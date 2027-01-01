//! What `shellite --shell` costs with the icons of Windows and with Shellite's own, on a desktop nobody sees.
//!
//!     cargo run --locked -p smooth-platform --example measure_desktop -- <rounds> <name>=<shellite.exe>,<windows|own> …
//!
//! It shows the files of the real desktop, which it only reads. Settings go to an empty temporary folder. It counts the process
//! that owns the desktop, not the one that watches it. At the end it names the DLLs that not every one of them has loaded.
mod input_monitor;
use std::collections::BTreeSet;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("kernel32.dll" "system" fn CreateJobObjectW(sa: *const u8, name: PCWSTR) -> HANDLE);
windows::core::link!("kernel32.dll" "system" fn SetInformationJobObject(job: HANDLE, class: i32, info: *const core::ffi::c_void, n: u32) -> BOOL);
windows::core::link!("kernel32.dll" "system" fn AssignProcessToJobObject(job: HANDLE, p: HANDLE) -> BOOL);
windows::core::link!("kernel32.dll" "system" fn TerminateJobObject(job: HANDLE, code: u32) -> BOOL);

const SETTLE: Duration = Duration::from_secs(12);
const QUIET: Duration = Duration::from_secs(8);

struct Cost {
    /// Private MiB, resident private MiB, MiB of DLL pages of its own, handles, GDI objects, threads' CPU until settled, then idle CPU and reads or writes.
    numbers: [f64; 8],
    dlls: BTreeSet<String>,
}
const NAMES: [&str; 8] = ["private MiB", "resident private MiB", "written DLL MiB", "handles", "GDI", "start CPU ms", "idle CPU ms", "idle I/O"];

unsafe fn cpu(p: HANDLE) -> f64 {
    unsafe {
        let mut t = [FILETIME::default(); 4];
        let [a, b, k, u] = &mut t;
        GetProcessTimes(p, a, b, k, u).unwrap();
        [t[2], t[3]].iter().map(|f| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64).sum::<u64>() as f64 / 1e4
    }
}
unsafe fn moves(p: HANDLE) -> f64 {
    unsafe {
        let mut i = IO_COUNTERS::default();
        GetProcessIoCounters(p, &mut i).unwrap();
        (i.ReadOperationCount + i.WriteOperationCount) as f64
    }
}
/// The names of the DLLs, and how much of them this process has written to.
unsafe fn dlls(p: HANDLE) -> (BTreeSet<String>, f64) {
    unsafe {
        let mut all = [HMODULE::default(); 1024];
        let mut n = 0;
        EnumProcessModulesEx(p, all.as_mut_ptr(), size_of_val(&all) as u32, &mut n, LIST_MODULES_ALL).unwrap();
        let (mut names, mut written) = (BTreeSet::new(), 0);
        for m in &all[..n as usize / size_of::<HMODULE>()] {
            let mut b = [0u16; 260];
            let k = GetModuleBaseNameW(p, Some(*m), &mut b);
            names.insert(String::from_utf16_lossy(&b[..k as usize]).to_lowercase());
            let mut i = MODULEINFO::default();
            let _ = GetModuleInformation(p, *m, &mut i, size_of::<MODULEINFO>() as u32);
            let (mut at, end) = (i.lpBaseOfDll as usize, i.lpBaseOfDll as usize + i.SizeOfImage as usize);
            let mut r = MEMORY_BASIC_INFORMATION::default();
            while at < end && VirtualQueryEx(p, Some(at as _), &mut r, size_of::<MEMORY_BASIC_INFORMATION>()) != 0 {
                if r.Protect.0 & (PAGE_READWRITE.0 | PAGE_EXECUTE_READWRITE.0) != 0 {
                    written += r.RegionSize;
                }
                at = r.BaseAddress as usize + r.RegionSize;
            }
        }
        (names, written as f64 / 1048576.0)
    }
}

