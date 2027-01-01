//! Compare release binaries against the same local files on a private Windows desktop.
//! cargo run -p smooth-platform --example measure_folders -- <before.exe> <after.exe>
//! Add --open-only before the paths for a longer series without idle or edit checks.
//! With --compare-handoff <base.exe> <candidate.exe>, use direct delivery for the warm candidate.
//! Timings are cumulative from the request. Process I/O counters include non-disk activity.
//! The full run samples the hidden spare separately, then checks Back after the idle and file-change tests.
mod input_monitor;
use std::{
    fs,
    path::Path,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{ProcessStatus::*, StationsAndDesktops::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
};

fn until<T>(check: impl Fn() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(12), "Explorer timed out");
        sleep(Duration::from_millis(1));
    }
}

fn metrics(process: HANDLE) -> (u64, IO_COUNTERS, usize) {
    unsafe {
        let mut io = IO_COUNTERS::default();
        GetProcessIoCounters(process, &mut io).unwrap();
        let mut memory = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        GetProcessMemoryInfo(process, &mut memory as *mut _ as _, memory.cb).unwrap();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        GetProcessTimes(process, &mut FILETIME::default(), &mut FILETIME::default(), &mut kernel, &mut user).unwrap();
        let ticks = |v: FILETIME| ((v.dwHighDateTime as u64) << 32) + v.dwLowDateTime as u64;
        (ticks(kernel) + ticks(user), io, memory.PrivateUsage)
    }
}

windows::core::link!("kernel32.dll" "system" fn CreateJobObjectW(sa: *const u8, name: PCWSTR) -> HANDLE);
windows::core::link!("kernel32.dll" "system" fn AssignProcessToJobObject(job: HANDLE, process: HANDLE) -> BOOL);
windows::core::link!("kernel32.dll" "system" fn TerminateJobObject(job: HANDLE, code: u32) -> BOOL);

