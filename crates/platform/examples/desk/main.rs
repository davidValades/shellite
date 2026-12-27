//! The icons of the desktop in a window of their own, with their menus: nothing of the desktop in use is touched, but what is
//! deleted there is deleted.
//!
//!     cargo run -p smooth-platform --example desk
//!     cargo run -p smooth-platform --example desk -- pictures C:\folder     on a desktop nobody sees, a picture of each menu
//!     cargo run -p smooth-platform --example desk -- drop C:\folder         the same for what is dropped, moved, renamed and deleted,
//!                                                                         in a temporary folder that stands in for the desktop
//!     cargo run -p smooth-platform --example desk -- drop-bin C:\folder     dropping on the bin what is too large for it
//!     cargo run -p smooth-platform --example desk -- on C:\folder program …  any program there, with a picture of each window it opens;
//!                                                                         none with - for the folder, so nothing holds the program up
mod tries;
use shellite_look::{ask, Look};
use smooth_platform::util::{hwnd, id};
use smooth_platform::{desk_icons::Icons, desk_menu, image};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Console::*;
use windows::Win32::System::Environment::GetCommandLineW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);
const CHOOSE: u32 = WM_APP + 1;
const QUESTION: u32 = WM_APP + 2;
const RENAME: u32 = WM_APP + 3;
const LOOK: &str = "light=0\nopacity=100\nbg=131419\nline=2a2b32\nhover=2a2b32\nactive=35363d\naccent=7aa2f7\ntext=f1f2f6\ndim=a5a8b4\n";

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}
unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
    unsafe {
        if IsWindowVisible(h).as_bool() {
            (*(l.0 as *mut Vec<isize>)).push(id(h));
        }
    }
    true.into()
}
unsafe fn shoot(h: HWND, to: &std::path::Path) {
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, r.right - r.left, r.bottom - r.top);
        let old = SelectObject(dc, b.into());
        let _ = PrintWindow(h, dc, 2);
        SelectObject(dc, old);
        let mut c = [0u16; 64];
        GetClassNameW(h, &mut c);
        let ok = image::from_hbitmap(b).map(|p| image::save_png(to, &p).is_ok());
        println!("{} {:?} {}x{} {ok:?}", to.display(), smooth_platform::util::text(&c), r.right - r.left, r.bottom - r.top);
    }
}

/// The same once more, on that desktop from the start. It is not enough to send one thread there: the questions come from others,
/// and those would begin on the desktop in use.
unsafe fn again(other: Option<String>) -> i32 {
    unsafe {
        std::env::set_var("SHELLITE_HIDDEN", "1");
        let line = other.map_or_else(|| GetCommandLineW().as_wide().to_vec(), |l| l.encode_utf16().collect());
        let mut line: Vec<u16> = line.into_iter().chain([0]).collect();
        let mut name: Vec<u16> = "ShelliteDesk\0".encode_utf16().collect();
        let std = |n| GetStdHandle(n).unwrap_or_default();
        let how = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(name.as_mut_ptr()),
            dwFlags: STARTF_USESTDHANDLES,
            hStdInput: std(STD_INPUT_HANDLE),
            hStdOutput: std(STD_OUTPUT_HANDLE),
            hStdError: std(STD_ERROR_HANDLE),
            ..Default::default()
        };
        let mut p = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, true, CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS, None, None, &how, &mut p).expect("process");
        let mut code = 1;
        if WaitForSingleObject(p.hProcess, 280_000) != WAIT_OBJECT_0 {
            println!("BAD  it hangs");
            let _ = TerminateProcess(p.hProcess, 1);
        }
        let _ = GetExitCodeProcess(p.hProcess, &mut code);
        code as i32
    }
}

