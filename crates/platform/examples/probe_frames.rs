//! Which parts of the frame Windows draws can be changed for a window of another program, and does it last?
//! Everything happens on a desktop of its own that nobody sees, with windows made here and programs named on the command line.
//!
//!     cargo run --locked -p smooth-platform --example probe_frames -- [<name>=<program.exe and its arguments>] …
//!
//! A program that is packaged, such as one from the Store, must not be given: it would open in the session in use.
//! What cannot be answered here is how it looks: the window manager does not draw a desktop that is not on screen.
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::AsRawHandle;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);

/// 0x00BBGGRR, so that a mix-up of the two ends would show.
const RED: u32 = 0x0020_10e0;
const GREEN: u32 = 0x0010_c030;
const ALL: [(&str, DWMWINDOWATTRIBUTE, u32, u32); 6] = [
    ("border", DWMWA_BORDER_COLOR, RED, DWMWA_COLOR_DEFAULT),
    ("corners", DWMWA_WINDOW_CORNER_PREFERENCE, 3, 0),
    ("caption", DWMWA_CAPTION_COLOR, RED, DWMWA_COLOR_DEFAULT),
    ("text", DWMWA_TEXT_COLOR, GREEN, DWMWA_COLOR_DEFAULT),
    ("dark", DWMWA_USE_IMMERSIVE_DARK_MODE, 1, 0),
    ("backdrop", DWMWA_SYSTEMBACKDROP_TYPE, 2, 0),
];

fn said(r: Result<()>) -> String {
    r.map_or_else(|e| format!("{:#010x}", e.code().0), |_| "ok".into())
}
fn set(h: HWND, a: DWMWINDOWATTRIBUTE, v: u32) -> String {
    said(unsafe { DwmSetWindowAttribute(h, a, &v as *const _ as _, 4) })
}
fn get(h: HWND, a: DWMWINDOWATTRIBUTE) -> String {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h, a, &mut v as *mut _ as _, 4) }.map_or_else(|e| format!("{:#010x}", e.code().0), |_| format!("reads {v:#x}"))
}
fn pump(time: Duration) {
    let end = Instant::now() + time;
    let mut m = MSG::default();
    while Instant::now() < end {
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&m) };
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
/// The frame as Windows hands it out: the middle of the caption, and how many pixels have exactly one of our two colours.
fn pixels(h: HWND) -> String {
    picture(h, None)
}
fn picture(h: HWND, save: Option<&str>) -> String {
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        if r.right - r.left < 20 || r.bottom - r.top < 20 {
            return "gone".into();
        }
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let (w, t) = (r.right - r.left, r.bottom - r.top);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -t, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let b = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let old = SelectObject(dc, b.into());
        let ok = PrintWindow(h, dc, 2).as_bool();
        let swapped = |c: u32| (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff;
        let all = std::slice::from_raw_parts(bits as *const u32, (w * t) as usize);
        let count = |c: u32| all.iter().filter(|p| **p & 0xff_ffff == swapped(c)).count();
        let out = format!("{}caption {:06x}, {} px red, {} px green", if ok { "" } else { "no picture, " }, swapped(all[(14 * w + w / 2) as usize] & 0xff_ffff), count(RED), count(GREEN));
        SelectObject(dc, old);
        // Only when asked for: SHELLITE_FRAMES names a folder.
        if let (Some(name), Some(dir)) = (save, std::env::var_os("SHELLITE_FRAMES")) {
            if let Some(p) = smooth_platform::image::from_hbitmap(b) {
                let _ = smooth_platform::image::save_png(&std::path::Path::new(&dir).join(format!("{name}.png")), &p);
            }
        }
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        // A frame drawn by the program itself: everything belongs to its contents.
        if m == WM_NCCALCSIZE && w.0 != 0 && GetWindowLongPtrW(h, GWLP_USERDATA) == 1 {
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}
/// The other program.
fn child(kind: &str) {
    unsafe {
        let hi: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        let class = w!("Shellite.FrameProbe");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: class, ..Default::default() });
        let style = match kind {
            "dialog" => WS_POPUP | WS_CAPTION | WS_SYSMENU,
            "popup" => WS_POPUP,
            _ => WS_OVERLAPPEDWINDOW,
        };
        let ex = if kind == "dialog" { WS_EX_DLGMODALFRAME } else { Default::default() };
        let h = CreateWindowExW(ex, class, w!("Probe"), style, 100, 100, 640, 420, None, None, Some(hi), None).unwrap();
        if kind == "own frame" {
            SetWindowLongPtrW(h, GWLP_USERDATA, 1);
            SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER).unwrap();
        }
        if kind == "own colours" {
            set(h, DWMWA_BORDER_COLOR, GREEN);
            set(h, DWMWA_CAPTION_COLOR, GREEN);
            set(h, DWMWA_WINDOW_CORNER_PREFERENCE, 1);
        }
        let _ = ShowWindow(h, SW_SHOW);
        println!("{} own read-back: {} / {} / {}", h.0 as isize, get(h, DWMWA_BORDER_COLOR), get(h, DWMWA_CAPTION_COLOR), get(h, DWMWA_WINDOW_CORNER_PREFERENCE));
        let _ = std::io::stdout().flush();
        pump(Duration::from_secs(20));
    }
}

