//! Runs `smooth --shell` on a desktop of its own that nobody sees, where there is no Explorer. The desktop in use is not
//! touched: windows, keys and messages of one desktop do not reach another.
//!
//!     cargo run -p smooth-platform --example isolated -- target\fast\smooth.exe
use smooth_platform::util::{hwnd, id, text};
use smooth_platform::wins::{snap, Arrow};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const NAME: &str = "SmoothCheck";

fn start(exe: &str, args: &str) -> PROCESS_INFORMATION {
    let mut line: Vec<u16> = format!("\"{exe}\" {args}").encode_utf16().chain([0]).collect();
    let mut desk: Vec<u16> = format!("WinSta0\\{NAME}").encode_utf16().chain([0]).collect();
    let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desk.as_mut_ptr()), ..Default::default() };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe { CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, Default::default(), None, None, &si, &mut pi).expect("start") };
    pi
}
fn code(p: &PROCESS_INFORMATION, secs: u32) -> Option<u32> {
    unsafe {
        let mut c = 0;
        (WaitForSingleObject(p.hProcess, secs * 1000) == WAIT_OBJECT_0 && GetExitCodeProcess(p.hProcess, &mut c).is_ok()).then_some(c)
    }
}
fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}
fn private(pid: u32) -> f64 {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return -1.0 };
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        let _ = GetProcessMemoryInfo(p, &mut m as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
        let _ = CloseHandle(p);
        m.PrivateUsage as f64 / 1048576.0
    }
}
unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
    unsafe { (*(l.0 as *mut Vec<isize>)).push(id(h)) };
    true.into()
}
/// The process that is the shell there.
fn look(d: HDESK, all: bool) -> u32 {
    let mut v: Vec<isize> = vec![];
    unsafe {
        let _ = EnumDesktopWindows(Some(d), Some(add), LPARAM(&mut v as *mut _ as isize));
        let shell = GetShellWindow();
        println!("  shell window {:?}, process {}, {:.1} MB private", shell.0, pid(shell), private(pid(shell)));
        for h in v.into_iter().map(hwnd).filter(|_| all) {
            let mut c = [0u16; 128];
            GetClassNameW(h, &mut c);
            let mut r = RECT::default();
            let _ = GetWindowRect(h, &mut r);
            if IsWindowVisible(h).as_bool() || text(&c).contains("Tray") {
                println!("  {} {} visible={} [{},{},{},{}]", pid(h), text(&c), IsWindowVisible(h).as_bool(), r.left, r.top, r.right, r.bottom);
            }
        }
        pid(shell)
    }
}

windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);

