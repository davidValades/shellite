//! A second, tiny process that waits for the first one to end. However that happens, the
//! Windows taskbar comes back, and so do the screens if they were on trial.
use smooth_platform::{displays, taskbar, util};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

/// What a program that has panicked ends with.
pub const PANIC: u32 = 101;

fn spawn(how: &str, pid: u32) {
    if let Ok(exe) = std::env::current_exe() {
        // Its own process group, so closing a console does not take it along.
        let _ = Command::new(exe).args([how, &pid.to_string()]).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    }
}
pub fn start() {
    spawn("--guard", std::process::id());
}
/// The guard is started by a process that ends at once. That way it belongs to nobody, and
/// "End process tree" in Task Manager does not reach it.
pub fn detach(pid: u32) {
    spawn("--watch", pid);
}

pub fn restore(reason: &'static str, code: Option<u32>) {
    if taskbar::hidden() {
        taskbar::restore();
        crate::recovery::record(reason, if taskbar::hidden() { "taskbar-pending" } else { "taskbar-restored" }, code);
    }
}

/// The guard itself.
pub fn watch(pid: u32) {
    let (code, owner) = unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return restore("guard-open", None);
        };
        // Holds almost nothing in memory while it waits.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        let started = util::now();
        WaitForSingleObject(p, INFINITE);
        let mut code = 0;
        let _ = GetExitCodeProcess(p, &mut code);
        let owner = displays::Owner::of(p);
        let _ = CloseHandle(p);
        ((code, util::now() - started), owner)
    };
    // First of all: without a picture nobody sees the rest. Also when the next copy is there already, which knows nothing of it.
    let screens = displays::recover(owner, "guard-exit", Some(code.0));
    clean_up(code);
    // While the computer is locked they have to wait, and nothing else should.
    if let Some(s) = screens {
        s.wait();
    }
}
fn clean_up(code: (u32, i64)) {
    // Only what that process left. A copy that is there already keeps its own.
    smooth_platform::still::recover("effects-guard");
    smooth_platform::frames::recover("frames-guard");
    // The next copy may be there already. It looks after the taskbar itself.
    if !running() {
        restore("guard-exit", Some(code.0));
    }
    let second = Duration::from_secs(1);
    std::thread::sleep(second * 2);
    taskbar::settle();
    // Come back after a crash, but not in circles, and not when somebody ended it on purpose.
    let (code, lived) = code;
    if (code == PANIC || code >= 0xC000_0000) && lived > 60 {
        let started = std::env::current_exe().and_then(|exe| Command::new(exe).spawn()).is_ok();
        crate::recovery::record("guard-crash", if started { "restart" } else { "restart-failed" }, Some(code));
        return;
    }
    // Explorer itself may be down, or just starting. Wait until there is a taskbar to give back,
    // unless another copy has taken over.
    for _ in 0..600 {
        if !taskbar::hidden() || running() {
            break;
        }
        std::thread::sleep(second);
        taskbar::restore();
        if !taskbar::hidden() {
            crate::recovery::record("guard-retry", "taskbar-restored", Some(code));
            std::thread::sleep(second * 2);
            taskbar::settle();
        }
    }
}

/// Each data folder has its own instance.
fn name() -> HSTRING {
    let id = util::data_dir().to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    HSTRING::from(format!("Local\\SmoothShell-{id:016x}"))
}
fn running() -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name()).map(|m| CloseHandle(m)).is_ok() }
}
/// `true` when this is the only instance using this data folder.
pub fn alone() -> bool {
    unsafe {
        let Ok(m) = CreateMutexW(None, false, &name()) else { return false };
        // Kept open until the process ends, but not if it belongs to somebody else: it would outlive them.
        let ours = GetLastError() != ERROR_ALREADY_EXISTS;
        if !ours {
            let _ = CloseHandle(m);
        }
        ours
    }
}
/// Wait for a process to end, but not for longer than that.
pub fn ended(pid: u32, time: Duration) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let gone = WaitForSingleObject(p, time.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(p);
        gone
    }
}
