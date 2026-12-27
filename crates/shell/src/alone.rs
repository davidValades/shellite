//! Smooth as the shell itself. One process watches, the other one is the desktop. If that one fails too often, or is
//! told to leave, Explorer starts, so there always is a way back.
use crate::{entry, guard, win};
use smooth_core::session::{Next, Rescue};
use smooth_platform::{desktop, folders};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};

/// How the process that watches starts the other one.
pub const SHELL: &str = "--shell-run";
/// There is a shell already. Nothing was changed.
pub const TAKEN: i32 = 3;
/// The desktop has put a new version of itself in place, which is to be started now.
pub const UPDATED: i32 = 4;
/// Set by the desktop before it leaves for that.
pub static REPLACED: AtomicBool = AtomicBool::new(false);

fn windows(file: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(file)
}

/// Runs `ShellAppRuntime.exe`, which hosts apps of the Store in place of Explorer from Windows 11 24H2 on. Without it,
/// neither they nor the settings of Windows open.
struct Host {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Host {
    /// It is there when this returns, unless it does not want to be: it has to come before the desktop.
    fn start() -> Host {
        desktop::startup_is_ours();
        let stop = Arc::new(AtomicBool::new(false));
        let over = stop.clone();
        let thread = std::thread::spawn(move || {
            // From some version on, Windows starts it itself for a shell that is not Explorer.
            for _ in 0..5 {
                if desktop::hosted() {
                    return;
                }
                let Ok(mut p) = Command::new(windows(r"System32\ShellAppRuntime.exe")).spawn() else { return };
                while !matches!(p.try_wait(), Ok(Some(_)) | Err(_)) {
                    if over.load(SeqCst) {
                        let _ = p.kill();
                        let _ = p.wait();
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                // Somebody ended it.
                std::thread::sleep(Duration::from_secs(1));
                if over.load(SeqCst) || desktop::taken() {
                    return;
                }
            }
        });
        for _ in 0..50 {
            if desktop::hosted() || thread.is_finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Host { stop, thread: Some(thread) }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        desktop::end_host();
    }
}

/// The desktop.
pub fn shell() {
    if !desktop::begin() {
        std::process::exit(TAKEN);
    }
    desktop::ready();
    crate::run(false);
    if REPLACED.load(SeqCst) {
        std::process::exit(UPDATED);
    }
}

/// What has become of the wish to do without Explorer.
#[derive(Debug, PartialEq)]
pub enum Place {
    Now,
    /// From the next sign-in on.
    Later,
}
/// How long the desktop has to be there before it counts.
const LASTS: Duration = Duration::from_secs(3);
/// Take the place of Explorer, now and whenever this user signs in. `exe` is the copy that stays. Whatever goes wrong,
/// Explorer is the desktop again afterwards.
pub fn take_over(exe: &Path) -> Result<Place, String> {
    entry::enable(exe)?;
    // Everything the desktop starts would be an administrator, too, without anybody having asked for it.
    if desktop::testing() || smooth_platform::wins::elevated(std::process::id()) {
        return Ok(Place::Later);
    }
    if !desktop::explorer_is_shell() {
        // Ours, or that of somebody else.
        return Ok(if win::there() { Place::Now } else { Place::Later });
    }
    if let Some(pid) = win::call(win::Call::Quit) {
        if !guard::ended(pid, Duration::from_secs(10)) {
            smooth_platform::wins::end(pid);
        }
        // The one who looks after the taskbar gives it back first.
        std::thread::sleep(Duration::from_millis(500));
    }
    let _ = desktop::startup_is_due();
    let start = || Command::new(exe).arg("--shell").creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    let up = desktop::end_explorer()
        && start().is_ok_and(|mut p| {
            let since = Instant::now();
            let mut there: Option<Instant> = None;
            while since.elapsed() < Duration::from_secs(25) && matches!(p.try_wait(), Ok(None)) {
                // One that fails right after it has shown itself has not made it.
                there = there.or(Some(Instant::now())).filter(|_| win::there());
                if there.is_some_and(|t| t.elapsed() >= LASTS) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = p.kill();
            false
        });
    if up {
        return Ok(Place::Now);
    }
    entry::disable();
    if !desktop::explorer_is_shell() {
        entry::give_to_explorer();
    }
    Err("the desktop did not start, so Explorer is back".into())
}

/// The one who watches. Returns the exit code. `sign_in`: Windows has started us in place of Explorer.
pub fn watch(sign_in: bool) -> i32 {
    if sign_in && !desktop::taken() {
        if !entry::sign_in() {
            smooth_platform::desktops::recover();
            return i32::from(!entry::give_to_explorer());
        }
        smooth_platform::util::thread("lasted", || {
            std::thread::sleep(Duration::from_secs(60));
            entry::lasted();
        });
    }
    if desktop::taken() {
        if desktop::explorer_is_shell() {
            smooth_platform::desktops::recover();
        }
        // Only now that it ends: see `speaks`.
        crate::use_console();
        eprintln!("Explorer is running, so there is a desktop already. Nothing was changed.");
        return TAKEN;
    }
    // Checks must not start anything that is not ours.
    let test = std::env::var_os("SMOOTH_TEST").is_some();
    let host = (!test).then(Host::start);
    if !test {
        smooth_platform::util::thread("startup", || {
            // They want to find the notification area.
            std::thread::sleep(Duration::from_secs(3));
            desktop::startup();
        });
    }
    // Only while there is no Explorer.
    let files = desktop::file_manager().filter(|_| !test);
    let begun = files.is_some().then(folders::Begun::new);
    if let Some(exe) = files.clone() {
        folders::take_over(&exe);
        smooth_platform::util::thread("files", move || {
            // Everything that belongs to the desktop comes first.
            std::thread::sleep(Duration::from_secs(4));
            folders::ahead(&exe);
        });
    }
    let (mut rescue, since) = (Rescue::default(), Instant::now());
    let mut fresh = false;
    loop {
        let ended = std::env::current_exe().and_then(|exe| {
            let mut c = Command::new(exe);
            c.arg(SHELL);
            if fresh {
                crate::update::first_run(c)
            } else {
                c.status().map(|s| s.code())
            }
        });
        // Also runs after process::exit, abort or a crash before App::leave.
        // Do this before either a retry or the handoff to Explorer.
        smooth_platform::desktops::recover();
        let code = ended.ok().flatten().map_or(guard::PANIC, |c| c as u32);
        fresh = code == UPDATED as u32;
        if fresh {
            continue;
        }
        if code == TAKEN as u32 {
            // Explorer was faster. The other one leaves by itself then.
            files.inspect(|exe| folders::give_back(exe));
            return TAKEN;
        }
        match rescue.ended(code, since.elapsed().as_millis() as u64) {
            Next::Again => std::thread::sleep(Duration::from_millis(300)),
            Next::Explorer => {
                if code == 0 {
                    entry::lasted();
                }
                break;
            }
        }
    }
    files.inspect(|exe| folders::give_back(exe));
    drop(begun);
    folders::no_more_ahead();
    // Or Explorer would find a shell and not become one.
    drop(host);
    if test {
        crate::use_console();
        eprintln!("Explorer would start now.");
        return 0;
    }
    i32::from(!entry::give_to_explorer())
}
