//! A virtual folder in the current tab. The normal list remains empty so file
//! operations can never target repository roots from this read-only overview.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::*;
use std::{cell::{Cell, RefCell}, sync::{Arc, atomic::{AtomicBool, Ordering}}};
use windows_sys::Win32::Graphics::Gdi::*;
use ui::{pal, sc, rc};
mod catalog;
mod editors;
pub(crate) mod project;
mod side;
mod status;
mod view;
pub(crate) use catalog::{root, title};

pub(crate) fn is(dir: &Path) -> bool { dir.as_os_str() == ui::REPOS }

pub(crate) enum Update {
    Listed(u64, catalog::Catalog, Found),
    Checked(u64, usize, Option<status::Summary>),
    Graph(u64, project::Content),
}
/// What the worker looks up besides the projects.
#[derive(Default)]
pub(crate) struct Found { editors: Vec<editors::Editor>, editor: usize, pending: Option<Vec<PathBuf>> }

/// The projects that had something pending the last time. With them the list has its order from the start, and does not
/// change under the pointer when Git has answered.
mod before {
    use super::*;
    fn file() -> PathBuf { PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"WinRust\repo-pending.txt") }
    pub fn read() -> Option<Vec<PathBuf>> { Some(fs::read_to_string(file()).ok()?.lines().map(PathBuf::from).collect()) }
    pub fn write(paths: &[&Path]) {
        let text: String = paths.iter().map(|p| format!("{}\n", p.display())).collect();
        let file = file();
        if let Some(dir) = file.parent() { let _ = fs::create_dir_all(dir); }
        let _ = winrust_common::style::write_atomic_bytes(&file, text.as_bytes());
    }
}

fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }
fn ago(seconds: i64) -> String {
    use winrust_common::tf;
    let (minutes, hours, days) = (seconds / 60, seconds / 3600, seconds / 86_400);
    match () {
        _ if minutes < 1 => t!("сейчас", "now", es: "ahora").into(),
        _ if hours < 1 => tf!("{} мин назад", "{} min ago", es: "hace {} min", minutes),
        _ if days < 1 => tf!("{} ч назад", "{} h ago", es: "hace {} h", hours),
        _ if days == 1 => t!("вчера", "yesterday", es: "ayer").into(),
        _ if days < 60 => tf!("{} дн. назад", "{} days ago", es: "hace {} días", days),
        _ if days < 730 => tf!("{} мес. назад", "{} months ago", es: "hace {} meses", days / 30),
        _ => tf!("{} г. назад", "{} years ago", es: "hace {} años", days / 365),
    }
}

#[derive(Clone, Copy, Default)]
enum Check {
    #[default]
    Waiting,
    Failed,
    Done(status::Summary),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    /// Pending or not, and how many.
    Title(bool, usize),
    /// Its place in `shown`.
    Project(usize),
}

#[derive(Default)]
struct Page {
    generation: u64,
    cancel: Arc<AtomicBool>,
    catalog: Option<catalog::Catalog>,
    checks: Vec<Check>,
    /// How many of them are still to come.
    left: usize,
    pending: Vec<bool>,
    grouped: bool,
    shown: Vec<usize>,
    lines: Vec<Line>,
    editors: Vec<editors::Editor>,
    editor: usize,
    /// The user has picked something: the selection stays with it.
    touched: bool,
    /// The one that was selected when the user went into a project: back again, it is selected.
    keep: Option<PathBuf>,
    query: String,
    selected: usize,
    top: usize,
    hot: Option<usize>,
    wheel: i32,
}
impl Page {
    fn filter(&mut self, reset: bool) {
        self.shown = self.catalog.as_ref().map_or_else(Vec::new, |cat| cat.filter(&self.query));
        self.hot = None;
        self.lines = (0..self.shown.len()).map(Line::Project).collect();
        if self.grouped {
            self.shown.sort_by_key(|&i| !self.pending[i]);
            let first = self.shown.iter().filter(|&&i| self.pending[i]).count();
            if first < self.shown.len() { self.lines.insert(first, Line::Title(false, self.shown.len() - first)); }
            if first > 0 { self.lines.insert(0, Line::Title(true, first)); }
        }
        if reset { self.selected = 0; self.top = 0; }
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
    }

