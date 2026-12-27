//! A virtual folder in the current tab. The normal list remains empty so file
//! operations can never target repository roots from this read-only overview.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::*;
use std::{cell::{Cell, RefCell}, sync::{Arc, atomic::{AtomicBool, Ordering}}};
use windows_sys::Win32::Graphics::Gdi::*;
use ui::{pal, sc, rc};
mod catalog;
pub(crate) mod project;
mod status;
mod view;
pub(crate) use catalog::{root, title};

pub(crate) fn is(dir: &Path) -> bool { dir.as_os_str() == ui::REPOS }

pub(crate) enum Update {
    Listed(u64, catalog::Catalog),
    Checked(u64, usize, Option<status::Summary>),
}

#[derive(Clone, Copy, Default)]
enum Check {
    #[default]
    Waiting,
    Failed,
    Done(status::Summary),
}

#[derive(Default)]
struct Page {
    generation: u64,
    cancel: Arc<AtomicBool>,
    catalog: Option<catalog::Catalog>,
    checks: Vec<Check>,
    shown: Vec<usize>,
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
        if reset { self.selected = 0; self.top = 0; }
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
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
    let post = |update| wm::ROWS.post(hwnd, listing::Answer::Repos(update)).is_ok();
    if cancelled() || !post(Update::Listed(generation, list)) { return; }
    let git = status::executable();
    // Two workers at most. Results can arrive out of order without moving rows.
    let inspect = |offset| {
        for i in (offset..paths.len()).step_by(2) {
            if cancelled() { break; }
            let result = git.as_ref().and_then(|exe| status::inspect(exe, &paths[i], &cancelled));
            if cancelled() || !post(Update::Checked(generation, i, result)) { break; }
        }
    };
    std::thread::scope(|s| {
        let other = std::thread::Builder::new().name("repo-status".into()).spawn_scoped(s, || inspect(1));
        inspect(0);
        if other.is_err() { inspect(1); }
    });
}

pub(crate) fn received(h: HWND, update: Update) {
    let panel = PANEL.get();
    if panel.is_null() { return; }
    let listed = PAGE.with_borrow_mut(|page| match update {
        Update::Listed(id, catalog) if page.generation == id => {
            page.checks = vec![Check::Waiting; catalog.rows.len()];
            page.catalog = Some(catalog);
            page.filter(false);
            Some(true)
        }
        Update::Checked(id, i, result) if page.generation == id => {
            *page.checks.get_mut(i)? = result.map_or(Check::Failed, Check::Done);
            Some(false)
        }
        _ => None,
    });
    unsafe {
        if listed == Some(true) { view::sync(panel); ui::status_dirty(h); }
        if listed.is_some() { InvalidateRect(panel, ptr::null(), 0); }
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
                PAGE.with_borrow_mut(|p| { p.cancel.store(true, Ordering::Relaxed); p.catalog = None; p.checks.clear(); p.shown.clear(); });
                DestroyWindow(panel);
                if restore || GetFocus().is_null() { SetFocus(ST.with_borrow(|s| s.list)); }
            }
            return;
        }
        if panel.is_null() {
            panel = view::create(h);
            if panel.is_null() { return; }
            PANEL.set(panel);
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
            p.checks.fill(Check::Waiting);
            (p.generation, p.cancel.clone())
        });
        let hwnd = h as isize;
        if std::thread::Builder::new().name("repo-catalog".into()).spawn(move || scan(hwnd, generation, stop)).is_err() {
            received(h, Update::Listed(generation, catalog::Catalog::new(root())));
        }
        InvalidateRect(panel, ptr::null(), 0);
    }
}

pub(crate) fn focus_target(list: HWND) -> HWND {
    let panel = PANEL.get();
    if panel.is_null() { project::focus_target(list) } else { panel }
}

pub(crate) unsafe fn place(x: i32, y: i32, width: i32, height: i32) {
    let panel = PANEL.get();
    if !panel.is_null() { MoveWindow(panel, x, y, width.max(0), height, 1); }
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
