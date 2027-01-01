//! Open windows: which there are, whose they are, and what can be done with them.
use crate::image::{self, Pixels};
use crate::util::{file_stem, hwnd, id, process_path, reg_keys, reg_text, text};
use crate::Post;
use smooth_core::basics::Window;
use smooth_core::layout::land;
use smooth_core::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// The app's own id if it has one.
    pub aumid: String,
    pub exe: String,
    pub pid: u32,
    pub minimized: bool,
    pub monitor: isize,
}

#[derive(Clone)]
struct Owner {
    aumid: String,
    exe: String,
    pid: u32,
}

/// Remembers who owns which window, so listing them is cheap.
#[derive(Default)]
pub struct Lister {
    owners: RefCell<HashMap<isize, Owner>>,
}

pub fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as _, 4);
    }
    v != 0
}
pub fn title(h: isize) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd(h), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// A transparent window that lets clicks through.
fn click_through(ex: WINDOW_EX_STYLE) -> bool {
    ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED)
}
/// Overlays that never take focus or clicks do not count as full-screen apps.
fn overlay_style(ex: WINDOW_EX_STYLE) -> bool {
    click_through(ex) || ex.contains(WS_EX_NOACTIVATE)
}

/// A window of its own that can be seen and has a title bar, as dialogs do.
pub fn has_title(h: isize) -> bool {
    let w = hwnd(h);
    unsafe { IsWindowVisible(w).as_bool() && GetAncestor(w, GA_ROOT) == w && GetWindowLongW(w, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 }
}
/// Would the taskbar show it?
fn on_taskbar(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        if click_through(ex) {
            return false;
        }
        let forced = ex.contains(WS_EX_APPWINDOW);
        if !forced && (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())) {
            return false;
        }
        // Apps may ask the taskbar to leave a window out.
        if !GetPropW(h, w!("ITaskList_Deleted")).is_invalid() || cloaked(h) {
            return false;
        }
        !matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

/// Windows that are there but on another desktop.
pub fn cloaked_ones() -> std::collections::HashSet<isize> {
    unsafe extern "system" fn each(h: HWND, all: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(h).as_bool() && cloaked(h) {
                (*(all.0 as *mut std::collections::HashSet<isize>)).insert(id(h));
            }
        }
        true.into()
    }
    let mut all = std::collections::HashSet::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
    all
}
/// The frame Windows puts around an app from the Store.
pub fn from_store(h: isize) -> bool {
    class(hwnd(h)) == "ApplicationFrameWindow"
}

fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = s.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let t = v.to_string();
        (!t.is_empty()).then_some(t)
    }
}
fn process_aumid(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 256], 256u32);
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        r.is_ok().then(|| text(&b))
    }
}
fn owner_of(h: HWND) -> Owner {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // Store apps live inside a frame that belongs to someone else.
        if class(h) == "ApplicationFrameWindow" {
            if let Ok(c) = FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(c, Some(&mut pid));
            }
        }
        Owner { aumid: window_aumid(h).or_else(|| process_aumid(pid)).unwrap_or_default(), exe: process_path(pid).unwrap_or_default(), pid }
    }
}

impl Lister {
    /// Front to back.
    pub fn list(&self) -> Vec<Win> {
        unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
            unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
            true.into()
        }
        let mut all: Vec<HWND> = Vec::with_capacity(256);
        unsafe {
            let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        }
        let mut owners = self.owners.borrow_mut();
        let out: Vec<Win> = all
            .into_iter()
            .filter(|h| on_taskbar(*h))
            .filter_map(|h| {
                let t = title(id(h));
                if t.is_empty() {
                    return None;
                }
                let o = owners.entry(id(h)).or_insert_with(|| owner_of(h)).clone();
                let monitor = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize };
                Some(Win { hwnd: id(h), title: t, aumid: o.aumid, exe: o.exe, pid: o.pid, minimized: unsafe { IsIconic(h).as_bool() }, monitor })
            })
            .collect();
        let live: std::collections::HashSet<isize> = out.iter().map(|w| w.hwnd).collect();
        owners.retain(|h, _| live.contains(h));
        out
    }
}

/// The icon a window shows for itself. It may have to answer first, so not for the thread of the interface.
pub fn icon(h: isize) -> Option<Pixels> {
    let w = hwnd(h);
    let asked = |kind: u32| unsafe {
        let mut out = 0usize;
        SendMessageTimeoutW(w, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, 300, Some(&mut out));
        out
    };
    let of_class = |i| unsafe { GetClassLongPtrW(w, i) };
    // These belong to the window and are not ours to destroy.
    let read = |i: usize| (i != 0).then(|| image::from_hicon(HICON(i as _))).flatten();
    let own = [ICON_BIG, ICON_SMALL2, ICON_SMALL].into_iter().find_map(|k| read(asked(k)));
    own.or_else(|| [GCLP_HICON, GCLP_HICONSM].into_iter().find_map(|i| read(of_class(i)))).map(image::trim)
}

