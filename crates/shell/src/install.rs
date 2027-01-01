//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use smooth_core::i18n::tr;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::desk_menu::{ask, sure, tell};
use smooth_platform::{apps, folders, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::Error;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// How Smooth was started with Windows before this took its place, to be put back on the way out.
const EARLIER: &str = r"Software\Shellite";
const THEIRS: &str = "Smooth";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Shellite";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some()
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", exe().display()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\Shellite")
}
/// Whether this is the copy that `install` has made.
pub fn installed(exe: &Path) -> bool {
    exe.parent().is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(home().as_os_str()))
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Shellite.lnk")
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    // As the desktop it brings Explorer first, which takes a while.
    for _ in 0..250 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Shellite is still running")))
}

/// What comes with this program and may lie next to it: the file manager and the licences.
const FILES: [&str; 2] = ["shellite-files.exe", "shellite-licences.txt"];
/// Another file manager, which 0.1.0 brought along for those who wanted it. It is not used any more, only taken away in the end.
const FOLDER: &str = "rustyfiles";
/// None of it is needed for the bar, so nothing here stops the installation.
fn bring_along(from: &Path) {
    let Some(dir) = from.parent().filter(|d| *d != home()) else { return };
    for f in FILES {
        // Also while a folder is open that the one before shows.
        if let Ok(b) = std::fs::read(dir.join(f)) {
            let _ = crate::companion::put(&home().join(f), &b, &util::sha256(&b));
        }
    }
    // Whoever comes from Smooth finds everything as it was. Its own folder stays as it is.
    let theirs = folder("LOCALAPPDATA", r"Smooth\config.toml");
    let ours = util::data_dir().join("config.toml");
    if std::env::var_os("SMOOTH_HOME").is_none() && theirs.is_file() && !ours.exists() {
        let _ = std::fs::create_dir_all(util::data_dir()).and_then(|_| std::fs::copy(theirs, ours));
    }
}

