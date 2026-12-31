//! Can a window of another program be made clear between being created and being shown, without anything put into it?
//! Measures that on a desktop of its own that nobody sees, with windows made here. Nothing of the session in use is touched.
//!
//!     cargo run --locked --profile fast -p smooth-platform --example probe_open_effect
//!
//! What cannot be answered here is how it looks: the window manager does not draw a desktop that is not on screen.
use std::cell::RefCell;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);

const CLASS: PCWSTR = w!("Shellite.OpenEffectProbe");
const TEAL: COLORREF = COLORREF(0x00bf_d42d);
const ROUNDS: usize = 20;

fn now() -> i64 {
    let mut t = 0;
    unsafe { QueryPerformanceCounter(&mut t).unwrap() };
    t
}
fn ms(from: i64, to: i64) -> f64 {
    let mut f = 0;
    unsafe { QueryPerformanceFrequency(&mut f).unwrap() };
    (to - from) as f64 * 1000.0 / f as f64
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut p);
                let b = CreateSolidBrush(TEAL);
                FillRect(dc, &p.rcPaint, b);
                let _ = DeleteObject(b.into());
                let _ = EndPaint(h, &p);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
fn window(class: PCWSTR, ex: WINDOW_EX_STYLE) -> HWND {
    unsafe {
        let hi: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: class, ..Default::default() });
        CreateWindowExW(ex, class, w!("Probe"), WS_OVERLAPPEDWINDOW, 100, 100, 640, 420, None, None, Some(hi), None).unwrap()
    }
}
fn pump(time: Duration) {
    let end = std::time::Instant::now() + time;
    let mut m = MSG::default();
    while std::time::Instant::now() < end {
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn layered(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0 }
}
fn clear(h: HWND) -> bool {
    let (mut a, mut f) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    layered(h) && unsafe { GetLayeredWindowAttributes(h, None, Some(&mut a), Some(&mut f)) }.is_ok() && a == 0
}

/// The other program. `gap`: what it does between making the window and showing it.
fn child(gap: u64, busy: bool, bare: bool) {
    let h = window(CLASS, if bare { WS_EX_NOREDIRECTIONBITMAP } else { Default::default() });
    let made = now();
    if busy {
        std::thread::sleep(Duration::from_millis(gap));
    } else if gap > 0 {
        pump(Duration::from_millis(gap));
    }
    let before = clear(h);
    let show = now();
    let _ = unsafe { ShowWindow(h, SW_SHOW) };
    let shown = now();
    let _ = unsafe { UpdateWindow(h) };
    let after = clear(h);
    pump(Duration::from_millis(250));
    println!("{made} {show} {shown} {before} {after} {}", layered(h));
    let _ = std::io::stdout().flush();
}

#[derive(Default, Clone, Debug)]
struct Seen {
    heard: i64,
    attributes: i64,
    style: i64,
    veiled: i64,
    shown: i64,
    thumb: Option<(i32, f64)>,
    off: i32,
    cloak: i32,
    hidden_pixel: u32,
    pixel: u32,
}
thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
    static HOST: RefCell<HWND> = RefCell::default();
}

fn pixel(h: HWND) -> u32 {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, 640, 420);
        let old = SelectObject(dc, b.into());
        let _ = PrintWindow(h, dc, 2);
        let c = GetPixel(dc, 320, 210).0;
        SelectObject(dc, old);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        c
    }
}
unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, id: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || id != 0 {
        return;
    }
    let mut name = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut name) } as usize;
    if name[..n] != *unsafe { CLASS.as_wide() } {
        return;
    }
    SEEN.with_borrow_mut(|s| unsafe {
        if ev == EVENT_OBJECT_CREATE {
            s.heard = now();
            let set = |a, v: u32| DwmSetWindowAttribute(h, a, &v as *const _ as _, 4).map_or_else(|e| e.code().0, |_| 0);
            s.off = set(DWMWA_TRANSITIONS_FORCEDISABLED, 1);
            s.cloak = set(DWMWA_CLOAK, 1);
            s.attributes = now();
            SetWindowLongW(h, GWL_EXSTYLE, GetWindowLongW(h, GWL_EXSTYLE) | WS_EX_LAYERED.0 as i32);
            s.style = now();
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
            s.veiled = now();
        } else {
            s.shown = now();
            let t = now();
            s.thumb = DwmRegisterThumbnail(HOST.with_borrow(|h| *h), h).ok().map(|id| {
                let z = DwmQueryThumbnailSourceSize(id).unwrap_or_default();
                let took = ms(t, now());
                let _ = DwmUnregisterThumbnail(id);
                (z.cx, took)
            });
            std::thread::sleep(Duration::from_millis(40));
            s.hidden_pixel = pixel(h);
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongW(h, GWL_EXSTYLE, GetWindowLongW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as i32));
            let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
            std::thread::sleep(Duration::from_millis(40));
            s.pixel = pixel(h);
        }
    });
}

