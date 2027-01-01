//! What a shell owes Windows when Explorer is not there: a desktop, room for the bar, startup programs, a few keys.
//!
//! Nothing here runs unless `begin` was called, and that refuses while another shell is there.
use crate::util::{self, hwnd, id};
use crate::wallpaper::{self, Picture};
use smooth_core::session;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) static ALONE: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static ICONS: AtomicIsize = AtomicIsize::new(0);
static WIDGETS: AtomicBool = AtomicBool::new(false);
static WIDGETS_LIGHT: AtomicBool = AtomicBool::new(false);
static PEEKING: AtomicBool = AtomicBool::new(false);
const ARRANGE: usize = 1;
/// One-shot debounce/settle/retry timer for legacy `IShellView`. Never runs periodically while idle.
const SAVE_ICONS: usize = 2;
/// One-shot retry when `EVENT_SYSTEM_MINIMIZESTART` fires before `IsIconic` becomes true.
const TIDY_MINIMIZED: usize = 3;
const SAVE_DELAY_MS: u32 = 500;
const REDRAWN_DELAY_MS: u32 = 1000;
const SETTLE_DELAY_MS: u32 = 1000;
const MINIMIZE_DELAY_MS: u32 = 120;
const MAX_SETTLE_ATTEMPTS: u8 = 6;
const MAX_SAVE_ATTEMPTS: u8 = 3;
const MAX_MINIMIZE_ATTEMPTS: u8 = 3;
const MAX_PENDING_MINIMIZED: usize = 16;
const SET_WIDGETS: u32 = WM_APP + 0x540;
pub(crate) const FILES_FAILED: u32 = WM_APP + 0x541;
const FLUSH_ICONS: u32 = WM_APP + 0x542;

/// Enable or disable the optional desktop widgets live (in shell mode or alongside Explorer).
pub fn set_widgets(on: bool, light: bool) {
    WIDGETS.store(on, SeqCst);
    WIDGETS_LIGHT.store(light, SeqCst);
    let h = hwnd(WINDOW.load(SeqCst));
    if !h.is_invalid() {
        unsafe {
            let _ = PostMessageW(Some(h), SET_WIDGETS, WPARAM(usize::from(on)), LPARAM(isize::from(light)));
        }
    } else {
        crate::desk_widgets::set_companion(on, light);
    }
}

/// Smooth is the shell.
pub fn alone() -> bool {
    ALONE.load(SeqCst)
}
/// Some other program is.
pub fn taken() -> bool {
    !unsafe { GetShellWindow() }.is_invalid() && !hosted()
}
/// What runs apps of the Store when Explorer does not. Windows takes it for the shell, and it gives up when somebody else is
/// that already. It has no desktop, no bar and no icons, so all of those are still ours.
pub fn hosted() -> bool {
    shell_host(unsafe { GetShellWindow() })
}
fn shell_host(h: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid != 0 && util::process_path(pid).is_some_and(|p| util::file_stem(&p).eq_ignore_ascii_case("ShellAppRuntime"))
}
/// End it: Explorer does not become the shell while it is there. Windows may have started it, not we.
pub fn end_host() {
    if !hosted() {
        return;
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        if let Ok(p) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
            let _ = TerminateProcess(p, 0);
            WaitForSingleObject(p, 2000);
            let _ = CloseHandle(p);
        }
    }
}
pub fn explorer_is_shell() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid)) };
    pid != 0 && util::process_path(pid).is_some_and(|p| util::file_stem(&p).eq_ignore_ascii_case("explorer"))
}
/// TaskbarCreated may also be our own bar. Only relinquish the shell's keys
/// when Explorer really owns the desktop.
pub fn explorer_returned() -> bool {
    alone() && explorer_is_shell() && ALONE.swap(false, SeqCst)
}
/// Close the Explorer that is the shell, with the folders it shows. Other programs go on. `false`: it is still there.
pub fn end_explorer() -> bool {
    if testing() || !explorer_is_shell() {
        return !taken();
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        let Ok(p) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) else { return false };
        // What "Exit Explorer" does, which hides behind Ctrl, Shift and a right click on the taskbar. Windows does not start it again then.
        let mut bar = HWND::default();
        while let Ok(h) = FindWindowExW(None, Some(bar), w!("Shell_TrayWnd"), None) {
            bar = h;
            if crate::wins::pid(h) == pid {
                let _ = PostMessageW(Some(h), WM_USER + 436, WPARAM(0), LPARAM(0));
                break;
            }
        }
        // One that has only just started may never get done with leaving.
        if WaitForSingleObject(p, 8000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(p, 1);
            WaitForSingleObject(p, 3000);
        }
        let _ = CloseHandle(p);
    }
    !explorer_is_shell()
}
mod startup;
pub use startup::Startup;
/// Checks change nothing that reaches beyond their own desktop.
pub fn testing() -> bool {
    std::env::var_os("SMOOTH_TEST").is_some()
}

pub(crate) fn everything() -> RECT {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        RECT { left: x, top: y, right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN), bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN) }
    }
}

