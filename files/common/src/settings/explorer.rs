use crate::proc;
use std::{thread::sleep, time::Duration};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::{FindWindowExW, GetShellWindow, GetWindowThreadProcessId}};

pub(super) fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn pid_of(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, &mut p) };
    p
}

fn shell_pid() -> Option<u32> {
    let h = unsafe { GetShellWindow() };
    (!h.is_null()).then(|| pid_of(h))
}

pub fn explorer_shell() -> bool {
    shell_is("explorer.exe")
}

fn shell_is(exe: &str) -> bool {
    shell_pid().is_some_and(|p| proc::list().iter().any(|(i, n)| *i == p && n.eq_ignore_ascii_case(exe)))
}

/// The shell's own taskbar comes last (the topbar has a Shell_TrayWnd of its own, so only one that belongs to the shell process counts).
pub(super) fn explorer_tray() -> bool {
    let Some(sp) = shell_pid() else { return false };
    let cls = w("Shell_TrayWnd");
    let mut t = std::ptr::null_mut();
    loop {
        t = unsafe { FindWindowExW(std::ptr::null_mut(), t, cls.as_ptr(), std::ptr::null()) };
        if t.is_null() {
            return false;
        }
        if pid_of(t) == sp {
            return true;
        }
    }
}

pub(super) fn wait(n: u32, mut done: impl FnMut() -> bool) {
    for _ in 0..n {
        if done() {
            return;
        }
        sleep(Duration::from_millis(100));
    }
}

/// Marks this session's autostart as done, the way Explorer did itself on older builds: an Explorer started as the shell
/// runs the Run keys and the Startup folder again otherwise (a second Chrome window each time Settings opened). The keys
/// are volatile: they go with the session.
pub fn mark_autostart_done() {
    use windows_sys::Win32::System::{Registry::*, RemoteDesktop::ProcessIdToSessionId};
    let mut sid = 0u32;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut sid) };
    for name in ["RunStuffHasBeenRun", "StartupHasBeenRun"] {
        let key = w(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{sid}\{name}"));
        let mut h: HKEY = std::ptr::null_mut();
        if unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, std::ptr::null(), REG_OPTION_VOLATILE, KEY_WRITE, std::ptr::null(), &mut h, std::ptr::null_mut()) } == 0 {
            unsafe { RegCloseKey(h) };
        }
    }
}

/// After WinRust's shell parts are gone: makes sure Explorer is the shell with its taskbar. An explorer.exe started while
/// our desktop (a Progman window) was up stays a plain folder host, and the user was left with no taskbar (#324).
pub fn ensure_explorer_shell() {
    let up = || explorer_shell() && explorer_tray();
    wait(30, up);
    if up() {
        return;
    }
    proc::kill_shell_explorers();
    mark_autostart_done();
    let _ = proc::start_shell_explorer();
    wait(200, up);
}

/// Whether Windows starts Explorer as this user's shell (HKCU Winlogon\Shell overrides HKLM; rs-shell's user mode sets it).
fn explorer_is_configured_shell() -> bool {
    const WL: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
    let shell = crate::reg::get_text(&format!(r"HKCU\{WL}"), "Shell").or_else(|| crate::reg::get_text(&format!(r"HKLM\{WL}"), "Shell"));
    shell.is_none_or(|s| s.trim().is_empty() || s.to_ascii_lowercase().trim_matches('"').ends_with("explorer.exe"))
}

/// Explorer is the shell and its own taskbar is up.
pub fn explorer_ready() -> bool {
    explorer_shell() && explorer_tray()
}

/// Windows starts Explorer as the shell: at sign-in, and again at once when it crashes or is killed (Winlogon restarts it),
/// unless rs-shell replaces it (ReplaceExplorer) or another shell is configured.
pub fn explorer_comes() -> bool {
    (crate::reg::get_dword(r"HKCU\Software\rs-shell", "ReplaceExplorer") != Some(1) || crate::reg::get_dword(r"HKCU\Software\rs-shell", "NativeDesktop") == Some(1))
        && explorer_is_configured_shell()
}

/// Pure gate for [`wait_for_explorer`]: matches `rs-shell`'s `DesktopPolicy` where `NativeDesktop = 1`
/// overrides `ReplaceExplorer = 1` and keeps Windows Explorer alive as the real desktop shell.
pub(super) fn should_wait_for_explorer(explorer_up: bool, replace_explorer: bool, native_desktop: bool, explorer_configured: bool) -> bool {
    !explorer_up && (!replace_explorer || native_desktop) && explorer_configured
}

/// At sign-in Explorer and WinRust start together, and Explorer becomes the shell only if no other desktop (Progman) or
/// taskbar (Shell_TrayWnd) is there yet: with the bar or the rust-explorer desktop up first, the session had no shell
/// Explorer at all, and so no Settings or Game Bar (COM activation fails with 0x80040900). While Explorer is meant to stay
/// the shell (`ReplaceExplorer` off, or `NativeDesktop = 1` overriding replacement), our windows wait for it. Returns at
/// once in every other case, gives up when no explorer.exe has appeared within 10 s (it is not coming) and after `max` in
/// any case. True when Explorer is the shell.
pub fn wait_for_explorer(max: Duration) -> bool {
    let up = || explorer_shell() && explorer_tray();
    let already_up = up();
    if already_up {
        return true;
    }
    let replace = crate::reg::get_dword(r"HKCU\Software\rs-shell", "ReplaceExplorer") == Some(1);
    let native = crate::reg::get_dword(r"HKCU\Software\rs-shell", "NativeDesktop") == Some(1);
    if !should_wait_for_explorer(already_up, replace, native, explorer_is_configured_shell()) {
        return false;
    }
    let t = std::time::Instant::now();
    while !explorer_ready() {
        let e = t.elapsed();
        if e >= max || (e >= Duration::from_secs(10) && proc::pids("explorer.exe").is_empty()) {
            return false;
        }
        sleep(Duration::from_millis(250));
    }
    true
}

pub(super) const LENT: &str = "Local\\WinRust-ExplorerLent";

/// True while a Settings page holds Explorer as the shell (rs-shell must not raise our desktop then: a desktop raised under it
/// leaves Settings cloaked, and Explorer stays forever waiting for a window that never shows). A named object, set before our
/// desktop is ended, so there is no moment where the desktop is gone and Explorer not yet visible as the shell.
pub fn explorer_lent() -> bool {
    use windows_sys::Win32::{Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError}, System::Threading::OpenMutexW};
    let h = unsafe { OpenMutexW(0x0010_0000 /* SYNCHRONIZE */, 0, w(LENT).as_ptr()) };
    if h.is_null() {
        return unsafe { GetLastError() } == ERROR_ACCESS_DENIED; // made by the elevated bar: exists, just not ours to open
    }
    unsafe { CloseHandle(h) };
    true
}
