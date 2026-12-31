//! What the bar costs while nobody touches it, for two builds of it or two settings, on a desktop nobody sees.
//!
//!     cargo run --locked -p smooth-platform --example measure_shell -- <rounds> <name>=<shellite.exe>[,effect] …
//!
//! Every run has an empty folder for its settings, with nothing in it that reads the clipboard or goes to the network.
//! With an effect, windows open and close as well before the quiet part, to see whether anything of it stays behind.
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SETTLE: Duration = Duration::from_secs(8);
const QUIET: Duration = Duration::from_secs(12);

struct Cost {
    cpu_ms: f64,
    /// Finer than the time, which comes in steps of 16 ms.
    mcycles: f64,
    private_mib: f64,
    handles: u32,
    io: u64,
}
fn time(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}
fn cpu(p: HANDLE) -> f64 {
    let (mut a, mut b, mut k, mut u) = Default::default();
    unsafe { GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u).unwrap() };
    (time(k) + time(u)) as f64 / 1e4
}
windows::core::link!("kernel32.dll" "system" fn QueryProcessCycleTime(p: HANDLE, cycles: *mut u64) -> BOOL);
fn cycles(p: HANDLE) -> f64 {
    let mut c = 0;
    unsafe { QueryProcessCycleTime(p, &mut c).unwrap() };
    c as f64 / 1e6
}
fn io(p: HANDLE) -> u64 {
    let mut c = IO_COUNTERS::default();
    unsafe { GetProcessIoCounters(p, &mut c).unwrap() };
    c.ReadOperationCount + c.WriteOperationCount
}
fn pump(time: Duration) {
    let since = Instant::now();
    let mut m = MSG::default();
    while since.elapsed() < time {
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn run(desk: &str, exe: &str, effect: Option<&str>) -> Cost {
    let home = std::env::temp_dir().join(format!("shellite-measure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let effect_line = effect.map_or(String::new(), |e| format!("[look]\nwindow_effect = \"{e}\"\n"));
    std::fs::write(home.join("config.toml"), format!("[general]\nwelcomed = true\nupdates = false\n[feeds]\nclipboard = false\n[home]\nnotifications = false\n{effect_line}")).unwrap();
    std::env::set_var("SMOOTH_HOME", &home);
    std::env::set_var("SMOOTH_TEST", "1");
    let mut line: Vec<u16> = format!("\"{exe}\" --try").encode_utf16().chain([0]).collect();
    let mut desk: Vec<u16> = format!("WinSta0\\{desk}").encode_utf16().chain([0]).collect();
    let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desk.as_mut_ptr()), ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, Default::default(), None, None, &si, &mut pi).expect("start");
        pump(SETTLE);
        for _ in 0..5 {
            let h = CreateWindowExW(Default::default(), w!("STATIC"), w!("Sample"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 100, 700, 420, None, None, None, None).unwrap();
            pump(Duration::from_millis(900));
            DestroyWindow(h).unwrap();
            pump(Duration::from_millis(300));
        }
        pump(Duration::from_secs(6));
        let (c, y, i) = (cpu(pi.hProcess), cycles(pi.hProcess), io(pi.hProcess));
        pump(QUIET);
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        GetProcessMemoryInfo(pi.hProcess, &mut m as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32).unwrap();
        let mut handles = 0;
        GetProcessHandleCount(pi.hProcess, &mut handles).unwrap();
        let out = Cost { cpu_ms: cpu(pi.hProcess) - c, mcycles: cycles(pi.hProcess) - y, private_mib: m.PrivateUsage as f64 / 1048576.0, handles, io: io(pi.hProcess) - i };
        let _ = TerminateProcess(pi.hProcess, 0);
        WaitForSingleObject(pi.hProcess, 5000);
        let _ = (CloseHandle(pi.hProcess), CloseHandle(pi.hThread));
        let _ = std::fs::remove_dir_all(&home);
        out
    }
}
fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rounds: usize = args.first().and_then(|a| a.parse().ok()).expect("how many rounds");
    let name = format!("ShelliteMeasure-{}", std::process::id());
    unsafe {
        let d = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).expect("desktop");
        SetThreadDesktop(d).expect("a thread without windows");
    }
    let what: Vec<(&str, &str, Option<&str>)> = args[1..]
        .iter()
        .map(|a| {
            let (name, exe) = a.split_once('=').expect("name=exe");
            let (exe, effect) = exe.split_once(',').map_or((exe, None), |(x, e)| (x, Some(e)));
            (name, exe, effect)
        })
        .collect();
    let mut all: Vec<Vec<Cost>> = what.iter().map(|_| vec![]).collect();
    for _ in 0..rounds {
        for (w, list) in what.iter().zip(&mut all) {
            let c = run(&name, w.1, w.2);
            println!("{:<12} cpu {:6.1} ms and {:6.1} million cycles in 12 s, private {:6.2} MiB, handles {}, reads and writes {}", w.0, c.cpu_ms, c.mcycles, c.private_mib, c.handles, c.io);
            list.push(c);
        }
    }
    println!("medians:");
    for (w, list) in what.iter().zip(&all) {
        let m = |f: fn(&Cost) -> f64| median(list.iter().map(f).collect());
        println!(
            "{:<12} cpu {:6.1} ms, {:6.1} million cycles, private {:6.2} MiB, handles {:.0}, reads and writes {:.0}",
            w.0,
            m(|c| c.cpu_ms),
            m(|c| c.mcycles),
            m(|c| c.private_mib),
            m(|c| c.handles as f64),
            m(|c| c.io as f64)
        );
    }
}
