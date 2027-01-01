//! Smooth as the shell itself. One process watches, the other one is the desktop. If that one fails too often, or is
//! told to leave, Explorer starts, so there always is a way back.
use crate::{entry, guard, recovery, win};
use smooth_core::session::{Next, Rescue};
use smooth_platform::{desktop, displays, folders};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{Owned, HSTRING};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, INFINITE};

/// How the process that watches starts the other one.
pub const SHELL: &str = "--shell-run";
/// There is a shell already. Nothing was changed.
pub const TAKEN: i32 = 3;
/// The desktop has put a new version of itself in place, which is to be started now.
pub const UPDATED: i32 = 4;
/// The supervisor confirmed a hang. Hand back to Explorer without retrying a long start.
const STALLED: i32 = 5;
/// Set by the desktop before it leaves for that.
pub static REPLACED: AtomicBool = AtomicBool::new(false);

fn windows(file: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(file)
}

/// Runs `ShellAppRuntime.exe`, which hosts apps of the Store in place of Explorer from Windows 11 24H2 on. Without it,
/// neither they nor the settings of Windows open.
struct Host {
    stop: Arc<OwnedHandle>,
    thread: Option<JoinHandle<()>>,
}
impl Host {
    /// It is there when this returns, unless it does not want to be: it has to come before the desktop.
    fn start() -> Option<Host> {
        if desktop::hosted() {
            return None;
        }
        let stop = Arc::new(unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None).ok()?.0) });
        let over = stop.clone();
        let thread = std::thread::spawn(move || {
            let stop = HANDLE(over.as_raw_handle());
            // Windows starts it before a shell that is not Explorer only where an administrator or a
            // remote session asks for it: `EnableUniversalAppsForCustomShell` under Winlogon (read by
            // userinitext.dll), or the property of the same name of the remote desktop protocol.
            for _ in 0..5 {
                if desktop::hosted() {
                    return;
                }
                let Ok(p) = Command::new(windows(r"System32\ShellAppRuntime.exe")).spawn() else { return };
                if !restart_host(p, stop) || desktop::taken() {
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
        Some(Host { stop, thread: Some(thread) })
    }
}
/// Wait for the child or shutdown. Only an unexpected exit warrants another start.
fn restart_host(mut child: Child, stop: HANDLE) -> bool {
    let handles = [HANDLE(child.as_raw_handle()), stop];
    let wake = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
    if wake == WAIT_OBJECT_0 {
        return unsafe { WaitForSingleObject(stop, 1000) == WAIT_TIMEOUT };
    }
    if wake.0 == WAIT_OBJECT_0.0 + 1 && child.kill().is_ok() {
        let _ = child.wait();
    }
    false
}
impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(HANDLE(self.stop.as_raw_handle())) };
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
    let disabled = entry::disable();
    if !handoff("takeover-failed", None) {
        return Err("neither the desktop nor Explorer started".into());
    }
    disabled.map_err(|e| e.to_string())?;
    Err("the desktop did not start, so Explorer is back".into())
}

/// A slow launch or a transient delay must not cost the user their desktop.
fn confirmed(first: win::Health, recheck: impl FnOnce() -> win::Health) -> win::Health {
    if first == win::Health::Ready {
        return first;
    }
    let second = recheck();
    if second == first || second == win::Health::Ready {
        second
    } else {
        win::Health::Unknown
    }
}

fn health_after(p: &Child, ms: u32) -> win::Health {
    if unsafe { WaitForSingleObject(HANDLE(p.as_raw_handle()), ms) } == WAIT_TIMEOUT {
        win::health(p.id())
    } else {
        win::Health::Unknown
    }
}

fn dispatch<T>(pending: &mut Option<T>, health: win::Health, start: impl FnOnce(T)) {
    if health == win::Health::Ready {
        if let Some(claim) = pending.take() {
            start(claim);
        }
    }
}

pub fn stalled_at_start(p: &Child, startup: &mut Option<desktop::Startup>) -> bool {
    let since = Instant::now();
    if startup.is_some() {
        // Give the notification area a chance to appear. A slow desktop gets
        // another chance at the regular health check, without an extra timer.
        dispatch(startup, health_after(p, 3000), desktop::Startup::dispatch);
    }
    let left = Duration::from_secs(20).saturating_sub(since.elapsed());
    let health = confirmed(health_after(p, left.as_millis() as u32), || health_after(p, 10_000));
    dispatch(startup, health, desktop::Startup::dispatch);
    matches!(health, win::Health::Hung | win::Health::Missing)
}

fn rescue_event(pid: u32) -> Option<Owned<HANDLE>> {
    let name = HSTRING::from(format!(r"Local\ShelliteRescue-{pid}"));
    unsafe { CreateEventW(None, false, false, &name).ok().map(|e| Owned::new(e)) }
}

/// An explicit --quit timed out. Only the supervisor can act on its own child.
pub fn request_rescue(pid: u32) {
    if let Some(event) = rescue_event(pid) {
        let _ = unsafe { SetEvent(*event) };
        // Keep the request alive even if the supervisor is still checking startup.
        guard::ended(pid, Duration::from_secs(30));
    }
}