fn tops() -> Vec<HWND> {
    unsafe extern "system" fn f(h: HWND, l: LPARAM) -> BOOL {
        unsafe { &mut *(l.0 as *mut Vec<HWND>) }.push(h);
        true.into()
    }
    let mut v: Vec<HWND> = vec![];
    unsafe {
        let d = GetThreadDesktop(GetCurrentThreadId()).unwrap();
        let _ = EnumDesktopWindows(Some(d), Some(f), LPARAM(&mut v as *mut _ as isize));
    }
    v
}
fn about(h: HWND) -> String {
    let mut n = [0u16; 128];
    let c = unsafe { GetClassNameW(h, &mut n) } as usize;
    let (s, x) = unsafe { (GetWindowLongW(h, GWL_STYLE) as u32, GetWindowLongW(h, GWL_EXSTYLE) as u32) };
    format!("{} style {s:#010x} ex {x:#010x} caption {}", String::from_utf16_lossy(&n[..c]), s & WS_CAPTION.0 == WS_CAPTION.0)
}

fn examine(f: &mut impl Write, kind: &str, h: HWND) {
    let mut line = |t: String| writeln!(f, "    {t}").unwrap();
    line(about(h));
    line(format!("untouched: {}", picture(h, Some(&format!("{kind}-0")))));
    for (a, v, back) in [(DWMWA_CAPTION_COLOR, 0x0060_4010, DWMWA_COLOR_DEFAULT), (DWMWA_TEXT_COLOR, GREEN, DWMWA_COLOR_DEFAULT)] {
        set(h, a, v);
        pump(Duration::from_millis(100));
        line(format!("dark title, then text too: {}", picture(h, Some(&format!("{kind}-{}", if a == DWMWA_TEXT_COLOR { 2 } else { 1 })))));
        if a == DWMWA_TEXT_COLOR {
            set(h, DWMWA_CAPTION_COLOR, back);
            set(h, a, back);
        }
    }
    for (name, a, v, back) in ALL {
        let before = get(h, a);
        let t = Instant::now();
        let r = set(h, a, v);
        let took = t.elapsed().as_micros();
        pump(Duration::from_millis(60));
        let (after, seen) = (get(h, a), pixels(h));
        let all = format!("{name:<9} set {r} in {took} us | before {before} | after {after} | {seen}");
        let b = set(h, a, back);
        line(format!("{all} | back {b}, {}", get(h, a)));
    }
    // And whether it lasts.
    for (_, a, v, _) in ALL {
        set(h, a, v);
    }
    let now = |h| ALL.iter().filter(|a| !get(h, a.1).starts_with("0x")).map(|(n, a, ..)| format!("{n} {}", get(h, *a))).collect::<Vec<_>>().join(", ");
    line(format!("all set: {} | {}", now(h), pixels(h)));
    unsafe {
        let mut ask = |what: &str, m: u32, w: usize| {
            let _ = SendMessageTimeoutW(h, m, WPARAM(w), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
            pump(Duration::from_millis(80));
            line(format!("{what}: {} | {}", now(h), pixels(h)));
        };
        ask("frame inactive", WM_NCACTIVATE, 0);
        ask("frame active", WM_NCACTIVATE, 1);
        ask("theme changed", WM_THEMECHANGED, 0);
        let area: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
        // WM_SETTINGCHANGE carries a pointer, which Windows copies for this message only when it is sent.
        let _ = SendMessageTimeoutW(h, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.as_ptr() as isize), SMTO_ABORTIFHUNG, 1000, None);
        pump(Duration::from_millis(80));
        line(format!("colours changed: {} | {}", now(h), pixels(h)));
        for (what, how) in [("maximised", SW_MAXIMIZE), ("minimised", SW_MINIMIZE), ("restored", SW_RESTORE)] {
            let _ = ShowWindowAsync(h, how);
            pump(Duration::from_millis(400));
            line(format!("{what}: {} | {}", now(h), pixels(h)));
        }
    }
    for (_, a, _, back) in ALL {
        set(h, a, back);
    }
}