fn run(desk: &str, exe: &str, own: bool) -> Cost {
    let home = std::env::temp_dir().join(format!("shellite-measure-desktop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    for (var, dir) in [("SMOOTH_HOME", "home"), ("APPDATA", "roaming"), ("LOCALAPPDATA", "local")] {
        std::fs::create_dir_all(home.join(dir)).unwrap();
        std::env::set_var(var, home.join(dir));
    }
    std::env::set_var("SMOOTH_TEST", "1");
    std::env::set_var("SHELLITE_NATIVE_FILES", if own { "1" } else { "0" });
    std::fs::write(home.join("home/config.toml"), "[general]\nwelcomed = true\nupdates = false\n[feeds]\nclipboard = false\n[home]\nnotifications = false\n").unwrap();
    let mut line: Vec<u16> = format!("\"{exe}\" --shell").encode_utf16().chain([0]).collect();
    let mut desk: Vec<u16> = format!("WinSta0\\{desk}").encode_utf16().chain([0]).collect();
    let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desk.as_mut_ptr()), ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        // Neither the one that watches nor its helpers outlive this.
        let job = CreateJobObjectW(std::ptr::null(), PCWSTR::null());
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION with nothing but JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.
        let mut limit = [0u32; 36];
        limit[4] = 0x2000;
        SetInformationJobObject(job, 9, limit.as_ptr() as _, size_of_val(&limit) as u32).unwrap();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_SUSPENDED, None, None, &si, &mut pi).expect("start");
        AssignProcessToJobObject(job, pi.hProcess).unwrap();
        ResumeThread(pi.hThread);
        std::thread::sleep(SETTLE);
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        assert_ne!(pid, 0, "no desktop");
        let p = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).unwrap();
        let (start, io) = (cpu(p), moves(p));
        std::thread::sleep(QUIET);
        let (idle, io) = (cpu(p) - start, moves(p) - io);
        let mut m = PROCESS_MEMORY_COUNTERS_EX2::default();
        GetProcessMemoryInfo(p, &mut m as *mut _ as _, size_of_val(&m) as u32).unwrap();
        let mut handles = 0;
        GetProcessHandleCount(p, &mut handles).unwrap();
        let (dlls, written) = dlls(p);
        let gdi = GetGuiResources(p, GR_GDIOBJECTS);
        let _ = TerminateJobObject(job, 0);
        WaitForSingleObject(p, 5000);
        WaitForSingleObject(pi.hProcess, 5000);
        let _ = (CloseHandle(p), CloseHandle(pi.hProcess), CloseHandle(pi.hThread), CloseHandle(job));
        std::thread::sleep(Duration::from_millis(500));
        let _ = std::fs::remove_dir_all(&home);
        let mib = |n: usize| n as f64 / 1048576.0;
        Cost { numbers: [mib(m.PrivateUsage), mib(m.PrivateWorkingSetSize), written, handles as f64, gdi as f64, start, idle, io], dlls }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rounds: usize = args.first().and_then(|a| a.parse().ok()).expect("how many rounds");
    let name = format!("ShelliteDesktop-{}", std::process::id());
    unsafe {
        let d = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).expect("desktop");
        SetThreadDesktop(d).expect("a thread without windows");
    }
    input_monitor::start(&name);
    let what: Vec<(&str, &str, bool)> = args[1..]
        .iter()
        .map(|a| {
            let (name, rest) = a.split_once('=').expect("name=exe,view");
            let (exe, view) = rest.rsplit_once(',').expect("which view");
            (name, exe, view == "own")
        })
        .collect();
    let mut all: Vec<Vec<Cost>> = what.iter().map(|_| vec![]).collect();
    for _ in 0..rounds {
        for (w, list) in what.iter().zip(&mut all) {
            list.push(run(&name, w.1, w.2));
        }
    }
    for (w, list) in what.iter().zip(&all) {
        println!("{}: {} DLLs", w.0, list[0].dlls.len());
        for (i, n) in NAMES.iter().enumerate() {
            let mut v: Vec<f64> = list.iter().map(|c| c.numbers[i]).collect();
            v.sort_by(f64::total_cmp);
            println!("  {n:<21} {:8.2}  of {:.2?}", v[v.len() / 2], v);
        }
    }
    let common = all.iter().flatten().map(|c| c.dlls.clone()).reduce(|a, b| &a & &b).unwrap_or_default();
    for (w, list) in what.iter().zip(&all) {
        println!("only sometimes, {}: {}", w.0, list.iter().flat_map(|c| &c.dlls - &common).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(" "));
    }
    println!("always: {}", common.into_iter().collect::<Vec<_>>().join(" "));
}
