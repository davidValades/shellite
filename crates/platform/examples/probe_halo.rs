//! How far behind is a window of ours that follows one of another program, as light around it would have to?
//! On a desktop of its own that nobody sees, with windows made here.
//!
//!     cargo run --release --locked -p smooth-platform --example probe_halo
//!
//! Another process moves its window by itself, as Windows does while somebody drags it. We hear of it and move ours. Both times are
//! taken with the same clock. A picture that is made in between shows the window in its new place and our light in the old one. How
//! often that happens follows from the delay and the time between two pictures, whatever the moment of the move is. Ours is empty and
//! its process does nothing else, so this is the best case: drawing the light in its new size comes on top.
//! The pictures themselves cannot be seen here: the window manager does not draw a desktop that is not on screen.
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MOVES: i32 = 600;
const AROUND: i32 = 24;

fn now() -> i64 {
    let mut t = 0;
    unsafe { QueryPerformanceCounter(&mut t).unwrap() };
    t
}
fn ms(ticks: i64) -> f64 {
    let mut f = 0;
    unsafe { QueryPerformanceFrequency(&mut f).unwrap() };
    ticks as f64 * 1000.0 / f as f64
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}
fn window(ex: WINDOW_EX_STYLE, style: WINDOW_STYLE, r: RECT) -> HWND {
    unsafe {
        let hi: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        let class = w!("Shellite.HaloProbe");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: class, ..Default::default() });
        CreateWindowExW(ex, class, w!("Probe"), style | WS_VISIBLE, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(hi), None).unwrap()
    }
}
fn pump(time: Duration) {
    let end = Instant::now() + time;
    let mut m = MSG::default();
    loop {
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        // Wakes up as soon as something is heard, as the loop of Shellite does.
        unsafe { MsgWaitForMultipleObjects(None, false, left.as_millis().max(1) as u32, QS_ALLINPUT) };
    }
}

/// The other program: that many windows, and one of them on its way.
fn child(count: i32, size: bool) {
    let all: Vec<HWND> = (0..count).map(|i| window(Default::default(), WS_OVERLAPPEDWINDOW, RECT { left: 50 + i * 20, top: 50 + i * 15, right: 750 + i * 20, bottom: 550 + i * 15 })).collect();
    println!("{}", all.iter().map(|h| (h.0 as isize).to_string()).collect::<Vec<_>>().join(" "));
    let _ = std::io::stdout().flush();
    pump(Duration::from_millis(1500));
    let h = all[0];
    let mut out = String::new();
    for i in 1..=MOVES {
        // About as often as a fast mouse reports, and never in step with anything.
        pump(Duration::from_micros(3000 + (i as u64 * 7919 % 5000)));
        let (x, w) = if size { (50, 700 + i) } else { (50 + i, 700) };
        unsafe { SetWindowPos(h, None, x, 50, w, 500, SWP_NOZORDER | SWP_NOACTIVATE).unwrap() };
        out += &format!("{i} {}\n", now());
    }
    pump(Duration::from_millis(300));
    // Brought to the front, when something else had covered it.
    unsafe { SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap() };
    println!("{out}front {}\nend", now());
    let _ = std::io::stdout().flush();
    pump(Duration::from_millis(500));
}

#[derive(Default)]
struct Follow {
    halos: HashMap<isize, HWND>,
    size: bool,
    /// Which step, when it was heard, and when ours had been moved.
    steps: Vec<(i32, i64, i64)>,
    front: Option<i64>,
}
thread_local!(static FOLLOW: RefCell<Follow> = RefCell::default());