/// A picture of each window that opens on that desktop, a moment later and again when its name changes.
fn watch(desk: isize, dir: std::path::PathBuf) {
    std::thread::spawn(move || unsafe {
        let _ = OleInitialize(None); // for the pictures
        let mut seen: Vec<(isize, String, u32)> = vec![];
        loop {
            let mut all: Vec<isize> = vec![];
            let _ = EnumDesktopWindows(Some(HDESK(hwnd(desk).0)), Some(each), LPARAM(&mut all as *mut _ as isize));
            for w in all {
                let (mut t, mut c) = ([0u16; 300], [0u16; 64]);
                InternalGetWindowText(hwnd(w), &mut t);
                GetClassNameW(hwnd(w), &mut c);
                let (t, c) = (smooth_platform::util::text(&t), smooth_platform::util::text(&c));
                if c.contains("Shadow") || c.starts_with("UAC") || c == "PseudoConsoleWindow" {
                    continue;
                }
                let n = seen.iter().position(|s| s.0 == w && s.1 == t).unwrap_or_else(|| {
                    println!("window {}: {c} {t:?}", seen.len());
                    seen.push((w, t, 0));
                    seen.len() - 1
                });
                seen[n].2 += 1;
                if seen[n].2 == 3 {
                    shoot(hwnd(w), &dir.join(format!("{n}-{}.png", c.trim_start_matches('#'))));
                }
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    });
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let drop = args.first().is_some_and(|a| a.starts_with("drop"));
    let pictures = (drop || args.first().is_some_and(|a| a == "pictures" || a == "on")).then(|| std::path::PathBuf::from(&args[1]));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let desk = pictures.as_ref().map(|_| {
            let d = CreateDesktopW(w!("ShelliteDesk"), None, None, Default::default(), 0x01FF, None).expect("desktop");
            if std::env::var_os("SHELLITE_HIDDEN").is_none() {
                let on = args[0] == "on";
                if on && args[1] != "-" {
                    watch(id(HWND(d.0)), std::path::PathBuf::from(&args[1]));
                }
                // The rest as it was given, with its quotes.
                let quoted: Vec<String> = args.iter().skip(2).map(|a| if a.is_empty() || a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect();
                std::process::exit(again(on.then(|| quoted.join(" "))));
            }
            id(HWND(d.0))
        });
        let _ = OleInitialize(None);
        if std::env::args().any(|a| a == "es") {
            smooth_core::i18n::set_language("es");
        }
        desk_menu::dress("Segoe UI Variable Text", Some(LOOK));
        if let (true, Some(dir)) = (drop, &pictures) {
            return tries::run(dir.clone(), args[0] == "drop-bin");
        }
        let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("DeskTry"), hbrBackground: CreateSolidBrush(COLORREF(0x503020)), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(Default::default(), w!("DeskTry"), w!("Desk"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 900, 700, None, None, None, None).expect("window");
        let icons = Icons::new(h).expect("icons");
        desk_menu::begin(&icons);
        if let (Some(dir), Some(desk)) = (pictures, desk) {
            let (view, main) = (id(icons.window), id(h));
            std::thread::spawn(move || {
                let _ = SetThreadDesktop(HDESK(hwnd(desk).0));
                let list = FindWindowExW(Some(hwnd(view)), None, w!("SysListView32"), None).expect("list");
                std::thread::sleep(Duration::from_secs(3));
                let look = |name: &str| {
                    std::thread::sleep(Duration::from_millis(2500));
                    let mut all: Vec<isize> = vec![];
                    let _ = EnumDesktopWindows(Some(HDESK(hwnd(desk).0)), Some(each), LPARAM(&mut all as *mut _ as isize));
                    for (n, w) in all.iter().filter(|w| **w != main).enumerate() {
                        shoot(hwnd(*w), &dir.join(format!("{name}-{n}.png")));
                    }
                };
                let away = || {
                    let _ = PostMessageW(Some(hwnd(view)), WM_CANCELMODE, WPARAM(0), LPARAM(0));
                    std::thread::sleep(Duration::from_millis(700));
                };
                let menu = |at: isize| {
                    let _ = PostMessageW(Some(hwnd(view)), WM_CONTEXTMENU, WPARAM(id(list) as usize), LPARAM(at));
                };
                // Nothing is selected: the menu of the desktop itself.
                menu(300 << 16 | 500);
                look("desktop");
                away();
                // Ctrl+A would need the focus, which a desktop nobody sees does not give: choose the first one by its number.
                let _ = PostMessageW(Some(hwnd(main)), CHOOSE, WPARAM(0), LPARAM(0));
                std::thread::sleep(Duration::from_millis(800));
                menu(300 << 16 | 500);
                look("icon");
                away();
                let _ = PostMessageW(Some(hwnd(main)), RENAME, WPARAM(0), LPARAM(0));
                std::thread::sleep(Duration::from_millis(800));
                let edit = FindWindowExW(Some(list), None, w!("Edit"), None).unwrap_or_default();
                println!("box for the name: {}", IsWindowVisible(edit).as_bool());
                shoot(edit, &dir.join("name.png"));
                let _ = PostMessageW(Some(edit), WM_KEYDOWN, WPARAM(0x1B), LPARAM(0));
                std::thread::sleep(Duration::from_millis(500));
                let _ = PostMessageW(Some(hwnd(main)), QUESTION, WPARAM(0), LPARAM(0));
                look("question");
                if let Ok(q) = FindWindowW(w!("ShelliteAsk"), None) {
                    let _ = PostMessageW(Some(q), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                let _ = PostMessageW(Some(hwnd(main)), WM_CLOSE, WPARAM(0), LPARAM(0));
                std::thread::sleep(Duration::from_secs(1));
                std::process::exit(0);
            });
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == CHOOSE {
                println!("chosen {:?}", icons.choose(0));
                continue;
            }
            if m.message == RENAME {
                println!("rename {:?}", desk_menu::rename(&icons));
                continue;
            }
            if m.message == QUESTION {
                // Made up: the real bin may be empty.
                let a = ask::Ask {
                    head: "¿Vaciar la papelera?",
                    text: "12 elementos, 3,4 GB. No se puede deshacer.",
                    glyph: Some('\u{E74D}'),
                    grave: true,
                    buttons: &[("Vaciar", ask::Kind::Danger), ("Cancelar", ask::Kind::Normal)],
                    first: 1,
                    ..Default::default()
                };
                println!("{:?}", ask::ask(0, Look::parse(LOOK).unwrap(), "Segoe UI Variable Text", &a));
                continue;
            }
            if icons.takes(&m) {
                continue;
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