    /// Puts what is pending first. The selected project stays selected, wherever it goes.
    fn group(&mut self, pending: Vec<bool>) {
        if self.grouped && self.pending == pending { return; }
        let kept = self.shown.get(self.selected).copied().filter(|_| self.touched);
        self.pending = pending;
        self.grouped = true;
        self.filter(kept.is_none());
        if let Some(place) = kept.and_then(|k| self.shown.iter().position(|&i| i == k)) { self.selected = place; }
    }

    /// Everything is known now.
    fn settle(&mut self) {
        // One that cannot be read is no "up to date" either.
        self.group(self.checks.iter().map(|c| !matches!(c, Check::Done(s) if !s.pending())).collect());
        let Some(cat) = &self.catalog else { return };
        before::write(&cat.rows.iter().zip(&self.pending).filter(|r| *r.1).map(|r| r.0.path.as_path()).collect::<Vec<_>>());
    }

    fn path(&self, index: usize) -> Option<PathBuf> {
        Some(self.catalog.as_ref()?.rows.get(*self.shown.get(index)?)?.path.clone())
    }
}
thread_local! {
    static FRAME: RefCell<winrust_common::backbuf::BackBuffer> = const { RefCell::new(winrust_common::backbuf::BackBuffer::new()) };
    static PAGE: RefCell<Page> = RefCell::default();
    static PANEL: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static EDIT: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
}

fn release_frame() { FRAME.set(winrust_common::backbuf::BackBuffer::new()); }

unsafe fn paint_frame(h: HWND, draw: impl FnOnce(HDC, RECT)) {
    let mut ps = PAINTSTRUCT::default();
    let wdc = BeginPaint(h, &mut ps);
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    FRAME.with_borrow(|frame| {
        let dc = frame.get(wdc, r.right, r.bottom);
        if !dc.is_null() {
            draw(dc, r);
            frame.show(wdc, &r);
        }
    });
    EndPaint(h, &ps);
}

pub(crate) fn count() -> Option<usize> {
    (!PANEL.get().is_null()).then(|| PAGE.with_borrow(|p| p.shown.len()))
}

fn scan(hwnd: isize, generation: u64, stop: Arc<AtomicBool>) {
    let cancelled = || stop.load(Ordering::Relaxed);
    let list = catalog::scan(root(), &cancelled);
    let paths: Vec<_> = list.rows.iter().map(|r| r.path.clone()).collect();
    let (editors, editor) = editors::find();
    let found = Found { editors, editor, pending: before::read() };
    let post = |update| wm::ROWS.post(hwnd, listing::Answer::Repos(update)).is_ok();
    if cancelled() || !post(Update::Listed(generation, list, found)) { return; }
    let git = status::executable();
    // Four workers at most. Results can arrive out of order without moving rows.
    const WORKERS: usize = 4;
    let inspect = |offset| {
        for i in (offset..paths.len()).step_by(WORKERS) {
            if cancelled() { break; }
            let result = git.as_ref().and_then(|exe| status::inspect(exe, &paths[i], &cancelled));
            if cancelled() || !post(Update::Checked(generation, i, result)) { break; }
        }
    };
    std::thread::scope(|s| {
        let inspect = &inspect;
        let missing: Vec<_> = (1..WORKERS).filter(|&n| std::thread::Builder::new().name("repo-status".into()).spawn_scoped(s, move || inspect(n)).is_err()).collect();
        inspect(0);
        missing.into_iter().for_each(inspect);
    });
}