pub fn foreground() -> isize {
    unsafe { id(GetForegroundWindow()) }
}
/// Does the program in front show a menu? `known` are the windows on the taskbar, which are none.
pub fn menu_of(process: u32, known: impl Fn(isize) -> bool) -> bool {
    let h = foreground();
    if process == 0 || pid(hwnd(h)) != process {
        return false;
    }
    unsafe {
        // An ordinary menu belongs to a window that stays hidden, others are a window themselves.
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let open = GetGUIThreadInfo(GetWindowThreadProcessId(hwnd(h), None), &mut i).is_ok() && (i.flags & (GUI_INMENUMODE | GUI_POPUPMENUMODE)).0 != 0;
        open || !known(h) && IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool()
    }
}
/// The window itself, or the main one if it is a dialog of it.
pub fn root_owner(h: isize) -> isize {
    unsafe { id(GetAncestor(hwnd(h), GA_ROOTOWNER)) }
}
pub fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}
pub fn exists(h: isize) -> bool {
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}
pub fn activate(h: isize) {
    unsafe {
        let w = hwnd(h);
        // The other way to the front brings it back as well. Asked for both, a maximised one would lose its size.
        if IsIconic(w).as_bool() && !crate::util::heard() {
            return SwitchToThisWindow(w, true);
        }
        // Windows refuses this for programs that run as administrator, but lets us switch to them,
        // which brings them back as well.
        if IsIconic(w).as_bool() && !ShowWindowAsync(w, SW_RESTORE).as_bool() {
            crate::util::foreground(w);
            SwitchToThisWindow(w, true);
        }
    }
    front(h);
}
/// Bring a minimised window back without the keyboard, behind the one that has it. A program that runs as administrator does
/// not take this from us, and stays in the bar: the only other way would give it the keyboard.
pub fn restore_behind(h: isize, front: isize) {
    let (w, front) = (hwnd(h), hwnd(front));
    unsafe {
        if IsIconic(w).as_bool() && !ShowWindowAsync(w, SW_SHOWNOACTIVATE).as_bool() {
            return;
        }
        // One that stays on top is above it anyway.
        if GetWindowLongW(front, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 {
            let _ = SetWindowPos(w, Some(front), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }
}
/// Whether it can be seen, as far as the window itself has a say in it.
pub fn stands(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool() }
}
/// The whole window a click at this point goes to.
pub fn at(x: i32, y: i32) -> isize {
    unsafe { id(GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT)) }
}
/// Give it the keyboard, whatever state it is in.
pub fn front(h: isize) {
    // Bring its open dialog, if there is one.
    crate::util::foreground(unsafe { GetLastActivePopup(hwnd(h)) });
}

/// Let whoever wants to come to the front, as far as this is ours to give.
pub fn let_forward() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Where a window ends up when it is dropped somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub monitor: isize,
    /// What will be seen of it, on the desktop.
    pub seen: Rect,
    /// Its real place, which includes the invisible edges that are there to be grabbed.
    pub(crate) place: Rect,
    pub(crate) maximized: bool,
}
pub(crate) fn from(r: RECT) -> Rect {
    rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}