/// What the wallpaper looks like where the desktop begins at 0, 0. It is drawn again behind every icon that moves, so it
/// is kept ready.
pub(crate) struct Paper {
    /// What it was made from; made again only when that changes.
    key: String,
    parts: Vec<(HBITMAP, RECT)>,
}
impl Drop for Paper {
    fn drop(&mut self) {
        for (b, _) in self.parts.drain(..) {
            unsafe {
                let _ = DeleteObject(b.into());
            }
        }
    }
}
#[derive(Default)]
struct IconTracker {
    /// How many icons there were at the last look. They come in bit by bit.
    count: usize,
    /// For which set of screens they have been put back.
    placed: String,
    saved: Option<session::Places>,
    /// The names there were when they were last put back, in lower case.
    here: std::collections::HashSet<String>,
    /// Places of icons that had not come in by then. They count as kept until the icon is there.
    late: session::Places,
    settle_attempts: u8,
    save_attempts: u8,
    save_dirty: bool,
    timer_armed: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum IconStep {
    /// Steady and persisted (or bounded retries exhausted). No timer is armed.
    Idle,
    /// Icons are still loading; schedule one bounded follow-up.
    Settle(u32),
    /// Saving or reading failed; schedule one bounded retry (also stays due for the next event/close).
    RetrySave(u32),
}

#[derive(Debug, PartialEq, Eq)]
enum IconAction {
    Idle,
    Settle(u32),
    Restore {
        screens: String,
        size: (i32, i32),
    },
    /// Some came in after the others had been put back.
    Late {
        places: session::Places,
        size: (i32, i32),
    },
    Save {
        screens: String,
        places: session::Places,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum MinimizeAction {
    Hide,
    Retry,
    Ignore,
}

fn should_hide_shell_host(is_shell_window: bool, is_hosted: bool, is_visible: bool) -> bool {
    is_shell_window && is_hosted && is_visible
}

fn minimize_action(visible: bool, iconic: bool, left: i32, attempts: u8) -> MinimizeAction {
    if !visible {
        return MinimizeAction::Ignore;
    }
    if iconic {
        return if left > -30000 { MinimizeAction::Hide } else { MinimizeAction::Ignore };
    }
    if attempts < MAX_MINIMIZE_ATTEMPTS {
        MinimizeAction::Retry
    } else {
        MinimizeAction::Ignore
    }
}

impl IconTracker {
    fn on_event(&mut self) {
        self.settle_attempts = 0;
        self.save_attempts = 0;
    }

    /// Pure state transition. Never performs COM or disk I/O so callers release `DESK` before acting.
    fn plan(&mut self, now: Vec<(String, (i32, i32))>, screens: &str, size: (i32, i32)) -> IconAction {
        let steady = std::mem::replace(&mut self.count, now.len()) == now.len() && !now.is_empty();
        if !steady {
            if self.settle_attempts < MAX_SETTLE_ATTEMPTS {
                self.settle_attempts += 1;
                return IconAction::Settle(SETTLE_DELAY_MS);
            }
            return IconAction::Idle;
        }
        self.settle_attempts = 0;
        if self.placed != screens {
            self.here = now.iter().map(|(n, _)| n.to_lowercase()).collect();
            return IconAction::Restore { screens: screens.to_owned(), size };
        }
        let came: std::collections::HashSet<String> = now.iter().map(|(n, _)| n.to_lowercase()).collect();
        let places: session::Places = self.late.iter().filter(|(n, _)| came.contains(&n.to_lowercase())).map(|(n, p)| (n.clone(), *p)).collect();
        if !places.is_empty() {
            return IconAction::Late { places, size };
        }
        match self.unsaved(now) {
            Some(places) => IconAction::Save { screens: screens.to_owned(), places },
            None => {
                self.save_attempts = 0;
                IconAction::Idle
            }
        }
    }

    /// What has to be written down, if anything. An icon that is still to come, or to be put back, keeps its place.
    fn unsaved(&self, now: Vec<(String, (i32, i32))>) -> Option<session::Places> {
        let late: std::collections::HashSet<String> = self.late.keys().map(|n| n.to_lowercase()).collect();
        let mut places: session::Places = now.into_iter().filter(|(n, _)| !late.contains(&n.to_lowercase())).collect();
        places.extend(self.late.clone());
        (self.save_dirty || self.saved.as_ref() != Some(&places)).then_some(places)
    }

    /// Look again: the others may have been moved in the meantime.
    fn finish_late(&mut self, places: &session::Places) -> IconStep {
        self.late.retain(|n, _| !places.contains_key(n));
        IconStep::Settle(SAVE_DELAY_MS)
    }

    /// The user has put these somewhere: they are not waited for any more, or they would go back.
    fn moved(&mut self, names: &[String]) {
        self.late.retain(|kept, _| !names.iter().any(|n| n.to_lowercase() == kept.to_lowercase()));
    }

    /// The kept places could not be read. Until they can, these screens do not count as done, so nothing is written over them.
    fn unread(&mut self) -> IconStep {
        self.retry()
    }

    fn retry(&mut self) -> IconStep {
        if self.save_attempts < MAX_SAVE_ATTEMPTS {
            self.save_attempts += 1;
            IconStep::RetrySave(SETTLE_DELAY_MS * u32::from(self.save_attempts))
        } else {
            IconStep::Idle
        }
    }

    fn finish_restore(&mut self, screens: String, restored: Option<session::Places>) {
        self.late = restored.iter().flatten().filter(|(n, _)| !self.here.contains(&n.to_lowercase())).map(|(n, p)| (n.clone(), *p)).collect();
        self.saved = restored;
        self.placed = screens;
        self.save_dirty = false;
        self.save_attempts = 0;
    }

    fn finish_save(&mut self, places: session::Places, ok: bool) -> IconStep {
        if ok {
            self.saved = Some(places);
            self.save_dirty = false;
            self.save_attempts = 0;
            IconStep::Idle
        } else {
            self.save_dirty = true;
            self.retry()
        }
    }

    #[cfg(test)]
    fn step(
        &mut self,
        now: Vec<(String, (i32, i32))>,
        screens: &str,
        size: (i32, i32),
        mut put_back: impl FnMut(&str, (i32, i32)) -> Option<session::Places>,
        mut save: impl FnMut(String, &session::Places) -> bool,
    ) -> IconStep {
        match self.plan(now, screens, size) {
            IconAction::Idle => IconStep::Idle,
            IconAction::Settle(ms) => IconStep::Settle(ms),
            IconAction::Restore { screens, size } => {
                let restored = put_back(&screens, size);
                self.finish_restore(screens, restored);
                IconStep::Idle
            }
            IconAction::Late { places, size } => {
                put_back(screens, size);
                self.finish_late(&places)
            }
            IconAction::Save { screens, places } => {
                let ok = save(screens, &places);
                self.finish_save(places, ok)
            }
        }
    }
}

struct RestoringGuard;
impl RestoringGuard {
    fn enter() -> Self {
        RESTORING.set(true);
        Self
    }
}
impl Drop for RestoringGuard {
    fn drop(&mut self) {
        RESTORING.set(false);
    }
}

struct Desk {
    paper: Option<Paper>,
    icons: Option<crate::desk_icons::Icons>,
    tracker: IconTracker,
    list_view: isize,
    view_hooks: Vec<isize>,
    pending_min: Vec<(isize, u8)>,
}
thread_local! {
    /// Separate from `DESK` so synchronous COM/window callbacks during `put_back` never trip `RefCell`.
    static RESTORING: Cell<bool> = const { Cell::new(false) };
    static HOST_LOOKS: Cell<u8> = const { Cell::new(0) };
    static HOST_TIMER: Cell<usize> = const { Cell::new(0) };
    static DESK: RefCell<Desk> = RefCell::new(Desk { paper: None, icons: None, tracker: IconTracker::default(), list_view: 0, view_hooks: Vec::new(), pending_min: Vec::new() });
}

pub(crate) fn arrangements() -> std::path::PathBuf {
    util::data_dir().join("desktop.json")
}

fn legacy_shell_view() -> Option<crate::desk_icons::Icons> {
    if crate::desk_widgets::active() {
        return None;
    }
    DESK.with_borrow(|d| d.icons.clone()).filter(|i| i.native().is_none())
}

fn arm_icon_timer(h: HWND, delay_ms: u32) {
    if h.is_invalid() {
        return;
    }
    DESK.with_borrow_mut(|d| d.tracker.timer_armed = true);
    unsafe {
        SetTimer(Some(h), SAVE_ICONS, delay_ms, None);
    }
}

/// Signal that the legacy `IShellView` may have changed (load, drag, create/delete/rename, display/DPI).
/// No-op when native desktop or widgets own the layout.
pub(crate) fn icons_changed() {
    if RESTORING.get() || legacy_shell_view().is_none() {
        return;
    }
    let h = hwnd(WINDOW.load(SeqCst));
    if !h.is_invalid() {
        DESK.with_borrow_mut(|d| d.tracker.on_event());
        arm_icon_timer(h, SAVE_DELAY_MS);
    }
}

/// The user has dropped these icons somewhere on the legacy `IShellView`.
pub(crate) fn icons_moved(names: &[String]) {
    DESK.with_borrow_mut(|d| d.tracker.moved(names));
    icons_changed();
}

/// The list was drawn again: icons may stand elsewhere, though mostly it is only the pointer passing over them.
/// Never puts off a look that is already due, or a moving wallpaper would keep a dragged icon from ever being saved.
pub(crate) fn icons_redrawn() {
    if RESTORING.get() || crate::desk_widgets::active() {
        return;
    }
    // Windows can ask for this in the middle of anything, also while `DESK` is in use. A redraw is no reason to read a busy
    // file again and again either: once its attempts are used up, only a real change gives it new ones.
    let due = DESK.with(|d| {
        d.try_borrow_mut().is_ok_and(|d| {
            let t = &d.tracker;
            !t.timer_armed && !t.placed.is_empty() && t.save_attempts < MAX_SAVE_ATTEMPTS && d.icons.as_ref().is_some_and(|i| i.native().is_none())
        })
    });
    let h = hwnd(WINDOW.load(SeqCst));
    if due && !h.is_invalid() {
        arm_icon_timer(h, REDRAWN_DELAY_MS);
    }
}

/// Execute a planned tracker action with `DESK` unlocked so COM/paint callbacks may safely re-enter.
fn run_icon_action(
    action: IconAction,
    mut load_and_put_back: impl FnMut(&str, (i32, i32)) -> std::io::Result<Option<session::Places>>,
    put_late: impl FnOnce(&session::Places, (i32, i32)),
    mut save: impl FnMut(String, &session::Places) -> bool,
) -> IconStep {
    match action {
        IconAction::Idle => IconStep::Idle,
        IconAction::Settle(ms) => IconStep::Settle(ms),
        IconAction::Restore { screens, size } => {
            let restored = {
                let _guard = RestoringGuard::enter();
                load_and_put_back(&screens, size)
            };
            DESK.with_borrow_mut(|d| match restored {
                Ok(restored) => {
                    d.tracker.finish_restore(screens, restored);
                    IconStep::Idle
                }
                Err(_) => d.tracker.unread(),
            })
        }
        IconAction::Late { places, size } => {
            {
                let _guard = RestoringGuard::enter();
                put_late(&places, size);
            }
            DESK.with_borrow_mut(|d| d.tracker.finish_late(&places))
        }
        IconAction::Save { screens, places } => {
            let ok = save(screens, &places);
            DESK.with_borrow_mut(|d| d.tracker.finish_save(places, ok))
        }
    }
}

/// Synchronously persist pending icon moves before closing, switching views, or shutting down.
pub(crate) fn flush_icons() {
    let icons = DESK.with_borrow(|d| d.icons.clone());
    let Some(icons) = icons else { return };
    if let Some(native) = icons.native() {
        native.flush_now();
        return;
    }
    if crate::desk_widgets::active() {
        return;
    }
    let now = icons.places();
    let screens = layout_key();
    let unsaved = DESK.with_borrow(|d| if d.tracker.placed != screens || now.is_empty() { None } else { d.tracker.unsaved(now) });
    if let Some(places) = unsaved {
        let ok = save_places(&arrangements(), screens, &places).is_some();
        DESK.with_borrow_mut(|d| {
            let _ = d.tracker.finish_save(places, ok);
        });
    }
}

/// Put the icons where they were left, once for every set of screens. From then on, write down where they are.
/// Only used for the legacy `IShellView` backend; native desktop saves directly from its own worker events.
fn keep_icons(h: HWND) {
    DESK.with_borrow_mut(|d| d.tracker.timer_armed = false);
    let Some(icons) = legacy_shell_view() else { return };
    let now = icons.places();
    let r = everything();
    let size = (r.right - r.left, r.bottom - r.top);
    let screens = layout_key();
    let action = DESK.with_borrow_mut(|d| d.tracker.plan(now, &screens, size));
    let step = run_icon_action(
        action,
        |key, sz| {
            let mut all = layouts()?;
            if let Some(kept) = all.get(key) {
                icons.put_back(kept, sz);
            }
            let mut kept = all.remove(key);
            // Or what was deleted while nobody looked would be waited for, and kept, for ever.
            kept.iter_mut().for_each(|k| k.retain(|name, _| !gone(Path::new(name))));
            Ok(kept)
        },
        |places, sz| icons.put_back(places, sz),
        |key, places| save_places(&arrangements(), key, places).is_some(),
    );
    match step {
        IconStep::Idle => {}
        IconStep::Settle(ms) | IconStep::RetrySave(ms) => arm_icon_timer(h, ms),
    }
}

/// Deleted for certain. A folder that is not there at all may only be away.
pub(crate) fn gone(path: &Path) -> bool {
    path.is_absolute() && path.parent().is_some_and(Path::is_dir) && matches!(path.try_exists(), Ok(false))
}

/// The program is about to end, and nobody destroys the window of the desktop before that. Waits, but not for long.
pub fn flush() {
    let h = hwnd(WINDOW.load(SeqCst));
    if !h.is_invalid() {
        unsafe { SendMessageTimeoutW(h, FLUSH_ICONS, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 3000, None) };
    }
}

fn unhook_view() {
    let hooks = DESK.with_borrow_mut(|d| {
        d.list_view = 0;
        std::mem::take(&mut d.view_hooks)
    });
    unsafe {
        for hook in hooks {
            let _ = UnhookWinEvent(HWINEVENTHOOK(hook as _));
        }
    }
}

/// Legacy `IShellView` does not expose a dedicated layout-change callback for programmatic moves.
/// Subscribe only to our own desktop thread's capture/accessibility events so steady state uses zero timers.
fn sync_view_hooks(icons: Option<&crate::desk_icons::Icons>) {
    use windows::Win32::UI::Accessibility::SetWinEventHook;
    unhook_view();
    if crate::desk_widgets::active() {
        return;
    }
    let Some(icons) = icons.filter(|i| i.native().is_none()) else { return };
    unsafe {
        let list = FindWindowExW(Some(icons.window), None, w!("SysListView32"), None).ok().map(id).unwrap_or(0);
        let (pid, tid) = (GetCurrentProcessId(), GetCurrentThreadId());
        let mut hooks = Vec::new();
        for (min, max) in [
            (EVENT_SYSTEM_CAPTUREEND, EVENT_SYSTEM_CAPTUREEND),
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY),
            (EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE),
        ] {
            let hook = SetWinEventHook(min, max, None, Some(view_event), pid, tid, WINEVENT_OUTOFCONTEXT);
            if !hook.is_invalid() {
                hooks.push(hook.0 as isize);
            }
        }
        DESK.with_borrow_mut(|d| {
            d.list_view = list;
            d.view_hooks = hooks;
        });
    }
}

unsafe extern "system" fn view_event(_: HWINEVENTHOOK, event: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let matches = DESK.with_borrow(|d| {
        let iv = d.icons.as_ref().map_or(0, |i| id(i.window));
        let lv = d.list_view;
        let target = id(h);
        if event == EVENT_SYSTEM_CAPTUREEND {
            target == lv || target == iv || target == 0
        } else {
            target != 0 && (target == lv || target == iv)
        }
    });
    if matches {
        icons_changed();
    }
}

unsafe extern "system" fn shell_show_event(_: HWINEVENTHOOK, _: u32, h: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if id_object != OBJID_WINDOW.0 || h.is_invalid() || testing() {
        return;
    }
    unsafe {
        // Every window that appears comes by here, so do not look up a process for the others.
        if h == GetShellWindow() {
            hide_shell_host();
        } else if GetWindowLongW(h, GWL_STYLE) as u32 & WS_CHILD.0 == 0 && shell_host(h) {
            // It shows its window and becomes the shell after that, which nobody reports. Look for a few seconds.
            HOST_LOOKS.set(20);
            let old = HOST_TIMER.replace(0);
            if old != 0 {
                let _ = KillTimer(None, old);
            }
            HOST_TIMER.set(SetTimer(None, 0, 250, Some(look_for_host)));
        }
    }
}

unsafe extern "system" fn look_for_host(_: HWND, _: u32, timer: usize, _: u32) {
    let left = HOST_LOOKS.get().saturating_sub(1);
    HOST_LOOKS.set(left);
    if hide_shell_host() || left == 0 {
        let _ = unsafe { KillTimer(None, timer) };
        HOST_TIMER.set(0);
    }
}

fn hide_shell_host() -> bool {
    unsafe {
        let shell = GetShellWindow();
        let hide = !shell.is_invalid() && should_hide_shell_host(true, hosted(), IsWindowVisible(shell).as_bool());
        if hide {
            let _ = ShowWindowAsync(shell, SW_HIDE);
        }
        hide
    }
}

unsafe extern "system" fn minimize_event(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    tidy_minimized_window(h);
}

pub(crate) fn layout_key() -> String {
    util::monitors().iter().map(|m| format!("{}x{}@{},{}", m.w, m.h, m.x, m.y)).collect::<Vec<_>>().join(" ")
}

/// An error: they are there, but somebody else has them open.
pub(crate) fn layouts() -> std::io::Result<session::Arrangements> {
    layouts_from(&util::data_dir().join("desktop-explorer-v1.json"), &arrangements())
}

/// For a thread that nobody waits for. It gives a busy file more time, but not for ever.
pub(crate) fn layouts_patiently() -> Option<session::Arrangements> {
    (0..4).find_map(|_| layouts().ok())
}

fn layouts_from(explorer: &Path, own: &Path) -> std::io::Result<session::Arrangements> {
    // Once there have been places of our own, Explorer has no say any more, also when they cannot be read.
    let Some(own) = own_layouts(own)? else { return Ok(session::Arrangements::new()) };
    let mut saved = read_layouts(explorer).unwrap_or_default();
    saved.extend(own);
    Ok(saved)
}

fn read_layouts(path: &Path) -> Option<session::Arrangements> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// `None`: there was a file, and it is of no use. An error: it is busy, which says nothing about what is in it.
fn own_layouts(path: &Path) -> std::io::Result<Option<session::Arrangements>> {
    let bad = path.with_extension("bad");
    if let Some(text) = smooth_core::store::text(path, &[0, 50, 150, 400])? {
        let layouts = serde_json::from_str(&text).ok();
        if layouts.is_none() {
            let _ = std::fs::rename(path, &bad);
        }
        return Ok(layouts);
    }
    // Earlier versions put a busy one aside with everything in it.
    match std::fs::read(&bad) {
        Ok(text) => Ok(serde_json::from_slice(&text).ok()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Some(session::Arrangements::new())),
        Err(e) => Err(e),
    }
}

pub(crate) fn save_places(path: &std::path::Path, screens: String, now: &session::Places) -> Option<()> {
    static SAVE_LOCK: Mutex<()> = Mutex::new(());
    let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // While it is busy, what it says about other screens is not known: leave it, and try again later.
    let mut all = own_layouts(path).ok()?.unwrap_or_default();
    if all.get(&screens) != Some(now) || !path.exists() {
        all.insert(screens, now.clone());
        smooth_core::store::save(path, &all).ok()?;
    }
    Some(())
}

/// One picture across all screens, instead of one on each.
fn spans() -> bool {
    util::reg_text(HKEY_CURRENT_USER, r"Control Panel\Desktop", "WallpaperStyle").as_deref() == Some("22")
}
pub(crate) fn paper(old: Option<Paper>) -> Option<Paper> {
    let all = everything();
    let screens = util::monitors();
    let places: Vec<RECT> = if spans() { vec![all] } else { screens.iter().map(|m| RECT { left: m.x, top: m.y, right: m.x + m.w, bottom: m.y + m.h }).collect() };
    let main = screens.first().map_or((0, 0), |m| (m.x, m.y));
    let pictures: Vec<Picture> = places.iter().map(|r| if places.len() == 1 { wallpaper::current(main.0, main.1) } else { wallpaper::current(r.left, r.top) }).collect();
    let mut key = String::new();
    for (p, r) in pictures.iter().zip(&places) {
        let what = match p {
            Picture::File(f) => format!("{f} {:?}", std::fs::metadata(f).and_then(|m| m.modified()).ok()),
            Picture::Colour(r, g, b) => format!("{r} {g} {b}"),
        };
        key += &format!("{what} {} {} {} {}\n", r.left - all.left, r.top - all.top, r.right - all.left, r.bottom - all.top);
    }
    if old.as_ref().is_some_and(|p| p.key == key) {
        return old;
    }
    drop(old);
    let mut out = Paper { key, parts: vec![] };
    for (p, r) in pictures.iter().zip(&places) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let px = wallpaper::pixels(p, w as u32, h as u32);
        let i = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        unsafe {
            let screen = GetDC(None);
            let b = CreateCompatibleBitmap(screen, w, h);
            SetDIBits(Some(screen), b, 0, h as u32, px.bgra.as_ptr() as _, &i, DIB_RGB_COLORS);
            ReleaseDC(None, screen);
            out.parts.push((b, RECT { left: r.left - all.left, top: r.top - all.top, right: r.right - all.left, bottom: r.bottom - all.top }));
        }
    }
    Some(out)
}
/// Bring wallpaper and icons in line with the screens as they are now.
fn arrange(h: HWND) {
    tidy();
    // Not held while Windows is asked: it may send messages here before it answers.
    let new = paper(DESK.with_borrow_mut(|d| d.paper.take()));
    let all = everything();
    let areas: Vec<RECT> = util::monitors()
        .iter()
        .filter_map(|m| unsafe {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(HMONITOR(m.id as _), &mut i).as_bool().then(|| {
                let r = i.rcWork;
                RECT { left: r.left - all.left, top: r.top - all.top, right: r.right - all.left, bottom: r.bottom - all.top }
            })
        })
        .collect();
    let icons = DESK.with_borrow_mut(|d| {
        d.paper = new;
        d.icons.clone()
    });
    if let Some(i) = icons {
        i.place(&areas);
        if i.native().is_none() && !crate::desk_widgets::active() {
            DESK.with_borrow_mut(|d| d.tracker.on_event());
            arm_icon_timer(h, SAVE_DELAY_MS);
        }
    }
    unsafe {
        let _ = InvalidateRect(Some(h), None, true);
    }
}
pub(crate) fn draw_paper(dc: HDC, paper: Option<&Paper>) {
    unsafe {
        let from = CreateCompatibleDC(Some(dc));
        for (b, r) in paper.iter().flat_map(|p| &p.parts) {
            let old = SelectObject(from, (*b).into());
            let _ = BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(from), 0, 0, SRCCOPY);
            SelectObject(from, old);
        }
        let _ = DeleteDC(from);
    }
}
pub(crate) fn draw(dc: HDC) {
    DESK.with_borrow(|d| draw_paper(dc, d.paper.as_ref()));
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_ERASEBKGND => {
                draw(HDC(w.0 as _));
                LRESULT(1)
            }
            WM_WINDOWPOSCHANGING => {
                let p = &mut *(l.0 as *mut WINDOWPOS);
                p.hwndInsertAfter = HWND_BOTTOM;
                p.flags &= !SWP_NOZORDER;
                LRESULT(0)
            }
            // Whoever clicks the desktop wants the icons.
            WM_SETFOCUS => {
                let i = hwnd(ICONS.load(SeqCst));
                if !i.is_invalid() {
                    let _ = SetFocus(Some(i));
                }
                LRESULT(0)
            }
            WM_SIZE => {
                let i = hwnd(ICONS.load(SeqCst));
                if !i.is_invalid() {
                    let _ = SetWindowPos(i, None, 0, 0, (l.0 & 0xffff) as i32, (l.0 >> 16 & 0xffff) as i32, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
                let r = everything();
                let _ = SetWindowPos(h, Some(HWND_BOTTOM), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
                // The icons look after themselves in part, but nobody else tells them.
                let i = hwnd(ICONS.load(SeqCst));
                if !i.is_invalid() {
                    SendMessageW(i, m, Some(w), Some(l));
                }
                // Several of these come at once, and they all mean the same.
                SetTimer(Some(h), ARRANGE, 300, None);
                LRESULT(0)
            }
            WM_TIMER if w.0 == crate::folders::TIMER => {
                if !crate::folders::follow() {
                    let _ = KillTimer(Some(h), crate::folders::TIMER);
                }
                LRESULT(0)
            }
            WM_TIMER if w.0 == SAVE_ICONS => {
                let _ = KillTimer(Some(h), SAVE_ICONS);
                keep_icons(h);
                LRESULT(0)
            }
            WM_TIMER if w.0 == TIDY_MINIMIZED => {
                let _ = KillTimer(Some(h), TIDY_MINIMIZED);
                retry_minimized(h);
                LRESULT(0)
            }
            WM_TIMER => {
                let _ = KillTimer(Some(h), ARRANGE);
                arrange(h);
                LRESULT(0)
            }
            FLUSH_ICONS => {
                flush_icons();
                LRESULT(1)
            }
            SET_WIDGETS => {
                let on = w.0 != 0;
                let light = l.0 != 0;
                if on {
                    if crate::desk_widgets::active() {
                        crate::desk_widgets::retheme(light);
                    } else if let Some(icons) = DESK.with_borrow(|d| d.icons.clone()) {
                        flush_icons();
                        crate::desk_widgets::begin(h, Some(icons), light);
                        unhook_view();
                        let _ = KillTimer(Some(h), SAVE_ICONS);
                        DESK.with_borrow_mut(|d| d.tracker.timer_armed = false);
                    }
                } else {
                    crate::desk_widgets::end(h);
                    let icons = DESK.with_borrow(|d| d.icons.clone());
                    sync_view_hooks(icons.as_ref());
                    icons_changed();
                }
                LRESULT(0)
            }
            WM_ENDSESSION => {
                if w.0 != 0 {
                    flush_icons();
                }
                LRESULT(0)
            }
            // Alt+F4 on the desktop must not take the desktop away.
            WM_CLOSE => LRESULT(0),
            WM_DESTROY => {
                let _ = KillTimer(Some(h), ARRANGE);
                let _ = KillTimer(Some(h), SAVE_ICONS);
                let _ = KillTimer(Some(h), TIDY_MINIMIZED);
                DESK.with_borrow_mut(|d| {
                    d.tracker.timer_armed = false;
                    d.pending_min.clear();
                });
                flush_icons();
                unhook_view();
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// Windows has these two, but its documentation does not.
unsafe fn set_shell_window(h: HWND) -> bool {
    unsafe {
        let Ok(user) = GetModuleHandleW(w!("user32.dll")) else { return false };
        let Some(f) = GetProcAddress(user, s!("SetShellWindow")) else { return false };
        let f: unsafe extern "system" fn(HWND) -> BOOL = std::mem::transmute(f);
        f(h).as_bool()
    }
}

fn tidy_shell_and_metrics() {
    unsafe {
        // The host of the Store apps has a desktop as well, of one colour and across all screens.
        hide_shell_host();
        // Without this, minimised windows lie about as little title bars, and nobody reports new ones.
        let mut m = MINIMIZEDMETRICS { cbSize: size_of::<MINIMIZEDMETRICS>() as u32, ..Default::default() };
        let size = m.cbSize;
        let known = SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, size, Some(&mut m as *mut _ as _), Default::default()).is_ok();
        if known && m.iArrange.0 & ARW_HIDE != ARW_HIDE {
            m.iArrange = MINIMIZEDMETRICS_ARRANGE(m.iArrange.0 | ARW_HIDE);
            let _ = SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, size, Some(&mut m as *mut _ as _), Default::default());
        }
    }
}

fn check_minimized_window(h: HWND, attempts: u8) -> MinimizeAction {
    unsafe {
        let mut r = RECT::default();
        let visible = IsWindowVisible(h).as_bool();
        let iconic = IsIconic(h).as_bool();
        let left = if visible && iconic && GetWindowRect(h, &mut r).is_ok() { r.left } else { i32::MIN };
        let action = minimize_action(visible, iconic, left, attempts);
        if action == MinimizeAction::Hide {
            let _ = SetWindowPos(h, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
        action
    }
}

fn tidy_minimized_window(h: HWND) {
    if testing() || h.is_invalid() {
        return;
    }
    tidy_shell_and_metrics();
    if check_minimized_window(h, 0) == MinimizeAction::Retry {
        let desk = hwnd(WINDOW.load(SeqCst));
        if !desk.is_invalid() {
            DESK.with_borrow_mut(|d| {
                let raw = id(h);
                if d.pending_min.len() < MAX_PENDING_MINIMIZED && !d.pending_min.iter().any(|(w, _)| *w == raw) {
                    d.pending_min.push((raw, 1));
                }
            });
            unsafe {
                SetTimer(Some(desk), TIDY_MINIMIZED, MINIMIZE_DELAY_MS, None);
            }
        }
    }
}

fn retry_minimized(desk: HWND) {
    let pending = DESK.with_borrow_mut(|d| std::mem::take(&mut d.pending_min));
    let mut keep = Vec::new();
    for (raw, attempts) in pending {
        if check_minimized_window(hwnd(raw), attempts) == MinimizeAction::Retry {
            keep.push((raw, attempts + 1));
        }
    }
    if !keep.is_empty() {
        DESK.with_borrow_mut(|d| d.pending_min = keep);
        unsafe {
            SetTimer(Some(desk), TIDY_MINIMIZED, MINIMIZE_DELAY_MS, None);
        }
    }
}

/// Run once at startup, recovery, and display/setting changes — never on a periodic idle timer.
fn tidy() {
    if testing() {
        return;
    }
    tidy_shell_and_metrics();
    unsafe {
        // Those that lie there already stay there, unless they are put away.
        unsafe extern "system" fn away(h: HWND, _: LPARAM) -> BOOL {
            unsafe {
                let mut r = RECT::default();
                if IsWindowVisible(h).as_bool() && IsIconic(h).as_bool() && GetWindowRect(h, &mut r).is_ok() && r.left > -30000 {
                    let _ = SetWindowPos(h, None, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                }
                true.into()
            }
        }
        let _ = EnumWindows(Some(away), LPARAM(0));
    }
}

/// Become the shell. `false` if there is one already, or Windows does not agree.
pub fn begin() -> bool {
    if taken() {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    // Not `util::thread`: the icons need an apartment of their own, and more room.
    let made = std::thread::Builder::new().name("desktop".into()).spawn(move || unsafe {
        let _ = OleInitialize(None);
        let Ok(hi) = GetModuleHandleW(None) else { return };
        // Programs look for the desktop by this name.
        let class = w!("Progman");
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let r = everything();
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("Program Manager"), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(hi.into()), None) else { return };
        if !hosted() && !set_shell_window(h) {
            let _ = DestroyWindow(h);
            return;
        }
        WINDOW.store(id(h), SeqCst);
        ALONE.store(true, SeqCst);
        tidy();
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = tx.send(());
        arrange(h);
        let attach = |icons: Option<crate::desk_icons::Icons>| {
            ICONS.store(icons.as_ref().map_or(0, |i| id(i.window)), SeqCst);
            DESK.with_borrow_mut(|d| {
                d.icons = icons.clone();
                d.tracker = IconTracker::default();
            });
            icons.iter().for_each(crate::desk_menu::begin);
            if icons.is_some() && (WIDGETS.load(SeqCst) || std::env::var("SHELLITE_NATIVE_DESKTOP").as_deref() == Ok("1")) {
                crate::desk_widgets::begin(h, icons.clone(), WIDGETS_LIGHT.load(SeqCst) || crate::desk_menu::dressed().1.light);
            }
            sync_view_hooks(icons.as_ref());
            arrange(h);
            icons
        };
        let mut icons = attach(crate::desk_icons::Icons::desktop(h));
        if file_manager().is_some() {
            crate::folders::watch(h);
        }
        let min_hook = windows::Win32::UI::Accessibility::SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZESTART,
            None,
            Some(minimize_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let show_hook = windows::Win32::UI::Accessibility::SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shell_show_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        // Hide any Store app host window that became visible before `show_hook` was registered.
        tidy_shell_and_metrics();
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == FILES_FAILED {
                if let Some(replacement) = icons.as_ref().and_then(|i| i.fallback(h, m.hwnd)) {
                    icons = attach(Some(replacement));
                }
                continue;
            }
            if !crate::desk_widgets::owns(m.hwnd) && icons.as_ref().is_some_and(|i| i.takes(&m)) {
                continue;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        flush_icons();
        unhook_view();
        if !show_hook.is_invalid() {
            let _ = UnhookWinEvent(show_hook);
        }
        if !min_hook.is_invalid() {
            let _ = UnhookWinEvent(min_hook);
        }
    });
    made.is_ok() && rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok()
}

/// Signing in shows its picture until the shell says that there is something to see.
pub fn ready() {
    for name in [w!("ShellDesktopSwitchEvent"), w!("msgina: ShellReadyEvent"), w!("Global\\msgina: ShellReadyEvent")] {
        unsafe {
            if let Ok(e) = OpenEventW(EVENT_MODIFY_STATE, false, name) {
                let _ = SetEvent(e);
                let _ = CloseHandle(e);
            }
        }
    }
}

/// The program that shows folders when Explorer does not. It takes a folder, `/select,"file"` and `shell:` places, as Explorer does.
pub fn file_manager() -> Option<PathBuf> {
    files_beside(&std::env::current_exe().ok()?)
}
fn files_beside(exe: &Path) -> Option<PathBuf> {
    Some(exe.with_file_name("shellite-files.exe")).filter(|p| p.is_file())
}
/// The program that shows our window where others ask for a file; see `files/plugins/rust-explorer/picker/src/companion.rs`.
/// It ends when this is dropped, and also when we end in any other way, since it only waits for the other end of a pipe.
pub struct FileDialogs(std::process::Child);
impl FileDialogs {
    pub fn start() -> Option<FileDialogs> {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new(file_manager()?);
        c.arg("--picker").stdin(std::process::Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        c.spawn().ok().map(FileDialogs)
    }
    pub fn running(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}
impl Drop for FileDialogs {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
    }
}
/// What the shell calls this computer, the page that Explorer starts with, and the recycle bin.
pub const HOME: &str = "::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}";
pub const COMPUTER: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
pub const BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
static FILES_FAILED_TO_START: Mutex<Option<crate::Post<String>>> = Mutex::new(None);
/// Who tells the user that Files did not start. It gets the folder or file that should have been shown.
pub fn on_files_failed(tell: crate::Post<String>) {
    *FILES_FAILED_TO_START.lock().unwrap_or_else(|e| e.into_inner()) = Some(tell);
}
/// One wish of the user, however many folders it opens. It is only complained about once.
#[derive(Clone)]
pub(crate) struct Attempt {
    told: std::sync::Arc<AtomicBool>,
    tell: Option<crate::Post<String>>,
}
impl Attempt {
    pub(crate) fn new() -> Attempt {
        Attempt { told: Default::default(), tell: FILES_FAILED_TO_START.lock().unwrap_or_else(|e| e.into_inner()).clone() }
    }
    fn failed(&self, path: &str) {
        if !self.told.swap(true, SeqCst) {
            if let Some(tell) = &self.tell {
                tell(path.into());
            }
        }
    }
    /// It can also end right after the start, such as when a file it needs is gone. Then nobody has seen a window.
    fn watch(self, mut child: std::process::Child, path: String) {
        util::thread("files start", move || {
            use std::os::windows::io::AsRawHandle;
            unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 5000) };
            if matches!(child.try_wait(), Ok(Some(end)) if !end.success()) {
                self.failed(&path);
            }
        });
    }
}

/// Show a folder. `false` when there is nothing of ours to do it.
pub fn folder(path: &str) -> bool {
    open_files(path, shellite_ahead::Open::Folder, &Attempt::new()).unwrap_or(false)
}

// Only a missing manager permits a Windows fallback. A failed request never changes shell ownership.
fn open_files(path: &str, how: shellite_ahead::Open, attempt: &Attempt) -> Option<bool> {
    let path = if matches!(path, COMPUTER | HOME) { "shell:MyComputerFolder" } else { path };
    if path.is_empty() || path.contains(['"', '\0']) {
        return Some(false);
    }
    let exe = file_manager()?;
    if preloaded(&exe, path, how) {
        return Some(true);
    }
    // Pass two argv entries so a trailing slash cannot escape a quote.
    let mut command = std::process::Command::new(&exe);
    if let Some(dir) = exe.parent() {
        command.current_dir(dir);
    }
    if how == shellite_ahead::Open::Select {
        command.arg("--select");
    }
    Some(match command.arg(path).spawn() {
        Ok(child) => {
            attempt.clone().watch(child, path.into());
            true
        }
        Err(_) => false,
    })
}

/// Whoever has one of these is done with it, also when Files did not start. Handing it to Windows after that
/// would bring Explorer in by the back door.
pub(crate) fn route(route: shellite_ahead::route::Route) -> bool {
    route_as(route, &Attempt::new())
}
/// The same for one of several things that are opened together.
pub(crate) fn route_as(route: shellite_ahead::route::Route, attempt: &Attempt) -> bool {
    route_told(route, attempt, |path, how| open_files(path, how, attempt))
}
fn route_told(route: shellite_ahead::route::Route, attempt: &Attempt, files: impl FnOnce(&str, shellite_ahead::Open) -> Option<bool>) -> bool {
    let files = |path: &str, how| {
        let answer = files(path, how);
        if answer == Some(false) {
            attempt.failed(path);
        }
        answer
    };
    route_with(route, files, windows_folder, windows_select)
}

fn route_with(route: shellite_ahead::route::Route, files: impl FnOnce(&str, shellite_ahead::Open) -> Option<bool>, folder: impl FnOnce(&str) -> bool, chosen: impl FnOnce(&str) -> bool) -> bool {
    match route {
        shellite_ahead::route::Route::Folder(path) => files(&path, shellite_ahead::Open::Folder).unwrap_or_else(|| folder(&path)),
        shellite_ahead::route::Route::Select(path) => select_with(&path, files, chosen),
    }
}

/// Not `explorer.exe` by itself: without another shell around it would want to be one.
fn windows_folder(path: &str) -> bool {
    let path = if path.starts_with("::{") { format!("shell:{path}") } else { path.into() };
    !testing() && util::run(&path, "", false)
}

fn windows_select(path: &str) -> bool {
    if testing() {
        return false;
    }
    unsafe {
        let mut p = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(path), None, &mut p, 0, None).is_err() {
            return false;
        }
        let opened = SHOpenFolderAndSelectItems(p, None, 0).is_ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p as _));
        opened
    }
}

// Use the same working directory as util::run, even when the caller lives elsewhere.
fn preloaded(exe: &Path, path: &str, how: shellite_ahead::Open) -> bool {
    exe.parent().is_some_and(|cwd| shellite_ahead::try_open(exe, Path::new(path), how, cwd))
}
/// Win+E.
pub fn files() {
    route(shellite_ahead::route::Route::Folder(COMPUTER.into()));
}
/// The same with a file in it that is selected.
pub fn select(path: &str) -> bool {
    let attempt = Attempt::new();
    select_with(path, |path, how| open_files(path, how, &attempt), |_| false)
}

fn select_with(path: &str, launch: impl FnOnce(&str, shellite_ahead::Open) -> Option<bool>, missing: impl FnOnce(&str) -> bool) -> bool {
    let decoded = shellite_ahead::route::file_url(path);
    let path = decoded.as_deref().unwrap_or(path);
    launch(path, shellite_ahead::Open::Select).unwrap_or_else(|| missing(path))
}

/// Show a file selected in its folder.
pub fn reveal(path: &str) {
    route(shellite_ahead::route::Route::Select(path.into()));
}

#[test]
fn only_a_missing_file_manager_brings_windows_in() {
    use shellite_ahead::route::Route;
    for route in [Route::Folder(r"C:\a".into()), Route::Select(r"C:\a\b.txt".into())] {
        let again = || match &route {
            Route::Folder(p) => Route::Folder(p.clone()),
            Route::Select(p) => Route::Select(p.clone()),
        };
        for answer in [true, false] {
            assert_eq!(route_with(again(), |_, _| Some(answer), |_| panic!("Windows"), |_| panic!("Windows")), answer);
        }
        let asked = RefCell::new(vec![]);
        let note = |what: &'static str| {
            let asked = &asked;
            move |path: &str| {
                asked.borrow_mut().push((what, path.to_owned()));
                true
            }
        };
        assert!(route_with(again(), |_, _| None, note("folder"), note("select")));
        let wanted = if matches!(route, Route::Folder(_)) { ("folder", r"C:\a") } else { ("select", r"C:\a\b.txt") };
        assert_eq!(asked.into_inner(), [(wanted.0, wanted.1.to_owned())]);
    }
}

#[cfg(test)]
fn attempt_for_test() -> (Attempt, std::sync::mpsc::Receiver<String>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    (Attempt { told: Default::default(), tell: Some(std::sync::Arc::new(move |path| tx.lock().unwrap().send(path).unwrap())) }, rx)
}

#[test]
fn files_that_does_not_start_is_told_once_for_each_wish() {
    use shellite_ahead::route::Route;
    let (attempt, told) = attempt_for_test();
    // Three folders opened with one press of Enter.
    for name in ["a", "b", "c"] {
        assert!(!route_told(Route::Folder(format!(r"C:\{name}")), &attempt, |_, _| Some(false)));
    }
    assert_eq!(told.try_iter().collect::<Vec<_>>(), [r"C:\a"]);
    // The next wish is told about again, and one that worked is not.
    let (attempt, told) = attempt_for_test();
    assert!(route_told(Route::Select(r"C:\a\b.txt".into()), &attempt, |_, _| Some(true)));
    assert!(told.try_recv().is_err());
    assert!(!route_told(Route::Select(r"C:\a\b.txt".into()), &attempt, |_, _| Some(false)));
    assert_eq!(told.try_iter().collect::<Vec<_>>(), [r"C:\a\b.txt"]);
}

#[test]
fn files_that_ends_at_once_is_told_about_unless_it_ended_well() {
    use std::os::windows::process::CommandExt;
    for (code, tells) in [("0", false), ("3", true)] {
        let (attempt, told) = attempt_for_test();
        for _ in 0..2 {
            let child = std::process::Command::new("cmd.exe").args(["/d", "/c", "exit", code]).creation_flags(CREATE_NO_WINDOW.0).spawn().unwrap();
            attempt.clone().watch(child, "folder".into());
        }
        // It ends once the last one that could tell is gone.
        drop(attempt);
        assert_eq!(told.iter().count(), usize::from(tells), "{code}");
    }
}

#[test]
fn reveal_retries_only_when_files_is_missing() {
    for success in [true, false] {
        let mut calls = vec![];
        let result = select_with(
            "file:///C:/one%20two/a,b.txt",
            |path, how| {
                calls.push((path.to_owned(), how == shellite_ahead::Open::Select));
                Some(success)
            },
            |_| panic!("unexpected Windows fallback"),
        );
        assert_eq!(calls, [(r"C:\one two\a,b.txt".to_owned(), true)]);
        assert_eq!(result, success);
    }
    assert!(select_with("missing", |_, _| None, |name| name == "missing"));
}
/// Win+R: the window Windows has for it.
pub fn run_box() {
    util::thread("run", || unsafe {
        type Ask = unsafe extern "system" fn(HWND, HICON, PCWSTR, PCWSTR, PCWSTR, u32);
        let Ok(shell) = LoadLibraryW(w!("shell32.dll")) else { return };
        // It has a number, but no name.
        let Some(f) = GetProcAddress(shell, PCSTR(61 as _)) else { return };
        let f: Ask = std::mem::transmute(f);
        f(HWND::default(), HICON::default(), PCWSTR::null(), PCWSTR::null(), PCWSTR::null(), 0);
    });
}
/// Win+P: the window Windows has for a second screen.
pub fn project() {
    util::run("DisplaySwitch.exe", "", false);
}
/// A separate process so closing the monitor can never close the desktop.
pub fn task_manager() {
    if std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("--tasks").spawn()).is_err() {
        util::open("taskmgr.exe");
    }
}

/// Win+X: the way to the tools of Windows. `names` are what to call them, in the order of `TOOLS`.
pub const TOOLS: usize = 8;
pub fn tools(names: [String; TOOLS]) {
    let to: [(&'static str, &'static str, bool); TOOLS] = [
        ("wt.exe", "", false),
        ("wt.exe", "", true),
        ("taskmgr.exe", "", false),
        ("ms-settings:", "", false),
        ("devmgmt.msc", "", false),
        ("diskmgmt.msc", "", false),
        ("compmgmt.msc", "", false),
        ("eventvwr.msc", "", false),
    ];
    // A menu holds up whoever shows it, so it has a thread and a window to itself.
    util::thread("tools", move || unsafe {
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Static"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None) else { return };
        let _ = SetWindowSubclass(h, Some(crate::desk_menu::owner), 1, 0);
        let Ok(m) = CreatePopupMenu() else { return };
        for (i, n) in names.iter().enumerate() {
            // Settings and what follows are another kind of thing.
            if i == 3 || i == 4 {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            }
            let _ = AppendMenuW(m, MF_STRING, i + 1, &HSTRING::from(n.as_str()));
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut i);
        // Without the keyboard, neither Esc nor a click elsewhere would close it.
        crate::wins::front(id(h));
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN, i.rcWork.left + 12, i.rcWork.bottom - 8, None, h, None).0 as usize;
        shellite_look::menu::closed();
        let _ = DestroyMenu(m);
        let _ = DestroyWindow(h);
        if c == 3 {
            task_manager();
        } else if let Some((program, args, admin)) = c.checked_sub(1).and_then(|i| to.get(i)) {
            if !util::run(program, args, *admin) && *program == "wt.exe" {
                // Not everybody has the new one.
                util::run("powershell.exe", args, *admin);
            }
        }
    });
}
/// Live preview of the desktop (Windows Aero Peek) while hovering over Show desktop.
/// Uses DWM's internal `DwmpActivateLivePreview` (`dwmapi.dll` ordinal 113); Shellite's
/// bar and desktop widgets set `DWMWA_EXCLUDED_FROM_PEEK` so they stay visible on top.
pub fn peek(on: bool, topmost: isize) {
    if testing() {
        return;
    }
    if !on && !PEEKING.swap(false, SeqCst) {
        return;
    }
    if on && PEEKING.swap(true, SeqCst) {
        return;
    }
    unsafe {
        type LivePreview = unsafe extern "system" fn(u32, HWND, HWND, u32, usize, usize) -> HRESULT;
        let Ok(dwm) = LoadLibraryW(w!("dwmapi.dll")) else {
            PEEKING.store(false, SeqCst);
            return;
        };
        if let Some(f) = GetProcAddress(dwm, PCSTR(113 as _)) {
            let f: LivePreview = std::mem::transmute(f);
            let hr = f(u32::from(on), HWND::default(), if on { hwnd(topmost) } else { HWND::default() }, 1, 0, 0);
            if on && hr.is_err() {
                PEEKING.store(false, SeqCst);
            }
        } else if on {
            PEEKING.store(false, SeqCst);
        }
        let _ = FreeLibrary(dwm);
    }
}

/// The windows that were put away, the one that was in front first.
static AWAY: Mutex<Vec<isize>> = Mutex::new(vec![]);
/// Win+Shift+M: bring back what Win+M or Win+D put away.
pub fn restore_windows() {
    let list = session::restore_plan(&mut AWAY.lock().unwrap_or_else(|e| e.into_inner()));
    bring_back(list);
}
fn bring_back(list: Vec<isize>) {
    for h in list {
        unsafe {
            if IsWindowVisible(hwnd(h)).as_bool() && IsIconic(hwnd(h)).as_bool() {
                let _ = ShowWindowAsync(hwnd(h), SW_RESTORE);
            }
        }
    }
}
/// Win+D and the Show desktop button: minimize open windows without asking Explorer
/// to raise its desktop over Shellite's bar, or restore the ones that were put away.
pub fn show_desktop(open: Vec<isize>) {
    let mut away = AWAY.lock().unwrap_or_else(|e| e.into_inner());
    let live: Vec<isize> = open.into_iter().filter(|&h| unsafe { IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool() }).collect();
    match session::show_desktop_plan(live, &mut away) {
        session::ShowDesktop::Minimize(list) => list.into_iter().for_each(crate::wins::minimize),
        session::ShowDesktop::Restore(list) => bring_back(list),
    }
}

/// The names of the values under a key.
pub(crate) fn values(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            let mut b = vec![0u16; 16384];
            let mut n = b.len() as u32;
            while RegEnumValueW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_ok() {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
                n = b.len() as u32;
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}

pub(crate) const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
pub(crate) const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
pub(crate) const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

pub(crate) fn startup_approved(value: Result<Option<Vec<u8>>>) -> bool {
    // Missing means enabled. An unreadable or empty value is not a missing value.
    value.is_ok_and(|bytes| session::approved(bytes.as_deref()))
}

fn startup_command(root: HKEY, path: &str, name: &str) -> Option<String> {
    // RegGetValueW repairs the text on the way: half a character disappears and the rest would run.
    let (kind, bytes) = util::raw_value(root, path, name)?;
    command(kind, &bytes)
}
pub(crate) fn command(kind: REG_VALUE_TYPE, bytes: &[u8]) -> Option<String> {
    let line = command_text(bytes)?;
    match kind {
        REG_SZ => Some(line),
        REG_EXPAND_SZ => util::expand(&line),
        _ => None,
    }
}

fn command_text(bytes: &[u8]) -> Option<String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    let line = String::from_utf16(&pairs.iter().map(|p| u16::from_le_bytes(*p)).collect::<Vec<_>>()).ok()?;
    // Any number of them may end it. One in between hides what comes after it.
    let line = line.trim_end_matches('\0');
    (!line.contains('\0')).then(|| line.into())
}

/// Everything that starts with Windows and is not switched off: program and arguments. Entries of the Store and those
/// that run only once are not among them.
pub fn startup_list() -> Vec<(String, String)> {
    let mut out = vec![];
    if unsafe { GetSystemMetrics(SM_CLEANBOOT) } != 0 {
        return out;
    }
    let on = |root, list: &str, name: &str| startup_approved(util::read_value(root, &format!(r"{APPROVED}\{list}"), name, RRF_RT_REG_BINARY));
    for (root, path, list) in [(HKEY_LOCAL_MACHINE, RUN, "Run"), (HKEY_LOCAL_MACHINE, RUN_32, "Run32"), (HKEY_CURRENT_USER, RUN, "Run")] {
        let restriction = if root == HKEY_LOCAL_MACHINE { REST_NOLOCALMACHINERUN } else { REST_NOCURRENTUSERRUN };
        if unsafe { SHRestricted(restriction) } != 0 {
            continue;
        }
        for name in values(root, path) {
            // We are here already.
            if name.eq_ignore_ascii_case(smooth_core::APP) || !on(root, list, &name) {
                continue;
            }
            let Some(line) = startup_command(root, path, &name) else { continue };
            let (program, args) = session::split(&line);
            if !program.is_empty() {
                out.push((program, args));
            }
        }
    }
    for (root, folder) in [(HKEY_LOCAL_MACHINE, &FOLDERID_CommonStartup), (HKEY_CURRENT_USER, &FOLDERID_Startup)] {
        let Ok(dir) = (unsafe { SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None) }).map(util::take) else { continue };
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if !name.eq_ignore_ascii_case("desktop.ini") && on(root, "StartupFolder", &name) {
                out.push((f.path().to_string_lossy().into_owned(), String::new()));
            }
        }
    }
    out
}
fn run_once(name: &str, safe: bool, line: &str, remove: impl FnOnce() -> bool, start: impl FnOnce(&str, &str) -> bool) {
    let Some(deferred) = session::run_once_deferred(name, safe) else { return };
    let (program, args) = session::split(line);
    if program.is_empty() {
        return;
    }
    // Gone before it starts, so what brings Windows down does not do it every time. Those with a mark ask to stay until they have started.
    if deferred {
        if start(&program, &args) {
            remove();
        }
    } else if remove() {
        start(&program, &args);
    }
}

