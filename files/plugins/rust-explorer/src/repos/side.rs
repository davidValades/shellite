//! Beside the list of projects, the graph of the one that is selected; beside the files of a folder, that of the project the
//! folder belongs to. And what to open it with.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use project::{Content, Item, commit_row};
use ui::{fill, text, mix, kept_font, ui_face};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TRACKMOUSEEVENT, TME_LEAVE, TrackMouseEvent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Spot { Grip, Commit(usize), Open, Editor, Pick, Terminal, Close, Document(readme::Action), Git(remote::Action), References }

/// Whose graph it is.
struct Subject { path: PathBuf, name: String, branch: String, check: Check, folder: bool }

#[derive(Default)]
struct Side {
    bar: toolbar::Bar,
    reference_motion: ui::icon_motion::Panel,
    reader: readme::Reader,
    path: PathBuf,
    items: Vec<Item>,
    lanes: usize,
    serial: u64,
    stop: Arc<AtomicBool>,
    state: State,
    /// Of the project whose files are shown. The list of projects has its own.
    branch: String,
    check: Check,
    read: Option<std::time::Instant>,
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

impl Side {
    fn bar_top(&self) -> i32 { sc(if self.reader.tabs() { 114 } else { 72 }) }
    fn head(&self) -> i32 { self.bar_top() + if self.reader.reading() { 0 } else { toolbar::height() + sc(34) } }
    fn references(&self, r: RECT) -> RECT { rc(sc(14), self.head() - sc(34), r.right - sc(14), self.head() - sc(4)) }
    fn task(&self) -> readme::Task {
        readme::Task { hwnd: unsafe { GetParent(WINDOW.get()) } as isize, serial: self.serial, root: self.path.clone(), stop: self.stop.clone() }
    }
}
fn foot() -> i32 { sc(60) }
fn row() -> i32 { sc(52) }
fn fits(r: RECT, s: &Side) -> usize { ((r.bottom - s.head() - foot()) / row()).max(1) as usize }

/// Switched off for folders with its cross, and on again from the menu. Kept for the next time, as the details pane is.
fn marker() -> PathBuf { place_file().with_file_name("git-pane-off") }
thread_local! { static OFF: Cell<Option<bool>> = const { Cell::new(None) }; }
pub(crate) fn enabled() -> bool {
    let off = OFF.get().unwrap_or_else(|| marker().exists());
    OFF.set(Some(off));
    !off
}
/// The menu item and the cross. The details pane has the same place: whoever is asked for last is shown.
pub(crate) unsafe fn toggle(h: HWND) {
    // It is on, but the window is too narrow for both: then the history takes the place of the files.
    if enabled() && !crate::details::enabled() && !shown() && !project::browsing() { return project::history(); }
    let on = !enabled() || crate::details::enabled();
    OFF.set(Some(!on));
    let file = marker();
    if on { let _ = fs::remove_file(file); }
    else {
        if let Some(dir) = file.parent() { let _ = fs::create_dir_all(dir); }
        let _ = fs::write(file, "");
    }
    if on && crate::details::enabled() { crate::details::toggle(h); }
    project::beside_files(h, false);
}

/// Whether `dir` belongs to the project whose graph is here already. Then it stays while the branch is read again.
pub(super) fn holds(dir: &Path) -> bool { SIDE.with_borrow(|s| !s.path.as_os_str().is_empty() && dir.starts_with(&s.path)) }

/// How much of `width` it takes beside the files of a folder.
pub(crate) fn beside_files(width: i32) -> i32 {
    let here = !WINDOW.get().is_null() && PANEL.get().is_null() && enabled() && !crate::details::enabled() && !project::browsing();
    if !here || room(width) == 0 { return 0; }
    // Laying out can happen while the folder is being changed.
    let dir = ST.with(|s| s.try_borrow().map(|s| s.dir.clone())).unwrap_or_default();
    if project::root().is_some() || holds(&dir) { room(width) } else { 0 }
}
fn room(width: i32) -> i32 { splitter::width(width, true) }

fn subject(p: &Page) -> Option<Subject> {
    if !PANEL.get().is_null() {
        let place = *p.shown.get(p.selected)?;
        let repo = &p.catalog.as_ref()?.rows[place];
        return Some(Subject { path: repo.path.clone(), name: repo.name.clone(), branch: repo.branch.clone(), check: p.checks[place], folder: false });
    }
    // Coming from the list the folder is there before its branch is known again.
    let (path, branch) = project::root().or_else(|| SIDE.with_borrow(|s| (!s.path.as_os_str().is_empty()).then(|| (s.path.clone(), s.branch.clone()))))?;
    let name = path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy()).into_owned();
    Some(Subject { name, branch, check: SIDE.with_borrow(|s| s.check), path, folder: true })
}

