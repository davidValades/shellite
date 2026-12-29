//! Changes tab. The system edit control owns text selection, IME, clipboard and undo.
use super::*;
use ui::{fill, text, mix, kept_font, ui_face, icon_motion};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Button { Toggle(usize), Commit(bool) }

impl Button {
    fn id(self) -> i32 { match self { Self::Toggle(i) => i as i32, Self::Commit(false) => -2, Self::Commit(true) => -3 } }
}

#[derive(Default)]
pub(super) struct Composer {
    pub staged: usize,
    conflicts: bool,
    has_message: bool,
    pub hot: Option<Button>,
    pub down: Option<Button>,
    pub restore: Option<(usize, usize)>,
    pub(super) motion: icon_motion::Panel,
}

thread_local! { static INPUT: Cell<HWND> = const { Cell::new(ptr::null_mut()) }; }

pub(super) fn shown(p: &Project) -> bool { TAB.get() == Tab::Changes && !p.detail }
pub(super) fn staged_label() -> &'static str { t!("В индексе", "Staged", es: "Preparados", cs: "Připraveno", ja: "ステージ済み", pt: "Preparados", zh: "已暂存", de: "Vorgemerkt", fr: "Indexés", tr: "Hazırlanan", tw: "已暫存", ko: "스테이징됨", uk: "Підготовлено", ar: "جاهزة", pl: "Przygotowane") }
fn hint() -> &'static str { t!("Сообщение коммита", "Commit message", es: "Mensaje del commit", cs: "Zpráva commitu", ja: "コミットメッセージ", pt: "Mensagem do commit", zh: "提交信息", de: "Commit-Nachricht", fr: "Message de commit", tr: "Commit mesajı", tw: "提交訊息", ko: "커밋 메시지", uk: "Повідомлення коміту", ar: "رسالة الإيداع", pl: "Opis commitu") }

impl Composer {
    pub fn ready(&self) -> bool { self.staged > 0 && !self.conflicts && self.has_message }
    pub fn update(&mut self, rows: &[Item]) {
        self.staged = rows.iter().filter(|i| matches!(i, Item::File { staged: true, .. })).count();
        self.conflicts = rows.iter().any(|i| matches!(i, Item::File { code: b'U', .. }));
    }
    pub fn reset_hover(&mut self) { self.down = None; self.hot = None; self.motion = Default::default(); }
}

pub(super) fn message() -> String {
    let edit = INPUT.get();
    if edit.is_null() { return String::new(); }
    unsafe {
        let mut data = vec![0; GetWindowTextLengthW(edit).max(0) as usize + 1];
        let n = GetWindowTextW(edit, data.as_mut_ptr(), data.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&data[..n])
    }
}
pub(super) fn clear() {
    if !INPUT.get().is_null() { unsafe { SetWindowTextW(INPUT.get(), w("").as_ptr()); } }
}
pub(super) fn destroy() { INPUT.set(ptr::null_mut()); }
pub(super) fn input(h: HWND) -> bool { !h.is_null() && h == INPUT.get() }
pub(super) fn changed(win: HWND) {
    let present = !message().trim().is_empty();
    if PROJECT.with_borrow_mut(|p| std::mem::replace(&mut p.composer.has_message, present)) != present {
        unsafe { InvalidateRect(win, ptr::null(), 0); }
    }
}

pub(super) fn top() -> i32 { sc(176) }
fn bar(width: i32) -> [(Button, RECT); 2] {
    let right = width - sc(14);
    let step = ((width - sc(20)) / 2).clamp(1, sc(156));
    [false, true].map(|push| {
        let x = right - if push { 0 } else { step };
        (Button::Commit(push), rc(x - step + sc(7), sc(131), x, sc(165)))
    })
}

