//! What a shell owes Windows when Explorer is not there: a desktop, room for the bar, startup programs, a few keys.
//!
//! Nothing here runs unless `begin` was called, and that refuses while another shell is there.
use crate::util::{self, hwnd, id};
use crate::wallpaper::{self, Picture};
use smooth_core::session;
use std::cell::RefCell;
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
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static ALONE: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static ICONS: AtomicIsize = AtomicIsize::new(0);
static WIDGETS: AtomicBool = AtomicBool::new(false);
static WIDGETS_LIGHT: AtomicBool = AtomicBool::new(false);
static PEEKING: AtomicBool = AtomicBool::new(false);
const ARRANGE: usize = 1;
/// Look where the icons are. Nobody says when one has been moved.
const ICONS_KEPT: usize = 2;
const EVERY_MS: u32 = 4000;
const SET_WIDGETS: u32 = WM_APP + 0x540;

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
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid)) };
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
/// It would start the startup programs, too, and also those that are switched off.
pub fn startup_is_ours() {
    let mut session = 0;
    unsafe {
        let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut session);
        for mark in ["RunStuffHasBeenRun", "StartupHasBeenRun"] {
            let mut k = HKEY::default();
            let path = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\{mark}");
            // Gone when the user signs out, like those of Explorer.
            if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, None, REG_OPTION_VOLATILE, KEY_WRITE, None, &mut k, None).is_ok() {
                let _ = RegCloseKey(k);
            }
        }
    }
}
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
struct Desk {
    paper: Option<Paper>,
    icons: Option<crate::desk_icons::Icons>,
    /// How many icons there were at the last look. They come in bit by bit.
    count: usize,
    /// For which set of screens they have been put back.
    placed: String,
    saved: Option<session::Places>,
}
thread_local!(static DESK: RefCell<Desk> = const { RefCell::new(Desk { paper: None, icons: None, count: 0, placed: String::new(), saved: None }) });

fn arrangements() -> std::path::PathBuf {
    util::data_dir().join("desktop.json")
}
/// Put the icons where they were left, once for every set of screens. From then on, write down where they are.
fn keep_icons() {
    let Some(icons) = DESK.with_borrow(|d| d.icons.clone()) else { return };
    let now = icons.places();
    let r = everything();
    let size = (r.right - r.left, r.bottom - r.top);
    let screens: Vec<String> = util::monitors().iter().map(|m| format!("{}x{}@{},{}", m.w, m.h, m.x, m.y)).collect();
    let screens = screens.join(" ");
    let (steady, placed) = DESK.with_borrow_mut(|d| {
        let steady = std::mem::replace(&mut d.count, now.len()) == now.len() && !now.is_empty();
        (steady, d.placed == screens)
    });
    if !steady {
        return;
    }
    if !placed {
        let mut all: session::Arrangements = smooth_core::store::load(&arrangements());
        if let Some(kept) = all.get(&screens) {
            icons.put_back(kept, size);
        }
        DESK.with_borrow_mut(|d| {
            d.saved = all.remove(&screens);
            d.placed = screens;
        });
        return;
    }
    let now: session::Places = now.into_iter().collect();
    if DESK.with_borrow(|d| d.saved.as_ref() == Some(&now)) {
        return;
    }
    // Merge with the other monitor layouts only on a change. Retry a failed save on the next tick.
    if let Some(saved) = save_places(&arrangements(), screens, now) {
        DESK.with_borrow_mut(|d| d.saved = Some(saved));
    }
}

