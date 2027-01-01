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
use windows::core::HSTRING;
use windows::Win32::System::Registry::{RegDeleteKeyValueW, HKEY_CURRENT_USER};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const SHELL: &str = "Shell";
/// How Windows starts us.
pub const SIGN_IN: &str = "--sign-in";
const TASK: &str = "Shellite desktop check";
const EXPLORER_ONCE: &str = "explorer-once";

fn explorer() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("explorer.exe")
}
fn value() -> windows::core::Result<Option<String>> {
    util::reg_string(HKEY_CURRENT_USER, WINLOGON, SHELL)
}
/// Whether signing in starts this program and not Explorer.
pub fn enabled() -> bool {
    value().ok().flatten().is_some_and(|v| session::is_ours(&v))
}

fn powershell(script: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let exe = explorer().with_file_name(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let args = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script];
    Command::new(exe).args(args).creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0).status().is_ok_and(|s| s.success())
}
/// The check at sign-in as this version sets it up. An update brings it to those who have an earlier one.
pub fn renew_check() {
    if cfg!(test) || desktop::testing() {
        return;
    }
    if let Some(command) = value().ok().flatten().filter(|v| session::is_ours(v)) {
        powershell(&session::check_task(TASK, command.trim()));
    }
}
/// Off again. The value first: it is the one that matters.
pub fn disable() -> windows::core::Result<()> {
    if value()?.is_some_and(|v| session::is_ours(&v)) {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(WINLOGON), &HSTRING::from(SHELL)).ok()? };
    }
    let _ = std::fs::remove_file(count());
    let _ = std::fs::remove_file(count().with_extension(EXPLORER_ONCE));
    powershell(&format!("Unregister-ScheduledTask '{TASK}' -Confirm:$false -ErrorAction SilentlyContinue"));
    Ok(())
}
/// Only a deliberate, permanent switch back prompts for machine policies. Crash recovery and Shift
/// must bring Explorer back without waiting for a dialog or administrator approval.
///
/// The outer result is about Explorer, the inner one about the policies. One says nothing about the other.
pub fn choose_explorer() -> Result<std::io::Result<()>, String> {
    explorer_then(|| disable().map_err(|e| e.to_string()), offer_restore)
}
fn explorer_then(explorer: impl FnOnce() -> Result<(), String>, policies: impl FnOnce() -> std::io::Result<()>) -> Result<std::io::Result<()>, String> {
    explorer().map(|()| policies())
}