/// The whole of a screen, the part windows may use, and its scale.
pub(crate) fn info(m: HMONITOR) -> Option<(Rect, Rect, u32)> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut x, mut y) = (96, 96);
    unsafe {
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        GetMonitorInfoW(m, &mut i).as_bool().then(|| (from(i.rcMonitor), from(i.rcWork), x))
    }
}
/// The place of a window, and how much of its frame nobody sees: left, top, right, bottom.
pub(crate) fn frame(w: HWND) -> Option<(Rect, [f32; 4])> {
    let (mut r, mut q) = (RECT::default(), RECT::default());
    unsafe {
        GetWindowRect(w, &mut r).ok()?;
        let known = DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok();
        let edges = if known { [q.left - r.left, q.top - r.top, r.right - q.right, r.bottom - q.bottom] } else { [0; 4] };
        Some((from(r), edges.map(|e| e.max(0) as f32)))
    }
}
/// Where window `h` goes when it is dropped at that point of the desktop. A maximised one stays
/// maximised and a full-screen one full-screen, so on the screen they are on they go nowhere.
/// Others keep their size.
pub fn landing(h: isize, x: i32, y: i32) -> Option<Landing> {
    unsafe {
        let w = hwnd(h);
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(w, &mut p).ok()?;
        let info = |m: HMONITOR| {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(m, &mut i).as_bool().then_some(i)
        };
        let dpi = |m: HMONITOR| {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            x as f32
        };
        let (was, to) = (MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST));
        let (old, new) = (info(was)?, info(to)?);
        let hidden = IsIconic(w).as_bool();
        let maximized = IsZoomed(w).as_bool() || hidden && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        if maximized && !hidden && was == to {
            return None;
        }
        let mut place = from(p.rcNormalPosition);
        let mut edges = [0.0; 4];
        if !hidden && !maximized {
            let mut r = RECT::default();
            GetWindowRect(w, &mut r).ok()?;
            place = from(r);
            if r == old.rcMonitor {
                let all = from(new.rcMonitor);
                return (was != to).then_some(Landing { monitor: id_of(to), seen: all, place: all, maximized });
            }
            let mut q = RECT::default();
            if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
                edges = [q.left - r.left, q.top - r.top, r.right - q.right, r.bottom - q.bottom].map(|e| e.max(0) as f32);
            }
        }
        let k = dpi(to) / dpi(was);
        let [l, t, r, b] = edges;
        let seen = land(((place.w - l - r) * k, (place.h - t - b) * k), (x as f32, y as f32), from(new.rcWork));
        let place = rect(seen.x - l * k, seen.y - t * k, seen.w + (l + r) * k, seen.h + (t + b) * k);
        Some(Landing { monitor: id_of(to), seen: if maximized { from(new.rcWork) } else { seen }, place, maximized })
    }
}
/// Move it there. `false` when Windows does not allow it, because the program
/// runs as administrator. A program that hangs moves when it is back.
pub fn move_to(h: isize, l: &Landing) -> bool {
    unsafe {
        let (w, r) = (hwnd(h), l.place);
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            let p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                flags: WPF_ASYNCWINDOWPLACEMENT,
                showCmd: SW_SHOWNOACTIVATE.0 as u32,
                rcNormalPosition: RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 },
                ..Default::default()
            };
            if SetWindowPlacement(w, &p).is_err() {
                return false;
            }
        }
        // On a screen with another scale it changes its size by itself, so it is told twice.
        for _ in 0..2 {
            if SetWindowPos(w, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_err() {
                return false;
            }
        }
        if l.maximized {
            let _ = ShowWindowAsync(w, SW_MAXIMIZE);
        }
        true
    }
}
fn id_of(m: HMONITOR) -> isize {
    m.0 as isize
}
/// Move it to the screen beside the one it is on.
pub fn throw(h: isize, right: bool) {
    let all = crate::util::monitors();
    let on = unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST).0 as isize };
    let places: Vec<_> = all.iter().map(|m| rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32)).collect();
    let Some(to) = all.iter().position(|m| m.id == on).and_then(|i| smooth_core::session::beside(&places, i, right)) else { return };
    if crate::tiles::over(h, HMONITOR(on as _), all[to].id) {
        return;
    }
    if let Some(l) = landing(h, all[to].x + all[to].w / 2, all[to].y + all[to].h / 2) {
        move_to(h, &l);
    }
}
pub fn minimize(h: isize) {
    unsafe {
        // A program that runs as administrator does not take this from us, but it does take the command of its own menu.
        if !ShowWindowAsync(hwnd(h), SW_MINIMIZE).as_bool() {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
        }
    }
}
/// Win+Up and Win+Down, for a window that has the buttons for it.
pub fn resize(h: isize, up: bool) {
    unsafe {
        let w = hwnd(h);
        let style = GetWindowLongW(w, GWL_STYLE) as u32;
        let (needs, to) = match (up, IsZoomed(w).as_bool()) {
            (true, _) => (WS_MAXIMIZEBOX, SW_MAXIMIZE),
            (false, true) => (WS_MAXIMIZEBOX, SW_RESTORE),
            (false, false) => (WS_MINIMIZEBOX, SW_MINIMIZE),
        };
        if style & needs.0 != 0 {
            let _ = ShowWindowAsync(w, to);
        }
    }
}
/// Whether Win+Down would minimise it.
pub fn goes_to_the_bar(h: isize) -> bool {
    let w = hwnd(h);
    unsafe { !IsZoomed(w).as_bool() && !IsIconic(w).as_bool() && GetWindowLongW(w, GWL_STYLE) as u32 & WS_MINIMIZEBOX.0 != 0 }
}
pub fn minimized(h: isize) -> bool {
    unsafe { IsIconic(hwnd(h)).as_bool() }
}
/// What can be seen of a window, without the invisible edges, and on which monitor. For one that is minimised: where it will be
/// when it comes back.
pub fn seen(h: isize) -> Option<(isize, Rect)> {
    unsafe {
        let w = hwnd(h);
        if !IsIconic(w).as_bool() {
            let mut q = RECT::default();
            if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() {
                GetWindowRect(w, &mut q).ok()?;
            }
            return Some((id_of(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST)), from(q)));
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(w, &mut p).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return None;
        }
        if p.flags.contains(WPF_RESTORETOMAXIMIZED) {
            return Some((id_of(m), from(i.rcWork)));
        }
        let style = GetWindowLongW(w, GWL_STYLE) as u32;
        let edge = if style & WS_THICKFRAME.0 != 0 {
            let dpi = GetDpiForWindow(w).max(96);
            // One pixel of it is the line that can be seen.
            (GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) - 1) as f32
        } else {
            0.0
        };
        // Placements are measured from the work area, except those of tool windows.
        let tool = GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        let (dx, dy) = if tool { (0, 0) } else { (i.rcWork.left - i.rcMonitor.left, i.rcWork.top - i.rcMonitor.top) };
        let r = from(p.rcNormalPosition).offset(dx as f32, dy as f32);
        Some((id_of(m), rect(r.x + edge, r.y, r.w - 2.0 * edge, r.h - edge)))
    }
}
pub fn close(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
    }
}
pub fn hung(h: isize) -> bool {
    unsafe { IsHungAppWindow(hwnd(h)).as_bool() }
}
/// The process that draws the desktop.
pub fn is_shell(pid: u32) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut p)) };
    pid == 0 || pid == p || crate::desktop::alone() && pid == std::process::id()
}
/// End a program, but never the desktop.
pub fn end_task(pid: u32) -> bool {
    !is_shell(pid) && end(pid)
}
/// Every process whose program lies in this folder or below it.
pub fn running_below(dir: &std::path::Path) -> Vec<u32> {
    use windows::Win32::System::ProcessStatus::EnumProcesses;
    let (mut all, mut bytes) = (vec![0u32; 8192], 0);
    let size = (all.len() * 4) as u32;
    if unsafe { EnumProcesses(all.as_mut_ptr(), size, &mut bytes) }.is_err() {
        return vec![];
    }
    all.truncate(bytes as usize / 4);
    let dir = dir.to_string_lossy().to_lowercase() + "\\";
    all.retain(|p| crate::util::process_path(*p).is_some_and(|e| e.to_lowercase().starts_with(&dir)));
    all
}
pub fn end(pid: u32) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let r = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        r
    }
}
pub fn elevated(pid: u32) -> bool {
    crate::util::query_process(pid).is_none_or(|p| token_elevated(*p))
}
pub(crate) fn token_elevated(p: HANDLE) -> bool {
    use windows::Win32::Security::*;
    unsafe {
        let mut t = HANDLE::default();
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut t).is_ok() && GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(t);
        !ok || e.TokenIsElevated != 0
    }
}

