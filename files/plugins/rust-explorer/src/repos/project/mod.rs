//! Repository navigation within a folder. The native file list stays intact while
//! reading Git and is restored with its original selection and scroll position.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use data::Request;
pub(crate) use data::{Content, Item};
pub(super) use view::{commit_row, link, measure};
mod data;
mod diff;
mod compose;
pub(super) mod local;
mod graph;
pub(super) mod operations;
mod refs;
mod view;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab { #[default] Files, Changes, History }

#[derive(Default)]
struct Project {
    snapshot: Arc<Vec<u8>>,
    composer: compose::Composer,
    refs: refs::Panel,
    bar: toolbar::Bar,
    dir: PathBuf,
    /// Another folder of the project is on its way: that alone is no reason to read Git again.
    moved: bool,
    root: PathBuf,
    branch: String,
    stop: Arc<AtomicBool>,
    offset: usize,
    rows: Vec<Item>,
    patch: data::Patch,
    diff: diff::Viewer,
    compare: Option<String>,
    detail: bool,
    loading: bool,
    failed: bool,
    selected: usize,
    saved: usize,
    top: usize,
    column: usize,
    lanes: usize,
    wheel: i32,
    hot: Option<usize>,
    tab_hot: Option<i32>,
    tab_motion: ui::icon_motion::Panel,
}
impl Project {
    fn len(&self) -> usize { if self.detail { self.diff.len() } else { self.rows.len() } }
    fn request(&self) -> Option<Request> {
        if self.detail { return self.rows.get(self.selected).cloned().map(|i| Request::Preview(i, self.diff.ignore_space, self.compare.clone())); }
        match TAB.get() {
            Tab::Changes => Some(Request::Changes),
            Tab::History => Some(Request::History(self.offset, self.refs.selected.as_ref().map(refs::Entry::tip))),
            Tab::Files => None,
        }
    }
}

thread_local! {
    static PROJECT: RefCell<Project> = RefCell::default();
    static WINDOW: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static TAB: Cell<Tab> = const { Cell::new(Tab::Files) };
    static SERIAL: Cell<u64> = const { Cell::new(0) };
    static WANTED: RefCell<Option<Destination>> = const { RefCell::new(None) };
}

/// The first page of the history, for the list of projects.
pub(super) fn graph_of(root: &Path, stop: &dyn Fn() -> bool) -> Content { data::read(root, Request::History(0, None), stop).unwrap_or(Content::Failed) }
pub(super) fn lanes(items: &[Item]) -> usize {
    items.iter().map(|i| if let Item::Commit { graph, .. } = i { graph.lanes() } else { 1 }).max().unwrap_or(1)
}
/// The project of the folder that is shown, and its branch.
pub(super) fn root() -> Option<(PathBuf, String)> {
    if WINDOW.get().is_null() { return None; }
    PROJECT.with_borrow(|p| Some((p.root.clone(), p.branch.clone())))
}
pub(super) fn changes() { switch(Tab::Changes); }
pub(super) fn history() { switch(Tab::History); }
pub(super) fn changes_name() -> &'static str { view::name(Tab::Changes) }

/// The details pane was switched on or off: it takes the place of the graph.
pub(crate) fn details_changed(h: HWND) { if inside() && !browsing() { beside_files(h, false); } }

/// Puts the graph beside the files, or takes it away. `again`: what is there may be out of date.
pub(super) fn beside_files(h: HWND, again: bool) {
    if !PANEL.get().is_null() { return; }
    let wanted = !WINDOW.get().is_null() && side::enabled() && !crate::details::enabled();
    unsafe {
        if wanted { side::create(h); } else { side::close(); }
        layout(h);
    }
    if wanted { side::load(again); }
}

/// The project that is opened next shows this commit in its history.
struct Destination { root: PathBuf, commit: Option<String>, base: Option<String> }
pub(super) fn open_at(root: &Path, commit: Option<String>) { WANTED.set(Some(Destination { root: root.into(), commit, base: None })); }

pub(super) fn window() -> HWND { WINDOW.get() }
/// Whether the folder that is shown belongs to a project.
pub(crate) fn inside() -> bool { !WINDOW.get().is_null() }

pub(crate) fn browsing() -> bool { TAB.get() != Tab::Files }
pub(crate) fn root_label() -> String { PROJECT.with_borrow(|p| p.root.to_string_lossy().into_owned()) }
pub(super) fn focus_target(list: HWND) -> HWND { if browsing() { WINDOW.get() } else { list } }
pub(crate) fn footer() -> Option<String> {
    if !browsing() { return None; }
    Some(PROJECT.with_borrow(|p| {
        if p.loading || p.failed { return String::new(); }
        if p.detail { return diff::footer(p); }
        if view::has_bar(p) {
            if let Some(base) = operations::marked(&p.root) { return format!("Diff  ·  {base:.8} → …"); }
        }
        let count = p.rows.iter().filter(|i| !matches!(i, Item::Previous | Item::Next)).count();
        if TAB.get() == Tab::History && count > 0 { format!("Commits  {} – {}", p.offset + 1, p.offset + count) }
        else { format!("{}  ·  {count}", view::name(TAB.get())) }
    }))
}

unsafe fn layout(h: HWND) {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    ui::layout_children(r.right, r.bottom);
    let (tab, list) = ST.with_borrow(|s| (s.tab, s.list));
    if !browsing() && !is(&cur_dir()) { ShowWindow(list, SW_SHOWNA); }
    ui::place_edit(tab);
    InvalidateRect(tab, ptr::null(), 0);
    ui::status_dirty(h);
}

/// The tabs come with the changes and the history. At the files the folder looks like any other, with the graph beside it.
pub(crate) unsafe fn place(x: i32, y: i32, width: i32, height: i32) {
    let win = WINDOW.get();
    if win.is_null() { return; }
    let show = if browsing() { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
    SetWindowPos(win, HWND_TOP, x, y, width.max(0), height, SWP_NOACTIVATE | show);
}

fn cancel() {
    SERIAL.set(SERIAL.get().wrapping_add(1));
    PROJECT.with_borrow(|p| p.stop.store(true, Ordering::Relaxed));
}

/// The tab starts empty; the folder, its repository and its branch stay.
fn show(tab: Tab) {
    cancel();
    TAB.set(tab);
    if tab == Tab::Files { release_frame(); }
    PROJECT.with_borrow_mut(|p| {
        *p = Project { dir: std::mem::take(&mut p.dir), root: std::mem::take(&mut p.root),
            branch: std::mem::take(&mut p.branch), ..Default::default() };
    });
}

pub(crate) fn leaving(h: HWND, next: Option<&Path>) {
    let win = WINDOW.get();
    if win.is_null() {
        // The graph can have come along from the list, for a project that turns out to be none.
        if PANEL.get().is_null() && side::exists() && !next.is_some_and(side::holds) { side::close(); unsafe { layout(h); } }
        return;
    }
    if PROJECT.with_borrow(|p| Some(p.dir.as_path()) == next) { return; }
    // A folder further in keeps the project: closing it until its branch is read would make the graph blink.
    let inside = next.filter(|dir| PROJECT.with_borrow(|p| dir.starts_with(&p.root)));
    let focused = unsafe { GetFocus() } == win;
    if let Some(dir) = inside {
        if browsing() { show(Tab::Files); PROJECT.with_borrow_mut(|p| (p.dir, p.moved) = (dir.to_owned(), true)); }
        else { return PROJECT.with_borrow_mut(|p| (p.dir, p.moved) = (dir.to_owned(), true)); }
        unsafe {
            layout(h);
            view::sync(win);
            if focused { SetFocus(ST.with_borrow(|s| s.list)); }
        }
        return;
    }
    cancel();
    WINDOW.set(ptr::null_mut());
    TAB.set(Tab::Files);
    PROJECT.set(Project::default());
    if PANEL.get().is_null() { side::close(); }
    unsafe {
        DestroyWindow(win);
        layout(h);
        if focused && !is(&cur_dir()) { SetFocus(ST.with_borrow(|s| s.list)); }
    }
}

pub(crate) fn detected(h: HWND, dir: PathBuf, repo: Option<(PathBuf, String)>) {
    let Some((root, branch)) = repo else { leaving(h, None); return };
    let (same, switched) = PROJECT.with_borrow(|p| (p.root == root, p.root == root && p.branch != branch));
    // The same folder once more is F5, a change in it, or the window coming to the front.
    let moved = PROJECT.with_borrow_mut(|p| std::mem::take(&mut p.moved));
    let again = PROJECT.with_borrow(|p| p.dir == dir) && !moved || switched;
    if !same && !WINDOW.get().is_null() { leaving(h, None); }
    PROJECT.with_borrow_mut(|p| { p.dir = dir; p.root = root; p.branch = branch; });
    if switched && !WINDOW.get().is_null() {
        // Another branch was checked out meanwhile: what the tab shows belongs to the one before.
        show(TAB.get());
        if browsing() { reload(); } else { unsafe { view::sync(WINDOW.get()) }; }
    }
    unsafe {
        if WINDOW.get().is_null() {
            let win = view::create(h);
            if win.is_null() { return; }
            WINDOW.set(win);
        } else if side::exists() == (side::enabled() && !crate::details::enabled()) {
            // Nothing moves.
            side::load(again);
            return wanted();
        }
    }
    beside_files(h, again);
    wanted();
}

/// Shows the commit that was picked in the list of projects.
fn wanted() {
    let here = PROJECT.with_borrow(|p| WANTED.with_borrow(|w| w.as_ref().is_some_and(|w| w.root == p.root && w.root == p.dir)));
    if here { switch(Tab::History); } else { WANTED.set(None); }
}

pub(crate) fn files() { if browsing() { switch(Tab::Files); } }

fn switch(tab: Tab) {
    let win = WINDOW.get();
    if win.is_null() { return; }
    if TAB.get() == tab {
        if PROJECT.with_borrow(|p| p.detail) { back(); }
        return;
    }
    show(tab);
    if tab == Tab::History && WANTED.with_borrow(|w| w.as_ref().is_some_and(|d| d.commit.is_none())) {
        PROJECT.with_borrow_mut(|p| p.refs.focused = true);
    }
    unsafe {
        let h = GetParent(win);
        layout(h);
        SetFocus(focus_target(ST.with_borrow(|s| s.list)));
        if browsing() { reload(); } else { view::sync(win); }
    }
}

/// F5: the branch may be another one by now, too.
pub(crate) fn refresh(h: HWND) {
    listing::git::refresh(h, &cur_dir());
    PROJECT.with_borrow_mut(|p| if !p.detail { p.refs.loaded = false; p.offset = 0; });
    reload();
}

fn reload() {
    if !browsing() { return; }
    cancel();
    let id = SERIAL.get();
    let task = PROJECT.with_borrow_mut(|p| {
        let request = p.request()?;
        p.stop = Arc::default();
        p.loading = true;
        p.failed = false;
        p.hot = None;
        p.diff.reset();
        p.patch = data::Patch::default();
        p.composer.reset_hover();
        if !p.detail { p.rows = Vec::new(); p.selected = 0; }
        p.top = 0;
        p.column = 0;
        let index = !p.refs.loaded && matches!(request, Request::History(..));
        Some((request, p.root.clone(), p.stop.clone(), index, p.refs.selected.clone()))
    });
    let Some((mut request, root, stop, index, selected)) = task else { return };
    let h = unsafe { GetParent(WINDOW.get()) };
    let hwnd = h as isize;
    unsafe { view::sync(WINDOW.get()); ui::status_dirty(h); }
    if std::thread::Builder::new().name("repo-view".into()).spawn(move || {
        let cancelled = || stop.load(Ordering::Relaxed);
        if index {
            let entries = refs::read(&root, &cancelled);
            if cancelled() { return; }
            if let Request::History(_, tip) = &mut request {
                *tip = selected.and_then(|old| entries.as_ref()?.iter().find(|e| e.same(&old)).map(refs::Entry::tip));
            }
            if wm::ROWS.post(hwnd, listing::Answer::Project(id, Content::References(entries))).is_err() { return; }
        }
        let result = data::read(&root, request, &cancelled).unwrap_or(Content::Failed);
        if !cancelled() { let _ = wm::ROWS.post(hwnd, listing::Answer::Project(id, result)); }
    }).is_err() { received(h, id, Content::Failed); }
}

pub(crate) fn received(h: HWND, id: u64, content: Content) {
    if id != SERIAL.get() || !browsing() { return; }
    if let Content::References(entries) = content {
        PROJECT.with_borrow_mut(|p| p.refs.replace(entries));
        return unsafe { view::sync(WINDOW.get()); };
    }
    PROJECT.with_borrow_mut(|p| {
        p.loading = false;
        match content {
            Content::References(_) => unreachable!(),
            Content::Changes(rows, raw) => {
                p.composer.update(&rows);
                p.snapshot = Arc::new(raw);
                p.rows = rows;
                if let Some((selected, top)) = p.composer.restore.take() {
                    p.selected = selected.min(p.rows.len().saturating_sub(1));
                    p.top = top.min(p.selected);
                }
            }
            Content::List(items) => {
                p.lanes = lanes(&items);
                p.rows = items;
            }
            Content::Patch(patch) => { p.diff.attach(&patch); p.patch = patch; }
            Content::Failed => p.failed = true,
        }
    });
    if let Some(Destination { root, commit: Some(wanted), base }) = WANTED.take().filter(|d| PROJECT.with_borrow(|p| p.root == d.root)) {
        let place = PROJECT.with_borrow(|p| p.rows.iter().position(|i| matches!(i, Item::Commit { hash, .. } if *hash == wanted)));
        if let Some(i) = place { return operations::show(&root, i, &wanted, base); }
    }
    unsafe { view::sync(WINDOW.get()); ui::status_dirty(h); }
}

fn choose_ref(h: HWND, change: impl FnOnce(&mut refs::Panel) -> bool) {
    if PROJECT.with_borrow_mut(|p| {
        if !change(&mut p.refs) { return false; }
        p.offset = 0;
        true
    }) { reload(); } else { unsafe { view::sync(h); } }
}

fn open(i: usize) {
    if PROJECT.with_borrow_mut(|p| {
        if p.loading || p.detail { return false; }
        match p.rows.get(i) {
            None => return false,
            Some(Item::Previous) => p.offset = p.offset.saturating_sub(data::PAGE),
            Some(Item::Next) => p.offset += data::PAGE,
            _ => { p.refs.focused = false; p.selected = i; p.saved = p.top; p.detail = true; }
        }
        true
    }) { reload(); }
}

fn back() {
    if !PROJECT.with_borrow(|p| p.detail) { files(); return; }
    cancel();
    PROJECT.with_borrow_mut(|p| {
        p.diff.reset();
        p.patch = data::Patch::default();
        p.detail = false;
        p.compare = None;
        p.failed = false;
        p.loading = false;
        p.hot = None;
        p.top = p.saved;
    });
    unsafe { view::sync(WINDOW.get()); ui::status_dirty(GetParent(WINDOW.get())); }
}

pub(crate) unsafe fn key(msg: &MSG) -> bool {
    let win = WINDOW.get();
    let list = ST.with_borrow(|s| s.list);
    // The list behind keeps its selection. If the focus ends up there, no key may reach files that are not in sight.
    let hidden = !win.is_null() && browsing() && msg.hwnd == list;
    if win.is_null() || msg.message != WM_KEYDOWN { return hidden && msg.message == WM_SYSKEYDOWN && msg.wParam == 0x79; } // Shift+F10
    let vk = msg.wParam as u32;
    let mods = winrust_common::shortcuts::current_mods();
    use winrust_common::shortcuts::{MOD_CONTROL, Action, get};
    if operations::typing(msg.hwnd) { return operations::edit_key(win, msg); }
    if PROJECT.with_borrow(compose::shown) && compose::key(win, msg, mods) { return true; }
    if msg.hwnd != win && msg.hwnd != list { return false; }
    if toolbar::shortcut(GetParent(win), msg, || {
        if !browsing() { return side::graph_root(); }
        PROJECT.with_borrow(|p| view::has_bar(p).then(|| p.root.clone()))
    }) { return true; }
    if mods == MOD_CONTROL && matches!(vk, 0x21 | 0x22) {
        let tabs = [Tab::Files, Tab::Changes, Tab::History];
        let index = tabs.iter().position(|&t| t == TAB.get()).unwrap_or_default();
        switch(tabs[(index + if vk == 0x21 { 2 } else { 1 }) % 3]);
        return true;
    }
    if !browsing() { return false; }
    if PROJECT.with_borrow(|p| p.detail) && diff::key(win, msg, mods) { return true; }
    if PROJECT.with_borrow(view::has_bar) {
        if !PROJECT.with_borrow(|p| p.refs.focused) && ((mods == 0 && matches!(vk, 0x5d | 0x4d | 0x43 | 0x42 | 0x54))
            || (mods == winrust_common::shortcuts::MOD_SHIFT && vk == 0x79)) {
            if msg.lParam & (1 << 30) == 0 { operations::history_menu(win, PROJECT.with_borrow(|p| p.selected), Some(vk)); }
            return true;
        }
        if mods == MOD_CONTROL && vk == 0x42 {
            SetFocus(win);
            if msg.lParam & (1 << 30) == 0 {
                choose_ref(win, |panel| { panel.focused ^= true; false });
            }
            return true;
        }
        if mods == 0 && PROJECT.with_borrow(|p| p.refs.focused) && matches!(vk, 0x08 | 0x0d | 0x1b | 0x21..=0x28) {
            let r = view::client(win);
            choose_ref(win, |panel| panel.key(r, vk));
            return true;
        }
    }
    if get(Action::ExplorerSearch).matches(mods, vk) { search_focus(); return true; }
    if get(Action::ExplorerAddress).matches(mods, vk) { address_focus(); return true; }
    if get(Action::ExplorerRefresh).matches(mods, vk) {
        if msg.lParam & (1 << 30) == 0 { refresh(GetParent(win)); }
        return true;
    }
    if mods & MOD_CONTROL != 0 && matches!(vk, 0x09 | 0x31..=0x39 | 0x4e | 0x54 | 0x57) {
        return handlers::handle_list_key(GetParent(win), vk, mods);
    }
    if mods != 0 { return hidden; }
    match vk {
        0x08 | 0x1b => back(),
        0x0d => open(PROJECT.with_borrow(|p| p.selected)),
        0x21..=0x28 => view::step(win, vk),
        _ => return hidden,
    }
    true
}