/// How much of `width` it takes; nothing when the list would get too narrow.
pub(super) fn width(width: i32) -> i32 { splitter::width(width, false) }
pub(crate) fn shown() -> bool { !WINDOW.get().is_null() && unsafe { IsWindowVisible(WINDOW.get()) != 0 } }
pub(crate) fn dragging() -> bool { splitter::dragging() }
pub(crate) unsafe fn redraw() {
    let win = WINDOW.get();
    if !win.is_null() { RedrawWindow(win, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_NOERASE | RDW_UPDATENOW); }
}

pub(super) unsafe fn create(h: HWND) {
    if !WINDOW.get().is_null() { return; }
    splitter::restore();
    let inst = GetModuleHandleW(ptr::null());
    let class = w("ShelliteRepositorySide");
    RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW), ..Default::default() });
    WINDOW.set(CreateWindowExW(0, class.as_ptr(), w("Git").as_ptr(), WS_CHILD, 0, 0, 0, 0, h, ptr::null_mut(), inst, ptr::null()));
}
pub(super) fn exists() -> bool { !WINDOW.get().is_null() }
pub(super) fn close() {
    let win = WINDOW.replace(ptr::null_mut());
    splitter::reset();
    SIDE.with_borrow(|s| s.stop.store(true, Ordering::Relaxed));
    let serial = SIDE.with_borrow(|s| s.serial + 1);
    SIDE.set(Side { serial, ..Default::default() });
    readme::trim();
    if !win.is_null() { unsafe { DestroyWindow(win); } }
    if PANEL.get().is_null() && !project::browsing() { release_frame(); }
}
pub(crate) unsafe fn place(x: i32, y: i32, width: i32, height: i32) {
    let win = WINDOW.get();
    if win.is_null() { return; }
    let before = shown();
    SetWindowPos(win, HWND_TOP, x, y, width, height, SWP_NOACTIVATE | if width > 0 { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW });
    if !before && width > 0 { load(false); }
    if before && width <= 0 {
        KillTimer(win, SOON);
        SIDE.with_borrow_mut(|s| {
            s.stop.store(true, Ordering::Relaxed);
            s.serial += 1;
            s.reader = Default::default();
            s.items = Vec::new();
            s.read = None;
        });
        readme::trim();
        if PANEL.get().is_null() && !project::browsing() { release_frame(); }
    }
}
pub(super) fn dirty() { if !WINDOW.get().is_null() { unsafe { InvalidateRect(WINDOW.get(), ptr::null(), 0); } } }

pub(super) fn graph_root() -> Option<PathBuf> {
    if !shown() { return None; }
    let path = PAGE.with_borrow(subject)?.path;
    SIDE.with_borrow(|s| (s.path == path && !s.reader.reading()).then_some(path))
}

pub(super) fn refresh_graph(root: &Path) {
    if SIDE.with_borrow_mut(|s| {
        if s.path != root || s.reader.reading() { return false; }
        s.read = None;
        s.top = 0;
        true
    }) { load(true); }
}