fn is_fullscreen_window(class: &str, style: WINDOW_STYLE, zoomed: bool, r: RECT, q: RECT) -> bool {
    if matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "IslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame") {
        return false;
    }
    // Programs that draw their own title bar clear `WS_CAPTION`, or resize to `rcWork` without
    // `WS_MAXIMIZE`, and while the taskbar is hidden `rcWork` is the whole screen.
    // Being maximised alone says nothing: a browser that was maximised still is while it plays a video in full
    // screen, but it has taken its frame off.
    let resizable = style.contains(WS_THICKFRAME);
    let maximised = zoomed || style.contains(WS_MAXIMIZE);
    if maximised && (resizable || style.contains(WS_CAPTION)) || resizable && !style.contains(WS_POPUP) {
        return false;
    }
    r.left <= q.left && r.top <= q.top && r.right >= q.right && r.bottom >= q.bottom
}

/// The monitor a window covers completely, taskbar area included.
pub fn fullscreen(h: isize) -> Option<isize> {
    unsafe {
        let w = hwnd(h);
        if h == 0 || !IsWindowVisible(w).as_bool() || cloaked(w) {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if overlay_style(ex) {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return None;
        }
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        is_fullscreen_window(&class(w), style, IsZoomed(w).as_bool(), r, i.rcMonitor).then_some(m.0 as isize)
    }
}
/// Does what is visible of a window reach into this part of a monitor (`left, top, right, bottom`)?
pub fn reaches(h: isize, monitor: isize, (l, t, r, b): (i32, i32, i32, i32)) -> bool {
    unsafe {
        let w = hwnd(h);
        // A maximised window hangs a little over the edges, into the next monitor.
        if IsZoomed(w).as_bool() && MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST).0 as isize != monitor {
            return false;
        }
        let mut q = RECT::default();
        // Without the invisible edges that are there to be grabbed.
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(w, &mut q).is_err() {
            return false;
        }
        q.left < r && q.right > l && q.top < b && q.bottom > t
    }
}
fn is_shell_overlay(class: &str, exe: &str) -> bool {
    if matches!(class, "MultitaskingViewFrame" | "XamlExplorerHostIslandWindow" | "ForegroundStaging") {
        return true;
    }
    let name = file_stem(exe);
    name.eq_ignore_ascii_case("StartMenuExperienceHost")
        || name.eq_ignore_ascii_case("SearchHost")
        || name.eq_ignore_ascii_case("SearchApp")
        || name.eq_ignore_ascii_case("SearchUI")
        || name.eq_ignore_ascii_case("ShellExperienceHost")
}

