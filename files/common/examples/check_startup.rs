//! Read-only snapshot for comparing sign-ins. A running executable does not prove who started it.
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use winrust_common::{proc, reg, startup};

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}

fn main() {
    let mine = session(std::process::id()).expect("current session");
    let running = proc::list();
    for task in startup::apps::tasks().into_iter().filter(|t| t.enabled) {
        let Some(exe) = std::path::Path::new(&task.exe).file_name() else { continue };
        let found = running.iter().any(|(pid, name)| {
            exe.eq_ignore_ascii_case(name)
                && session(*pid) == Some(mine)
                && proc::exe_path(*pid).is_some_and(|p| p.eq_ignore_ascii_case(&task.exe))
        });
        let state = if found { "running" } else { "not observed" };
        let package = task.full.split('_').next().unwrap_or_default();
        let id = task.key.rsplit('\\').next().unwrap_or_default();
        println!("{package} / {id}: {state}");
    }
    for key in [startup::RUN_ONCE_KEY, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce"] {
        println!("{key}: {} visible entries", reg::values(&format!(r"HKLM\{key}")).len());
    }
}