fn watch(out: &str, programs: &[String]) {
    let mut f = std::fs::File::create(out).unwrap();
    let me = std::env::current_exe().unwrap();
    // Saving a picture needs COM.
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
    for kind in ["classic", "own colours", "own frame", "dialog", "popup"] {
        let mut p = Command::new(&me).args(["child", kind]).stdout(Stdio::piped()).spawn().unwrap();
        let mut text = String::new();
        BufReader::new(p.stdout.take().unwrap()).read_line(&mut text).unwrap();
        writeln!(f, "{kind}: {}", text.trim()).unwrap();
        let h = HWND(text.split_whitespace().next().unwrap().parse::<isize>().unwrap() as _);
        pump(Duration::from_millis(200));
        examine(&mut f, kind, h);
        if kind == "classic" {
            writeln!(f, "    from a process with lower rights: {}", lower(&me, h)).unwrap();
        }
        let _ = p.kill();
        let _ = p.wait();
    }
    for p in programs {
        let (name, line) = p.split_once('=').unwrap();
        let old: HashSet<isize> = tops().iter().map(|h| h.0 as isize).collect();
        let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
        unsafe {
            // One job for all its processes, so that none is left.
            let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
            let mut pi = PROCESS_INFORMATION::default();
            if let Err(e) = CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, Default::default(), None, None, &si, &mut pi) {
                writeln!(f, "{name}: {e}").unwrap();
                continue;
            }
            let big = |h: &HWND| {
                let mut r = RECT::default();
                let _ = GetWindowRect(*h, &mut r);
                !old.contains(&(h.0 as isize)) && IsWindowVisible(*h).as_bool() && r.right - r.left > 150 && r.bottom - r.top > 100
            };
            let since = Instant::now();
            let found = loop {
                pump(Duration::from_millis(200));
                if let Some(h) = tops().into_iter().find(big) {
                    break Some(h);
                }
                if since.elapsed() > Duration::from_secs(20) {
                    break None;
                }
            };
            writeln!(f, "{name}:").unwrap();
            match found {
                Some(_) => {
                    // Some show a window for the moment until the real one is there.
                    pump(Duration::from_secs(4));
                    let Some(h) = tops().into_iter().find(big) else { continue };
                    examine(&mut f, name, h);
                }
                None => writeln!(f, "    no window on this desktop").unwrap(),
            }
            for h in tops().into_iter().filter(|h| !old.contains(&(h.0 as isize))) {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            if WaitForSingleObject(pi.hProcess, 4000) != WAIT_OBJECT_0 {
                let _ = TerminateProcess(pi.hProcess, 0);
            }
            let _ = (CloseHandle(pi.hProcess), CloseHandle(pi.hThread));
        }
    }
}