fn median(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[v.len() - 1])
}
fn watch(out: &str) {
    let mut f = std::fs::File::create(out).unwrap();
    HOST.set(window(w!("Shellite.OpenEffectHost"), Default::default()));
    let hooks = [EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW].map(|e| unsafe { SetWinEventHook(e, e, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) });
    for (label, gap, busy, bare) in [
        ("shows at once", 0, true, false),
        ("busy for 5 ms", 5, true, false),
        ("busy for 60 ms", 60, true, false),
        ("answers for 60 ms", 60, false, false),
        ("shows at once, no bitmap", 0, true, true),
        ("answers for 60 ms, no bitmap", 60, false, true),
    ] {
        let (mut heard, mut attributes, mut style, mut alpha, mut late, mut thumb) = (vec![], vec![], vec![], vec![], vec![], vec![]);
        let (mut before, mut after, mut left) = (0, 0, 0);
        let mut last = Seen::default();
        for _ in 0..ROUNDS {
            SEEN.set(Seen::default());
            let mut p = Command::new(std::env::current_exe().unwrap()).args(["child", &gap.to_string(), &busy.to_string(), &bare.to_string()]).stdout(Stdio::piped()).spawn().unwrap();
            while p.try_wait().unwrap().is_none() {
                pump(Duration::from_millis(1));
            }
            let text = std::io::read_to_string(p.stdout.take().unwrap()).unwrap();
            let v: Vec<&str> = text.split_whitespace().collect();
            let t = |i: usize| v[i].parse::<i64>().unwrap();
            last = SEEN.with_borrow(Clone::clone);
            if last.heard == 0 || last.shown == 0 {
                writeln!(f, "{label}: an event was missed").unwrap();
                continue;
            }
            heard.push(ms(t(0), last.heard));
            attributes.push(ms(last.heard, last.attributes));
            style.push(ms(last.attributes, last.style));
            alpha.push(ms(last.style, last.veiled));
            late.push(ms(t(1), last.shown));
            thumb.extend(last.thumb.map(|x| x.1));
            before += (v[3] == "true") as u32;
            after += (v[4] == "true") as u32;
            left += (v[5] == "true") as u32;
        }
        writeln!(f, "{label}: clear before showing {before}/{ROUNDS}, right after {after}/{ROUNDS}, layer left behind {left}").unwrap();
        for (what, v) in
            [("created -> heard", heard), ("transitions and cloak", attributes), ("layered style", style), ("alpha 0", alpha), ("ShowWindow -> SHOW heard", late), ("register picture", thumb)]
        {
            if !v.is_empty() {
                let (m, x) = median(v);
                writeln!(f, "    {what}: median {m:.2} ms, worst {x:.2} ms").unwrap();
            }
        }
        writeln!(
            f,
            "    transitions off {:#010x}, cloak {:#010x}, picture width {:?}, pixel while clear {:#08x}, afterwards {:#08x}",
            last.off,
            last.cloak,
            last.thumb.map(|t| t.0),
            last.hidden_pixel,
            last.pixel
        )
        .unwrap();
    }
    for h in hooks {
        let _ = unsafe { UnhookWinEvent(h) };
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("child") => return child(a[1].parse().unwrap(), a[2] == "true", a[3] == "true"),
        Some("watch") => return watch(&a[1]),
        _ => {}
    }
    unsafe {
        let name = format!("ShelliteOpenEffect{}", std::process::id());
        let desk = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).expect("desktop");
        let out = std::env::temp_dir().join(format!("{name}.txt"));
        let exe = std::env::current_exe().unwrap();
        let mut line: Vec<u16> = format!("\"{}\" watch \"{}\"", exe.display(), out.display()).encode_utf16().chain([0]).collect();
        let mut on: Vec<u16> = format!("WinSta0\\{name}").encode_utf16().chain([0]).collect();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(on.as_mut_ptr()), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &si, &mut pi).expect("start");
        if WaitForSingleObject(pi.hProcess, 180_000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(pi.hProcess, 1);
            println!("gave up");
        }
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
        println!("{}", std::fs::read_to_string(&out).unwrap_or_default());
        let _ = std::fs::remove_file(out);
        let _ = CloseDesktop(desk);
    }
}