// Keep the test process and the spare window it preloads in our own job.
// Each run measures a new window, even while the interactive shell is running.
struct Trial(HANDLE);
impl Drop for Trial {
    fn drop(&mut self) {
        unsafe {
            let _ = TerminateJobObject(self.0, 0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn run(exe: &str, desk: &str, folder: &Path, count: usize, idle: bool, warm: bool, direct: bool) {
    unsafe {
        let mut desktop: Vec<_> = format!("WinSta0\\{desk}\0").encode_utf16().collect();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desktop.as_mut_ptr()), ..Default::default() };
        let job = Trial(CreateJobObjectW(std::ptr::null(), PCWSTR::null()));
        assert!(!job.0.is_invalid());
        let launch = |arguments: &str| {
            let mut pi = PROCESS_INFORMATION::default();
            let mut args: Vec<_> = format!("\"{exe}\" {arguments}\0").encode_utf16().collect();
            CreateProcessW(None, Some(PWSTR(args.as_mut_ptr())), None, None, false, CREATE_SUSPENDED, None, None, &si, &mut pi).unwrap();
            if !AssignProcessToJobObject(job.0, pi.hProcess).as_bool() {
                TerminateProcess(pi.hProcess, 1).unwrap();
                panic!("cannot isolate the test process");
            }
            assert_ne!(ResumeThread(pi.hThread), u32::MAX);
            pi
        };
        let spare = warm.then(|| {
            let started = Instant::now();
            let pi = launch("--ahead");
            until(|| {
                let h = FindWindowW(w!("ShelliteFilesAhead"), None).ok()?;
                let mut owner = 0;
                GetWindowThreadProcessId(h, Some(&mut owner));
                (owner == pi.dwProcessId).then_some(())
            });
            let ready = started.elapsed().as_secs_f64() * 1000.0;
            if idle {
                sleep(Duration::from_secs(5));
                let (_, _, bytes) = metrics(pi.hProcess);
                println!("{exe} spare_ready_ms={ready:.2} spare_private_bytes={bytes}");
            }
            pi
        });
        let start = Instant::now();
        let request = if warm && direct {
            let exe = Path::new(exe);
            assert!(shellite_ahead::try_open(exe, folder, shellite_ahead::Open::NewWindow, exe.parent().unwrap()), "spare did not accept the folder");
            None
        } else {
            Some(launch(&format!("\"{}\" --new-window", folder.display())))
        };
        let resumed = start.elapsed().as_secs_f64() * 1000.0;
        let pi = spare.or(request).unwrap();
        let win = until(|| {
            let mut last = None;
            while let Ok(h) = FindWindowExW(None, last, w!("RustExplorer"), None) {
                let mut owner = 0;
                GetWindowThreadProcessId(h, Some(&mut owner));
                if owner == pi.dwProcessId && IsWindowVisible(h).as_bool() {
                    return Some(h);
                }
                last = Some(h);
            }
            None
        });
        let window = start.elapsed().as_secs_f64() * 1000.0;
        let list = until(|| {
            let mut last = None;
            while let Ok(h) = FindWindowExW(Some(win), last, w!("SysListView32"), None) {
                if IsWindowVisible(h).as_bool() {
                    return Some(h);
                }
                last = Some(h);
            }
            None
        });
        let rows = || SendMessageW(list, 0x1004, None, None).0 as usize;
        let showing = |dir: &Path| {
            let mut title = [0u16; 512];
            let n = GetWindowTextW(win, &mut title);
            String::from_utf16_lossy(&title[..n as usize]).eq_ignore_ascii_case(&dir.to_string_lossy())
        };
        until(|| (rows() == count && showing(folder)).then_some(()));
        let opened = start.elapsed().as_secs_f64() * 1000.0;
        println!("{exe} files={count} warm={warm} visible_ms={opened:.2} resumed_ms={resumed:.2} window_ms={window:.2} direct={}", warm && direct);
        if let (Some(_), Some(request)) = (spare, request) {
            CloseHandle(request.hThread).unwrap();
            CloseHandle(request.hProcess).unwrap();
        }
        if idle {
            sleep(Duration::from_secs(5));
            let (time, before, _) = metrics(pi.hProcess);
            sleep(Duration::from_secs(12));
            let (end, after, bytes) = metrics(pi.hProcess);
            println!(
                "idle_12s cpu_ms={:.2} other_io={} private_mib={:.2} private_bytes={bytes} read_ops={} write_ops={}",
                (end - time) as f64 / 10000.0,
                after.OtherOperationCount - before.OtherOperationCount,
                bytes as f64 / 1048576.0,
                after.ReadOperationCount - before.ReadOperationCount,
                after.WriteOperationCount - before.WriteOperationCount,
            );
            let extra = folder.join("added.txt");
            let change = Instant::now();
            fs::write(&extra, "new").unwrap();
            until(|| (rows() == count + 1).then_some(()));
            println!("added_ms={}", change.elapsed().as_millis());
            fs::remove_file(extra).unwrap();
            until(|| (rows() == count).then_some(()));

            // Go up and back inside the same window. Require both the expected folder and the list.
            for _ in 0..8 {
                PostMessageW(Some(win), WM_APP + 4, WPARAM(6), LPARAM(0)).unwrap();
                until(|| (showing(folder.parent().unwrap()) && rows() != count).then_some(()));
                let back = Instant::now();
                PostMessageW(Some(win), WM_APP + 4, WPARAM(4), LPARAM(0)).unwrap();
                until(|| (showing(folder) && rows() == count).then_some(()));
                println!("back_ms={:.2}", back.elapsed().as_secs_f64() * 1000.0);
            }
        }
        PostMessageW(Some(win), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        assert_eq!(WaitForSingleObject(pi.hProcess, 5000), WAIT_OBJECT_0);
        CloseHandle(pi.hThread).unwrap();
        CloseHandle(pi.hProcess).unwrap();
        drop(job);
        until(|| FindWindowW(w!("ShelliteFilesAhead"), None).is_err().then_some(()));
    }
}

fn main() {
    let mut args = std::env::args().skip(1).peekable();
    let open_only = args.next_if(|v| v == "--open-only").is_some();
    let compare = args.next_if(|v| v == "--compare-handoff").is_some();
    let mut binaries: Vec<_> = args.map(|p| fs::canonicalize(p).unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string()).collect();
    assert!(!binaries.is_empty());
    let candidate = compare.then(|| {
        assert_eq!(binaries.len(), 2);
        assert_ne!(binaries[0], binaries[1]);
        binaries[1].clone()
    });
    let name = format!("ShelliteMeasure-{}", std::process::id());
    let root = std::env::temp_dir().join(&name);
    fs::create_dir(&root).unwrap();
    let folder = root.join("files");
    fs::create_dir(&folder).unwrap();
    for var in ["APPDATA", "LOCALAPPDATA", "SMOOTH_HOME"] {
        std::env::set_var(var, root.join(var));
    }
    std::thread::spawn(move || {
        unsafe {
            let desktop = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desktop).unwrap();
            input_monitor::start(&name);
            assert!(GetShellWindow().is_invalid());
        }
        let mut previous = 0;
        for count in [20, 5000] {
            for i in previous..count {
                fs::write(folder.join(format!("item-{i:05}.txt")), b"").unwrap();
            }
            previous = count;
            for warm in [false, true] {
                let rounds = if open_only { 15 } else { 7 };
                for round in 0..=rounds {
                    for exe in &binaries {
                        run(exe, &name, &folder, count, !open_only && round == rounds && count == 5000, warm, candidate.as_ref() == Some(exe));
                    }
                    binaries.reverse();
                }
            }
        }
        fs::remove_dir_all(root).unwrap();
    })
    .join()
    .unwrap();
}
