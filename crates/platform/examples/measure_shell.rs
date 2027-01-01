//! What the bar costs while nobody touches it, for two builds of it or two settings, on a desktop nobody sees.
//!
//!     cargo run --locked -p smooth-platform --example measure_shell -- <rounds> <name>=<shellite.exe>[,effect|,frames] …
//!
//! Every run has an empty folder for its settings, with nothing in it that reads the clipboard or goes to the network.
//! With an effect, windows open and close as well before the quiet part, to see whether anything of it stays behind.
//!
//! A line of its own for every moment with reads or writes says how many, how much, and which threads of Shellite were at work.
//! It also says when Windows wrote to its list of notifications, which every program on this computer shares: Shellite reads the
//! ones that are there again then.
mod input_monitor;
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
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
    io: Io,
    /// How busy the whole computer was, in percent.
    load: f64,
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
windows::core::link!("kernel32.dll" "system" fn QueryThreadCycleTime(t: HANDLE, cycles: *mut u64) -> BOOL);
fn cycles(p: HANDLE) -> f64 {
    let mut c = 0;
    unsafe { QueryProcessCycleTime(p, &mut c).unwrap() };
    c as f64 / 1e6
}
#[derive(Clone, Copy, Default, PartialEq)]
struct Io {
    reads: u64,
    read: u64,
    writes: u64,
    written: u64,
}
impl Io {
    fn since(self, b: Io) -> Io {
        Io { reads: self.reads - b.reads, read: self.read - b.read, writes: self.writes - b.writes, written: self.written - b.written }
    }
}
impl std::fmt::Display for Io {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} reads ({} bytes), {} writes ({} bytes)", self.reads, self.read, self.writes, self.written)
    }
}
fn io(p: HANDLE) -> Io {
    let mut c = IO_COUNTERS::default();
    unsafe { GetProcessIoCounters(p, &mut c).unwrap() };
    Io { reads: c.ReadOperationCount, read: c.ReadTransferCount, writes: c.WriteOperationCount, written: c.WriteTransferCount }
}
/// Idle, and all of it, in time of all processors together.
fn system() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).unwrap() };
    // The time of the kernel includes the idle one.
    (time(i), time(k) + time(u))
}
fn load(a: (u64, u64), b: (u64, u64)) -> f64 {
    100.0 - 100.0 * (b.0 - a.0) as f64 / (b.1 - a.1).max(1) as f64
}
/// The threads of a process by number: what they are called, and what they have used so far.
fn threads(pid: u32) -> HashMap<u32, (String, u64)> {
    let mut all = HashMap::new();
    unsafe {
        let list = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0).unwrap());
        let mut e = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(*list, &mut e).is_ok();
        while more {
            if e.th32OwnerProcessID == pid {
                if let Ok(t) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, e.th32ThreadID) {
                    let t = Owned::new(t);
                    let name = GetThreadDescription(*t).map(|n| {
                        let text = n.to_string().unwrap_or_default();
                        LocalFree(Some(HLOCAL(n.0 as _)));
                        text
                    });
                    let mut used = 0;
                    let _ = QueryThreadCycleTime(*t, &mut used);
                    all.insert(e.th32ThreadID, (name.unwrap_or_default(), used));
                }
            }
            more = Thread32Next(*list, &mut e).is_ok();
        }
    }
    all
}
/// Changes whenever Windows writes to its list of notifications. Asking for it reads nothing.
fn listed() -> [Option<(u64, SystemTime)>; 2] {
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join(r"Microsoft\Windows\Notifications");
    ["wpndatabase.db", "wpndatabase.db-wal"].map(|f| std::fs::metadata(dir.join(f)).ok().and_then(|m| Some((m.len(), m.modified().ok()?))))
}
/// Wait, and note every moment in which something is read or written.
fn quiet(p: HANDLE, pid: u32) -> Vec<String> {
    let (start, mut moments) = (Instant::now(), vec![]);
    let (mut last, mut known, mut seen) = (io(p), threads(pid), Instant::now());
    let (mut list, mut looked) = (listed(), Instant::now());
    while start.elapsed() < QUIET {
        pump(Duration::from_millis(5));
        let now = io(p);
        if looked.elapsed() > Duration::from_millis(50) {
            looked = Instant::now();
            let now = listed();
            if std::mem::replace(&mut list, now) != now {
                moments.push(format!("after {:.2} s: Windows wrote to its list of notifications", start.elapsed().as_secs_f32()));
            }
        }
        if now != last {
            let current = threads(pid);
            let mut busy: Vec<_> = current
                .iter()
                .map(|(id, (name, used))| (used - known.get(id).map_or(0, |k| k.1.min(*used)), if name.is_empty() { format!("thread {id}") } else { name.clone() }))
                .filter(|b| b.0 > 0)
                .collect();
            busy.sort_by_key(|b| std::cmp::Reverse(b.0));
            let who: Vec<_> = busy.into_iter().take(4).map(|b| format!("{} ({:.1} million cycles)", b.1, b.0 as f64 / 1e6)).collect();
            moments.push(format!("after {:.2} s: {}; at work: {}", start.elapsed().as_secs_f32(), now.since(last), who.join(", ")));
            (last, known, seen) = (now, current, Instant::now());
        } else if seen.elapsed() > Duration::from_millis(250) {
            (known, seen) = (threads(pid), Instant::now());
        }
    }
    moments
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
    let effect_line =
        effect.filter(|e| *e != "frames").map_or(if effect.is_some() { "[look]\nwindow_frames = true\n".into() } else { String::new() }, |e| format!("[look]\nwindow_effect = \"{e}\"\n"));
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
            if effect == Some("frames") {
                // Without a shell window, this desktop does not report a new window. That one is minimised, it does.
                let _ = ShowWindow(h, SW_SHOWMINNOACTIVE);
                pump(Duration::from_millis(200));
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            pump(Duration::from_millis(900));
            if effect == Some("frames") {
                println!("  line around the window: {}", !GetPropW(h, w!("Shellite.Frames.Line.1")).is_invalid());
            }
            DestroyWindow(h).unwrap();
            pump(Duration::from_millis(300));
        }
        pump(Duration::from_secs(6));
        let (c, y, i) = (cpu(pi.hProcess), cycles(pi.hProcess), io(pi.hProcess));
        let busy = system();
        let moments = quiet(pi.hProcess, pi.dwProcessId);
        let load = load(busy, system());
        for m in moments {
            println!("  {m}");
        }
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        GetProcessMemoryInfo(pi.hProcess, &mut m as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32).unwrap();
        let mut handles = 0;
        GetProcessHandleCount(pi.hProcess, &mut handles).unwrap();
        let out = Cost { cpu_ms: cpu(pi.hProcess) - c, mcycles: cycles(pi.hProcess) - y, private_mib: m.PrivateUsage as f64 / 1048576.0, handles, io: io(pi.hProcess).since(i), load };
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
        input_monitor::start(&name);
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
            println!(
                "{:<12} cpu {:6.1} ms and {:6.1} million cycles in 12 s, private {:6.2} MiB, handles {}, {}, computer {:.0} % busy",
                w.0, c.cpu_ms, c.mcycles, c.private_mib, c.handles, c.io, c.load
            );
            list.push(c);
        }
    }
    println!("medians:");
    for (w, list) in what.iter().zip(&all) {
        let m = |f: fn(&Cost) -> f64| median(list.iter().map(f).collect());
        println!(
            "{:<12} cpu {:6.1} ms, {:6.1} million cycles, private {:6.2} MiB, handles {:.0}, reads {:.0}, writes {:.0}, rounds with any {} of {}",
            w.0,
            m(|c| c.cpu_ms),
            m(|c| c.mcycles),
            m(|c| c.private_mib),
            m(|c| c.handles as f64),
            m(|c| c.io.reads as f64),
            m(|c| c.io.writes as f64),
            list.iter().filter(|c| c.io != Io::default()).count(),
            list.len()
        );
    }
}
