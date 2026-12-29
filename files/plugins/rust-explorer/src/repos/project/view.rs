use super::*;
use ui::{fill, text, mix, kept_font, ui_face};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TRACKMOUSEEVENT, TME_LEAVE, TrackMouseEvent};

const TABS: [Tab; 3] = [Tab::Files, Tab::Changes, Tab::History];
pub(super) fn name(tab: Tab) -> &'static str {
    match tab {
        Tab::Files => t!("Файлы", "Files", es: "Archivos", cs: "Soubory", ja: "ファイル", pt: "Arquivos", zh: "文件", de: "Dateien", fr: "Fichiers", tr: "Dosyalar", tw: "檔案", ko: "파일", uk: "Файли", ar: "الملفات", pl: "Pliki"),
        Tab::Changes => t!("Изменения", "Changes", es: "Cambios", cs: "Změny", ja: "変更", pt: "Alterações", zh: "更改", de: "Änderungen", fr: "Modifications", tr: "Değişiklikler", tw: "變更", ko: "변경 사항", uk: "Зміни", ar: "التغييرات", pl: "Zmiany"),
        Tab::History => t!("История", "History", es: "Historial", cs: "Historie", ja: "履歴", pt: "Histórico", zh: "历史", de: "Verlauf", fr: "Historique", tr: "Geçmiş", tw: "歷程記錄", ko: "기록", uk: "Історія", ar: "السجل", pl: "Historia"),
    }
}

pub(super) fn header() -> i32 { sc(44) }
fn tab_width(w: i32) -> i32 { ((w - sc(16)) / 3).clamp(1, sc(116)) }
pub(super) fn has_bar(p: &Project) -> bool { TAB.get() == Tab::History && !p.detail }
fn start(p: &Project) -> i32 { if has_bar(p) { refs::start() } else if compose::shown(p) { compose::top() } else { header() + sc(44) } }
fn height(p: &Project) -> i32 { sc(if p.detail { 21 } else if TAB.get() == Tab::History { 52 } else { 48 }) }
fn visible(p: &Project, r: RECT) -> usize { ((r.bottom - if p.detail { diff::top(p, r) } else { start(p) }) / height(p)).max(1) as usize }
pub(super) unsafe fn client(h: HWND) -> RECT {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    r
}

pub(super) unsafe fn create(h: HWND) -> HWND {
    let inst = GetModuleHandleW(ptr::null());
    let class = w("ShelliteGitProject");
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW), ..Default::default() });
    let win = CreateWindowExW(0, class.as_ptr(), w("Git").as_ptr(), WS_CHILD | WS_CLIPCHILDREN | WS_VSCROLL, 0, 0, 0, 0,
        h, ptr::null_mut(), inst, ptr::null());
    if !win.is_null() {
        let light = winrust_common::style::style().light();
        SetWindowTheme(win, w(if light { "Explorer" } else { "DarkMode_Explorer" }).as_ptr(), ptr::null());
    }
    win
}

pub(super) unsafe fn sync(h: HWND) {
    let r = client(h);
    let bar = PROJECT.with_borrow_mut(|p| {
        let page = visible(p, r);
        p.top = p.top.min(p.len().saturating_sub(page));
        // Keep the history's client width stable when the compact list takes over the scrollbar.
        let panel = if p.detail { p.diff.compact_scroll(p, r) } else { p.refs.compact_scroll(r) };
        let (len, page, pos) = panel.unwrap_or((p.len(), page, p.top));
        let keep = if has_bar(p) || p.detail { SIF_DISABLENOSCROLL } else { 0 };
        SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_POS | SIF_PAGE | keep,
            nMax: len.saturating_sub(1) as i32, nPage: page as u32, nPos: pos as i32, ..Default::default() }
    });
    SetScrollInfo(h, SB_VERT, &bar, 1);
    compose::layout(h, client(h));
    InvalidateRect(h, ptr::null(), 0);
}