/// The same relation as ours to a program that runs as administrator: one with low integrity asks for a window of ours.
fn lower(me: &std::path::Path, h: HWND) -> String {
    unsafe {
        let mut own = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut own).unwrap();
        let mut low = HANDLE::default();
        DuplicateTokenEx(own, TOKEN_ALL_ACCESS, None, SecurityImpersonation, TokenPrimary, &mut low).unwrap();
        let mut sid = PSID::default();
        ConvertStringSidToSidW(w!("S-1-16-4096"), &mut sid).unwrap();
        let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: 0x20 } };
        SetTokenInformation(low, TokenIntegrityLevel, &label as *const _ as _, size_of_val(&label) as u32 + GetLengthSid(sid)).unwrap();
        let path = std::env::temp_dir().join(format!("shellite-frames-{}.txt", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        let o = HANDLE(file.as_raw_handle());
        SetHandleInformation(o, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
        let mut line: Vec<u16> = format!("\"{}\" ask {}", me.display(), h.0 as isize).encode_utf16().chain([0]).collect();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, dwFlags: STARTF_USESTDHANDLES, hStdOutput: o, hStdError: o, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        if let Err(e) = CreateProcessAsUserW(Some(low), None, Some(PWSTR(line.as_mut_ptr())), None, None, true, CREATE_NO_WINDOW, None, None, &si, &mut pi) {
            return format!("not started: {e}");
        }
        WaitForSingleObject(pi.hProcess, 10_000);
        let mut code = 0;
        let _ = GetExitCodeProcess(pi.hProcess, &mut code);
        drop(file);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_file(path);
        format!("exit {code:#x}; {}", text.trim())
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("child") => return child(&a[1]),
        Some("watch") => return watch(&a[1], &a[2..]),
        Some("ask") => {
            let h = HWND(a[1].parse::<isize>().unwrap() as _);
            let prop = said(unsafe { SetPropW(h, w!("Shellite.Probe"), Some(HANDLE(1 as _))) });
            return println!("{}, mark {prop}", ALL.iter().map(|(n, at, v, _)| format!("{n} {}", set(h, *at, *v))).collect::<Vec<_>>().join(", "));
        }
        _ => {}
    }
    unsafe {
        let name = format!("ShelliteFrames{}", std::process::id());
        // Open to low integrity as well, as the desktop in use is.
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:(A;;GA;;;WD)S:(ML;;NW;;;LW)"), 1, &mut sd, None).unwrap();
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let desk = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, Some(&sa)).expect("desktop");
        let out = std::env::temp_dir().join(format!("{name}.txt"));
        let exe = std::env::current_exe().unwrap();
        let more: String = a.iter().map(|p| format!(" \"{}\"", p.replace('"', "\\\""))).collect();
        let mut line: Vec<u16> = format!("\"{}\" watch \"{}\"{more}", exe.display(), out.display()).encode_utf16().chain([0]).collect();
        let mut on: Vec<u16> = format!("WinSta0\\{name}").encode_utf16().chain([0]).collect();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(on.as_mut_ptr()), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &si, &mut pi).expect("start");
        if WaitForSingleObject(pi.hProcess, 150_000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(pi.hProcess, 1);
            println!("gave up");
        }
        let _ = (CloseHandle(pi.hThread), CloseHandle(pi.hProcess));
        println!("{}", std::fs::read_to_string(&out).unwrap_or_default());
        let _ = std::fs::remove_file(out);
        let _ = CloseDesktop(desk);
    }
}
