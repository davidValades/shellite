//! Beside the list: the graph of the project that is selected, and what to open it with.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use project::{Content, Item, commit_row};
use ui::{fill, text, mix, kept_font, ui_face};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TRACKMOUSEEVENT, TME_LEAVE, TrackMouseEvent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Spot { Commit(usize), Open, Editor, Pick, Terminal }

#[derive(Default)]
struct Side {
    path: PathBuf,
    items: Vec<Item>,
    lanes: usize,
    serial: u64,
    stop: Arc<AtomicBool>,
    state: State,
    top: usize,
    wheel: i32,
    hot: Option<Spot>,
}
#[derive(Clone, Copy, Default, PartialEq)]
enum State { #[default] Loading, Failed, Ready }

thread_local! {
    static SIDE: RefCell<Side> = RefCell::default();
    static WINDOW: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
}
const SOON: usize = 1;

fn head() -> i32 { sc(72) }
fn foot() -> i32 { sc(60) }
fn row() -> i32 { sc(52) }
fn fits(r: RECT) -> usize { ((r.bottom - head() - foot()) / row()).max(1) as usize }

/// How much of `width` it takes; nothing when the list would get too narrow.
pub(super) fn width(width: i32) -> i32 { if width < sc(700) { 0 } else { (width * 2 / 5).clamp(sc(310), sc(430)) } }
pub(super) fn shown() -> bool { !WINDOW.get().is_null() && unsafe { IsWindowVisible(WINDOW.get()) != 0 } }

pub(super) unsafe fn create(h: HWND) {
    let inst = GetModuleHandleW(ptr::null());
    let class = w("ShelliteRepositorySide");
    RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW), ..Default::default() });
    WINDOW.set(CreateWindowExW(0, class.as_ptr(), w("Git").as_ptr(), WS_CHILD, 0, 0, 0, 0, h, ptr::null_mut(), inst, ptr::null()));
}
pub(super) fn close() {
    let win = WINDOW.replace(ptr::null_mut());
    SIDE.with_borrow(|s| s.stop.store(true, Ordering::Relaxed));
    let serial = SIDE.with_borrow(|s| s.serial + 1);
    SIDE.set(Side { serial, ..Default::default() });
    if !win.is_null() { unsafe { DestroyWindow(win); } }
}
pub(super) unsafe fn place(x: i32, y: i32, width: i32, height: i32) {
    let win = WINDOW.get();
    if win.is_null() { return; }
    let before = shown();
    SetWindowPos(win, HWND_TOP, x, y, width, height, SWP_NOACTIVATE | if width > 0 { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW });
    if !before && width > 0 { load(false); }
}
pub(super) fn dirty() { if !WINDOW.get().is_null() { unsafe { InvalidateRect(WINDOW.get(), ptr::null(), 0); } } }

/// The selection moved with the keyboard: it may go on moving.
pub(super) fn soon() {
    if shown() { unsafe { SetTimer(WINDOW.get(), SOON, 140, None); } }
    dirty();
}
/// Reads the graph of the selected project, unless it is there already.
pub(super) fn load(again: bool) {
    dirty();
    if !shown() { return; }
    let Some(path) = PAGE.with_borrow(|p| p.path(p.selected)) else { return };
    let task = SIDE.with_borrow_mut(|s| {
        if s.path == path && !again { return None; }
        s.stop.store(true, Ordering::Relaxed);
        s.serial += 1;
        s.stop = Arc::default();
        if s.path != path { s.items = Vec::new(); s.top = 0; s.state = State::Loading; }
        s.path = path.clone();
        s.hot = None;
        Some((s.serial, s.stop.clone()))
    });
    let Some((serial, stop)) = task else { return };
    let hwnd = unsafe { GetParent(WINDOW.get()) } as isize;
    if std::thread::Builder::new().name("repo-graph".into()).spawn(move || {
        let content = project::graph_of(&path, &|| stop.load(Ordering::Relaxed));
        if !stop.load(Ordering::Relaxed) { let _ = wm::ROWS.post(hwnd, listing::Answer::Repos(Update::Graph(serial, content))); }
    }).is_err() { received(serial, Content::Failed); }
}
pub(super) fn received(serial: u64, content: Content) {
    SIDE.with_borrow_mut(|s| {
        if s.serial != serial { return; }
        match content {
            Content::List(mut items) => {
                items.retain(|i| matches!(i, Item::Commit { .. }));
                s.lanes = project::lanes(&items);
                s.items = items;
                s.state = State::Ready;
            }
            _ => { s.items = Vec::new(); s.state = State::Failed; }
        }
    });
    dirty();
}