pub(super) unsafe fn step(h: HWND, vk: u32) {
    let r = client(h);
    PROJECT.with_borrow_mut(|p| {
        let page = visible(p, r);
        let last = p.len().saturating_sub(1);
        let pos = if p.detail { p.top } else { p.selected };
        let next = match vk {
            0x24 => 0, 0x23 => last,
            0x21 => pos.saturating_sub(page), 0x22 => (pos + page).min(last),
            0x26 => pos.saturating_sub(1), 0x28 => (pos + 1).min(last),
            0x25 if p.detail => { p.column = p.column.saturating_sub(12); return; }
            0x27 if p.detail => {
                let max = p.diff.width;
                p.column = (p.column + 12).min(max.saturating_sub(12));
                return;
            }
            _ => return,
        };
        if p.detail { p.diff.anchor = None; p.top = next; }
        else { p.selected = next; p.top = p.top.clamp((next + 1).saturating_sub(page), next); }
        p.hot = None;
    });
    sync(h);
}

fn hit(p: &Project, y: i32) -> Option<usize> {
    if y < start(p) || p.detail { return None; }
    let i = p.top + ((y - start(p)) / height(p)) as usize;
    (i < p.len()).then_some(i)
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = lp as i16 as i32;
    let y = (lp >> 16) as i16 as i32;
    if m == WM_LBUTTONDOWN {
        PROJECT.with_borrow(|p| {
            if y < header() { p.tab_motion.restart(); }
            else if p.detail { p.diff.motion.restart(); }
            else if compose::shown(p) { p.composer.motion.restart(); }
            else { p.bar.motion.restart(); }
        });
        InvalidateRect(h, ptr::null(), 0);
    }
    match m {
        WM_PAINT => paint_frame(h, |dc, r| PROJECT.with_borrow(|p| draw(dc, r, p))),
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            SetTextColor(dc, pal().text);
            SetBkColor(dc, ui::pill());
            SetDCBrushColor(dc, ui::pill());
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_COMMAND if operations::typing(lp as HWND) => {
            if wp >> 16 == 0x0200 { operations::cancel_name(); }
        }
        WM_COMMAND if compose::input(lp as HWND) => {
            if wp >> 16 == 0x0300 { compose::changed(h); }
            if matches!(wp >> 16, 0x0100 | 0x0200) { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_SIZE => sync(h),
        WM_TIMER if wp == toolbar::TIMER => toolbar::tick(h),
        WM_CHAR if PROJECT.with_borrow(|p| has_bar(p) && p.refs.focused) => {
            if let Some(c) = char::from_u32(wp as u32).filter(|c| !c.is_control()) {
                PROJECT.with_borrow_mut(|p| p.refs.type_char(c));
                sync(h);
            }
        }
        WM_RBUTTONUP if PROJECT.with_borrow(has_bar) => {
            let area = client(h);
            let row = PROJECT.with_borrow(|p| if p.refs.covers(area, x, y) { None } else { hit(p, y) });
            if let Some(i) = row { operations::history_menu(h, i, None); }
        }
        WM_LBUTTONDOWN if PROJECT.with_borrow(|p| p.detail) => {
            let width = client(h).right;
            PROJECT.with_borrow_mut(|p| p.diff.down = diff::hit_button(p, width, x, y));
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_LBUTTONDOWN => {
            if PROJECT.with_borrow(compose::shown) {
                let width = client(h).right;
                PROJECT.with_borrow_mut(|p| p.composer.down = compose::hit(p, width, x, y, hit(p, y)));
                InvalidateRect(h, ptr::null(), 0);
                return 0;
            }
            let action = toolbar::hit(client(h).right, header(), x, y);
            PROJECT.with_borrow_mut(|p| if has_bar(p) { p.bar.pressed = action; });
            if action.is_some() { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_LBUTTONUP if y >= header() && PROJECT.with_borrow(|p| p.detail) => {
            SetFocus(h);
            let area = client(h);
            let button = PROJECT.with_borrow_mut(|p| {
                let down = p.diff.down.take();
                let up = diff::hit_button(p, area.right, x, y);
                up.filter(|b| down == up || *b == diff::Button::Back)
            });
            if let Some(b) = button { diff::activate(h, b); }
            else { diff::files(h, |v, p| {
                if v.covers_files(p, area, x, y) { return v.click_files(p, area, y); }
                v.files_focused = false;
                false
            }); }
        }
        WM_LBUTTONUP => {
            if PROJECT.with_borrow(compose::shown) {
                let width = client(h).right;
                let (down, up) = PROJECT.with_borrow_mut(|p| (p.composer.down.take(), compose::hit(p, width, x, y, hit(p, y))));
                if down.is_some() || up.is_some() {
                    InvalidateRect(h, ptr::null(), 0);
                    if let Some(button) = up.filter(|_| down == up) { local::start(h, button); }
                    return 0;
                }
            }
            if let Some(a) = PROJECT.with_borrow_mut(|p| p.bar.pressed.take()) {
                InvalidateRect(h, ptr::null(), 0);
                if toolbar::hit(client(h).right, header(), x, y) == Some(a) && PROJECT.with_borrow(has_bar) {
                    if let Some((path, _)) = root() { remote::start(GetParent(h), path, a); }
                }
                return 0;
            }
            if y < header() {
                if x >= sc(8) {
                    let i = ((x - sc(8)) / tab_width(client(h).right)) as usize;
                    if let Some(tab) = TABS.get(i) { switch(*tab); }
                }
            } else if browsing() {
                SetFocus(h);
                let area = client(h);
                if PROJECT.with_borrow(|p| has_bar(p) && p.refs.covers(area, x, y)) {
                    choose_ref(h, |panel| panel.click(area, y));
                }
                else if let Some(i) = PROJECT.with_borrow(|p| hit(p, y)) { open(i); }
            }
        }
        WM_MOUSEMOVE | ui::WM_MOUSELEAVE => {
            let area = client(h);
            let hot = if m == WM_MOUSEMOVE {
                TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                PROJECT.with_borrow(|p| if has_bar(p) && p.refs.covers(area, x, y) { None } else { hit(p, y) })
            } else { None };
            let action = (m == WM_MOUSEMOVE).then(|| toolbar::hit(client(h).right, header(), x, y)).flatten();
            if PROJECT.with_borrow_mut(|p| {
                let tab = (m == WM_MOUSEMOVE && (0..header()).contains(&y) && x >= sc(8))
                    .then(|| (x - sc(8)) / tab_width(area.right)).filter(|&i| i < TABS.len() as i32);
                let tab_changed = std::mem::replace(&mut p.tab_hot, tab) != tab;
                if p.detail {
                    if m == ui::WM_MOUSELEAVE { p.diff.down = None; }
                    return tab_changed | diff::update(p, |v, p| v.hover(p, area, x, if m == WM_MOUSEMOVE { y } else { -1 }));
                }
                let prev = p.bar.hot;
                let before = p.composer.hot;
                p.composer.hot = if m == WM_MOUSEMOVE { compose::hit(p, area.right, x, y, hot) } else { p.composer.down = None; None };
                p.bar.hot = action.filter(|_| has_bar(p));
                if m == ui::WM_MOUSELEAVE { p.bar.pressed = None; }
                let changed = has_bar(p) && p.refs.hover(area, x, if m == WM_MOUSEMOVE { y } else { -1 });
                std::mem::replace(&mut p.hot, hot) != hot || prev != p.bar.hot || before != p.composer.hot || changed || tab_changed
            }) { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_MOUSEWHEEL | WM_VSCROLL if browsing() => {
            let r = client(h);
            if m == WM_MOUSEWHEEL {
                let mut pt = POINT { x, y };
                ScreenToClient(h, &mut pt);
                if PROJECT.with_borrow(|p| p.detail && p.diff.covers_files(p, r, pt.x, pt.y)) {
                    PROJECT.with_borrow_mut(|p| diff::update(p, |v, p| v.scroll_files(p, r, (wp >> 16) as i16 as i32)));
                    sync(h);
                    return 0;
                }
                if PROJECT.with_borrow(|p| has_bar(p) && p.refs.covers(r, pt.x, pt.y)) {
                    PROJECT.with_borrow_mut(|p| p.refs.scroll(r, (wp >> 16) as i16 as i32));
                    sync(h);
                    return 0;
                }
            }
            PROJECT.with_borrow_mut(|p| {
                let panel = if p.detail { p.diff.compact_scroll(p, r) } else { p.refs.compact_scroll(r) };
                let (len, page, top) = panel.unwrap_or((p.len(), visible(p, r), p.top));
                let (page, top) = (page as i32, top as i32);
                let next = if m == WM_MOUSEWHEEL {
                    let (steps, rest) = wheel_steps(p.wheel, (wp >> 16) as i16 as i32 * 3);
                    p.wheel = rest;
                    top - steps
                } else {
                    match wp as u16 as i32 {
                        SB_LINEUP => top - 1, SB_LINEDOWN => top + 1,
                        SB_PAGEUP => top - page, SB_PAGEDOWN => top + page,
                        SB_THUMBTRACK | SB_THUMBPOSITION => {
                            let mut info = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_TRACKPOS, ..Default::default() };
                            GetScrollInfo(h, SB_VERT, &mut info);
                            info.nTrackPos
                        }
                        SB_TOP => 0, SB_BOTTOM => len as i32, _ => top,
                    }
                };
                if panel.is_some() && p.detail { diff::update(p, |v, p| v.scroll_files_to(p, r, next.max(0) as usize)); }
                else if panel.is_some() { p.refs.scroll_to(r, next.max(0) as usize); }
                else { p.diff.anchor = None; p.top = next.max(0) as usize; }
                p.hot = None;
                p.composer.reset_hover();
            });
            sync(h);
        }
        WM_XBUTTONUP if wp >> 16 == 1 && PROJECT.with_borrow(|p| p.detail) => back(),
        WM_XBUTTONUP => nav(GetParent(h), wp >> 16 == 1),
        WM_DESTROY => { operations::cancel_name(); compose::destroy(); cancel(); release_frame(); }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

unsafe fn font(dc: HDC, size: i32, bold: bool) {
    SelectObject(dc, kept_font(size, if bold { 600 } else { 400 }, ui_face()) as _);
}
pub(in crate::repos) fn link() -> u32 { mix(pal().text, pal().accent, if winrust_common::style::style().light() { 0.7 } else { 0.5 }) }
fn green() -> u32 { if winrust_common::style::style().light() { 0x337219 } else { 0x71C051 } }
unsafe fn draw(dc: HDC, r: RECT, p: &Project) {
    let bg = ui::listbg();
    fill(dc, r, bg, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let old = SelectObject(dc, kept_font(13, 400, ui_face()) as _);
    let width = tab_width(r.right);
    let bottom = header();
    fill(dc, rc(0, bottom - 1, r.right, bottom), pal().line, 0);
    let mut tabs = ui::icon_motion::Frame::for_panel(&p.tab_motion, p.tab_hot.unwrap_or(-1));
    for (i, tab) in TABS.into_iter().enumerate() {
        let x = sc(8) + width * i as i32;
        let active = TAB.get() == tab;
        let color = if active { pal().text } else { pal().dim };
        let with_icon = width >= sc(103);
        if with_icon {
            SelectObject(dc, kept_font(15, 400, winrust_common::style::icon_face()) as _);
            tabs.draw(dc, Some(i as i32), ["\u{E8B7}", "\u{E70F}", "\u{E81C}"][i], rc(x, 0, x + sc(34), bottom), color, 15);
        }
        font(dc, 13, active);
        text(dc, name(tab), rc(x + if with_icon { sc(34) } else { 0 }, 0, x + width, bottom), color, if with_icon { DT_LEFT } else { DT_CENTER });
        if active { fill(dc, rc(x + sc(4), bottom - sc(3), x + width - sc(6), bottom), pal().accent, sc(2)); }
    }
    if tabs.finish_panel(&p.tab_motion) { SetTimer(WINDOW.get(), toolbar::TIMER, 16, None); }
    let right = r.right - sc(18);
    let room = right - sc(20) - width * 3;
    if room > sc(76) {
        font(dc, 12, true);
        let mut size = RECT::default();
        DrawTextW(dc, w(&p.branch).as_ptr(), -1, &mut size, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        let left = right - (size.right + sc(42)).min(room);
        fill(dc, rc(left, sc(9), right, sc(35)), mix(bg, pal().accent, 0.12), sc(8));
        super::super::view::fork(dc, left + sc(12), sc(22), link());
        text(dc, &p.branch, rc(left + sc(29), 0, right - sc(8), bottom), link(), DT_LEFT);
    }
    let mut graph = r;
    if has_bar(p) {
        p.bar.draw(WINDOW.get(), dc, r.right, header());
        graph.left = p.refs.draw(dc, r);
    }
    if browsing() && graph.left < graph.right { body(dc, graph, p); }
    if compose::shown(p) { compose::paint(dc, r, p); }
    SelectObject(dc, old);
}

unsafe fn body(dc: HDC, r: RECT, p: &Project) {
    if p.detail { return diff::draw(dc, r, p); }
    let start = start(p);
    if p.len() == 0 {
        let message = if p.loading { t!("Загрузка…", "Loading…", es: "Cargando…", cs: "Načítání…", ja: "読み込み中…", pt: "Carregando…", zh: "正在加载…", de: "Wird geladen…", fr: "Chargement…", tr: "Yükleniyor…", tw: "載入中…", ko: "불러오는 중…", uk: "Завантаження…", ar: "جارٍ التحميل…", pl: "Wczytywanie…") }
            else if p.failed { t!("Ошибка Git", "Cannot read Git data", es: "No se pudo leer Git", cs: "Data Gitu nelze načíst", ja: "Git を読み込めません", pt: "Não foi possível ler o Git", zh: "无法读取 Git 数据", de: "Git-Daten nicht lesbar", fr: "Lecture de Git impossible", tr: "Git verileri okunamadı", tw: "無法讀取 Git 資料", ko: "Git 데이터를 읽을 수 없음", uk: "Не вдалося прочитати дані Git", ar: "تعذّرت قراءة بيانات Git", pl: "Nie można odczytać danych Git") }
            else if TAB.get() == Tab::History { t!("Нет коммитов", "No commits yet", es: "Todavía no hay commits", cs: "Zatím žádné commity", ja: "コミットはまだありません", pt: "Ainda não há commits", zh: "还没有提交", de: "Noch keine Commits", fr: "Aucun commit pour l’instant", tr: "Henüz commit yok", tw: "尚無提交", ko: "아직 커밋 없음", uk: "Комітів ще немає", ar: "لا توجد عمليات إيداع بعد", pl: "Nie ma jeszcze commitów") }
            else { t!("Нет изменений", "No local changes", es: "Sin cambios locales", cs: "Žádné místní změny", ja: "ローカルの変更はありません", pt: "Sem alterações locais", zh: "没有本地更改", de: "Keine lokalen Änderungen", fr: "Aucune modification locale", tr: "Yerel değişiklik yok", tw: "沒有本機變更", ko: "로컬 변경 사항 없음", uk: "Немає локальних змін", ar: "لا توجد تغييرات محلية", pl: "Brak lokalnych zmian") };
        font(dc, 14, false);
        text(dc, message, rc(r.left, start, r.right, start + sc(90)), pal().dim, DT_CENTER);
    }
    let base = operations::marked(&p.root);
    for i in p.top..(p.top + visible(p, r) + 1).min(p.len()) {
        let top = start + (i - p.top) as i32 * height(p);
        let row = rc(r.left + sc(10), top, r.right - sc(10), top + height(p));
        if i == p.selected || p.hot == Some(i) {
            let color = if i == p.selected { mix(ui::listbg(), pal().accent, 0.11) } else { pal().hover };
            fill(dc, rc(row.left, top + sc(2), row.right, row.bottom - sc(2)), color, sc(7));
        }
        let lanes = graph::shown(p.lanes, row.right - row.left);
        // The line between two rows leaves the graph alone.
        let from = if TAB.get() == Tab::History { row.left + graph::width(lanes) } else { sc(18) };
        fill(dc, rc(from, row.bottom - 1, row.right - sc(8), row.bottom), pal().line, 0);
        if matches!(&p.rows[i], Item::Commit { hash, .. } if base.as_ref() == Some(hash)) {
            fill(dc, rc(row.left, top + sc(6), row.left + sc(3), row.bottom - sc(6)), pal().accent, sc(2));
        }
        entry(dc, row, &p.rows[i], lanes);
    }
}

pub(in crate::repos) unsafe fn measure(dc: HDC, s: &str) -> i32 {
    let mut size = RECT::default();
    DrawTextW(dc, w(s).as_ptr(), -1, &mut size, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
    size.right
}

/// The names on a commit, in front of what it says. Returns where that starts. `room` is the most they may take.
unsafe fn names(dc: HDC, mut x: i32, y: i32, room: i32, names: &[(graph::Kind, String)], color: u32) -> i32 {
    use graph::Kind;
    let end = x + room;
    font(dc, 12, true);
    for (i, (kind, name)) in names.iter().enumerate() {
        let left = names.len() - i;
        let more = if left > 1 { sc(34) } else { 0 };
        let wanted = measure(dc, name) + sc(16);
        // The first one is always there, shortened if need be; the rest only whole.
        if i > 0 && x + wanted + more > end {
            text(dc, &format!("+{left}"), rc(x, y - sc(9), x + sc(30), y + sc(9)), pal().dim, DT_LEFT);
            return x + sc(30);
        }
        let pill = rc(x, y - sc(9), x + wanted.min((end - x - more).max(sc(40))), y + sc(9));
        let (back, ink) = match kind {
            Kind::Head => (color, ui::listbg()),
            Kind::Branch => (mix(ui::listbg(), color, 0.18), color),
            Kind::Remote => (pal().active, pal().dim),
            Kind::Tag => (pal().active, pal().text),
        };
        fill(dc, pill, back, sc(if *kind == Kind::Tag { 5 } else { 18 }));
        text(dc, name, rc(pill.left + sc(8), pill.top, pill.right - sc(6), pill.bottom), ink, DT_LEFT);
        x = pill.right + sc(6);
    }
    x + if names.is_empty() { 0 } else { sc(2) }
}

/// One commit with its lines, for the list of projects. `lanes` is what all of them need.
pub(in crate::repos) unsafe fn commit_row(dc: HDC, r: RECT, item: &Item, lanes: usize) { entry(dc, r, item, graph::shown(lanes, r.right - r.left)); }

unsafe fn entry(dc: HDC, r: RECT, item: &Item, lanes: usize) {
    let y = (r.top + r.bottom) / 2;
    let left = r.left + sc(44);
    let right = r.right - sc(12);
    let wide = r.right - r.left > sc(500);
    match item {
        Item::File { path, old, code, staged } => {
            let (symbol, color) = match code {
                b'?' => ("?", green()), b'A' => ("A", green()), b'D' => ("D", ui::error_red()),
                b'U' => ("!", ui::error_red()), b'R' => ("R", link()), b'C' => ("C", link()),
                _ => ("M", if winrust_common::style::style().light() { 0x005987 } else { 0x53BFE3 }),
            };
            let tag = match code {
                b'?' => t!("Новый", "Untracked", es: "Sin seguimiento", cs: "Nesledováno", ja: "未追跡", pt: "Não rastreado", zh: "未跟踪", de: "Nicht verfolgt", fr: "Non suivi", tr: "İzlenmiyor", tw: "未追蹤", ko: "추적 안 됨", uk: "Не відстежується", ar: "غير متتبَّع", pl: "Nieśledzone"),
                b'U' => t!("Конфликт", "Conflict", es: "En conflicto", cs: "Konflikt", ja: "競合", pt: "Conflito", zh: "冲突", de: "Konflikt", fr: "Conflit", tr: "Çakışma", tw: "衝突", ko: "충돌", uk: "Конфлікт", ar: "تعارض", pl: "Konflikt"),
                _ if *staged => t!("В индексе", "Staged", es: "Preparado", cs: "Připraveno", ja: "ステージ済み", pt: "Preparado", zh: "已暂存", de: "Bereitgestellt", fr: "Indexé", tr: "Hazır", tw: "已暫存", ko: "스테이지됨", uk: "Підготовлено", ar: "مُجهّز", pl: "Przygotowane"),
                _ => t!("Изменён", "Unstaged", es: "Sin preparar", cs: "Nepřipraveno", ja: "未ステージ", pt: "Não preparado", zh: "未暂存", de: "Nicht bereitgestellt", fr: "Non indexé", tr: "Hazır değil", tw: "未暫存", ko: "스테이지 안 됨", uk: "Не підготовлено", ar: "غير مُجهّز", pl: "Nieprzygotowane"),
            };
            font(dc, 14, true);
            text(dc, symbol, rc(r.left, r.top, left, r.bottom), color, DT_CENTER);
            let end = right - sc(35);
            let pill = rc(end - sc(116), y - sc(12), end, y + sc(12));
            fill(dc, pill, mix(ui::listbg(), color, 0.12), sc(12));
            font(dc, 12, true);
            text(dc, tag, pill, color, DT_CENTER);
            let (parent, file) = path.rsplit_once('/').unwrap_or(("", path));
            let folder = old.as_deref().unwrap_or(parent);
            let end = pill.left - sc(8);
            font(dc, 14, true);
            text(dc, if file.is_empty() { path } else { file }, rc(left, r.top, end, if folder.is_empty() { r.bottom } else { y + sc(3) }), pal().text, DT_LEFT);
            if !folder.is_empty() {
                font(dc, 12, false);
                text(dc, folder, rc(left, y, end, r.bottom - sc(2)), pal().dim, DT_LEFT);
            }
        }
        Item::Commit { hash, author, date, subject, names: on, graph: lines } => {
            graph::draw(dc, r, lines, lanes, on.iter().any(|n| n.0 == graph::Kind::Head));
            let left = r.left + graph::width(lanes);
            let end = if wide { right - sc(100) } else { right };
            let from = names(dc, left, y - sc(11), (end - left) / 2, on, graph::ink(lines.color));
            font(dc, 14, true);
            text(dc, subject, rc(from, y - sc(22), end, y), pal().text, DT_LEFT);
            font(dc, 12, false);
            let meta = if wide { format!("{author}  ·  {date}") } else { format!("{date}  ·  {author}") };
            text(dc, &meta, rc(left, y, end, y + sc(22)), pal().dim, DT_LEFT);
            if wide {
                let badge = rc(right - sc(86), y - sc(13), right, y + sc(13));
                fill(dc, badge, pal().active, sc(7));
                SelectObject(dc, kept_font(13, 400, "Consolas") as _);
                text(dc, &hash[..8], badge, link(), DT_CENTER);
            }
        }
        _ => { font(dc, 13, true); text(dc, item.title(), r, link(), DT_CENTER); }
    }
}