/// Behind `--install`: Explorer goes at once.
pub const DESKTOP: &str = "--desktop";
/// How it ends when everything is installed and the bar runs, but Explorer has stayed.
const EXPLORER_STAYS: i32 = 5;
/// What follows once the files are in place.
#[derive(Clone, Copy, PartialEq)]
pub enum Then {
    /// The bar, next to Explorer.
    Bar,
    /// The whole desktop, without Explorer.
    Desktop,
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install(then: Then) -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let (from, to) = (exe(), home().join("shellite.exe"));
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(home()).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
    }
    bring_along(&from);
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"))?;
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", &env!("CARGO_PKG_AUTHORS").replace(':', ", ")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // One bar at a time: when Smooth starts with Windows, this does so instead.
        if let Some(line) = util::reg_text(HKEY_CURRENT_USER, RUN, THEIRS).filter(|_| std::env::var_os("SMOOTH_HOME").is_none()) {
            util::reg_set_text(HKEY_CURRENT_USER, EARLIER, "SmoothRun", &line)?;
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &line)?;
            util::reg_delete(HKEY_CURRENT_USER, RUN, THEIRS);
        }
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
        }
    }
    let mut stays = false;
    if then == Then::Desktop {
        match crate::alone::take_over(&to) {
            Ok(crate::alone::Place::Now) => {
                crate::entry::turn_off_replaced_and_print();
                return Ok(());
            }
            Ok(crate::alone::Place::Later) => {}
            // The bar works without it, so the installation is still good.
            Err(e) => {
                eprintln!("{e}");
                stays = true;
            }
        }
    }
    // Not a second one, which would only open the settings of the first.
    if from != to || !crate::win::there() {
        Command::new(&to).spawn().map_err(wrong)?;
    }
    if stays {
        std::process::exit(EXPLORER_STAYS);
    }
    // The bar first: Windows may wait long for its answer.
    if then == Then::Desktop {
        crate::entry::turn_off_replaced_and_print();
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("shellite.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
/// What went wrong. Somebody who does not give the permission after all has decided so, and needs no message about it.
fn trouble(r: std::io::Result<()>) -> Option<std::io::Error> {
    r.err().filter(|e| !smooth_platform::search_policy::cancelled(e))
}
pub fn uninstall() -> Done {
    folders::dress_as_before();
    if !sure(tr("Remove Shellite from this computer?"), "", tr("Uninstall"), ask::Kind::Main) {
        return Ok(());
    }
    let to = home().join("shellite.exe");
    // First of all: without it, leaving the desktop would keep the switch as it is.
    crate::entry::disable()?;
    call(Call::Quit);
    std::thread::sleep(Duration::from_millis(1500));
    taskbar::restore();
    smooth_platform::arranging::recover("snapping-uninstall");
    smooth_platform::frames::recover("frames-uninstall");
    if smooth_platform::thermal_service::installed() && sure(tr("Remove the temperature reader for all users?"), tr("Shared reader · Keeps PawnIO when removed"), tr("Uninstall"), ask::Kind::Main) {
        if let Some(e) = trouble(smooth_platform::thermal_setup::request(true)) {
            tell(&format!("{} · {e}", tr("That did not work")), true);
        }
    }
    if let Some(e) = trouble(crate::entry::offer_restore()) {
        tell(&format!("{} · {e}", tr("That did not work")), true);
    }
    if claude_undo().is_ok() {
        // Both were only there to give the status line back.
        for f in [earlier_line(), before_us(&claude_settings())] {
            let _ = std::fs::remove_file(f);
        }
    }
    set_autostart(false)?;
    if let Some(line) = util::reg_text(HKEY_CURRENT_USER, EARLIER, "SmoothRun") {
        let _ = util::reg_set_text(HKEY_CURRENT_USER, RUN, THEIRS, &line);
    }
    util::reg_delete_tree(HKEY_CURRENT_USER, EARLIER);
    let startup = smooth_platform::startup::give_back();
    let _ = std::fs::remove_file(shortcut());
    crate::update::clean_beside(&to);
    for p in smooth_platform::wins::running_below(&home().join(FOLDER)) {
        smooth_platform::wins::end(p);
    }
    for f in FILES {
        let _ = std::fs::remove_file(home().join(f));
    }
    crate::companion::clean(&home());
    let _ = std::fs::remove_dir_all(home().join(FOLDER));
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("SMOOTH_HOME").is_none() && util::data_dir().exists();
    // What is switched off at startup is nowhere else.
    if ours && startup.is_some() && sure(tr("Delete your settings, notes and lists too?"), tr("This cannot be undone."), tr("Delete"), ask::Kind::Danger) {
        let _ = std::fs::remove_dir_all(util::data_dir());
    } else if ours {
        smooth_core::store::forget(&util::data_dir());
    }
    tell(&farewell(startup.is_some()), startup.is_none());
    if exe() == to {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        let line = format!("/C ping -n 4 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", to.display(), home().display());
        Command::new("cmd.exe").raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

/// The last word. `back`: every startup app that was switched off here is where Windows looks again. Otherwise our data
/// stays, and another Shellite finds them in it.
fn farewell(back: bool) -> String {
    let gone = tr("Shellite has been removed.");
    if back {
        return gone.into();
    }
    format!("{gone}\n{}", tr("Some startup apps may still be switched off. Install Shellite again to switch them on."))
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    folders::dress_as_before();
    tell(&e.message(), true);
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// How the settings of Claude Code were before Smooth first changed them.
fn before_us(settings: &Path) -> PathBuf {
    settings.with_extension("json.before-smooth")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
/// Connected, and to a copy of Smooth that is still there: whoever moves or deletes it can connect again.
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| line_of(&m).is_some_and(|l| l.contains(FLAG) && copy(l).is_none_or(|p| p.is_file())))
}
/// Which copy of Smooth a status line runs. `None` if that is not plain to see: whoever has put a command of their own around it knows better.
fn copy(line: &str) -> Option<&Path> {
    let before = line.split_once(FLAG)?.0.trim();
    let p = before.strip_prefix('"').and_then(|p| p.strip_suffix('"')).unwrap_or(before);
    (Path::new(p).is_absolute() && !p.contains('"') && p.matches(':').count() == 1).then_some(Path::new(p))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = before_us(&p);
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
/// Give the user their own status line back, and forget what Claude Code told.
pub fn claude_undo() -> Result<(), String> {
    let _ = std::fs::remove_file(crate::jobs::claude_file());
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => m["statusLine"]["command"] = c.into(),
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    if plan.is_some() {
        let _ = write_atomic(&crate::jobs::claude_file(), json.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let left = if ai.count == smooth_core::config::Count::Left { " left" } else { "" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%{left}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::{copy, farewell, trouble};
    use smooth_core::i18n::known;
    use std::path::Path;

    #[test]
    fn a_permission_that_is_not_given_is_no_failure() {
        let error = |code: u32| Err(std::io::Error::from_raw_os_error(code as i32));
        assert!(trouble(Ok(())).is_none() && trouble(error(1223)).is_none() && trouble(error(0x800704C7)).is_none());
        assert!(trouble(error(5)).is_some() && trouble(Err(std::io::ErrorKind::PermissionDenied.into())).is_some());
    }

    #[test]
    fn says_so_when_startup_apps_stay_switched_off() {
        let (good, bad) = (farewell(true), farewell(false));
        let more = bad.strip_prefix(&good).unwrap().trim();
        assert!(!more.is_empty() && known(more) && known(&good));
    }
    #[test]
    fn knows_which_copy_a_status_line_runs() {
        assert_eq!(copy("C:/Apps/smooth.exe --claude-statusline"), Some(Path::new("C:/Apps/smooth.exe")));
        assert_eq!(copy("\"C:/My Apps/smooth.exe\" --claude-statusline"), Some(Path::new("C:/My Apps/smooth.exe")));
        for own in [
            "bash -c 'C:/Apps/smooth.exe --claude-statusline | head -1'",
            "& \"C:/Apps/smooth.exe\" --claude-statusline",
            "C:/wrap.exe C:/Apps/smooth.exe --claude-statusline",
            "~/smooth.exe --claude-statusline",
            "ccusage statusline",
        ] {
            assert_eq!(copy(own), None, "{own}");
        }
    }
}