pub fn wait_for_desktop(p: &mut Child, sign_in: bool, startup: &mut Option<desktop::Startup>) -> std::io::Result<Option<i32>> {
    let mut timeout = if sign_in { 40_000 } else { INFINITE };
    if let Some(event) = rescue_event(p.id()) {
        let handles = [HANDLE(p.as_raw_handle()), *event];
        loop {
            let wake = unsafe { WaitForMultipleObjects(&handles, false, timeout) };
            if wake != WAIT_TIMEOUT && wake.0 != WAIT_OBJECT_0.0 + 1 {
                break;
            }
            let health = confirmed(win::health(p.id()), || health_after(p, 10_000));
            dispatch(startup, health, desktop::Startup::dispatch);
            if health == win::Health::Hung && p.kill().is_ok() {
                p.wait()?;
                return Ok(Some(STALLED));
            }
            if wake == WAIT_TIMEOUT {
                // The first 20 seconds were spent checking startup. No timer after this.
                timeout = INFINITE;
                if health == win::Health::Ready {
                    entry::lasted();
                }
            }
        }
    }
    p.wait().map(|s| s.code())
}

fn handoff(reason: &'static str, code: Option<u32>) -> bool {
    if desktop::testing() {
        recovery::record(reason, "simulated", code);
        return true;
    }
    let restored = desktop::explorer_is_shell() || entry::give_to_explorer();
    recovery::record(reason, if restored { "explorer" } else { "explorer-failed" }, code);
    restored
}

#[derive(Clone, Copy, PartialEq)]
pub enum Start {
    SignIn,
    Resume,
    ShellLauncher,
}

impl Start {
    pub fn sign_in() -> Self {
        if !desktop::testing() && desktop::Startup::managed() {
            Self::ShellLauncher
        } else {
            Self::SignIn
        }
    }

    fn pending<T>(self, test: bool, reserve: impl FnOnce() -> Option<T>) -> Option<T> {
        if test || self == Self::ShellLauncher {
            return None;
        }
        // A manual takeover follows Explorer. Keep the markers, never replay its queue.
        reserve().filter(|_| self == Self::SignIn)
    }
}

/// Shell Launcher owns both the startup queue and the configured exit action.
pub fn watch(mode: Start) -> i32 {
    let mut screens = vec![];
    let code = supervise(mode, &mut screens);
    // Locked before they could be put back. Everything else goes on meanwhile.
    screens.into_iter().for_each(displays::Pending::wait);
    code
}
fn supervise(mode: Start, screens: &mut Vec<displays::Pending>) -> i32 {
    let sign_in = mode == Start::SignIn;
    let test = desktop::testing();
    smooth_platform::arranging::recover("snapping-start");
    if sign_in && !desktop::taken() {
        if let Some(reason) = entry::fallback_reason() {
            smooth_platform::desktops::recover_for(reason);
            return i32::from(!handoff(reason, None));
        }
    }
    if desktop::taken() {
        if desktop::explorer_is_shell() {
            smooth_platform::desktops::recover_for("explorer-returned");
        }
        // Only now that it ends: see `speaks`.
        crate::use_console();
        eprintln!("Explorer is running, so there is a desktop already. Nothing was changed.");
        return TAKEN;
    }
    // Checks must not start anything that is not ours.
    let managed = mode == Start::ShellLauncher;
    let mut startup = mode.pending(test, desktop::Startup::reserve);
    let host = if test || managed || smooth_platform::wins::elevated(std::process::id()) { None } else { Host::start() };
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
    let (reason, exit) = loop {
        let mut owner = None;
        let mut arranging = None;
        let ended = std::env::current_exe().and_then(|exe| {
            let mut c = Command::new(exe);
            c.arg(SHELL);
            arranging = smooth_platform::arranging::Undo::prepare(&mut c);
            if fresh {
                crate::update::first_run(c, sign_in, &mut startup, &mut owner)
            } else {
                let mut p = c.spawn()?;
                owner = displays::Owner::of(HANDLE(p.as_raw_handle()));
                if stalled_at_start(&p, &mut startup) && p.kill().is_ok() {
                    p.wait()?;
                    return Ok(Some(STALLED));
                }
                wait_for_desktop(&mut p, sign_in, &mut startup)
            }
        });
        // Also runs after process::exit, abort or a crash before App::leave.
        // Do this before either a retry or the handoff to Explorer. The screens come first: without them nobody sees the rest.
        screens.extend(displays::recover(owner, "desktop-exit", ended.as_ref().ok().copied().flatten().map(|c| c as u32)));
        drop(arranging);
        smooth_platform::arranging::recover("snapping-supervisor");
        smooth_platform::taskbar::recover_work_areas();
        smooth_platform::desktops::recover_for("workspace-supervisor");
        smooth_platform::still::recover("effects-supervisor");
        smooth_platform::frames::recover("frames-supervisor");
        let exit = ended.ok().flatten().map(|c| c as u32);
        let code = exit.unwrap_or(guard::PANIC);
        fresh = code == UPDATED as u32;
        if fresh {
            continue;
        }
        if code == TAKEN as u32 {
            // Explorer was faster. The other one leaves by itself then.
            files.inspect(|exe| folders::give_back(exe));
            // Nothing was started yet, so the queue is not ours to keep.
            if let Some(pending) = startup {
                pending.return_to_windows();
            }
            return TAKEN;
        }
        if code == STALLED as u32 {
            break ("desktop-stalled", None);
        }
        match rescue.ended(code, since.elapsed().as_millis() as u64) {
            Next::Again => {
                recovery::record(if exit.is_some() { "desktop-crash" } else { "desktop-error" }, "retry", exit);
                std::thread::sleep(Duration::from_millis(300));
            }
            Next::Explorer => {
                if sign_in && code == 0 {
                    entry::lasted();
                }
                break (if code == 0 { "quit" } else { "crash-limit" }, exit);
            }
        }
    };
    files.inspect(|exe| folders::give_back(exe));
    drop(begun);
    folders::no_more_ahead();
    // Or Explorer would find a shell and not become one.
    drop(host);
    if managed {
        recovery::record(reason, "shell-launcher", exit);
        return exit.unwrap_or(guard::PANIC) as i32;
    }
    if let Some(pending) = startup {
        pending.return_to_windows();
    }
    i32::from(!handoff(reason, exit))
}