fn user_run_once(start: impl Fn(&str, &str) -> bool) {
    let mut key = HKEY::default();
    let key = unsafe {
        if SHRestricted(REST_NOCURRENTUSERRUNONCE) != 0 || RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(ONCE), None, KEY_QUERY_VALUE | KEY_SET_VALUE, &mut key).is_err() {
            return;
        }
        Owned::new(key)
    };
    let safe = unsafe { GetSystemMetrics(SM_CLEANBOOT) } != 0;
    for name in values(HKEY_CURRENT_USER, ONCE) {
        let read = || startup_command(*key, "", &name);
        let Some(line) = read() else { continue };
        // A setup program may have replaced its value while it was launching.
        let remove = || read().as_ref() == Some(&line) && unsafe { RegDeleteValueW(*key, &HSTRING::from(&name)).is_ok() };
        run_once(&name, safe, &line, remove, &start);
    }
}

/// Start them, but only once each time somebody signs in.
fn startup() {
    if testing() || crate::wins::elevated(std::process::id()) || explorer_is_shell() {
        return;
    }
    let start = |program: &str, args: &str| util::run(program, args, false);
    // Machine RunOnce belongs to an administrator after reboot. Packaged StartupTasks need OS activation.
    user_run_once(start);
    for (program, args) in unique_commands(&startup_list()) {
        start(program, args);
    }
}

