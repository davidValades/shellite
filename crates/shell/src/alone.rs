//! Smooth as the shell itself. One process watches, the other one is the desktop. If that one fails too often, or is
//! told to leave, Explorer starts, so there always is a way back.
use crate::guard;
use smooth_core::session::{Next, Rescue};
use smooth_platform::{desktop, folders};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// How the process that watches starts the other one.
pub const SHELL: &str = "--shell-run";
/// There is a shell already. Nothing was changed.
pub const TAKEN: i32 = 3;

fn windows(file: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(file)
}

/// The desktop.
pub fn shell() {
    if !desktop::begin() {
        std::process::exit(TAKEN);
    }
    desktop::ready();
    crate::run(false);
}

/// The one who watches. Returns the exit code.
pub fn watch() -> i32 {
    if desktop::taken() {
        eprintln!("Explorer is running, so there is a desktop already. Nothing was changed.");
        return TAKEN;
    }
    // Checks must not start anything that is not ours.
    let test = std::env::var_os("SMOOTH_TEST").is_some();
    // Hosts apps of the Store in place of Explorer, from Windows 11 24H2 on.
    let mut host: Option<Child> = (!test).then(|| Command::new(windows(r"System32\ShellAppRuntime.exe")).spawn().ok()).flatten();
    if !test {
        smooth_platform::util::thread("startup", || {
            // They want to find the notification area.
            std::thread::sleep(Duration::from_secs(3));
            desktop::startup();
        });
    }
    // Only while there is no Explorer.
    let files = desktop::file_manager().filter(|_| !test);
    if let Some(exe) = &files {
        folders::take_over(exe);
    }
    let (mut rescue, since) = (Rescue::default(), Instant::now());
    loop {
        let code = match std::env::current_exe().and_then(|exe| Command::new(exe).arg(SHELL).status()) {
            Ok(s) => s.code().map_or(guard::PANIC, |c| c as u32),
            Err(_) => guard::PANIC,
        };
        if code == TAKEN as u32 {
            // Explorer was faster.
            files.inspect(|exe| folders::give_back(exe));
            return TAKEN;
        }
        match rescue.ended(code, since.elapsed().as_millis() as u64) {
            Next::Again => std::thread::sleep(Duration::from_millis(300)),
            Next::Explorer => break,
        }
    }
    files.inspect(|exe| folders::give_back(exe));
    if let Some(h) = &mut host {
        let _ = h.kill();
    }
    if test {
        eprintln!("Explorer would start now.");
        return 0;
    }
    i32::from(Command::new(windows("explorer.exe")).spawn().is_err())
}