/// The selection moved with the keyboard: it may go on moving.
pub(super) fn soon() {
    if shown() { unsafe { SetTimer(WINDOW.get(), SOON, 140, None); } }
    dirty();
}
/// From the list into the selected project: what is known goes along.
pub(super) fn keep_for(dir: &Path) -> bool {
    let known = PAGE.with_borrow(subject).filter(|k| holds(dir) && dir.starts_with(&k.path));
    let Some(known) = known else { return false };
    SIDE.with_borrow_mut(|s| { s.branch = known.branch; s.check = known.check; s.read = None; });
    true
}
/// Reads the graph of the project, unless it is there already.
pub(super) fn load(again: bool) {
    dirty();
    if !shown() { return; }
    let Some(Subject { path, branch, folder, .. }) = PAGE.with_borrow(subject) else {
        SIDE.with_borrow_mut(|s| {
            s.stop.store(true, Ordering::Relaxed);
            *s = Side { serial: s.serial + 1, ..Default::default() };
        });
        return;
    };
    let wants_editors = folder && PAGE.with_borrow(|p| p.editors.is_empty());
    let task = SIDE.with_borrow_mut(|s| {
        // Beside files the state has to be read as well, even when the graph has come along from the list.
        let stale = again || s.read.is_none();
        if s.path == path && !stale { return None; }
        // A window that is brought to the front again and again must not start Git each time.
        if s.path == path && s.read.is_some_and(|t| t.elapsed().as_millis() < 1000) { return None; }
        s.read = Some(std::time::Instant::now());
        s.branch = branch.clone();
        s.stop.store(true, Ordering::Relaxed);
        s.serial += 1;
        s.stop = Arc::default();
        if s.path != path { s.reader = Default::default(); s.items = Vec::new(); s.top = 0; s.state = State::Loading; s.check = Check::Waiting; }
        s.path = path.clone();
        s.bar = Default::default();
        s.hot = None;
        Some((s.serial, s.stop.clone()))
    });
    let Some((serial, stop)) = task else { return };
    let hwnd = unsafe { GetParent(WINDOW.get()) } as isize;
    if std::thread::Builder::new().name("repo-graph".into()).spawn(move || {
        let cancelled = || stop.load(Ordering::Relaxed);
        let post = |update| !cancelled() && wm::ROWS.post(hwnd, listing::Answer::Repos(update)).is_ok();
        let home = readme::discover(&path, &cancelled);
        let graph = matches!(home, readme::Reply::Home(_, None));
        if !post(Update::Reader(serial, Box::new(home))) { return; }
        if graph && !post(Update::Graph(serial, project::graph_of(&path, &cancelled))) { return; }
        if !post(Update::Reader(serial, Box::new(readme::website(&path, &branch, &cancelled)))) || !folder { return; }
        let state = status::executable().and_then(|git| status::inspect(&git, &path, &cancelled));
        if post(Update::State(serial, state)) && wants_editors { 
            let (editors, editor) = editors::find();
            post(Update::Editors(Found { editors, editor, pending: None }));
         }
    }).is_err() { received(serial, Content::Failed); }
}
pub(super) fn document(h: HWND, serial: u64, reply: readme::Reply) {
    let folder = SIDE.with_borrow_mut(|s| {
        if s.serial != serial { return None; }
        let dir = s.reader.receive(reply);
        if s.reader.reading() { s.items = Vec::new(); s.top = 0; }
        dirty();
        dir
    });
    if let Some(dir) = folder { go(h, dir); }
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

pub(super) fn state_received(serial: u64, state: Option<status::Summary>) {
    SIDE.with_borrow_mut(|s| if s.serial == serial { s.check = state.map_or(Check::Failed, Check::Done); });
    dirty();
}

fn cross(r: RECT) -> RECT { rc(r.right - sc(40), sc(10), r.right - sc(12), sc(38)) }
/// Open, the editor, the arrow beside it, and the terminal.
fn buttons(r: RECT) -> [(Spot, RECT); 4] {
    let (left, right, gap) = (sc(16), r.right - sc(14), sc(8));
    let (top, bottom) = (r.bottom - sc(48), r.bottom - sc(12));
    let room = right - left - 2 * gap;
    let (first, last) = if PANEL.get().is_null() {
        // Beside files the pane is narrow, and in some languages "Changes" is a long word: each gets what its text takes.
        let long = |s: &str| 3 + s.chars().map(|c| if c >= '\u{1100}' { 2 } else { 1 }).sum::<i32>();
        let (a, b) = (1 + long(project::changes_name()), long(editors::terminal_name()));
        let words = room - sc(30);
        (words * a / (a + b + 11), words * b / (a + b + 11))
    } else { (room * 25 / 100, room * 28 / 100) };
    let middle = (left + first + gap, right - last - gap);
    [(Spot::Open, rc(left, top, left + first, bottom)), (Spot::Editor, rc(middle.0, top, middle.1 - sc(30), bottom)),
     (Spot::Pick, rc(middle.1 - sc(30), top, middle.1, bottom)), (Spot::Terminal, rc(right - last, top, right, bottom))]
}
fn hit(r: RECT, x: i32, y: i32) -> Option<Spot> {
    if splitter::edge(x) { return Some(Spot::Grip); }
    if let Some(b) = buttons(r).iter().find(|b| ui::inside(&b.1, x, y)) { return Some(b.0); }
    if PANEL.get().is_null() && ui::inside(&cross(r), x, y) { return Some(Spot::Close); }
    if y >= r.bottom - foot() { return None; }
    SIDE.with_borrow(|s| {
        if let Some(action) = s.reader.hit(x, y) { return Some(Spot::Document(action)); }
        if !s.reader.reading() && s.head() <= r.bottom - foot() {
            if ui::inside(&s.references(r), x, y) { return Some(Spot::References); }
            if let Some(a) = toolbar::hit(r.right, s.bar_top(), x, y) { return Some(Spot::Git(a)); }
        }
        if y < s.head() || s.reader.reading() { return None; }
        let i = s.top + ((y - s.head()) / row()) as usize;
        (i < s.items.len()).then_some(Spot::Commit(i))
    })
}

pub(super) unsafe fn act_editor(h: HWND, pick: bool) {
    let Some(Subject { path, .. }) = PAGE.with_borrow(subject) else { return };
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
    if let Some(subject) = PAGE.with_borrow(subject) { editors::terminal(h, &subject.path); }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    if splitter::mouse(h, m, x, r.right) { return 0; }
    match m {
        WM_SIZE => { InvalidateRect(h, ptr::null(), 0); }
        WM_PAINT => paint_frame(h, |dc, r| PAGE.with_borrow(|p| SIDE.with_borrow(|s| draw(dc, r, p, s)))),
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT && splitter::cursor(h) => return 1,
        WM_SETCURSOR if SIDE.with_borrow(|s| matches!(s.hot, Some(Spot::Document(_)))) => { SetCursor(LoadCursorW(ptr::null_mut(), IDC_HAND)); return 1; }
        WM_TIMER if wp == SOON => { KillTimer(h, SOON); load(false); }
        WM_TIMER if wp == toolbar::TIMER => toolbar::tick(h),
        WM_LBUTTONDOWN => {
            if let Some(Spot::Git(a)) = hit(r, x, y) {
                SIDE.with_borrow_mut(|s| { s.bar.motion.restart(); s.bar.pressed = Some(a); });
                dirty();
            }
        }
        WM_MOUSEMOVE | ui::WM_MOUSELEAVE => {
            let hot = if m == WM_MOUSEMOVE {
                TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                hit(r, x, y)
            } else { None };
            if SIDE.with_borrow_mut(|s| {
                s.bar.hot = match hot { Some(Spot::Git(a)) => Some(a), _ => None };
                if m == ui::WM_MOUSELEAVE { s.bar.pressed = None; }
                std::mem::replace(&mut s.hot, hot)
            }) != hot { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_MOUSEWHEEL => {
            SIDE.with_borrow_mut(|s| {
                if s.reader.reading() { s.reader.scroll((wp >> 16) as i16 as i32); return; }
                let (steps, rest) = wheel_steps(s.wheel, (wp >> 16) as i16 as i32 * 3);
                s.wheel = rest;
                s.top = (s.top as i32 - steps).clamp(0, s.items.len().saturating_sub(fits(r, s)) as i32) as usize;
                s.hot = None;
            });
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_RBUTTONUP => {
            if let Some(Spot::Commit(i)) = hit(r, x, y) {
                if let Some(Subject { path, folder, .. }) = PAGE.with_borrow(subject) {
                    let target = SIDE.with_borrow(|s| match s.items.get(i) {
                        Some(Item::Commit { hash, .. }) if s.path == path => Some(hash.clone()),
                        _ => None,
                    });
                    if let Some(hash) = target { project::operations::side_menu(GetParent(h), path, hash, folder); }
                }
            }
        }
        WM_LBUTTONUP => {
            let pressed = SIDE.with_borrow_mut(|s| s.bar.pressed.take());
            if let Some(a) = pressed {
                dirty();
                if hit(r, x, y) == Some(Spot::Git(a)) {
                    if let Some(path) = graph_root() { remote::start(GetParent(h), path, a); }
                }
                return 0;
            }
            SetFocus(focus_target(ST.with_borrow(|s| s.list)));
            let main = GetParent(h);
            let Some(Subject { path, folder, .. }) = PAGE.with_borrow(subject) else { return 0 };
            match hit(r, x, y) {
                Some(Spot::Document(action)) if SIDE.with_borrow(|s| s.path == path) => {
                    use readme::Action;
                    if matches!(action, Action::Readme | Action::Branches) {
                        readme::remember(action == Action::Branches);
                        SIDE.with_borrow_mut(|s| { s.read = None; s.state = State::Loading; });
                        load(true);
                    } else {
                        SIDE.with_borrow_mut(|s| s.reader.activate(action, s.task()));
                        dirty();
                    }
                }
                Some(Spot::Grip | Spot::Document(_) | Spot::Git(_)) => {}
                Some(Spot::Close) => toggle(main),
                Some(Spot::Open) if folder => project::changes(),
                Some(Spot::Open) => go(main, path),
                Some(Spot::Editor) => act_editor(main, false),
                Some(Spot::Pick) => act_editor(main, true),
                Some(Spot::Terminal) => act_terminal(main),
                Some(Spot::References) => {
                    if graph_root().as_ref() == Some(&path) {
                        project::open_at(&path, None);
                        if folder { project::history(); } else { go(main, path); }
                    }
                }
                Some(Spot::Commit(i)) => {
                    // The graph can still be that of the project selected before.
                    let commit = SIDE.with_borrow(|s| match s.items.get(i) { Some(Item::Commit { hash, .. }) if s.path == path => Some(hash.clone()), _ => None });
                    if let Some(hash) = commit {
                        project::open_at(&path, Some(hash));
                        if folder { project::history(); } else { go(main, path); }
                    }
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
    let Some(repo) = subject(p) else { SelectObject(dc, old); return };
    let right = r.right - sc(14);
    text(dc, &repo.name, rc(sc(18), sc(11), right - if repo.folder { sc(30) } else { 0 }, sc(39)), pal().text, DT_LEFT);
    let hot_spot = match s.hot { Some(Spot::References) => 0, Some(Spot::Close) => 1, _ => -1 };
    let mut panel_icons = ui::icon_motion::Frame::for_panel(&s.reference_motion, hot_spot);
    if repo.folder {
        let b = cross(r);
        let close_hot = s.hot == Some(Spot::Close);
        if close_hot { fill(dc, b, winrust_common::style::rgb(196, 43, 28), b.bottom - b.top); }
        SelectObject(dc, kept_font(11, 400, winrust_common::style::icon_face()) as _);
        panel_icons.draw(dc, Some(1), "\u{E711}", b, if close_hot { 0xffffff } else { pal().dim }, 11);
    }
    font(dc, 13, false);
    let right = if s.path == repo.path { s.reader.header(dc, right) } else { right };
    let (words, color) = view::state(repo.check, true);
    let words_w = project::measure(dc, &words);
    let room = right - sc(18);
    text(dc, &words, rc(sc(18), sc(38), right, sc(60)), color, DT_LEFT);
    let branch_x = sc(18) + words_w.min(room) + sc(14);
    if right - branch_x > sc(60) {
        view::fork(dc, branch_x, sc(49), pal().dim);
        text(dc, &repo.branch, rc(branch_x + sc(15), sc(38), right, sc(60)), pal().dim, DT_LEFT);
    }

    let end = r.bottom - foot();
    let head = s.head();
    if !s.reader.reading() && s.path == repo.path && head <= end {
        s.bar.draw(WINDOW.get(), dc, r.right, s.bar_top());
        let b = s.references(r);
        if s.hot == Some(Spot::References) { fill(dc, b, pal().hover, sc(8)); }
        font(dc, 13, true);
        let caption = t!("Ветки, метки и stash", "Branches, tags and stashes", es: "Ramas, etiquetas y stashes", cs: "Větve, značky a stash", ja: "ブランチ、タグ、スタッシュ", pt: "Ramos, etiquetas e stashes", zh: "分支、标签和暂存", de: "Branches, Tags und Stashes", fr: "Branches, étiquettes et stashes", tr: "Dallar, etiketler ve stash’ler", tw: "分支、標籤和暫存", ko: "브랜치, 태그 및 스태시", uk: "Гілки, теги й stash", ar: "الفروع والوسوم والتغييرات المخزنة", pl: "Gałęzie, tagi i schowki");
        text(dc, caption, rc(b.left + sc(7), b.top, b.right - sc(24), b.bottom), project::link(), DT_LEFT);
        SelectObject(dc, kept_font(12, 400, winrust_common::style::icon_face()) as _);
        panel_icons.draw(dc, Some(0), "\u{E76C}", rc(b.right - sc(24), b.top, b.right, b.bottom), project::link(), 12);
    }
    if s.reader.reading() && s.path == repo.path {
        s.reader.draw(dc, rc(sc(18), head, r.right - sc(18), end), s.task());
    } else if s.items.is_empty() || s.path != repo.path {
        let message = match s.state {
            State::Failed => t!("Нет истории", "No history to show", es: "No se pudo leer el historial", cs: "Historii nelze načíst", ja: "履歴を読み込めません", pt: "Não foi possível ler o histórico", zh: "无法读取历史", de: "Verlauf nicht lesbar", fr: "Historique illisible", tr: "Geçmiş okunamadı", tw: "無法讀取歷程記錄", ko: "기록을 읽을 수 없음", uk: "Не вдалося прочитати історію", ar: "تعذّرت قراءة السجل", pl: "Nie można odczytać historii"),
            State::Ready => t!("Нет коммитов", "No commits yet", es: "Todavía no hay commits", cs: "Zatím žádné commity", ja: "コミットはまだありません", pt: "Ainda não há commits", zh: "还没有提交", de: "Noch keine Commits", fr: "Aucun commit pour l’instant", tr: "Henüz commit yok", tw: "尚無提交", ko: "아직 커밋 없음", uk: "Комітів ще немає", ar: "لا توجد عمليات إيداع بعد", pl: "Nie ma jeszcze commitów"),
            State::Loading => "",
        };
        font(dc, 14, false);
        if s.path == repo.path { text(dc, message, rc(0, head, r.right, head + sc(90)), pal().dim, DT_CENTER); }
    } else {
        let base = project::operations::marked(&s.path);
        for (k, item) in s.items.iter().enumerate().skip(s.top).take(fits(r, s) + 1) {
            let top = head + (k - s.top) as i32 * row();
            let b = rc(sc(8), top, r.right - sc(8), top + row());
            if s.hot == Some(Spot::Commit(k)) { fill(dc, rc(b.left, top + sc(2), b.right, b.bottom - sc(2)), pal().hover, sc(8)); }
            if matches!(item, Item::Commit { hash, .. } if base.as_ref() == Some(hash)) {
                fill(dc, rc(b.left, top + sc(6), b.left + sc(3), b.bottom - sc(6)), pal().accent, sc(2));
            }
            commit_row(dc, b, item, s.lanes);
        }
        // The rows run on under the buttons.
        fill(dc, rc(1, end, r.right, r.bottom), bg, 0);
        let all = s.items.len() as i32;
        let fit = fits(r, s) as i32;
        if all > fit {
            let (track, size) = (end - head, ((end - head) * fit / all).max(sc(28)));
            let y = head + (track - size) * s.top as i32 / (all - fit).max(1);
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
            Spot::Open if repo.folder => project::changes_name(),
            Spot::Open => t!("Открыть", "Open", es: "Abrir", cs: "Otevřít", ja: "開く", pt: "Abrir", zh: "打开", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기", uk: "Відкрити", ar: "فتح", pl: "Otwórz"),
            Spot::Terminal => editors::terminal_name(),
            Spot::Editor => {
                short = p.editors.get(p.editor).map(|e| e.name.replace("Visual Studio", "VS"));
                short.as_deref().unwrap_or(t!("Редактор…", "Editor…", es: "Editor…", cs: "Editor…", ja: "エディター…", pt: "Editor…", zh: "编辑器…", de: "Editor…", fr: "Éditeur…", tr: "Düzenleyici…", tw: "編輯器…", ko: "편집기…", uk: "Редактор…", ar: "المحرر…", pl: "Edytor…"))
            }
            _ => {
                SelectObject(dc, kept_font(11, 400, winrust_common::style::icon_face()) as _);
                "\u{E70D}"
            }
        };
        // A long word in a narrow pane is written smaller before it is cut.
        if spot != Spot::Pick {
            for size in [12, 11] {
                if project::measure(dc, label) <= b.right - b.left - sc(if spot == Spot::Editor { 4 } else { 8 }) { break; }
                font(dc, size, true);
            }
        }
        let ink = if main { ink_on(pal().accent) } else { pal().text };
        text(dc, label, rc(b.left + sc(4), b.top, b.right - sc(if spot == Spot::Editor { 0 } else { 4 }), b.bottom), ink, DT_CENTER);
    }
    let hot = s.hot == Some(Spot::Grip) || splitter::dragging();
    let mid = r.bottom / 2;
    let color = if hot { pal().accent } else { mix(bg, pal().text, 0.30) };
    fill(dc, rc(sc(2), mid - sc(21), sc(5), mid + sc(21)), color, sc(3));
    if panel_icons.finish_panel(&s.reference_motion) { SetTimer(WINDOW.get(), toolbar::TIMER, 16, None); }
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
    fn late_document_cannot_replace_the_new_selection() {
        SIDE.with_borrow_mut(|s| s.serial = 9);
        document(ptr::null_mut(), 8, readme::Reply::Home(Some("old.md".into()), None));
        SIDE.with_borrow(|s| assert!(!s.reader.tabs()));
        document(ptr::null_mut(), 9, readme::Reply::Home(Some("new.md".into()), None));
        SIDE.with_borrow(|s| assert!(s.reader.tabs()));
        close();
        SIDE.with_borrow(|s| assert!(!s.reader.tabs()));
    }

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
    fn beside_files_the_list_keeps_most_of_the_room() {
        assert_eq!(room(759), 0);
        for w in [760, 880, 1200, 2400] { assert!(room(w) >= 300 && w - room(w) >= 460, "{w}"); }
    }

    #[test]
    fn the_ink_reads_on_the_accent() {
        assert_eq!((ink_on(0x00FF_8A0A), ink_on(0x0080_DE4A)), (0x00FF_FFFF, 0x0018_1410));
    }
}