pub fn offer_restore() -> std::io::Result<()> {
    use search_policy::Value;
    use smooth_core::i18n::tr;
    use smooth_platform::search_policy;
    if cfg!(test) || desktop::testing() {
        return Ok(());
    }
    let now = search_policy::current();
    if now.doubtful() && agreed_in_doubt() {
        return search_policy::request(search_policy::Ask::All);
    }
    if now.each().contains(&Value::Ours) && agreed(tr("Undo Shellite’s changes to Windows Search and Widgets?")) {
        return search_policy::request(search_policy::Ask::Ours);
    }
    Ok(())
}
/// Here when the user wants Windows to keep its Search and Widgets: they said no, or took them back.
fn kept() -> PathBuf {
    util::data_dir().join("windows-parts-kept.txt")
}
pub fn keep_windows_parts(keep: bool) {
    let _ = if keep { std::fs::write(kept(), "") } else { std::fs::remove_file(kept()) };
}
/// Turn off what Windows has twice from now on. Only after the user chose the desktop of Shellite or an update of it, and never
/// at sign-in, because Windows asks for an administrator. A no is remembered. Not on the thread of the interface.
pub fn turn_off_replaced() -> std::io::Result<()> {
    use smooth_platform::search_policy::{current, request, Ask};
    if cfg!(test) || desktop::testing() {
        return Ok(());
    }
    // Once one of them is ours, Windows has refused the other: asking again would change nothing.
    let now = current();
    replaced_then(now.can_disable() && !now.ours(), &kept(), || request(Ask::Off))
}
fn replaced_then(can: bool, kept: &Path, request: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    if !can || kept.exists() {
        return Ok(());
    }
    let r = request();
    if r.as_ref().is_err_and(smooth_platform::search_policy::cancelled) {
        let _ = std::fs::write(kept, "");
    }
    r
}
/// The same after an update, for those who had this desktop before it did so. Whatever comes of it, the next update does not ask.
pub fn turn_off_replaced_after_update() -> std::io::Result<()> {
    turn_off_replaced().inspect_err(|_| keep_windows_parts(true))
}
/// The same where there is no window to say it in.
pub fn turn_off_replaced_and_print() {
    let before = smooth_platform::search_policy::current();
    let r = turn_off_replaced();
    if r.is_err() {
        if let Some((title, body)) = crate::features::outcome(true, before, smooth_platform::search_policy::current(), r) {
            eprintln!("{title} {body}");
        }
    }
}
fn agreed(question: &str) -> bool {
    use smooth_core::i18n::tr;
    use smooth_platform::desk_menu::{ask, sure};
    sure(question, tr("All users · Administrator required · Next sign-in"), tr("Restore"), ask::Kind::Main)
}
fn agreed_in_doubt() -> bool {
    agreed(smooth_core::i18n::tr("Something else may have set Windows Search or Widgets since. Restore them anyway?"))
}
/// Take back Windows Search and Widgets. What may belong to somebody else by now only if the user says so; a no leaves
/// that, and takes back what is surely ours. Not on the thread of the interface.
pub fn restore_features() -> std::io::Result<()> {
    use smooth_platform::search_policy::{current, request, Ask, Value};
    let now = current();
    if now.doubtful() && agreed_in_doubt() {
        return request(Ask::All);
    }
    if now.each().contains(&Value::Ours) {
        return request(Ask::Ours);
    }
    Ok(())
}
/// On. Only with the task in place, and never over the shell of somebody else.
pub fn enable(exe: &Path) -> Result<(), String> {
    if value().map_err(|e| e.to_string())?.is_some_and(|v| !v.trim().is_empty() && !session::is_ours(&v)) {
        return Err("another program is the shell already".into());
    }
    // It uses only what comes with Windows, so it does not depend on us in any way.
    let command = format!("\"{}\" {SIGN_IN}", exe.display());
    if !powershell(&session::check_task(TASK, &command)) {
        return Err("the check at sign-in could not be set up".into());
    }
    let _ = std::fs::remove_file(count());
    util::reg_set_text(HKEY_CURRENT_USER, WINLOGON, SHELL, &command).map_err(|e| e.to_string())?;
    // The last sure moment with an Explorer to ask. Without its answer the icons stand where Windows puts them.
    let _ = smooth_platform::desk_icons::import(Duration::from_secs(3));
    Ok(())
}

/// How often in a row the desktop did not last.
fn count() -> PathBuf {
    util::data_dir().join("sign-in.txt")
}

pub fn explorer_pending() -> bool {
    count().with_extension(EXPLORER_ONCE).is_file()
}

/// Let Windows process packaged startup tasks and machine RunOnce before we claim either startup marker.
pub fn explorer_once(request: bool) -> Result<(), String> {
    if request {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let command = format!("\"{}\" {SIGN_IN}", exe.display());
        if !value().map_err(|e| e.to_string())?.is_some_and(|v| v.eq_ignore_ascii_case(&command)) {
            return Err("this copy of Shellite is not the sign-in shell".into());
        }
    }
    set_explorer_once(&count(), request).map_err(|e| e.to_string())
}

fn set_explorer_once(counter: &Path, request: bool) -> std::io::Result<()> {
    let path = counter.with_extension(EXPLORER_ONCE);
    if !request {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path).map(drop)
}
/// A reason to return to Explorer, or None to start the desktop.
pub fn fallback_reason() -> Option<&'static str> {
    match begin_sign_in(&count(), || unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 }) {
        SignIn::Start => None,
        SignIn::Skip(reason) => Some(reason),
        SignIn::Disable(reason) => {
            if !desktop::testing() {
                let _ = disable();
            }
            Some(reason)
        }
    }
}

