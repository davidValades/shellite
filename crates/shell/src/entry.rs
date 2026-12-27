//! Signing in without Explorer: the switch for it, and every way back.
//!
//! Windows starts whatever the user's own `Shell` value names instead of Explorer. Nobody may end up without a desktop, so:
//! - holding Shift while signing in starts Explorer, for that once;
//! - when the desktop fails twice in a row before it has been up for a minute, the switch turns itself off;
//! - a task of Windows looks half a minute after signing in. If neither of the two is there, because this program was deleted
//!   or something keeps it from starting, it removes the value and starts Explorer;
//! - the value belongs to the user. Other accounts, and safe mode, never see it.
use smooth_core::session;
use smooth_platform::{desktop, util};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const SHELL: &str = "Shell";
/// How Windows starts us.
pub const SIGN_IN: &str = "--sign-in";
const TASK: &str = "Shellite desktop check";

fn explorer() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("explorer.exe")
}
fn value() -> Option<String> {
    util::reg_text(HKEY_CURRENT_USER, WINLOGON, SHELL)
}
/// Whether signing in starts this program and not Explorer.
pub fn enabled() -> bool {
    value().is_some_and(|v| session::is_ours(&v))
}

fn powershell(script: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let exe = explorer().with_file_name(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let args = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script];
    Command::new(exe).args(args).creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0).status().is_ok_and(|s| s.success())
}
/// Off again. The value first: it is the one that matters.
pub fn disable() {
    if enabled() {
        util::reg_delete(HKEY_CURRENT_USER, WINLOGON, SHELL);
    }
    let _ = std::fs::remove_file(count());
    powershell(&format!("Unregister-ScheduledTask '{TASK}' -Confirm:$false -ErrorAction SilentlyContinue"));
}
/// On. Only with the task in place, and never over the shell of somebody else.
pub fn enable(exe: &Path) -> Result<(), String> {
    if value().is_some_and(|v| !v.trim().is_empty() && !session::is_ours(&v)) {
        return Err("another program is the shell already".into());
    }
    // It uses only what comes with Windows, so it does not depend on us in any way.
    if !powershell(&session::check_task(TASK)) {
        return Err("the check at sign-in could not be set up".into());
    }
    let _ = std::fs::remove_file(count());
    util::reg_set_text(HKEY_CURRENT_USER, WINLOGON, SHELL, &format!("\"{}\" {SIGN_IN}", exe.display())).map_err(|e| e.to_string())
}

/// How often in a row the desktop did not last.
fn count() -> PathBuf {
    util::data_dir().join("sign-in.txt")
}
/// Windows has started us. `false`: Explorer it is, this time or from now on.
pub fn sign_in() -> bool {
    // Pressed while the picture of the sign-in is still there, so it may take a moment until it is seen.
    let since = Instant::now();
    while since.elapsed() < Duration::from_millis(700) {
        if unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0 {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let failed = std::fs::read_to_string(count()).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    if !session::trusted(failed) {
        disable();
        return false;
    }
    let _ = smooth_core::store::write_atomic(&count(), (failed + 1).to_string().as_bytes());
    true
}
/// It has been up long enough, or was ended on purpose.
pub fn lasted() {
    let _ = std::fs::remove_file(count());
}

/// Give the desktop to Explorer. It only takes it when the settings name it as the shell, so ours is out of the way meanwhile.
pub fn give_to_explorer() -> bool {
    desktop::end_host();
    let ours = value().filter(|v| session::is_ours(v));
    if ours.is_some() {
        util::reg_delete(HKEY_CURRENT_USER, WINLOGON, SHELL);
    }
    let started = Command::new(explorer()).spawn().is_ok();
    let since = Instant::now();
    while started && !desktop::explorer_is_shell() && since.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(100));
    }
    // Without Explorer, signing in the next time must not depend on us either.
    if let Some(v) = ours.filter(|_| desktop::explorer_is_shell()) {
        let _ = util::reg_set_text(HKEY_CURRENT_USER, WINLOGON, SHELL, &v);
    }
    started
}