/// Whether `h` belongs to a native Windows shell overlay (Start menu, Search, Task View, etc.).
pub fn shell_overlay(h: isize) -> bool {
    if h == 0 {
        return false;
    }
    unsafe {
        let w = hwnd(h);
        let mut p = 0;
        GetWindowThreadProcessId(w, Some(&mut p));
        if p == 0 || p == GetCurrentProcessId() {
            return false;
        }
        let c = class(w);
        if c == "ApplicationFrameWindow" {
            if let Ok(inner) = FindWindowExW(Some(w), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(inner, Some(&mut p));
            }
        }
        let exe = process_path(p).unwrap_or_default();
        is_shell_overlay(&c, &exe)
    }
}

/// Windows itself says a full-screen game is running.
pub fn game_running() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) }
}
/// One pass for a whole list of programs. Single lookups can still stop at the first match.
pub fn listed_games() -> impl Iterator<Item = String> {
    const LIST: &str = r"System\GameConfigStore\Children";
    reg_keys(HKEY_CURRENT_USER, LIST).into_iter().filter_map(|k| reg_text(HKEY_CURRENT_USER, &format!("{LIST}\\{k}"), "MatchedExeFullPath").map(|p| p.to_lowercase()))
}
/// Windows keeps a list of the games it has seen, for its Game Bar and Game Mode. It knows those that come from no shop
/// and those that fill the screen with an ordinary window. `exe` is a full path in small letters.
pub fn listed_game(exe: &str) -> bool {
    /// A game started for the first time may join the list a moment later, so a no is asked about again.
    const AGAIN: Duration = Duration::from_secs(5);
    thread_local!(static LAST: RefCell<(String, bool, Option<Instant>)> = const { RefCell::new((String::new(), false, None)) });
    if exe.is_empty() {
        return false;
    }
    LAST.with_borrow_mut(|last| {
        if last.0 != exe || !last.1 && last.2.is_none_or(|t| t.elapsed() > AGAIN) {
            let yes = listed_games().any(|p| p == exe);
            *last = (exe.into(), yes, Some(Instant::now()));
        }
        last.1
    })
}