enum SignIn {
    Start,
    Skip(&'static str),
    Disable(&'static str),
}

fn begin_sign_in(path: &Path, mut shift: impl FnMut() -> bool) -> SignIn {
    if std::fs::remove_file(path.with_extension(EXPLORER_ONCE)).is_ok() {
        return SignIn::Skip("explorer-once");
    }
    // Pressed while the picture of the sign-in is still there, so it may take a moment until it is seen.
    let since = Instant::now();
    while since.elapsed() < Duration::from_millis(700) {
        if shift() {
            return SignIn::Skip("shift");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    record_attempt(path).map_or_else(SignIn::Disable, |_| SignIn::Start)
}

/// Never enter an unbounded retry loop if the previous attempt cannot be read or recorded.
fn record_attempt(path: &Path) -> Result<(), &'static str> {
    let failed = match std::fs::read_to_string(path) {
        Ok(text) => text.trim().parse().map_err(|_| "counter-invalid")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(_) => return Err("counter-read"),
    };
    if !session::trusted(failed) {
        return Err("sign-in-limit");
    }
    smooth_core::store::write_atomic(path, (failed + 1).to_string().as_bytes()).map_err(|_| "counter-write")
}
/// It has been up long enough, or was ended on purpose.
pub fn lasted() {
    let _ = std::fs::remove_file(count());
}

/// Give the desktop to Explorer. It only takes it when the settings name it as the shell, so ours is out of the way meanwhile.
pub fn give_to_explorer() -> bool {
    desktop::end_host();
    let ours = value().ok().flatten().filter(|v| session::is_ours(v));
    if ours.is_some() {
        util::reg_delete(HKEY_CURRENT_USER, WINLOGON, SHELL);
    }
    let started = !desktop::explorer_is_shell() && Command::new(explorer()).spawn().is_ok();
    let since = Instant::now();
    while started && !desktop::explorer_is_shell() && since.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(100));
    }
    // Without Explorer, signing in the next time must not depend on us either.
    let recovered = desktop::explorer_is_shell();
    if let Some(v) = ours.filter(|_| recovered && matches!(value(), Ok(None))) {
        let _ = util::reg_set_text(HKEY_CURRENT_USER, WINLOGON, SHELL, &v);
    }
    recovered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_permission_is_no_failure_to_return_to_explorer() {
        let no = || Err(std::io::Error::from_raw_os_error(1223));
        let r = explorer_then(|| Ok(()), no).expect("Explorer is back");
        assert!(smooth_platform::search_policy::cancelled(&r.unwrap_err()));
        // Without Explorer nobody is asked about the rest.
        assert!(explorer_then(|| Err("no".into()), || panic!("asked")).is_err());
    }
    #[test]
    fn what_shellite_replaces_is_asked_for_once_and_a_no_is_remembered() {
        let path = std::env::temp_dir().join(format!("shellite-kept-{}", std::process::id()));
        let fail = |code| move || Err(std::io::Error::from_raw_os_error(code));
        let unasked = || panic!("asked");
        assert!(replaced_then(false, &path, unasked).is_ok());
        // What went wrong is no answer of the user.
        assert!(replaced_then(true, &path, || Ok(())).is_ok() && !path.exists());
        assert!(replaced_then(true, &path, fail(5)).is_err() && !path.exists());
        assert!(replaced_then(true, &path, fail(1223)).is_err() && path.exists());
        assert!(replaced_then(true, &path, unasked).is_ok());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn explorer_once_is_consumed_before_startup_and_preserves_failures() {
        let dir = std::env::temp_dir().join(format!("shellite-once-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("sign-in.txt");
        std::fs::write(&path, "1").unwrap();
        for request in [true, false, false, true, true] {
            set_explorer_once(&path, request).unwrap();
            assert_eq!(path.with_extension(EXPLORER_ONCE).exists(), request);
        }
        assert!(matches!(begin_sign_in(&path, || panic!("already requested")), SignIn::Skip("explorer-once")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "1");
        assert!(matches!(begin_sign_in(&path, || false), SignIn::Start));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn late_shift_skips_only_this_sign_in_without_changing_the_counter() {
        let path = std::env::temp_dir().join(format!("shellite-shift-{}.txt", std::process::id()));
        std::fs::write(&path, "1").unwrap();
        let mut keys = [false, true].into_iter();
        assert!(matches!(begin_sign_in(&path, || keys.next().unwrap()), SignIn::Skip("shift")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "1");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn sign_in_needs_a_reliable_failure_counter() {
        let dir = std::env::temp_dir().join(format!("shellite-attempt-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("sign-in.txt");
        record_attempt(&path).unwrap();
        record_attempt(&path).unwrap();
        assert_eq!(record_attempt(&path), Err("sign-in-limit"));
        std::fs::write(&path, "broken").unwrap();
        assert_eq!(record_attempt(&path), Err("counter-invalid"));
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(path.with_extension("tmp")).unwrap();
        assert_eq!(record_attempt(&path), Err("counter-write"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