pub(super) unsafe fn layout(win: HWND, area: RECT) {
    let mut edit = INPUT.get();
    if !PROJECT.with_borrow(shown) {
        if !edit.is_null() && IsWindowVisible(edit) != 0 { ShowWindow(edit, SW_HIDE); }
        return;
    }
    if edit.is_null() {
        edit = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(),
            WS_CHILD | WS_TABSTOP | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32, 0, 0, 0, 0,
            win, ptr::null_mut(), GetModuleHandleW(ptr::null()), ptr::null());
        if edit.is_null() { return; }
        INPUT.set(edit);
        SendMessageW(edit, 0x00C5, 8192, 0); // EM_SETLIMITTEXT
    }
    let has_message = !message().trim().is_empty();
    PROJECT.with_borrow_mut(|p| p.composer.has_message = has_message);
    SendMessageW(edit, WM_SETFONT, kept_font(14, 400, ui_face()) as usize, 0);
    SetWindowPos(edit, HWND_TOP, sc(23), sc(79), (area.right - sc(46)).max(1), sc(39), SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

fn toggle(r: RECT) -> RECT {
    let y = (r.top + r.bottom) / 2;
    rc(r.right - sc(37), y - sc(16), r.right - sc(5), y + sc(16))
}

pub(super) fn hit(p: &Project, width: i32, x: i32, y: i32, index: Option<usize>) -> Option<Button> {
    if !shown(p) || p.loading || p.failed || local::busy() || remote::busy().is_some() { return None; }
    if let Some(i) = index {
        let row = top() + (i - p.top) as i32 * sc(48);
        let b = toggle(rc(sc(10), row, width - sc(10), row + sc(48)));
        if matches!(p.rows.get(i), Some(Item::File { code: b'U', .. })) { return None; }
        return ui::inside(&b, x, y).then_some(Button::Toggle(i));
    }
    if !p.composer.ready() { return None; }
    bar(width).into_iter().find(|(_, b)| ui::inside(b, x, y)).map(|(a, _)| a)
}

pub(super) unsafe fn key(win: HWND, msg: &MSG, mods: u32) -> bool {
    use winrust_common::shortcuts::{MOD_CONTROL, MOD_SHIFT};
    let typing = input(msg.hwnd);
    if !typing && msg.hwnd != win { return false; }
    let vk = msg.wParam;
    let first = msg.lParam & (1 << 30) == 0;
    if vk == 0x0d && (mods == MOD_CONTROL || mods == MOD_CONTROL | MOD_SHIFT) {
        if first { local::start(win, Button::Commit(mods & MOD_SHIFT != 0)); }
    } else if (vk == 9 && (mods == 0 || mods == MOD_SHIFT)) || (typing && vk == 0x1b && mods == 0) {
        SetFocus(if typing { win } else { INPUT.get() });
    } else if !typing && mods == 0 && vk == 0x20 {
        if first { local::start(win, Button::Toggle(PROJECT.with_borrow(|p| p.selected))); }
    } else { return false; }
    true
}

pub(super) unsafe fn paint(dc: HDC, area: RECT, p: &Project) {
    let c = &p.composer;
    let busy = local::busy() || remote::busy().is_some();
    let ready = c.ready() && !busy && !p.loading && !p.failed;
    let hot = c.hot.filter(|_| !busy);
    let mut frame = icon_motion::Frame::for_panel(&c.motion, hot.map_or(-1, Button::id));
    let bg = ui::listbg();
    let right = area.right - sc(14);
    SelectObject(dc, kept_font(13, 600, ui_face()) as _);
    text(dc, hint(), rc(sc(16), sc(46), right / 2, sc(73)), pal().text, DT_LEFT);
    let status = if busy || p.loading { "…".into() } else { format!("{}  {} / {}", staged_label(), c.staged, p.rows.len()) };
    text(dc, &status, rc(right / 2, sc(46), right, sc(73)), view::link(), DT_RIGHT);
    let field = rc(sc(14), sc(73), right, sc(124));
    fill(dc, field, ui::pill(), sc(9));
    if input(GetFocus()) { fill(dc, rc(field.left + sc(4), field.bottom - sc(2), right - sc(4), field.bottom), pal().accent, sc(2)); }
    let buttons = bar(area.right);
    if buttons[0].1.left > sc(170) {
        SelectObject(dc, kept_font(12, 400, ui_face()) as _);
        text(dc, "Ctrl + Enter  ·  Commit", rc(sc(17), sc(131), buttons[0].1.left - sc(6), sc(165)), pal().dim, DT_LEFT);
    }
    for (a, b) in buttons {
        let push = a == Button::Commit(true);
        let over = ready && hot == Some(a);
        let ink = if !ready { pal().dim } else if push { view::link() } else { pal().text };
        let strength = if over && c.down == hot { 0.32 } else if over { 0.23 } else if ready { 0.14 } else { 0.05 };
        fill(dc, b, mix(bg, if ready { pal().accent } else { pal().text }, strength), sc(9));
        let label = if push { "Commit & Push" } else { "Commit" };
        SelectObject(dc, kept_font(13, 600, ui_face()) as _);
        let x = b.left + ((b.right - b.left - view::measure(dc, label) - sc(23)) / 2).max(0);
        text(dc, label, rc(x + sc(23), b.top, b.right, b.bottom), ink, DT_LEFT);
        SelectObject(dc, kept_font(14, 400, winrust_common::style::icon_face()) as _);
        frame.draw(dc, Some(a.id()), if push { "\u{E74A}" } else { "\u{E73E}" }, rc(x, b.top, x + sc(20), b.bottom), ink, 14);
    }
    fill(dc, rc(0, top() - 1, area.right, top()), pal().line, 0);
    for (i, item) in p.rows.iter().enumerate().skip(p.top) {
        let y = top() + (i - p.top) as i32 * sc(48);
        if y >= area.bottom { break; }
        let Item::File { code, staged, .. } = item else { continue };
        if *code == b'U' { continue; }
        let b = toggle(rc(sc(10), y, area.right - sc(10), y + sc(48)));
        let id = Button::Toggle(i);
        let over = hot == Some(id);
        if over { fill(dc, b, mix(bg, pal().accent, if c.down == hot { 0.28 } else { 0.16 }), sc(8)); }
        let ink = if busy { pal().dim } else if over { view::link() } else { pal().text };
        SelectObject(dc, kept_font(15, 400, if *staged { ui_face() } else { winrust_common::style::icon_face() }) as _);
        frame.draw(dc, Some(id.id()), if *staged { "−" } else { "\u{E710}" }, b, ink, 15);
    }
    if frame.finish_panel(&c.motion) { SetTimer(WINDOW.get(), toolbar::TIMER, 16, None); }
}