/// What Explorer puts its own surfaces in: the bubbles for volume and brightness, but also Alt+Tab and Task View.
const ISLAND: &str = "XamlExplorerHostIslandWindow";
/// Small enough for a bubble. The others cover the screen, or most of it.
fn bubble_size(r: RECT, screen: RECT) -> bool {
    let size = |r: RECT| (r.right - r.left, r.bottom - r.top);
    let ((w, h), (sw, sh)) = (size(r), size(screen));
    w > 0 && h > 0 && w * 3 < sw && h * 6 < sh
}
fn is_bubble(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() && bubble_size(r, m.rcMonitor)
    }
}
/// Hide it, if it is still what it was. Explorer shows it again by itself the next time, whether we are there or not.
pub fn hide_bubble(h: isize) {
    let h = hwnd(h);
    unsafe {
        if IsWindowVisible(h).as_bool() && class(h) == ISLAND && is_bubble(h) {
            // Not waiting: if Explorer hangs, the bar must not hang with it.
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Something appeared, disappeared, moved between desktops, was dropped somewhere or minimised.
    List,
    /// Another process took the foreground.
    Foreground,
    /// The window in front moved or changed size; only with `FOLLOW`.
    Moved,
    /// A taskbar window of Explorer was shown.
    Taskbar,
    /// A window is being dragged to an edge: the screen, and the part of the desktop it would get there. `None`: no longer.
    Edge(Option<(isize, Rect)>),
    Layout(Option<(isize, smooth_core::zones::Drop)>),
    Placed(isize, isize, smooth_core::zones::Zone),
    /// A window like the one Windows shows the volume in; which one.
    Bubble(isize),
    /// A window of a program was shown, or (`true`) uncovered, as Windows does with apps from the Store; only with `OPENED`.
    Opened(isize, bool),
}

/// Report `Change::Moved` as well.
pub static FOLLOW: AtomicBool = AtomicBool::new(false);
/// Report `Change::Opened` as well.
pub static OPENED: AtomicBool = AtomicBool::new(false);
/// While a window is dragged it moves with every step of the mouse; this often is enough.
const MOVES: Duration = Duration::from_millis(50);

thread_local! {
    static POST: RefCell<Option<Post<Change>>> = const { RefCell::new(None) };
    static FOLLOWED: Cell<Option<HWINEVENTHOOK>> = const { Cell::new(None) };
    static MOVED: Cell<Option<Instant>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn hear(post: Post<Change>) {
    POST.set(Some(post));
}
/// Only on the thread of `watch`.
pub(crate) fn tell(what: Change) {
    POST.with_borrow(|p| {
        if let Some(p) = p {
            p(what)
        }
    });
}

/// Watch for what the shell hook does not report. Runs on its own thread; costs nothing while nothing happens.
pub fn watch(post: Post<Change>) {
    unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
        if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
            return;
        }
        let what = match ev {
            EVENT_SYSTEM_FOREGROUND => {
                follow(h);
                Change::Foreground
            }
            EVENT_SYSTEM_MOVESIZESTART => return crate::tiles::begin(h),
            // It may be on another screen now, which changes the list.
            EVENT_SYSTEM_MOVESIZEEND => {
                crate::tiles::end(h);
                Change::List
            }
            EVENT_OBJECT_LOCATIONCHANGE => {
                let now = Instant::now();
                if unsafe { GetAncestor(h, GA_ROOT) } != h || MOVED.get().is_some_and(|t| now - t < MOVES) {
                    return;
                }
                MOVED.set(Some(now));
                Change::Moved
            }
            EVENT_OBJECT_SHOW => {
                match class(h).as_str() {
                    "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => {}
                    ISLAND if is_bubble(h) => return tell(Change::Bubble(id(h))),
                    _ if opened(h) => return tell(Change::Opened(id(h), false)),
                    _ => return,
                }
                // Explorer may show it as often as we hide it. Whoever hears of it looks again a little later.
                let now = Instant::now();
                if SHOWN.get().is_some_and(|t| now - t < MOVES) {
                    return;
                }
                SHOWN.set(Some(now));
                crate::tray::look();
                Change::Taskbar
            }
            EVENT_OBJECT_UNCLOAKED if opened(h) => {
                tell(Change::Opened(id(h), true));
                Change::List
            }
            _ => Change::List,
        };
        tell(what);
    }
    /// Most of what is shown are menus, tips and parts of windows.
    fn opened(h: HWND) -> bool {
        OPENED.load(Relaxed) && unsafe { GetAncestor(h, GA_ROOT) } == h && on_taskbar(h)
    }
    /// Places are reported for everything that moves, the pointer included, so listen to one thread only.
    fn follow(h: HWND) {
        unsafe {
            if let Some(old) = FOLLOWED.take() {
                let _ = UnhookWinEvent(old);
            }
            if FOLLOW.load(Relaxed) {
                let thread = GetWindowThreadProcessId(h, None);
                if thread != 0 {
                    let e = EVENT_OBJECT_LOCATIONCHANGE;
                    FOLLOWED.set(Some(SetWinEventHook(e, e, None, Some(hook), 0, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)));
                }
            }
        }
    }
    crate::util::thread("windows", move || unsafe {
        POST.set(Some(post));
        for (a, b) in [
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
        ] {
            SetWinEventHook(a, b, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        follow(GetForegroundWindow());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
}

/// A readable name for a program without one: its file description, else the file name.
pub fn describe(exe: &str) -> String {
    use windows::Win32::Storage::FileSystem::*;
    let read = || unsafe {
        let p = HSTRING::from(exe);
        let n = GetFileVersionInfoSizeW(&p, None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(&p, None, n, b.as_mut_ptr() as _).ok()?;
        let (mut q, mut len) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(b.as_ptr() as _, w!(r"\VarFileInfo\Translation"), &mut q, &mut len).as_bool() || len < 4 {
            return None;
        }
        let t = std::slice::from_raw_parts(q as *const u16, 2);
        let key = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", t[0], t[1]));
        if !VerQueryValueW(b.as_ptr() as _, &key, &mut q, &mut len).as_bool() || len < 2 {
            return None;
        }
        let s = text(std::slice::from_raw_parts(q as *const u16, len as usize));
        (!s.trim().is_empty()).then(|| s.trim().to_string())
    };
    read().unwrap_or_else(|| file_stem(exe))
}

pub(crate) fn started(p: HANDLE) -> Option<u64> {
    let (mut created, mut exit, mut kernel, mut user) = Default::default();
    unsafe { GetProcessTimes(p, &mut created, &mut exit, &mut kernel, &mut user).ok()? };
    Some((created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64)
}

/// All three properties must come from the same process, even if a PID is reused.
pub struct ProgramInfo {
    pub started: u64,
    pub exe: String,
    pub elevated: bool,
}

pub fn program_info(pid: u32) -> Option<ProgramInfo> {
    if pid == std::process::id() || is_shell(pid) {
        return None;
    }
    let p = crate::util::query_process(pid)?;
    Some(ProgramInfo { started: started(*p)?, exe: crate::util::image_path(*p)?, elevated: token_elevated(*p) })
}

/// Never reuse the snapshot's process handle or its elevation decision for a close.
pub fn current(w: &Window, for_close: bool) -> bool {
    let Some(p) = crate::util::query_process(w.pid) else { return false };
    started(*p) == Some(w.started) && (!for_close || !token_elevated(*p)) && pid(hwnd(w.hwnd)) == w.pid
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};

    /// Without it a label lets clicks through.
    const SS_NOTIFY: u32 = 0x100;

    #[test]
    fn only_a_live_window_with_the_same_process_start_matches() {
        unsafe {
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("snapshot"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            let w = Window { hwnd: id(h), pid: std::process::id(), started: started(GetCurrentProcess()).unwrap() };
            assert!(current(&w, false));
            assert_eq!(current(&w, true), !elevated(w.pid));
            assert!(!current(&Window { started: w.started + 1, ..w }, true));
            DestroyWindow(h).unwrap();
            assert!(!current(&w, false));
        }
    }

    #[test]
    fn a_window_shows_the_icon_it_was_given() {
        unsafe {
            let w = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("icon"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            assert!(icon(id(w)).is_none());
            let i = LoadIconW(None, IDI_WARNING).unwrap();
            SendMessageW(w, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(i.0 as isize)));
            assert!(icon(id(w)).is_some_and(|p| p.w > 0 && p.bgra.iter().any(|b| *b != 0)));
            DestroyWindow(w).unwrap();
            assert!(icon(id(w)).is_none(), "gone");
        }
    }
    #[test]
    fn a_window_comes_back_behind_the_one_in_front_on_a_private_desktop() {
        use windows::Win32::System::StationsAndDesktops::*;
        std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteBehind-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let make = |ex| CreateWindowExW(ex, w!("STATIC"), w!("behind"), WS_OVERLAPPEDWINDOW | WS_VISIBLE | WINDOW_STYLE(SS_NOTIFY), 100, 100, 500, 400, None, None, None, None).unwrap();
            let pump = || {
                let since = Instant::now();
                let mut m = MSG::default();
                while since.elapsed() < Duration::from_millis(100) {
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&m);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            let above = |a: HWND, b: HWND| std::iter::successors(Some(a), |h| GetWindow(*h, GW_HWNDNEXT).ok()).any(|h| h == b);
            for (ex, first) in [(WINDOW_EX_STYLE(0), SW_SHOWNORMAL), (WINDOW_EX_STYLE(0), SW_MAXIMIZE), (WS_EX_TOPMOST, SW_SHOWNORMAL)] {
                let asked = make(WINDOW_EX_STYLE(0));
                let _ = ShowWindow(asked, first);
                let mut before = RECT::default();
                GetWindowRect(asked, &mut before).unwrap();
                let _ = ShowWindow(asked, SW_MINIMIZE);
                let chosen = make(ex);
                let _ = SetActiveWindow(chosen);
                assert!(!stands(id(asked)) && stands(id(chosen)));
                // As in Shellite, the windows belong to somebody else. That decides in which order Windows does the two.
                let (to, a, c) = (desk.0 as usize, id(asked), id(chosen));
                let shell = std::thread::spawn(move || {
                    SetThreadDesktop(HDESK(to as _)).unwrap();
                    restore_behind(a, c);
                });
                pump();
                shell.join().unwrap();
                pump();
                let mut after = RECT::default();
                GetWindowRect(asked, &mut after).unwrap();
                assert!(stands(id(asked)));
                assert_eq!((after, IsZoomed(asked).as_bool()), (before, first == SW_MAXIMIZE), "as it was before");
                assert!(above(chosen, asked), "{first:?}");
                assert_eq!(GetActiveWindow(), chosen);
                assert_eq!(GetWindowLongW(asked, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0, 0);
                assert_eq!(at(300, 300), id(chosen));
                DestroyWindow(asked).unwrap();
                DestroyWindow(chosen).unwrap();
            }
            let _ = CloseDesktop(desk);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_program_windows_never_saw_as_a_game_is_not_listed() {
        assert!(!listed_game(""));
        assert!(!listed_game(r"c:\windows\explorer.exe"));
    }
    #[test]
    #[ignore = "needs a computer that has played something"]
    fn games_windows_has_seen_are_listed() {
        let list = r"System\GameConfigStore\Children";
        let all: Vec<_> = reg_keys(HKEY_CURRENT_USER, list).iter().filter_map(|k| reg_text(HKEY_CURRENT_USER, &format!("{list}\\{k}"), "MatchedExeFullPath")).collect();
        assert!(!all.is_empty());
        for p in all {
            assert!(listed_game(&p.to_lowercase()), "{p}");
        }
    }
    /// On such a desktop Windows takes no input from programs, as while some games run.
    #[test]
    fn a_maximised_window_comes_back_maximised() {
        use windows::Win32::System::StationsAndDesktops::*;
        std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteMaximised-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let (say, hear) = std::sync::mpsc::channel();
            let to = desk.0 as usize;
            // Of a thread that needs a moment to answer, or nothing is ever asked for twice.
            let program = std::thread::spawn(move || {
                SetThreadDesktop(HDESK(to as _)).unwrap();
                let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Maximised"), WS_OVERLAPPEDWINDOW, 50, 50, 400, 300, None, None, None, None).unwrap();
                let _ = ShowWindow(h, SW_MAXIMIZE);
                say.send(id(h)).unwrap();
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_APP {
                    std::thread::sleep(Duration::from_millis(20));
                    DispatchMessageW(&m);
                }
            });
            let h = hear.recv().unwrap();
            let wait = |ok: &dyn Fn() -> bool| {
                let t = Instant::now();
                while !ok() {
                    assert!(t.elapsed() < Duration::from_secs(20));
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            for behind in [false, false, true] {
                minimize(h);
                wait(&|| minimized(h));
                if behind {
                    restore_behind(h, 0);
                } else {
                    activate(h);
                }
                wait(&|| !minimized(h));
                std::thread::sleep(Duration::from_millis(150));
                assert!(IsZoomed(hwnd(h)).as_bool(), "it was asked for twice, and the second time took its size");
            }
            PostMessageW(Some(hwnd(h)), WM_APP, Default::default(), Default::default()).unwrap();
            program.join().unwrap();
        })
        .join()
        .unwrap();
    }

    #[test]
    fn borderless_maximised_windows_are_not_full_screen() {
        let screen = RECT { left: 0, top: 0, right: 2560, bottom: 1600 };
        let over = RECT { left: -7, top: -7, right: 2567, bottom: 1607 };
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP, false, screen, screen));
        assert!(is_fullscreen_window("UnityWndClass", WINDOW_STYLE(0), false, screen, screen));
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_MAXIMIZE | WS_SYSMENU, true, screen, screen), "a video in a browser that was maximised");
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE, true, over, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, true, screen, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_THICKFRAME, false, screen, screen));
        assert!(!is_fullscreen_window("IslandWindow", WS_POPUP, false, screen, screen));
        assert!(!is_fullscreen_window("Windows.UI.Core.CoreWindow", WS_POPUP, false, screen, screen));
    }
    #[test]
    fn a_bubble_is_small() {
        let screen = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(bubble_size(RECT { left: 2734, top: 960, right: 3026, bottom: 1037 }, screen));
        assert!(!bubble_size(screen, screen), "Task View");
        assert!(!bubble_size(RECT { left: 2200, top: 300, right: 3500, bottom: 700 }, screen), "Alt+Tab");
        assert!(!bubble_size(RECT::default(), screen));
    }
    #[test]
    fn click_through_and_overlay_styles() {
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST));
        assert!(!click_through(WS_EX_TRANSPARENT));
        assert!(!click_through(WS_EX_LAYERED));
        assert!(!click_through(WINDOW_EX_STYLE(0)));
        assert!(overlay_style(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(overlay_style(WS_EX_NOACTIVATE));
        assert!(!overlay_style(WS_EX_TOOLWINDOW));
        assert!(!overlay_style(WS_EX_TOPMOST));
    }
    #[test]
    fn shell_overlay_identifies_windows_start_and_excludes_desktop_and_apps() {
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\SearchHost.exe"));
        assert!(is_shell_overlay("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe"));
        assert!(is_shell_overlay("MultitaskingViewFrame", r"C:\Windows\explorer.exe"));
        assert!(is_shell_overlay("XamlExplorerHostIslandWindow", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("Progman", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("WorkerW", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("CabinetWClass", r"C:\Windows\explorer.exe"));
        assert!(!is_shell_overlay("Chrome_WidgetWin_1", r"C:\Program Files\Google\Chrome\Application\chrome.exe"));
        assert!(!is_shell_overlay("GLFW30", r"C:\Program Files\Java\bin\javaw.exe"));
    }
}