/// The icons, and what the desktop looks like.
fn desktop(picture: &std::path::Path) {
    unsafe {
        let d = GetShellWindow();
        let view = FindWindowExW(Some(d), None, w!("SHELLDLL_DefView"), None).unwrap_or_default();
        let list = FindWindowExW(Some(view), None, w!("SysListView32"), None).unwrap_or_default();
        const LVM_GETITEMCOUNT: u32 = 0x1004;
        println!("  icons: view {:?}, {} of them", view.0, SendMessageW(list, LVM_GETITEMCOUNT, None, None).0);
        let mut r = RECT::default();
        let _ = GetClientRect(d, &mut r);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, r.right, r.bottom);
        let old = SelectObject(dc, b.into());
        let ok = PrintWindow(d, dc, 2).as_bool();
        SelectObject(dc, old);
        let saved = smooth_platform::image::from_hbitmap(b).map(|p| smooth_platform::image::save_png(picture, &p).is_ok());
        println!("  picture: {ok} {saved:?}");
        let _ = (DeleteObject(b.into()), DeleteDC(dc), ReleaseDC(None, screen));
    }
}
/// A program that shows its progress on the taskbar, which some do not survive without one.
const PROGRAM: &str = r#"
param($out)
try {
  Add-Type -AssemblyName PresentationFramework
  $w = New-Object Windows.Window
  $w.Title = 'SmoothCheckWindow'; $w.Width = 600; $w.Height = 400
  $w.TaskbarItemInfo = New-Object Windows.Shell.TaskbarItemInfo
  $w.TaskbarItemInfo.ProgressState = 'Normal'; $w.TaskbarItemInfo.ProgressValue = 0.5
  $t = New-Object Windows.Threading.DispatcherTimer
  $t.Interval = [TimeSpan]::FromSeconds(14); $t.Add_Tick({ $w.Close() }); $t.Start()
  [void]$w.ShowDialog()
  'fine' | Set-Content $out
} catch { $_.Exception.ToString() | Set-Content $out }
"#;
fn program(home: &std::path::Path) {
    let (script, out) = (home.join("program.ps1"), home.join("program.txt"));
    let _ = std::fs::write(&script, PROGRAM);
    let ps = format!(r"{}\System32\WindowsPowerShell\v1.0\powershell.exe", std::env::var("SystemRoot").unwrap());
    let p = start(&ps, &format!("-NoProfile -Sta -WindowStyle Hidden -ExecutionPolicy Bypass -File \"{}\" \"{}\"", script.display(), out.display()));
    std::thread::sleep(Duration::from_secs(7));
    unsafe {
        match FindWindowW(None, w!("SmoothCheckWindow")) {
            Ok(h) => {
                let wait = || std::thread::sleep(Duration::from_millis(900));
                let bounds = || {
                    let mut q = RECT::default();
                    let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32);
                    (q.left, q.top, q.right, q.bottom)
                };
                println!("  window at {:?}", bounds());
                for a in [Arrow::Left, Arrow::Right, Arrow::Up, Arrow::Left, Arrow::Up, Arrow::Down, Arrow::Down] {
                    snap(id(h), a);
                    wait();
                    println!("  {a:?}: {:?} maximised={} minimised={}", bounds(), IsZoomed(h).as_bool(), IsIconic(h).as_bool());
                }
            }
            Err(_) => println!("  no window"),
        }
    }
    println!("  ended {:?}: {}", code(&p, 15), std::fs::read_to_string(out).unwrap_or_default().trim());
}

fn main() {
    let exe = std::env::args().nth(1).expect("path of smooth.exe");
    let exe = std::fs::canonicalize(exe).unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let home = std::env::temp_dir().join("smooth-isolated");
    let _ = std::fs::remove_dir_all(&home);
    std::env::set_var("SMOOTH_HOME", &home);
    std::env::set_var("SMOOTH_TEST", "1");
    let pause = |s| std::thread::sleep(Duration::from_secs(s));
    std::thread::spawn(move || unsafe {
        let d = CreateDesktopW(&HSTRING::from(NAME), None, None, Default::default(), GENERIC_ALL.0, None).expect("desktop");
        SetThreadDesktop(d).expect("thread");
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        assert!(GetShellWindow().is_invalid(), "there is no shell here yet");
        println!("start");
        let watch = start(&exe, "--shell");
        pause(6);
        let first = look(d, true);
        desktop(std::path::Path::new("isolated.png"));
        println!("a program");
        program(&home);
        println!("  now {:.1} MB private", private(first));
        println!("a second one: exit code {:?}", code(&start(&exe, "--shell"), 5));
        println!("after a crash");
        if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, first) {
            let _ = TerminateProcess(p, 0xC000_0005);
        }
        pause(5);
        let second = look(d, false);
        println!("  came back: {}", second != 0 && second != first);
        println!("quit: {:?}", code(&start(&exe, "--quit"), 15));
        let end = code(&watch, 15);
        println!("the one who watches ended: {end:?}");
        if end.is_none() {
            let _ = TerminateProcess(watch.hProcess, 1);
            for p in [first, second] {
                if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, p) {
                    let _ = TerminateProcess(p, 1);
                }
            }
        }
        if let Ok(t) = std::fs::read_to_string(home.join("crash.txt")) {
            println!("crash.txt: {t}");
        }
        let _ = std::fs::remove_dir_all(&home);
    })
    .join()
    .unwrap();
}