#[cfg(test)]
mod tests {
    use super::{confirmed, dispatch, win::Health::*, Start};

    #[test]
    fn startup_dispatch_survives_interrupted_update_and_emergency_handoff() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("ShelliteDispatch-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let marker = dir.join("reserved");
        let reserve = || fs::create_dir(&marker).ok().map(|_| marker.clone());
        let launch = |_: std::path::PathBuf| fs::create_dir(dir.join("started")).unwrap();
        for mode in [Start::SignIn, Start::Resume, Start::ShellLauncher] {
            assert!(mode.pending::<()>(true, || panic!("test touched startup")).is_none());
        }
        assert!(Start::ShellLauncher.pending::<()>(false, || panic!("claimed Windows startup")).is_none());
        let mut pending = Start::SignIn.pending(false, reserve);
        dispatch(&mut pending, Missing, launch);
        dispatch(&mut pending, Hung, launch);
        // Failed before readiness. Only this case can return the queue to Windows.
        fs::remove_dir(pending.take().unwrap()).unwrap();
        assert!(!dir.join("started").exists());
        let mut pending = Start::SignIn.pending(false, reserve);
        dispatch(&mut pending, Unknown, launch); // old child exited for update
        dispatch(&mut pending, Missing, launch); // replacement failed
        dispatch(&mut pending, Ready, launch); // rollback
        assert!(dir.join("started").exists());
        dispatch(&mut pending, Ready, launch); // replacement after a successful sign-in
        assert!(pending.is_none() && Start::SignIn.pending(false, reserve).is_none());
        fs::remove_dir(&marker).unwrap();
        assert!(Start::Resume.pending(false, reserve).is_none());
        assert!(Start::SignIn.pending(false, reserve).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn host_wait_distinguishes_child_exit_from_shutdown() {
        use super::{restart_host, Command, CreateEventW, Owned, SetEvent};
        let stop = unsafe { Owned::new(CreateEventW(None, true, false, None).unwrap()) };
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.args(["--list", "--exact", "no-such-test"]).stdout(std::process::Stdio::null());
        assert!(restart_host(child.spawn().unwrap(), *stop));
        unsafe { SetEvent(*stop) }.unwrap();
        assert!(!restart_host(child.spawn().unwrap(), *stop));
    }

    #[test]
    fn early_quit_reaches_the_supervisor_once() {
        use super::{rescue_event, SetEvent, WaitForSingleObject, WAIT_OBJECT_0, WAIT_TIMEOUT};
        let pid = std::process::id();
        let sender = rescue_event(pid).unwrap();
        unsafe { SetEvent(*sender) }.unwrap();
        let supervisor = rescue_event(pid).unwrap();
        drop(sender);
        assert_eq!(unsafe { WaitForSingleObject(*supervisor, 0) }, WAIT_OBJECT_0);
        assert_eq!(unsafe { WaitForSingleObject(*supervisor, 0) }, WAIT_TIMEOUT);
    }

    #[test]
    fn only_a_persistent_failure_allows_rescue() {
        assert!(confirmed(Hung, || Hung) == Hung);
        assert!(confirmed(Missing, || Missing) == Missing);
        assert!(confirmed(Ready, || panic!()) == Ready);
        for first in [Unknown, Hung, Missing] {
            assert!(confirmed(first, || Ready) == Ready);
            assert!(confirmed(first, || Unknown) == Unknown);
        }
        assert!(confirmed(Hung, || Missing) == Unknown);
        assert!(confirmed(Missing, || Hung) == Unknown);
    }
}