pub(crate) fn received(h: HWND, update: Update) {
    let panel = PANEL.get();
    if panel.is_null() { return; }
    let update = match update {
        Update::Graph(id, content) => return side::received(id, content),
        other => other,
    };
    // Whether the list is another one now.
    let moved = PAGE.with_borrow_mut(|page| match update {
        Update::Listed(id, catalog, found) if page.generation == id => {
            // After F5 what was known stays in sight until there is something newer.
            let old: std::collections::HashMap<_, _> = page.catalog.iter().flat_map(|c| &c.rows).zip(&page.checks).map(|(r, c)| (r.path.clone(), *c)).collect();
            page.checks = catalog.rows.iter().map(|r| old.get(&r.path).copied().unwrap_or_default()).collect();
            page.left = catalog.rows.len();
            page.grouped = false;
            page.pending = vec![false; catalog.rows.len()];
            let kept = page.keep.take().or_else(|| page.path(page.selected).filter(|_| page.touched));
            page.touched = kept.is_some();
            let before = found.pending.map(|b| catalog.rows.iter().map(|r| b.contains(&r.path)).collect());
            (page.editors, page.editor) = (found.editors, found.editor);
            page.catalog = Some(catalog);
            page.filter(kept.is_none());
            if let Some(before) = before { page.group(before); }
            if let Some(place) = kept.and_then(|k| (0..page.shown.len()).find(|&i| page.path(i).as_ref() == Some(&k))) { page.selected = place; }
            if page.left == 0 { page.settle(); }
            Some(true)
        }
        Update::Checked(id, i, result) if page.generation == id => {
            *page.checks.get_mut(i)? = result.map_or(Check::Failed, Check::Done);
            page.left = page.left.saturating_sub(1);
            if page.left == 0 { page.settle(); }
            Some(page.left == 0)
        }
        _ => None,
    });
    unsafe {
        if moved == Some(true) { view::sync(panel); side::load(false); ui::status_dirty(h); }
        if moved.is_some() { InvalidateRect(panel, ptr::null(), 0); side::dirty(); }
    }
}