fn unique_commands(entries: &[(String, String)]) -> impl Iterator<Item = &(String, String)> {
    let mut seen = std::collections::HashSet::new();
    entries.iter().filter(move |&entry| seen.insert(entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// On a desktop nobody sees, with windows of our own.
    #[test]
    fn what_was_put_away_comes_back_beside_a_new_window() {
        use windows::Win32::System::StationsAndDesktops::*;
        std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteRestore{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let window = |x: i32| CreateWindowExW(Default::default(), w!("STATIC"), w!("Sample"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, x, 80, 240, 100, None, None, None, None).unwrap();
            let settle = |done: &dyn Fn() -> bool| {
                let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while !done() && std::time::Instant::now() < until {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&m);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                assert!(done());
            };
            let away = |h: HWND| IsIconic(h).as_bool();
            let (a, b) = (window(80), window(400));
            show_desktop(vec![id(a), id(b)]);
            settle(&|| away(a) && away(b));
            let new = window(720);
            restore_windows();
            settle(&|| !away(a) && !away(b));
            assert!(!away(new));
            for h in [a, b, new] {
                DestroyWindow(h).unwrap();
            }
        })
        .join()
        .unwrap();
    }
    #[test]
    fn startup_never_runs_a_truncated_or_malformed_command() {
        let bytes = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        assert_eq!(command_text(&bytes("tarea.exe --año\0")).as_deref(), Some("tarea.exe --año"));
        assert!(command_text(&bytes("tarea.exe\0otra.exe")).is_none());
        assert!(command_text(&[b'a', 0, b'b']).is_none());
        assert!(command_text(&[0, 0xd8]).is_none());
    }

    /// A hive in a file of its own. The registry of the user is never opened.
    #[test]
    fn startup_commands_come_whole_from_the_registry() {
        let dir = std::env::temp_dir().join(format!("shellite-hive-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut key = HKEY::default();
        unsafe { RegLoadAppKeyW(&HSTRING::from(dir.join("hive").as_path()), &mut key, KEY_ALL_ACCESS.0, REG_PROCESS_APPKEY, None) }.ok().unwrap();
        let bytes = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let read = |kind: REG_VALUE_TYPE, value: &[u8]| {
            unsafe { RegSetKeyValueW(key, None, w!("job"), kind.0, Some(value.as_ptr().cast()), value.len() as u32) }.ok().unwrap();
            startup_command(key, "", "job")
        };
        let windows = std::env::var("SystemRoot").unwrap();
        let outcome = [
            read(REG_EXPAND_SZ, &bytes("%SystemRoot%\\a.exe /x\0")),
            read(REG_EXPAND_SZ, &bytes("%SystemRoot%\\a.exe")),
            read(REG_SZ, &bytes("%SystemRoot%\\a.exe\0\0")),
            read(REG_SZ, &[b'a', 0, b'b']),
            read(REG_EXPAND_SZ, &[b'a', 0, b'b']),
            read(REG_SZ, &bytes("a.exe\0b.exe\0")),
            read(REG_BINARY, &bytes("a.exe\0")),
            startup_command(key, "", "missing"),
        ];
        let _ = unsafe { RegCloseKey(key) };
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(outcome, [Some(format!("{windows}\\a.exe /x")), Some(format!("{windows}\\a.exe")), Some("%SystemRoot%\\a.exe".into()), None, None, None, None, None]);
    }

    #[test]
    fn startup_denied_read_cannot_authorize_launch() {
        assert!(!startup_approved(Err(E_ACCESSDENIED.into())));
        assert!(!startup_approved(Err(E_FAIL.into())));
    }

    #[test]
    fn startup_missing_approval_uses_the_default() {
        assert!(startup_approved(Ok(None)));
        assert!(startup_approved(Ok(Some(vec![2; 12]))));
    }

    #[test]
    fn startup_disabled_value_stays_disabled() {
        assert!(!startup_approved(Ok(Some(vec![3; 12]))));
        assert!(!startup_approved(Ok(Some(vec![7; 12]))));
        assert!(!startup_approved(Ok(Some(vec![]))));
    }

    #[test]
    fn repeated_startup_commands_keep_the_first_and_distinct_arguments() {
        let entries = [("a".into(), "x".into()), ("a".into(), "y".into()), ("a".into(), "x".into())];
        assert!(unique_commands(&entries).eq(&entries[..2]));
    }

    #[test]
    fn run_once_preserves_unreadable_or_unclaimed_entries() {
        run_once("job", false, "", || panic!("deleted empty entry"), |_, _| panic!("started empty entry"));
        run_once("job", false, "job.exe", || false, |_, _| panic!("started without claiming entry"));
        run_once("!job", false, "job.exe", || panic!("deleted failed entry"), |_, _| false);
        run_once("!job", true, "job.exe", || panic!("deleted in safe mode"), |_, _| panic!("started in safe mode"));
    }

    #[test]
    fn run_once_respects_deferred_removal() {
        for (name, expected) in [("job", "ds"), ("!job", "sd"), ("*!job", "sd")] {
            let calls = RefCell::new(String::new());
            let remove = || {
                calls.borrow_mut().push('d');
                true
            };
            run_once(name, false, "job.exe --once", remove, |program, args| {
                assert_eq!((program, args), ("job.exe", "--once"));
                calls.borrow_mut().push('s');
                true
            });
            assert_eq!(calls.into_inner(), expected);
        }
    }

    #[test]
    fn legacy_icon_tracker_stops_polling_in_steady_state_and_retries_failed_saves() {
        let mut tracker = IconTracker::default();
        let (mut puts, mut saves) = (0usize, 0usize);
        let initial = vec![("a".into(), (10, 20))];
        // First observation is not steady yet -> one bounded settle step.
        assert_eq!(
            tracker.step(
                initial.clone(),
                "one",
                (1920, 1080),
                |_, _| {
                    puts += 1;
                    None
                },
                |_, _| {
                    saves += 1;
                    true
                }
            ),
            IconStep::Settle(SETTLE_DELAY_MS)
        );
        assert_eq!((puts, saves), (0, 0));
        // Second identical observation restores the layout and goes Idle (no timer).
        assert_eq!(
            tracker.step(
                initial.clone(),
                "one",
                (1920, 1080),
                |_, _| {
                    puts += 1;
                    Some(session::Places::from([("a".into(), (10, 20))]))
                },
                |_, _| {
                    saves += 1;
                    true
                }
            ),
            IconStep::Idle
        );
        assert_eq!((puts, saves), (1, 0));
        // Repeated steady state does zero saves and returns Idle.
        for _ in 0..5 {
            assert_eq!(
                tracker.step(
                    initial.clone(),
                    "one",
                    (1920, 1080),
                    |_, _| {
                        puts += 1;
                        None
                    },
                    |_, _| {
                        saves += 1;
                        true
                    }
                ),
                IconStep::Idle
            );
        }
        assert_eq!((puts, saves), (1, 0));
        // Move with failing disk save: retries are bounded, then stops while keeping save_dirty.
        let moved = vec![("a".into(), (30, 40))];
        for attempt in 1..=MAX_SAVE_ATTEMPTS {
            assert_eq!(
                tracker.step(
                    moved.clone(),
                    "one",
                    (1920, 1080),
                    |_, _| None,
                    |_, _| {
                        saves += 1;
                        false
                    }
                ),
                IconStep::RetrySave(SETTLE_DELAY_MS * u32::from(attempt))
            );
        }
        assert_eq!(
            tracker.step(
                moved.clone(),
                "one",
                (1920, 1080),
                |_, _| None,
                |_, _| {
                    saves += 1;
                    false
                }
            ),
            IconStep::Idle
        );
        assert!(tracker.save_dirty);
        assert_eq!(saves, usize::from(MAX_SAVE_ATTEMPTS) + 1);
        // Next real event retries and succeeds, clearing dirty flag and returning Idle.
        tracker.on_event();
        assert_eq!(
            tracker.step(
                moved.clone(),
                "one",
                (1920, 1080),
                |_, _| None,
                |_, _| {
                    saves += 1;
                    true
                }
            ),
            IconStep::Idle
        );
        assert!(!tracker.save_dirty);
        assert_eq!(
            tracker.step(
                moved,
                "one",
                (1920, 1080),
                |_, _| None,
                |_, _| {
                    saves += 1;
                    true
                }
            ),
            IconStep::Idle
        );
        // No extra save once persisted.
        assert_eq!(saves, usize::from(MAX_SAVE_ATTEMPTS) + 2);
    }

    #[test]
    fn legacy_icon_tracker_bounds_empty_or_unstable_icon_loads() {
        let mut tracker = IconTracker::default();
        for _ in 0..MAX_SETTLE_ATTEMPTS {
            assert_eq!(tracker.step(vec![], "one", (1920, 1080), |_, _| None, |_, _| panic!("unexpected save")), IconStep::Settle(SETTLE_DELAY_MS));
        }
        // Stops scheduling once the bounded budget is exhausted.
        assert_eq!(tracker.step(vec![], "one", (1920, 1080), |_, _| None, |_, _| panic!("unexpected save")), IconStep::Idle);
    }

    #[test]
    fn explorer_snapshot_seeds_missing_layouts_without_overwriting_own_positions() {
        let dir = std::env::temp_dir().join(format!("shellite-explorer-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let explorer = dir.join("desktop-explorer-v1.json");
        let own = dir.join("desktop.json");
        let exp_m1 = session::Places::from([("a".into(), (1, 2)), ("b".into(), (3, 4))]);
        let exp_m2 = session::Places::from([("c".into(), (5, 6))]);
        let own_m1 = session::Places::from([("a".into(), (100, 200))]);
        smooth_core::store::save(&explorer, &session::Arrangements::from([("m1".into(), exp_m1.clone()), ("m2".into(), exp_m2.clone())])).unwrap();

        // Missing desktop.json imports both monitor sets from Explorer.
        let seeded = layouts_from(&explorer, &own).unwrap();
        assert_eq!(seeded["m1"], exp_m1);
        assert_eq!(seeded["m2"], exp_m2);

        // Once Shellite saves m1, own positions win for m1 while m2 still inherits Explorer's snapshot.
        save_places(&own, "m1".into(), &own_m1).unwrap();
        let merged = layouts_from(&explorer, &own).unwrap();
        assert_eq!(merged["m1"], own_m1);
        assert_eq!(merged["m2"], exp_m2);
        // Explorer snapshot file itself is never modified by Shellite saves.
        let explorer_after: session::Arrangements = smooth_core::store::load(&explorer);
        assert_eq!(explorer_after["m1"], exp_m1);

        // Corrupt Explorer snapshot does not discard saved Shellite positions.
        std::fs::write(&explorer, b"{bad json").unwrap();
        let resilient = layouts_from(&explorer, &own).unwrap();
        assert_eq!(resilient.len(), 1);
        assert_eq!(resilient["m1"], own_m1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_reentrancy_does_not_panic() {
        let initial = vec![("a".into(), (10, 20))];
        let action = DESK.with_borrow_mut(|d| {
            d.tracker = IconTracker::default();
            assert_eq!(d.tracker.plan(initial.clone(), "one", (1920, 1080)), IconAction::Settle(SETTLE_DELAY_MS));
            d.tracker.plan(initial, "one", (1920, 1080))
        });
        assert!(matches!(action, IconAction::Restore { .. }));
        let mut reentered = false;
        let step = run_icon_action(
            action,
            |_, _| {
                // Re-enter both `icons_changed()` and `draw()` while `put_back` is active.
                assert!(RESTORING.get());
                icons_changed();
                draw(HDC::default());
                reentered = true;
                Ok(Some(session::Places::from([("a".into(), (10, 20))])))
            },
            |_, _| panic!("nothing was late"),
            |_, _| panic!("unexpected save"),
        );
        assert!(reentered);
        assert!(!RESTORING.get());
        assert_eq!(step, IconStep::Idle);
    }

    #[test]
    fn an_icon_that_comes_late_goes_to_its_place_and_others_stay_moved() {
        let kept = session::Places::from([("a".into(), (500, 500)), ("Late".into(), (700, 700)), ("away".into(), (9, 9))]);
        let mut t = IconTracker::default();
        let look = |t: &mut IconTracker, now: &[(&str, (i32, i32))]| t.plan(now.iter().map(|(n, p)| (n.to_string(), *p)).collect(), "one", (1920, 1080));
        assert!(matches!(look(&mut t, &[("a", (0, 0))]), IconAction::Settle(_)));
        assert!(matches!(look(&mut t, &[("a", (0, 0))]), IconAction::Restore { .. }));
        t.finish_restore("one".into(), Some(kept.clone()));
        assert_eq!(look(&mut t, &[("a", (500, 500))]), IconAction::Idle);
        // One is moved before the other is there. Neither place may be lost, not even if the program ends now.
        let moved = session::Places::from([("a".into(), (1, 1)), ("Late".into(), (700, 700)), ("away".into(), (9, 9))]);
        assert_eq!(t.unsaved(vec![("a".into(), (1, 1)), ("late".into(), (0, 90))]), Some(moved.clone()));
        assert!(matches!(look(&mut t, &[("a", (1, 1)), ("late", (0, 90))]), IconAction::Settle(_)));
        let IconAction::Late { places, .. } = look(&mut t, &[("a", (1, 1)), ("late", (0, 90))]) else { panic!("not put back") };
        assert_eq!(places, session::Places::from([("Late".into(), (700, 700))]));
        assert_eq!(t.finish_late(&places), IconStep::Settle(SAVE_DELAY_MS));
        let IconAction::Save { places, .. } = look(&mut t, &[("a", (1, 1)), ("late", (700, 700))]) else { panic!("not saved") };
        assert_eq!(places, session::Places::from([("a".into(), (1, 1)), ("late".into(), (700, 700)), ("away".into(), (9, 9))]));
        t.finish_save(places, true);
        assert_eq!(look(&mut t, &[("a", (1, 1)), ("late", (700, 700))]), IconAction::Idle);
    }

    #[test]
    fn a_late_icon_that_the_user_moves_first_stays_there() {
        let kept = session::Places::from([("a".into(), (500, 500)), ("Late".into(), (700, 700)), ("away".into(), (9, 9))]);
        let mut t = IconTracker { here: ["a".to_string()].into(), count: 2, ..Default::default() };
        t.finish_restore("one".into(), Some(kept));
        t.moved(&["late".into()]);
        let now = vec![("a".into(), (500, 500)), ("late".into(), (300, 300))];
        let IconAction::Save { places, .. } = t.plan(now, "one", (1920, 1080)) else { panic!("it went back") };
        assert_eq!(places, session::Places::from([("a".into(), (500, 500)), ("late".into(), (300, 300)), ("away".into(), (9, 9))]));
    }

    #[test]
    fn a_busy_file_is_neither_replaced_nor_put_aside() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("shellite-busy-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (explorer, own) = (dir.join("desktop-explorer-v1.json"), dir.join("desktop.json"));
        let of = |x: i32| session::Places::from([("a".into(), (x, x))]);
        let mine = session::Arrangements::from([("one".into(), of(77)), ("two".into(), of(88))]);
        smooth_core::store::save(&explorer, &session::Arrangements::from([("one".into(), of(1))])).unwrap();
        smooth_core::store::save(&own, &mine).unwrap();
        // 4: whoever has it open lets others rename it.
        for share in [0, 4] {
            let lock = std::fs::OpenOptions::new().read(true).share_mode(share).open(&own).unwrap();
            assert!(layouts_from(&explorer, &own).is_err() && save_places(&own, "two".into(), &of(99)).is_none());
            drop(lock);
            assert!(!own.with_extension("bad").exists());
            assert_eq!(layouts_from(&explorer, &own).unwrap(), mine);
        }
        std::fs::remove_dir_all(dir).unwrap();

        // Nothing was put back, so there is nothing to write down either, not even when the program ends.
        let look = || vec![("a".to_string(), (0, 90))];
        DESK.with_borrow_mut(|d| d.tracker = IconTracker { count: 1, ..Default::default() });
        let mut waits = vec![];
        for _ in 0..=MAX_SAVE_ATTEMPTS {
            let action = DESK.with_borrow_mut(|d| d.tracker.plan(look(), "one", (1920, 1080)));
            assert!(matches!(action, IconAction::Restore { .. }));
            waits.push(run_icon_action(action, |_, _| Err(std::io::ErrorKind::PermissionDenied.into()), |_, _| panic!(), |_, _| panic!("written over")));
            assert!(DESK.with_borrow(|d| d.tracker.placed.is_empty()));
        }
        assert!(matches!(waits[0], IconStep::RetrySave(_)) && waits.last() == Some(&IconStep::Idle), "{waits:?}");
    }

    #[test]
    fn explorer_never_wins_after_a_restart_either() {
        let dir = std::env::temp_dir().join(format!("shellite-own-first-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (explorer, own) = (dir.join("desktop-explorer-v1.json"), dir.join("desktop.json"));
        let of = |x: i32| session::Arrangements::from([("one".into(), session::Places::from([("a".into(), (x, x))]))]);
        smooth_core::store::save(&explorer, &of(1)).unwrap();
        for broken in ["{corrupt", ""] {
            std::fs::write(&own, broken).unwrap();
            for start in 0..3 {
                assert!(layouts_from(&explorer, &own).unwrap().is_empty(), "{broken:?}, start {start}");
            }
            let _ = std::fs::remove_file(own.with_extension("bad"));
        }
        // It was only busy, and was put aside with everything in it.
        smooth_core::store::save(&own.with_extension("bad"), &of(77)).unwrap();
        let _ = std::fs::remove_file(&own);
        assert_eq!(layouts_from(&explorer, &own).unwrap(), of(77));
        save_places(&own, "two".into(), &session::Places::from([("b".into(), (2, 2))])).unwrap();
        assert_eq!(layouts_from(&explorer, &own).unwrap()["one"], of(77)["one"]);
        // An empty one that is in order is no damage.
        std::fs::write(&own, "{}").unwrap();
        assert_eq!(layouts_from(&explorer, &own).unwrap(), of(1));
        assert!(gone(&dir.join("not there")) && !gone(&own) && !gone(&dir.join("no folder").join("x")) && !gone(Path::new(BIN)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shell_host_visibility_decision() {
        assert!(should_hide_shell_host(true, true, true));
        assert!(!should_hide_shell_host(false, true, true));
        assert!(!should_hide_shell_host(true, false, true));
        assert!(!should_hide_shell_host(true, true, false));
    }

    #[test]
    fn minimize_retries_until_iconic_or_bounded() {
        assert_eq!(minimize_action(false, false, 0, 0), MinimizeAction::Ignore);
        assert_eq!(minimize_action(true, true, 10, 0), MinimizeAction::Hide);
        assert_eq!(minimize_action(true, true, -32000, 0), MinimizeAction::Ignore);
        assert_eq!(minimize_action(true, false, 10, 0), MinimizeAction::Retry);
        assert_eq!(minimize_action(true, false, 10, MAX_MINIMIZE_ATTEMPTS - 1), MinimizeAction::Retry);
        assert_eq!(minimize_action(true, false, 10, MAX_MINIMIZE_ATTEMPTS), MinimizeAction::Ignore);
    }

    #[test]
    fn concurrent_save_places_preserves_all_monitor_layouts() {
        let path = std::env::temp_dir().join(format!("shellite-concurrent-places-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        std::thread::scope(|scope| {
            for idx in 0..8 {
                let path = path.clone();
                scope.spawn(move || {
                    let places = session::Places::from([(format!("item-{idx}"), (idx * 10, idx * 20))]);
                    save_places(&path, format!("screen-{idx}"), &places).unwrap();
                });
            }
        });
        let all: session::Arrangements = smooth_core::store::load(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(all.len(), 8);
        for idx in 0..8 {
            assert_eq!(all[&format!("screen-{idx}")][&format!("item-{idx}")], (idx * 10, idx * 20));
        }
    }

    #[test]
    fn locked_own_desktop_json_retries_and_never_applies_explorer_snapshot() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("shellite-locked-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let explorer = dir.join("desktop-explorer-v1.json");
        let own = dir.join("desktop.json");
        let exp = session::Places::from([("a".into(), (1, 2))]);
        let mine = session::Places::from([("a".into(), (77, 88))]);
        smooth_core::store::save(&explorer, &session::Arrangements::from([("m1".into(), exp)])).unwrap();
        smooth_core::store::save(&own, &session::Arrangements::from([("m1".into(), mine.clone())])).unwrap();

        // Lock desktop.json exclusively (share_mode = 0) and release while store::load is retrying.
        let lock = std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&own).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(180));
            drop(lock);
        });
        let loaded = layouts_from(&explorer, &own).unwrap();
        release.join().unwrap();
        assert_eq!(loaded["m1"], mine);

        // Corrupt own file must NOT fall back to Explorer's snapshot.
        std::fs::write(&own, b"{corrupt").unwrap();
        let after_corrupt = layouts_from(&explorer, &own).unwrap();
        assert!(after_corrupt.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn idle_desktop_views_emit_no_timers_after_settle() {
        use std::sync::atomic::AtomicUsize;
        use std::time::{Duration, Instant};
        use windows::Win32::System::StationsAndDesktops::*;

        static TIMERS: AtomicUsize = AtomicUsize::new(0);
        unsafe extern "system" fn count_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == WM_TIMER {
                TIMERS.fetch_add(1, SeqCst);
                if w.0 == SAVE_ICONS {
                    unsafe {
                        let _ = KillTimer(Some(h), SAVE_ICONS);
                    }
                    keep_icons(h);
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        fn pump(ms: u64) {
            let until = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < until {
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        }

        let dir = std::env::temp_dir().join(format!("shellite-idle-timers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("one.txt"), "hello").unwrap();

        let prev = unsafe { GetThreadDesktop(GetCurrentThreadId()) }.unwrap();
        let desk = unsafe { CreateDesktopW(&HSTRING::from(format!("ShelliteIdle{}", std::process::id())), None, None, DF_ALLOWOTHERACCOUNTHOOK, GENERIC_ALL.0, None) }.unwrap();
        let child_dir = dir.clone();
        let desk_raw = desk.0 as usize;
        let outcome = std::thread::spawn(move || unsafe {
            SetThreadDesktop(HDESK(desk_raw as _)).unwrap();
            let _ = OleInitialize(None);
            let hi = GetModuleHandleW(None).unwrap();
            let class = w!("ShelliteIdleTestHost");
            let _ = RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(count_proc), hInstance: hi.into(), lpszClassName: class, ..Default::default() });
            let host = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!("idle"), WS_POPUP, 0, 0, 800, 600, None, None, Some(hi.into()), None).unwrap();

            // 1) Legacy IShellView: settle once via one-shot SAVE_ICONS, then verify zero WM_TIMER while idle.
            {
                let legacy = crate::desk_icons::Icons::of(host, Some(&child_dir)).expect("no IShellView to check");
                WINDOW.store(id(host), SeqCst);
                DESK.with_borrow_mut(|d| {
                    d.icons = Some(legacy.clone());
                    d.tracker = IconTracker::default();
                });
                sync_view_hooks(Some(&legacy));
                crate::desk_menu::begin(&legacy);
                arm_icon_timer(host, 50);
                pump(2200);
                assert!(TIMERS.load(SeqCst) > 0 && DESK.with_borrow(|d| !d.tracker.placed.is_empty()), "the view never settled");
                TIMERS.store(0, SeqCst);
                pump(2500);
                assert_eq!(TIMERS.load(SeqCst), 0, "legacy IShellView emitted WM_TIMER while idle");
                // Another program, or a new icon size, moves icons without a message and without an accessibility event.
                let name = legacy.places()[0].0.clone();
                legacy.put_back(&session::Places::from([(name.clone(), (400, 300))]), (800, 600));
                pump(1500);
                let now = legacy.places()[0].1;
                assert!(now.0 > 200, "the icon did not move: {now:?}");
                assert_eq!(own_layouts(&arrangements()).unwrap().unwrap()[&layout_key()][&name], now, "a move without an event was not written down");
                TIMERS.store(0, SeqCst);
                pump(1500);
                assert_eq!(TIMERS.load(SeqCst), 0, "one move is looked at once");
                // Drawing without end must not keep a move from being saved.
                icons_changed();
                for _ in 0..15 {
                    icons_redrawn();
                    pump(100);
                }
                assert!(TIMERS.load(SeqCst) > 0, "redraws put the save off");
                pump(1500);
                unhook_view();
                DESK.with_borrow_mut(|d| d.icons = None);
                let _ = DestroyWindow(legacy.window);
            }

            // 2) Native desktop view: wait for initial load, then verify zero WM_TIMER while idle.
            let native = crate::desk_icons::native::create_for_test(host, &child_dir).unwrap();
            DESK.with_borrow_mut(|d| {
                d.icons = Some(native.clone());
                d.tracker = IconTracker::default();
            });
            pump(1000);
            TIMERS.store(0, SeqCst);
            pump(2500);
            assert_eq!(TIMERS.load(SeqCst), 0, "native view emitted WM_TIMER while idle");
            DESK.with_borrow_mut(|d| d.icons = None);
            let _ = DestroyWindow(native.window);
            let _ = DestroyWindow(host);
            WINDOW.store(0, SeqCst);
        })
        .join();
        let _ = unsafe { SetThreadDesktop(prev) };
        let _ = unsafe { CloseDesktop(desk) };
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(util::data_dir());
        outcome.unwrap();
    }

    #[test]
    fn moving_icons_preserves_the_other_screen_layout() {
        let path = std::env::temp_dir().join(format!("shellite-places-{}.json", std::process::id()));
        let first = session::Places::from([("a".into(), (1, 2))]);
        let moved = session::Places::from([("a".into(), (3, 4))]);
        save_places(&path, "one".into(), &first).unwrap();
        save_places(&path, "two".into(), &first).unwrap();
        save_places(&path, "one".into(), &moved).unwrap();
        let all: session::Arrangements = smooth_core::store::load(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(all["one"], moved);
        assert_eq!(all["two"], first);
    }

    #[test]
    fn the_only_file_manager_is_ours() {
        let dir = std::env::temp_dir().join(format!("shellite-beside-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(r"rustyfiles\current")).unwrap();
        let (exe, ours) = (dir.join("shellite.exe"), dir.join("shellite-files.exe"));
        std::fs::write(dir.join(r"rustyfiles\current\rustyfiles.exe"), "").unwrap();
        std::fs::write(&ours, "").unwrap();
        assert_eq!(files_beside(&exe), Some(ours.clone()));
        std::fs::remove_file(ours).unwrap();
        assert_eq!(files_beside(&exe), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