fn save_places(path: &std::path::Path, screens: String, now: session::Places) -> Option<session::Places> {
    let mut all: session::Arrangements = smooth_core::store::load(path);
    if all.get(&screens) != Some(&now) {
        all.insert(screens, now.clone());
        smooth_core::store::save(path, &all).ok()?;
    }
    Some(now)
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
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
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
            WM_TIMER if w.0 == ICONS_KEPT => {
                tidy();
                if !crate::desk_widgets::active() {
                    keep_icons();
                }
                LRESULT(0)
            }
            WM_TIMER => {
                let _ = KillTimer(Some(h), ARRANGE);
                arrange(h);
                LRESULT(0)
            }
            SET_WIDGETS => {
                let on = w.0 != 0;
                let light = l.0 != 0;
                if on {
                    if crate::desk_widgets::active() {
                        crate::desk_widgets::retheme(light);
                    } else if let Some(icons) = DESK.with_borrow(|d| d.icons.clone()) {
                        crate::desk_widgets::begin(h, Some(icons), light);
                    }
                } else {
                    crate::desk_widgets::end(h);
                }
                LRESULT(0)
            }
            // Alt+F4 on the desktop must not take the desktop away.
            WM_CLOSE => LRESULT(0),
            WM_DESTROY => {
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

/// What others put back now and then, so it is looked after for as long as the desktop is there.
fn tidy() {
    if testing() {
        return;
    }
    unsafe {
        // The host of the Store apps has a desktop as well, of one colour and across all screens.
        if hosted() && IsWindowVisible(GetShellWindow()).as_bool() {
            let _ = ShowWindowAsync(GetShellWindow(), SW_HIDE);
        }
        // Without this, minimised windows lie about as little title bars, and nobody reports new ones.
        let mut m = MINIMIZEDMETRICS { cbSize: size_of::<MINIMIZEDMETRICS>() as u32, ..Default::default() };
        let size = m.cbSize;
        let known = SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, size, Some(&mut m as *mut _ as _), Default::default()).is_ok();
        if known && m.iArrange.0 & ARW_HIDE != ARW_HIDE {
            m.iArrange = MINIMIZEDMETRICS_ARRANGE(m.iArrange.0 | ARW_HIDE);
            let _ = SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, size, Some(&mut m as *mut _ as _), Default::default());
        }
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
        let native = WIDGETS.load(SeqCst) || std::env::var("SHELLITE_NATIVE_DESKTOP").as_deref() == Ok("1");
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
        let icons = crate::desk_icons::Icons::new(h);
        ICONS.store(icons.as_ref().map_or(0, |i| id(i.window)), SeqCst);
        DESK.with_borrow_mut(|d| d.icons = icons.clone());
        icons.iter().for_each(crate::desk_menu::begin);
        if native && icons.is_some() {
            crate::desk_widgets::begin(h, icons.clone(), WIDGETS_LIGHT.load(SeqCst) || crate::desk_menu::dressed().1.light);
        }
        arrange(h);
        if file_manager().is_some() {
            crate::folders::watch(h);
        }
        SetTimer(Some(h), ICONS_KEPT, EVERY_MS, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if !crate::desk_widgets::owns(m.hwnd) && icons.as_ref().is_some_and(|i| i.takes(&m)) {
                continue;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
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

/// Keep maximised windows off the bar. Usually Explorer works this out.
pub fn reserve(m: &util::Monitor, top: bool, height: i32) {
    let a = session::work_area(smooth_core::rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32), top, height as f32);
    let mut r = RECT { left: a.x as i32, top: a.y as i32, right: a.right() as i32, bottom: a.bottom() as i32 };
    if testing() {
        return;
    }
    unsafe {
        let i = {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(HMONITOR(m.id as _), &mut i);
            i
        };
        // Everybody is told about a change, so there must be one.
        if i.rcWork != r {
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut r as *mut _ as _), SPIF_SENDCHANGE);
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
/// Show a folder. `false` when there is nothing of ours to do it.
pub fn folder(path: &str) -> bool {
    let Some(exe) = file_manager() else { return false };
    if path == BIN {
        return util::run(&exe.to_string_lossy(), "--bin", false);
    }
    let path = if matches!(path, COMPUTER | HOME) { "shell:MyComputerFolder" } else { path };
    if preloaded(&exe, path, shellite_ahead::Open::Folder) {
        return true;
    }
    // A quotation mark after a backslash would belong to the path.
    let args = format!("\"{}{}\"", path, if path.ends_with('\\') { "\\" } else { "" });
    util::run(&exe.to_string_lossy(), &args, false)
}

// Use the same working directory as util::run, even when the caller lives elsewhere.
fn preloaded(exe: &Path, path: &str, how: shellite_ahead::Open) -> bool {
    exe.parent().is_some_and(|cwd| shellite_ahead::try_open(exe, Path::new(path), how, cwd))
}
/// Win+E.
pub fn files() {
    if folder(COMPUTER) {
        return;
    }
    // Not `explorer.exe` by itself: without another shell around it would want to be one.
    util::open("shell:MyComputerFolder");
}
/// The same with a file in it that is selected.
pub fn select(path: &str) -> bool {
    file_manager().is_some_and(|exe| preloaded(&exe, path, shellite_ahead::Open::Select) || util::run(&exe.to_string_lossy(), &format!("/select,\"{path}\""), false))
}
/// Show a file selected in its folder.
pub fn reveal(path: &str) {
    if select(path) {
        return;
    }
    unsafe {
        let mut p = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(path), None, &mut p, 0, None).is_ok() {
            let _ = SHOpenFolderAndSelectItems(p, None, 0);
            windows::Win32::System::Com::CoTaskMemFree(Some(p as _));
        }
    }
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

/// Win+D and the Show desktop button: minimize open windows without asking Explorer
/// to raise its desktop over Shellite's bar, or restore the ones that were put away.
pub fn show_desktop(open: Vec<isize>) {
    static AWAY: Mutex<Vec<isize>> = Mutex::new(vec![]);
    let mut away = AWAY.lock().unwrap_or_else(|e| e.into_inner());
    let live: Vec<isize> = open.into_iter().filter(|&h| unsafe { IsWindowVisible(hwnd(h)).as_bool() && !IsIconic(hwnd(h)).as_bool() }).collect();
    match session::show_desktop_plan(live, &mut away) {
        session::ShowDesktop::Minimize(list) => list.into_iter().for_each(crate::wins::minimize),
        session::ShowDesktop::Restore(list) => {
            for h in list {
                unsafe {
                    if IsWindowVisible(hwnd(h)).as_bool() && IsIconic(hwnd(h)).as_bool() {
                        let _ = ShowWindowAsync(hwnd(h), SW_RESTORE);
                    }
                }
            }
        }
    }
}

/// The names of the values under a key.
fn values(root: HKEY, path: &str) -> Vec<String> {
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

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

/// Everything that starts with Windows and is not switched off: program and arguments. Entries of the Store and those
/// that run only once are not among them.
pub fn startup_list() -> Vec<(String, String)> {
    let mut out = vec![];
    let on = |root, list: &str, name: &str| session::approved(util::reg_bytes(root, &format!(r"{APPROVED}\{list}"), name).as_deref());
    for (root, path, list) in [(HKEY_LOCAL_MACHINE, RUN, "Run"), (HKEY_LOCAL_MACHINE, RUN_32, "Run32"), (HKEY_CURRENT_USER, RUN, "Run")] {
        for name in values(root, path) {
            // We are here already.
            if name == smooth_core::APP || !on(root, list, &name) {
                continue;
            }
            let (program, args) = session::split(&util::reg_text(root, path, &name).unwrap_or_default());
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
/// `true` the first time since the user has signed in. Explorer has started them already when it was the shell until now.
pub fn startup_is_due() -> bool {
    unsafe {
        let (mut k, mut how) = (HKEY::default(), REG_CREATE_KEY_DISPOSITION::default());
        // This key is gone by itself when the user signs out.
        let made = RegCreateKeyExW(HKEY_CURRENT_USER, w!(r"Software\Shellite Session"), None, None, REG_OPTION_VOLATILE, KEY_WRITE, None, &mut k, Some(&mut how));
        if made.is_err() {
            return false;
        }
        let _ = RegCloseKey(k);
        how == REG_CREATED_NEW_KEY
    }
}
/// Start them, but only once each time somebody signs in.
pub fn startup() {
    if !startup_is_due() {
        return;
    }
    let start = |line: &str| {
        let (program, args) = session::split(line);
        !program.is_empty() && util::run(&program, &args, false)
    };
    for name in values(HKEY_CURRENT_USER, ONCE) {
        let line = util::reg_text(HKEY_CURRENT_USER, ONCE, &name).unwrap_or_default();
        // Gone before it starts, so what brings Windows down does not do it every time. Those with a mark ask to stay until they have started.
        let after = name.starts_with('!');
        if !after {
            util::reg_delete(HKEY_CURRENT_USER, ONCE, &name);
        }
        if start(&line) && after {
            util::reg_delete(HKEY_CURRENT_USER, ONCE, &name);
        }
    }
    for (program, args) in startup_list() {
        util::run(&program, &args, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_icons_preserves_the_other_screen_layout() {
        let path = std::env::temp_dir().join(format!("shellite-places-{}.json", std::process::id()));
        let first = session::Places::from([("a".into(), (1, 2))]);
        let moved = session::Places::from([("a".into(), (3, 4))]);
        save_places(&path, "one".into(), first.clone()).unwrap();
        save_places(&path, "two".into(), first.clone()).unwrap();
        assert_eq!(save_places(&path, "one".into(), moved.clone()), Some(moved.clone()));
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