pub(crate) fn navigate(h: HWND, dir: &Path) {
    unsafe {
        let mut panel = PANEL.get();
        if !is(dir) {
            if !panel.is_null() {
                let focus = GetFocus();
                let restore = focus == panel || focus == EDIT.get();
                PANEL.set(ptr::null_mut());
                EDIT.set(ptr::null_mut());
                PAGE.with_borrow_mut(|p| {
                    p.cancel.store(true, Ordering::Relaxed);
                    p.keep = p.path(p.selected);
                    p.catalog = None;
                    (p.checks, p.pending, p.shown, p.lines) = Default::default();
                });
                side::close();
                DestroyWindow(panel);
                if restore || GetFocus().is_null() { SetFocus(ST.with_borrow(|s| s.list)); }
            }
            return;
        }
        if panel.is_null() {
            panel = view::create(h);
            if panel.is_null() { return; }
            PANEL.set(panel);
            side::create(h);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            ui::layout_children(r.right, r.bottom);
            SetWindowPos(panel, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            SetFocus(panel);
        }
        let (generation, stop) = PAGE.with_borrow_mut(|p| {
            p.cancel.store(true, Ordering::Relaxed);
            p.generation = p.generation.wrapping_add(1);
            p.cancel = Arc::default();
            (p.generation, p.cancel.clone())
        });
        let hwnd = h as isize;
        if std::thread::Builder::new().name("repo-catalog".into()).spawn(move || scan(hwnd, generation, stop)).is_err() {
            received(h, Update::Listed(generation, catalog::Catalog::new(root()), Found::default()));
        }
        side::load(true);
        InvalidateRect(panel, ptr::null(), 0);
    }
}

pub(crate) fn focus_target(list: HWND) -> HWND {
    let panel = PANEL.get();
    if panel.is_null() { project::focus_target(list) } else { panel }
}

pub(crate) unsafe fn place(x: i32, y: i32, width: i32, height: i32) {
    let panel = PANEL.get();
    if panel.is_null() { return; }
    let beside = side::width(width);
    MoveWindow(panel, x, y, (width - beside).max(0), height, 1);
    side::place(x + width - beside, y, beside, height);
}

pub(crate) fn focus_search(value: Option<&str>) -> bool {
    let edit = EDIT.get();
    if edit.is_null() { return false; }
    unsafe {
        if let Some(value) = value { SetWindowTextW(edit, w(value).as_ptr()); }
        SetFocus(edit);
        SendMessageW(edit, EM_SETSEL, 0, -1);
    }
    true
}

pub(crate) unsafe fn key(msg: &MSG) -> bool {
    let panel = PANEL.get();
    if panel.is_null() || msg.message != WM_KEYDOWN { return false; }
    let edit = EDIT.get();
    let list = ST.with_borrow(|s| s.list);
    if msg.hwnd != panel && msg.hwnd != edit && msg.hwnd != list { return false; }
    let vk = msg.wParam as u32;
    let mods = winrust_common::shortcuts::current_mods();
    let h = GetParent(panel);
    use winrust_common::shortcuts::{MOD_CONTROL, Action, get};
    if get(Action::ExplorerSearch).matches(mods, vk) { return focus_search(None); }
    if get(Action::ExplorerAddress).matches(mods, vk) { address_focus(); return true; }
    if get(Action::ExplorerRefresh).matches(mods, vk) {
        if msg.lParam & (1 << 30) == 0 { navigate(h, Path::new(ui::REPOS)); }
        return true;
    }
    if mods & MOD_CONTROL != 0 && matches!(vk, 0x09 | 0x31..=0x39 | 0x4e | 0x54) {
        return handlers::handle_list_key(h, vk, mods);
    }
    if mods != 0 { return false; }
    match vk {
        0x1b if !PAGE.with_borrow(|p| p.query.is_empty()) => { SetWindowTextW(edit, w("").as_ptr()); SetFocus(panel); }
        0x1b if msg.hwnd == edit => { SetFocus(panel); }
        0x08 | 0x1b if msg.hwnd != edit => nav(h, true),
        0x0d => { if let Some(path) = PAGE.with_borrow(|p| p.path(p.selected)) { go(h, path); } }
        0x21 | 0x22 | 0x26 | 0x28 => view::step(panel, vk),
        0x23 | 0x24 if msg.hwnd != edit => view::step(panel, vk),
        0x09 => { SetFocus(if msg.hwnd == edit { panel } else { edit }); }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(names: &[&str]) -> Page {
        let rows = names.iter().map(|n| catalog::Repo::for_test(n)).collect();
        let mut page = Page { checks: vec![Check::Waiting; names.len()], pending: vec![false; names.len()], ..Default::default() };
        page.catalog = Some(catalog::Catalog { rows, available: true, ..catalog::Catalog::new(PathBuf::new()) });
        page.filter(true);
        page
    }

    #[test]
    fn what_is_pending_comes_first_and_the_selection_follows() {
        let mut p = page(&["a", "b", "c", "d"]);
        assert_eq!(p.lines.len(), 4); // nothing is known yet: no headings
        p.selected = 0;
        p.touched = true;
        p.group(vec![false, true, false, true]);
        assert_eq!(p.shown, [1, 3, 0, 2]);
        assert_eq!(p.lines, [Line::Title(true, 2), Line::Project(0), Line::Project(1), Line::Title(false, 2), Line::Project(2), Line::Project(3)]);
        assert_eq!(p.path(p.selected), Some("a".into()));
        p.query = "d".into();
        p.filter(true);
        assert_eq!((p.shown.as_slice(), p.lines.as_slice()), (&[3][..], &[Line::Title(true, 1), Line::Project(0)][..]));
    }

    #[test]
    fn nobody_has_touched_anything_so_the_first_one_is_selected() {
        let mut p = page(&["a", "b"]);
        p.group(vec![false, true]);
        assert_eq!(p.path(p.selected), Some("b".into()));
        p.group(vec![false, false]);
        assert_eq!((p.path(p.selected), p.lines.len()), (Some("a".into()), 3));
    }

    #[test]
    fn time_is_told_in_plain_words() {
        let all: Vec<_> = [5, 90, 7200, 90_000, 400_000, 6_000_000, 90_000_000].map(ago).into();
        for (i, a) in all.iter().enumerate() { assert!(!a.is_empty() && !all[..i].contains(a), "{all:?}"); }
        assert_eq!(ago(-40), ago(0)); // a clock that was set back
    }
}