/// Open, the editor, the arrow beside it, and the terminal.
fn buttons(r: RECT) -> [(Spot, RECT); 4] {
    let (left, right, gap) = (sc(16), r.right - sc(14), sc(8));
    let (top, bottom) = (r.bottom - sc(48), r.bottom - sc(12));
    let room = right - left - 2 * gap;
    let (first, last) = (room * 25 / 100, room * 28 / 100);
    let middle = (left + first + gap, right - last - gap);
    [(Spot::Open, rc(left, top, left + first, bottom)), (Spot::Editor, rc(middle.0, top, middle.1 - sc(30), bottom)),
     (Spot::Pick, rc(middle.1 - sc(30), top, middle.1, bottom)), (Spot::Terminal, rc(right - last, top, right, bottom))]
}
fn hit(r: RECT, x: i32, y: i32) -> Option<Spot> {
    if let Some(b) = buttons(r).iter().find(|b| ui::inside(&b.1, x, y)) { return Some(b.0); }
    if y < head() || y >= r.bottom - foot() { return None; }
    SIDE.with_borrow(|s| {
        let i = s.top + ((y - head()) / row()) as usize;
        (i < s.items.len()).then_some(Spot::Commit(i))
    })
}

pub(super) unsafe fn act_editor(h: HWND, pick: bool) {
    let Some(path) = PAGE.with_borrow(|p| p.path(p.selected)) else { return };
    let (list, place) = PAGE.with_borrow(|p| (p.editors.clone(), p.editor));
    let (list, place) = if pick || list.is_empty() {
        let Some(new) = editors::pick(h, &list, place) else { return };
        new
    } else { (list, place) };
    if let Some(editor) = list.get(place) { editors::open(h, editor, &path); }
    PAGE.with_borrow_mut(|p| { p.editors = list; p.editor = place; });
    dirty();
}
pub(super) unsafe fn act_terminal(h: HWND) {
    if let Some(path) = PAGE.with_borrow(|p| p.path(p.selected)) { editors::terminal(h, &path); }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    match m {
        WM_PAINT => paint_frame(h, |dc, r| PAGE.with_borrow(|p| SIDE.with_borrow(|s| draw(dc, r, p, s)))),
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == SOON => { KillTimer(h, SOON); load(false); }
        WM_MOUSEMOVE | ui::WM_MOUSELEAVE => {
            let hot = if m == WM_MOUSEMOVE {
                TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                hit(r, x, y)
            } else { None };
            if SIDE.with_borrow_mut(|s| std::mem::replace(&mut s.hot, hot)) != hot { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_MOUSEWHEEL => {
            SIDE.with_borrow_mut(|s| {
                let (steps, rest) = wheel_steps(s.wheel, (wp >> 16) as i16 as i32 * 3);
                s.wheel = rest;
                s.top = (s.top as i32 - steps).clamp(0, s.items.len().saturating_sub(fits(r)) as i32) as usize;
                s.hot = None;
            });
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_LBUTTONUP => {
            SetFocus(PANEL.get());
            let main = GetParent(h);
            let Some(path) = PAGE.with_borrow(|p| p.path(p.selected)) else { return 0 };
            match hit(r, x, y) {
                Some(Spot::Open) => go(main, path),
                Some(Spot::Editor) => act_editor(main, false),
                Some(Spot::Pick) => act_editor(main, true),
                Some(Spot::Terminal) => act_terminal(main),
                Some(Spot::Commit(i)) => {
                    // The graph can still be that of the project selected before.
                    let commit = SIDE.with_borrow(|s| match s.items.get(i) { Some(Item::Commit { hash, .. }) if s.path == path => Some(hash.clone()), _ => None });
                    if let Some(hash) = commit { project::open_at(&path, hash); go(main, path); }
                }
                None => {}
            }
        }
        WM_XBUTTONUP => nav(GetParent(h), wp >> 16 == 1),
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

unsafe fn font(dc: HDC, size: i32, bold: bool) { SelectObject(dc, kept_font(size, if bold { 600 } else { 400 }, ui_face()) as _); }

unsafe fn draw(dc: HDC, r: RECT, p: &Page, s: &Side) {
    let bg = ui::listbg();
    fill(dc, r, bg, 0);
    fill(dc, rc(0, 0, 1, r.bottom), pal().line, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let old = SelectObject(dc, kept_font(18, 600, ui_face()) as _);
    let place = p.shown.get(p.selected).copied();
    let (Some(place), Some(cat)) = (place, &p.catalog) else { SelectObject(dc, old); return };
    let repo = &cat.rows[place];
    let right = r.right - sc(14);
    text(dc, &repo.name, rc(sc(18), sc(11), right, sc(39)), pal().text, DT_LEFT);
    font(dc, 13, false);
    let (words, color) = view::state(p.checks[place], true);
    let words_w = project::measure(dc, &words);
    let room = right - sc(18);
    text(dc, &words, rc(sc(18), sc(38), right, sc(60)), color, DT_LEFT);
    let branch_x = sc(18) + words_w.min(room) + sc(14);
    if right - branch_x > sc(60) {
        view::fork(dc, branch_x, sc(49), pal().dim);
        text(dc, &repo.branch, rc(branch_x + sc(15), sc(38), right, sc(60)), pal().dim, DT_LEFT);
    }

    let end = r.bottom - foot();
    if s.items.is_empty() || s.path != repo.path {
        let message = match s.state {
            State::Failed => t!("Нет истории", "No history to show", es: "No se pudo leer el historial"),
            State::Ready => t!("Нет коммитов", "No commits yet", es: "Todavía no hay commits"),
            State::Loading => "",
        };
        font(dc, 14, false);
        if s.path == repo.path { text(dc, message, rc(0, head(), r.right, head() + sc(90)), pal().dim, DT_CENTER); }
    } else {
        for (k, item) in s.items.iter().enumerate().skip(s.top).take(fits(r) + 1) {
            let top = head() + (k - s.top) as i32 * row();
            let b = rc(sc(8), top, r.right - sc(8), top + row());
            if s.hot == Some(Spot::Commit(k)) { fill(dc, rc(b.left, top + sc(2), b.right, b.bottom - sc(2)), pal().hover, sc(8)); }
            commit_row(dc, b, item, s.lanes);
        }
        // The rows run on under the buttons.
        fill(dc, rc(1, end, r.right, r.bottom), bg, 0);
        let all = s.items.len() as i32;
        let fit = fits(r) as i32;
        if all > fit {
            let (track, size) = (end - head(), ((end - head()) * fit / all).max(sc(28)));
            let y = head() + (track - size) * s.top as i32 / (all - fit).max(1);
            fill(dc, rc(r.right - sc(5), y, r.right - sc(2), y + size), mix(bg, pal().text, 0.25), sc(3));
        }
    }
    for (spot, b) in buttons(r) {
        let hot = s.hot == Some(spot);
        let main = spot == Spot::Open;
        let back = if main { mix(pal().accent, pal().text, if hot { 0.12 } else { 0.0 }) } else { mix(bg, pal().text, if hot { 0.17 } else { 0.09 }) };
        // The two halves of the editor's button are one shape with a line between them.
        match spot {
            Spot::Editor => { fill(dc, b, back, sc(16)); fill(dc, rc(b.right - sc(12), b.top, b.right, b.bottom), back, 0); }
            Spot::Pick => { fill(dc, b, back, sc(16)); fill(dc, rc(b.left, b.top, b.left + sc(12), b.bottom), back, 0); fill(dc, rc(b.left, b.top + sc(8), b.left + 1, b.bottom - sc(8)), mix(bg, pal().text, 0.3), 0); }
            _ => fill(dc, b, back, sc(16)),
        }
        font(dc, 13, true);
        let short; // its whole name is in the menu
        let label = match spot {
            Spot::Open => t!("Открыть", "Open", es: "Abrir"),
            Spot::Terminal => editors::terminal_name(),
            Spot::Editor => {
                short = p.editors.get(p.editor).map(|e| e.name.replace("Visual Studio", "VS"));
                short.as_deref().unwrap_or(t!("Редактор…", "Editor…", es: "Editor…"))
            }
            _ => {
                SelectObject(dc, kept_font(11, 400, winrust_common::style::icon_face()) as _);
                "\u{E70D}"
            }
        };
        let ink = if main { ink_on(pal().accent) } else { pal().text };
        text(dc, label, rc(b.left + sc(6), b.top, b.right - sc(if spot == Spot::Editor { 2 } else { 6 }), b.bottom), ink, DT_CENTER);
    }
    SelectObject(dc, old);
}

/// Black or white, whichever reads better on `c`.
fn ink_on(c: u32) -> u32 {
    let (r, g, b) = (c & 255, c >> 8 & 255, c >> 16 & 255);
    if r * 299 + g * 587 + b * 114 > 140_000 { 0x0018_1410 } else { 0x00FF_FFFF }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_fit_and_do_not_overlap() {
        for w in [310, 349, 430] {
            let r = rc(0, 0, w, 600);
            let all = buttons(r);
            assert!(all.windows(2).all(|p| p[0].1.right <= p[1].1.left) && all[3].1.right < w && all.iter().all(|b| b.1.right - b.1.left >= 30));
        }
        assert_eq!(super::width(500), 0);
    }

    #[test]
    fn the_ink_reads_on_the_accent() {
        assert_eq!((ink_on(0x00FF_8A0A), ink_on(0x0080_DE4A)), (0x00FF_FFFF, 0x0018_1410));
    }
}