unsafe extern "system" fn heard(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, id: i32, _: u32, _: u32) {
    let t = now();
    if id != 0 || obj != OBJID_WINDOW.0 && ev != EVENT_OBJECT_REORDER {
        return;
    }
    FOLLOW.with_borrow_mut(|f| unsafe {
        if ev == EVENT_OBJECT_REORDER {
            for (w, halo) in &f.halos {
                let _ = SetWindowPos(*halo, Some(HWND(*w as _)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
            f.front = Some(now());
            return;
        }
        let Some(halo) = f.halos.get(&(h.0 as isize)).copied() else { return };
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return;
        }
        let _ = SetWindowPos(halo, Some(h), r.left - AROUND, r.top - AROUND, r.right - r.left + 2 * AROUND, r.bottom - r.top + 2 * AROUND, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        let step = if f.size { r.right - r.left - 700 } else { r.left - 50 };
        f.steps.push((step, t, now()));
    });
}
fn cost() -> (f64, f64) {
    unsafe {
        let p = GetCurrentProcess();
        let (mut a, mut b, mut k, mut u) = Default::default();
        GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u).unwrap();
        let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e4;
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        GetProcessMemoryInfo(p, &mut m as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32).unwrap();
        (t(k) + t(u), m.PrivateUsage as f64 / 1048576.0)
    }
}
fn watch(out: &str) {
    let mut f = std::fs::File::create(out).unwrap();
    for (count, size) in [(1, false), (1, true), (20, false), (20, true)] {
        let empty = cost();
        let mut p = Command::new(std::env::current_exe().unwrap()).args(["child", &count.to_string(), &size.to_string()]).stdout(Stdio::piped()).spawn().unwrap();
        let mut from = BufReader::new(p.stdout.take().unwrap());
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(from.lines().map_while(|l| l.ok()).take_while(|l| l != "end").collect::<Vec<_>>());
        });
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let halos: HashMap<isize, HWND> = line
            .split_whitespace()
            .map(|h| {
                let h = HWND(h.parse::<isize>().unwrap() as _);
                let mut r = RECT::default();
                let _ = unsafe { GetWindowRect(h, &mut r) };
                let halo = window(ex, WS_POPUP, RECT { left: r.left - AROUND, top: r.top - AROUND, right: r.right + AROUND, bottom: r.bottom + AROUND });
                let _ = unsafe { SetWindowPos(halo, Some(h), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
                (h.0 as isize, halo)
            })
            .collect();
        let target = HWND(line.split_whitespace().next().unwrap().parse::<isize>().unwrap() as _);
        let with = cost();
        FOLLOW.set(Follow { halos, size, ..Default::default() });
        let pid = p.id();
        let hooks = [(EVENT_OBJECT_LOCATIONCHANGE, pid), (EVENT_OBJECT_REORDER, 0)]
            .map(|(e, pid)| unsafe { SetWinEventHook(e, e, None, Some(heard), pid, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) });
        let before = cost().0;
        let told = loop {
            pump(Duration::from_millis(20));
            if let Ok(t) = rx.try_recv() {
                break t;
            }
        };
        pump(Duration::from_millis(200));
        let used = cost().0 - before;
        for h in hooks {
            let _ = unsafe { UnhookWinEvent(h) };
        }
        let seen = FOLLOW.take();
        let behind = unsafe { GetWindow(target, GW_HWNDNEXT) }.is_ok_and(|n| Some(&n) == seen.halos.get(&(target.0 as isize)));
        let steps: HashMap<i32, (i64, i64)> = seen.steps.iter().map(|s| (s.0, (s.1, s.2))).collect();
        let (mut delay, mut own, mut skipped) = (vec![], vec![], 0);
        let mut moved = vec![];
        for l in &told {
            let (i, t) = l.split_once(' ').unwrap();
            let t: i64 = t.parse().unwrap();
            if let Ok(i) = i.parse::<i32>() {
                moved.push((i, t));
            } else if let Some(front) = seen.front {
                writeln!(f, "{count} windows, {}: order put right {:.2} ms after it came to the front; directly behind it: {behind}", if size { "size" } else { "place" }, ms(front - t)).unwrap();
            }
        }
        for (i, t) in &moved {
            match steps.get(i) {
                Some((heard, done)) => {
                    delay.push(ms(done - t).max(0.));
                    own.push(ms(done - heard));
                }
                // Two moves heard as one: ours was late for the first.
                None => skipped += 1,
            }
        }
        let torn = |hz: f64| 100.0 * delay.iter().map(|d| (d * hz / 1000.0).min(1.0)).sum::<f64>() / delay.len() as f64;
        let most = |hz: f64| delay.iter().map(|d| (d * hz / 1000.0).ceil() as u32).max().unwrap();
        let (a, b) = (torn(60.), torn(144.));
        let (a1, b1) = (most(60.), most(144.));
        delay.sort_by(f64::total_cmp);
        own.sort_by(f64::total_cmp);
        let at = |v: &[f64], q: f64| v[((v.len() - 1) as f64 * q) as usize];
        writeln!(
            f,
            "    behind: median {:.2}, 95 % {:.2}, 99 % {:.2}, worst {:.2} ms (our own part: median {:.2}); {skipped} of {MOVES} never reached\n    chance per move that a picture shows the light in the wrong place: {a:.1} % at 60 Hz, {b:.1} % at 144 Hz; up to {a1} and {b1} pictures behind\n    cost: {used:.0} ms processor time for {MOVES} moves, {:.2} MiB for {count} empty windows",
            at(&delay, 0.5),
            at(&delay, 0.95),
            at(&delay, 0.99),
            at(&delay, 1.),
            at(&own, 0.5),
            with.1 - empty.1
        )
        .unwrap();
        for h in seen.halos.values() {
            let _ = unsafe { DestroyWindow(*h) };
        }
        let _ = p.wait();
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("child") => return child(a[1].parse().unwrap(), a[2] == "true"),
        Some("watch") => return watch(&a[1]),
        _ => {}
    }
    unsafe {
        let name = format!("ShelliteHalo{}", std::process::id());
        let desk = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).expect("desktop");
        let out = std::env::temp_dir().join(format!("{name}.txt"));
        let exe = std::env::current_exe().unwrap();
        let mut line: Vec<u16> = format!("\"{}\" watch \"{}\"", exe.display(), out.display()).encode_utf16().chain([0]).collect();
        let mut on: Vec<u16> = format!("WinSta0\\{name}").encode_utf16().chain([0]).collect();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(on.as_mut_ptr()), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &si, &mut pi).expect("start");
        if WaitForSingleObject(pi.hProcess, 120_000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(pi.hProcess, 1);
            println!("gave up");
        }
        let _ = (CloseHandle(pi.hThread), CloseHandle(pi.hProcess));
        println!("{}", std::fs::read_to_string(&out).unwrap_or_default());
        let _ = std::fs::remove_file(out);
        let _ = CloseDesktop(desk);
    }
}
