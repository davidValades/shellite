//! Takes the picture of a program's window on a desktop of its own, so that nothing else can be in it.
//!
//!     cargo run -p smooth-platform --example shoot -- out.png 1200x760 6 [click=x,y …] -- program.exe arguments
use smooth_platform::util::{hwnd, id, text};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);
const NAME: &str = "ShelliteShoot";

unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        if IsWindowVisible(h).as_bool() && r.right - r.left > 300 && r.bottom - r.top > 200 {
            (*(l.0 as *mut Vec<isize>)).push(id(h));
        }
    }
    true.into()
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cut = args.iter().position(|a| a == "--").expect("-- program");
    let (w, h) = args[1].split_once('x').map(|(w, h)| (w.parse::<i32>().unwrap(), h.parse::<i32>().unwrap())).unwrap();
    let wait = Duration::from_secs(args[2].parse().unwrap());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let desk = CreateDesktopW(&HSTRING::from(NAME), None, None, Default::default(), 0x01FF, None).expect("desktop");
        SetThreadDesktop(desk).expect("thread");
        let mut line: Vec<u16> = args[cut + 1..].iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(" ").encode_utf16().chain([0]).collect();
        let mut name: Vec<u16> = format!("WinSta0\\{NAME}").encode_utf16().chain([0]).collect();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_mut_ptr()), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, Default::default(), None, None, &si, &mut pi).expect("start");
        std::thread::sleep(wait);
        let mut all: Vec<isize> = vec![];
        let _ = EnumDesktopWindows(Some(desk), Some(each), LPARAM(&mut all as *mut _ as isize));
        for a in &all {
            let mut c = [0u16; 128];
            GetClassNameW(hwnd(*a), &mut c);
            let mut t = [0u16; 128];
            GetWindowTextW(hwnd(*a), &mut t);
            println!("{} «{}»", text(&c), text(&t));
        }
        let Some(first) = all.first().map(|a| hwnd(*a)) else { return println!("no window") };
        let _ = SetWindowPos(first, None, 40, 40, w, h, SWP_NOZORDER);
        std::thread::sleep(Duration::from_secs(2));
        for p in args[3..cut].iter().filter_map(|a| a.strip_prefix("click=")) {
            let (x, y) = p.split_once(',').map(|(x, y)| (x.parse::<i32>().unwrap(), y.parse::<i32>().unwrap())).unwrap();
            // Counted from the corner of the picture. The part of the window that lies there gets it.
            let mut at = POINT { x: x + 40, y: y + 40 };
            let mut to = first;
            loop {
                let mut p = at;
                let _ = ScreenToClient(to, &mut p);
                let next = ChildWindowFromPointEx(to, p, CWP_SKIPINVISIBLE);
                if next.is_invalid() || next == to {
                    at = p;
                    break;
                }
                to = next;
            }
            let at = LPARAM((at.y << 16 | at.x) as isize);
            for (m, k) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
                let _ = PostMessageW(Some(to), m, WPARAM(k), at);
                std::thread::sleep(Duration::from_millis(120));
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(first, &mut r);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, r.right - r.left, r.bottom - r.top);
        let old = SelectObject(dc, b.into());
        let ok = PrintWindow(first, dc, 2).as_bool();
        SelectObject(dc, old);
        let saved = smooth_platform::image::from_hbitmap(b).map(|p| smooth_platform::image::save_png(std::path::Path::new(&args[0]), &p).is_ok());
        println!("picture {ok} {saved:?}");
        for a in all {
            let _ = PostMessageW(Some(hwnd(a)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        std::thread::sleep(Duration::from_secs(1));
        let _ = TerminateProcess(pi.hProcess, 0);
    }
}
