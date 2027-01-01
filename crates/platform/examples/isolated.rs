//! Runs `smooth --shell` on a desktop of its own that nobody sees, where there is no Explorer. The desktop in use is not
//! touched: windows, keys and messages of one desktop do not reach another.
//!
//!     cargo run -p smooth-platform --example isolated -- target\fast\shellite.exe
//!
//! --recovery blocks the private UI thread before --quit. --recovery-start blocks it during startup.
//! --display-trial ends programs that have left a note of a trial of the screens, and looks whether the guard and the
//! supervisor notice. The screens themselves are left alone.
//! --native uses Shellite's own view of the files with large icons and takes a picture of it.
//! With `--folders` after it, other programs open folders there as well. For that, folders belong to `shellite-files.exe` in
//! all of the user's session until the check is over.
use smooth_core::tiles::Arrow;
use smooth_platform::tiles::snap;
use smooth_platform::util::{hwnd, id, text};
use smooth_platform::wins::throw;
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
        // It may be caught between the picture and the icons, and then the icons are missing in it.
        shoot(d, picture);
    }
}
fn shoot(d: HWND, picture: &std::path::Path) {
    unsafe {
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
/// Move the shortcut to a folder and see that it is remembered. Then open it, this computer and the recycle bin.
fn icons(home: &std::path::Path) {
    use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
    use windows::Win32::System::Memory::*;
    use windows::Win32::UI::Controls::*;
    unsafe {
        let view = FindWindowExW(Some(GetShellWindow()), None, w!("SHELLDLL_DefView"), None).unwrap_or_default();
        let list = FindWindowExW(Some(view), None, w!("SysListView32"), None).unwrap_or_default();
        let theirs = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_WRITE, false, pid(list)).expect("process");
        // What a message points to has to be in the process that gets it.
        let room = VirtualAllocEx(theirs, None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        let put = |at: usize, p: *const core::ffi::c_void, n: usize| WriteProcessMemory(theirs, room.byte_add(at), p, n, None).expect("write");
        let find = |name: &str| {
            let n: Vec<u16> = name.encode_utf16().chain([0]).collect();
            put(1024, n.as_ptr() as _, n.len() * 2);
            let f = LVFINDINFOW { flags: LVFI_STRING, psz: PCWSTR(room.byte_add(1024) as _), ..Default::default() };
            put(0, &f as *const _ as _, size_of_val(&f));
            SendMessageW(list, LVM_FINDITEMW, Some(WPARAM(usize::MAX)), Some(LPARAM(room as isize))).0
        };
        let choose = |i: isize| {
            for (i, state) in [(-1, LIST_VIEW_ITEM_STATE_FLAGS(0)), (i, LIST_VIEW_ITEM_STATE_FLAGS(3))] {
                let v = LVITEMW { state, stateMask: LIST_VIEW_ITEM_STATE_FLAGS(3), ..Default::default() };
                put(0, &v as *const _ as _, size_of_val(&v));
                SendMessageW(list, LVM_SETITEMSTATE, Some(WPARAM(i as usize)), Some(LPARAM(room as isize)));
            }
        };
        let kept = || std::fs::read_to_string(home.join("desktop.json")).unwrap_or_default().split_whitespace().collect::<String>();
        std::thread::sleep(Duration::from_secs(8));
        let i = find("Repos");
        println!("  Repos is {i}, remembered so far: {}", kept());
        SendMessageW(list, LVM_SETITEMPOSITION, Some(WPARAM(i as usize)), Some(LPARAM(700 << 16 | 1300)));
        std::thread::sleep(Duration::from_secs(9));
        println!("  moved: {}", kept());
        if i < 0 || !["12", "13"].iter().any(|x| kept().contains(&format!("Repos.lnk\":[{x}"))) {
            return println!("  not the one that was expected, so it stays closed");
        }
        for (i, picture) in [(i, "isolated-folder.png"), (0, "isolated-computer.png"), (1, "isolated-bin.png")] {
            choose(i);
            for m in [WM_KEYDOWN, WM_KEYUP] {
                let _ = PostMessageW(Some(list), m, WPARAM(0x0D), LPARAM(1));
            }
            std::thread::sleep(Duration::from_secs(4));
            files_shown(picture);
        }
    }
}
/// What Windows starts for a folder.
fn opens(kind: PCWSTR) -> String {
    use windows::Win32::UI::Shell::*;
    let (mut b, mut n) = ([0u16; 600], 600);
    let _ = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_COMMAND, kind, w!("open"), Some(PWSTR(b.as_mut_ptr())), &mut n) };
    text(&b)
}
/// Another program, which is this one again, opens folders. "Show in folder" cannot be seen here: whoever asks for it looks
/// at the windows that the Explorer of the session knows, and it knows none of this desktop.
fn others(exe: &str) {
    use smooth_platform::folders;
    let files = std::path::Path::new(exe).with_file_name("shellite-files.exe");
    println!("  taken over: {}", folders::take_over(&files));
    let all = [w!("Directory"), w!("Drive"), w!("Folder")].map(opens);
    println!("  {all:?}");
    // Otherwise a window would open on the desktop in use.
    if all.iter().all(|c| c.contains("shellite-files.exe")) {
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        for what in [r"C:\Windows\Web", r"C:\"] {
            let p = start(&me, &format!("--open {what}"));
            std::thread::sleep(Duration::from_secs(4));
            files_shown("isolated-open.png");
            println!("  it ended with {:?}", code(&p, 5));
        }
    }
    folders::give_back(&files);
    println!("  given back: {}", opens(w!("Directory")));
}
fn other(what: &str) {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let what = HSTRING::from(what);
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(what.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        std::process::exit(ShellExecuteExW(&mut i).map_or_else(|e| e.code().0, |_| 0));
    }
}
/// The window with a folder in it, which is closed afterwards.
fn files_shown(picture: &str) {
    unsafe {
        match FindWindowW(w!("RustExplorer"), None).or_else(|_| FindWindowW(w!("RxBin"), None)) {
            Ok(h) => {
                let mut t = [0u16; 200];
                GetWindowTextW(h, &mut t);
                println!("  folder window: {:?} visible={} {:.1} MB private", text(&t), IsWindowVisible(h).as_bool(), private(pid(h)));
                shoot(h, std::path::Path::new(picture));
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                std::thread::sleep(Duration::from_secs(2));
                println!("  closed: {}", !IsWindow(Some(h)).as_bool());
            }
            Err(_) => println!("  no folder window"),
        }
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
                throw(id(h), true);
                wait();
                println!("  other screen: {:?}", bounds());
                throw(id(h), true);
                wait();
                println!("  and back: {:?}", bounds());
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

/// The menus and questions of Shellite while desktops change. They belong to a thread that waits for them, as in a real program.
fn menus_and_questions(desk: isize) {
    use shellite_look::{ask, menu, Look};
    use smooth_core::desktops::Command::*;
    use smooth_platform::desktops::{recover, Workspaces};
    use std::sync::mpsc::channel;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    unsafe extern "system" fn owner(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        match m {
            WM_INITMENUPOPUP => menu::opened(HMENU(w.0 as _), Look::default(), "Segoe UI", |_| None),
            WM_EXITMENULOOP => menu::closed(),
            _ => {}
        }
        menu::message(m, w, l).unwrap_or_else(|| unsafe { DefSubclassProc(h, m, w, l) })
    }
    unsafe {
        let shown = |h: isize| IsWindowVisible(hwnd(h)).as_bool();
        let find = |class: PCWSTR| {
            let since = std::time::Instant::now();
            loop {
                if let Some(h) = FindWindowW(class, None).ok().filter(|h| IsWindowVisible(*h).as_bool()) {
                    std::thread::sleep(Duration::from_millis(300)); // until it waits for an answer
                    return id(h);
                }
                assert!(since.elapsed() < Duration::from_secs(10), "it does not open");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let (say, hear) = channel();
        SetThreadDesktop(HDESK(hwnd(desk).0)).unwrap();
        let app = std::thread::spawn(move || {
            SetThreadDesktop(HDESK(hwnd(desk).0)).unwrap();
            let h = CreateWindowExW(Default::default(), w!("STATIC"), w!("App"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 400, 300, None, None, None, None).unwrap();
            let _ = SetWindowSubclass(h, Some(owner), 1, 0);
            say.send(id(h)).unwrap();
            let a = ask::Ask { head: "Delete?", buttons: &[("Yes", ask::Kind::Main), ("No", ask::Kind::Normal)], ..Default::default() };
            for _ in 0..2 {
                say.send(ask::ask(id(h), Look::default(), "Segoe UI", &a).button.map_or(-1, |b| b as isize)).unwrap();
            }
            for _ in 0..2 {
                let m = CreatePopupMenu().unwrap();
                AppendMenuW(m, MF_STRING, 5, w!("Open")).unwrap();
                AppendMenuW(m, MF_STRING, 6, w!("Rename")).unwrap();
                say.send(TrackPopupMenu(m, TPM_RETURNCMD, 100, 100, None, h, None).0 as isize).unwrap();
                DestroyMenu(m).unwrap();
            }
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_APP {
                DispatchMessageW(&m);
            }
            DestroyWindow(h).unwrap();
        });
        let answer = || hear.recv_timeout(Duration::from_secs(10)).expect("an answer");
        let a = answer();
        let press = |h: isize, k: VIRTUAL_KEY| PostMessageW(Some(hwnd(h)), WM_KEYDOWN, WPARAM(k.0 as usize), LPARAM(1)).unwrap();

        let q = find(w!("ShelliteAsk"));
        let enabled = || IsWindowEnabled(hwnd(a)).as_bool();
        assert!(!enabled());
        let mut spaces = Workspaces::default();
        spaces.change(Create, &[a]).unwrap();
        assert!(!shown(a) && !shown(q));
        spaces.change(Left, &[]).unwrap();
        assert!(shown(a) && shown(q) && !enabled());
        // Shellite ends without a word while the question is away.
        SetPropW(hwnd(a), w!("Shellite.Isolated.Test"), Some(HANDLE(1usize as _))).unwrap();
        let child = start(std::env::current_exe().unwrap().to_str().unwrap(), &format!("--virtual-desktops {a}"));
        assert_eq!(code(&child, 15), Some(42));
        assert!(!shown(a) && !shown(q));
        recover();
        assert!(shown(a) && shown(q) && !enabled());
        press(id(GetDlgItem(Some(hwnd(q)), 100).unwrap()), VK_RETURN);
        assert_eq!(answer(), 0);
        println!("Passed: a question comes back, also after a crash, and can still be answered");

        let q = find(w!("ShelliteAsk"));
        let mut spaces = Workspaces::default();
        spaces.change(Create, &[a]).unwrap();
        PostMessageW(Some(hwnd(q)), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        assert_eq!(answer(), -1);
        println!("     closed while away: its window is shown {}", shown(a));
        spaces.change(Left, &[]).unwrap();
        assert!(shown(a) && enabled());
        println!("Passed: a question that ends while it is away leaves its window usable");

        spaces = Workspaces::default();
        let menu = find(w!("#32768"));
        press(a, VK_DOWN);
        press(a, VK_RETURN);
        assert_eq!(answer(), 5);
        assert!(!shown(menu));
        // A menu cannot wait: it would stay in front of the other desktop, without its window.
        let menu = find(w!("#32768"));
        spaces.change(Create, &[a]).unwrap();
        assert_eq!(answer(), 0);
        assert!(!shown(a) && !shown(menu));
        drop(spaces);
        assert!(shown(a) && enabled());
        println!("Passed: a menu closes when its window goes away");
        PostMessageW(Some(hwnd(a)), WM_APP, WPARAM(0), LPARAM(0)).unwrap();
        app.join().unwrap();
    }
}

// Compare the same process with all 24 test windows present, before and after
// grouping them. Also time the switches themselves, including journal I/O.
fn measure_desktops() {
    use smooth_core::desktops::Command::*;
    use smooth_platform::desktops::Workspaces;
    use std::time::Instant;
    unsafe {
        let windows: Vec<_> =
            (0..24).map(|_| id(CreateWindowExW(Default::default(), w!("STATIC"), w!("Sample"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 150, None, None, None, None).unwrap())).collect();
        let (left, right) = windows.split_at(12);
        let cold = private(std::process::id());
        // Measure the cost of showing and hiding the same windows without
        // grouping them first. Keep Windows' own allocations in the baseline.
        for _ in 0..4 {
            for flag in [SWP_HIDEWINDOW, SWP_SHOWWINDOW] {
                for &h in &windows {
                    SetWindowPos(hwnd(h), None, 0, 0, 0, 0, flag | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
                }
            }
        }
        let before = private(std::process::id());
        let mut spaces = Workspaces::default();
        spaces.change(Create, left).unwrap();
        let mut times = vec![];
        for _ in 0..20 {
            for (command, from, to) in [(Left, right, left), (Right, left, right)] {
                let start = Instant::now();
                spaces.change(command, from).unwrap();
                times.push(start.elapsed());
                assert!(from.iter().all(|&h| !IsWindowVisible(hwnd(h)).as_bool()));
                assert!(to.iter().all(|&h| IsWindowVisible(hwnd(h)).as_bool()));
            }
        }
        let after = private(std::process::id());
        times.sort();
        println!("24 windows, 40 switches: median {:?}, private MiB: cold {cold:.3}, control {before:.3}, grouped {after:.3} ({:+.2}% vs control)", times[20], 100.0 * (after / before - 1.0));
        drop(spaces);
        for h in windows {
            assert!(IsWindowVisible(hwnd(h)).as_bool());
            DestroyWindow(hwnd(h)).unwrap();
        }
    }
}

// A separate path: no shell process, file associations or input on the interactive desktop.
fn virtual_desktops() {
    use smooth_core::desktops::Command::*;
    use smooth_platform::desktops::{recover, Workspaces};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    unsafe {
        let d = CreateDesktopW(&HSTRING::from(NAME), None, None, Default::default(), GENERIC_ALL.0, None).expect("desktop");
        SetThreadDesktop(d).expect("isolated thread");
        assert!(GetShellWindow().is_invalid());
        // The parent owns the test window and pumps its messages. This copy
        // exits without running Drop, leaving its journal for the parent.
        if let Some(target) = std::env::args().nth(2) {
            let mut here = Vec::<isize>::new();
            EnumDesktopWindows(Some(d), Some(add), LPARAM(&mut here as *mut _ as isize)).unwrap();
            let target = target.parse().unwrap();
            assert!(here.contains(&target));
            assert!(!GetPropW(hwnd(target), w!("Shellite.Isolated.Test")).is_invalid());
            let mut spaces = Workspaces::default();
            spaces.change(Create, &[target]).unwrap();
            std::process::exit(42);
        }
        let home = std::env::temp_dir().join(format!("shellite-desktops-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        std::env::set_var("SMOOTH_HOME", &home);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let h = CreateWindowExW(Default::default(), w!("STATIC"), w!("Shellite test"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 300, 200, None, None, None, None).unwrap();
        match CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER) {
            Ok(manager) => println!("No shell. Current: {:?}, desktop: {:?}", manager.IsWindowOnCurrentVirtualDesktop(h), manager.GetWindowDesktopId(h)),
            Err(error) => println!("No shell. VirtualDesktopManager: {error:?}"),
        }
        let other = CreateWindowExW(Default::default(), w!("STATIC"), w!("Second"), WS_OVERLAPPEDWINDOW, 0, 0, 300, 200, None, None, None, None).unwrap();
        let shown = |w| IsWindowVisible(w).as_bool();
        let mut spaces = Workspaces::default();
        let (a, b) = (id(h), id(other));
        std::env::set_var("SMOOTH_HOME", std::env::current_exe().unwrap());
        assert!(spaces.change(Create, &[a]).is_err());
        assert!(shown(h));
        std::env::set_var("SMOOTH_HOME", &home);
        spaces.change(Create, &[a]).unwrap();
        assert!(!shown(h));
        _ = ShowWindow(other, SW_SHOWMINNOACTIVE);
        spaces.change(Left, &[b]).unwrap();
        assert!(shown(h) && !shown(other));
        spaces.change(Right, &[a]).unwrap();
        assert!(!shown(h) && shown(other) && IsIconic(other).as_bool());
        spaces.change(Close, &[b]).unwrap();
        assert!(shown(h) && shown(other));
        spaces.change(Create, &[a, b]).unwrap();
        assert!(!shown(h) && !shown(other));
        drop(spaces);
        assert!(shown(h) && shown(other));
        let mut spaces = Workspaces::default();
        spaces.change(Create, &[a]).unwrap();
        assert!(!shown(h));
        std::env::set_var("SMOOTH_HOME", std::env::current_exe().unwrap());
        assert!(spaces.change(Left, &[b]).is_err());
        assert!(shown(h) && shown(other));
        std::env::set_var("SMOOTH_HOME", &home);
        recover();
        _ = ShowWindow(other, SW_HIDE);
        println!("Passed: write failure, switching, minimized window, close and normal exit");

        SetPropW(h, w!("Shellite.Isolated.Test"), Some(HANDLE(1usize as _))).unwrap();
        let exe = std::env::current_exe().unwrap();
        let child = start(exe.to_str().unwrap(), &format!("--virtual-desktops {a}"));
        let since = std::time::Instant::now();
        let mut msg = MSG::default();
        while code(&child, 0).is_none() {
            assert!(since.elapsed() < Duration::from_secs(15));
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(code(&child, 0), Some(42));
        CloseHandle(child.hProcess).unwrap();
        CloseHandle(child.hThread).unwrap();
        assert!(!shown(h) && !shown(other));
        let path = std::fs::read_dir(&home).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|s| s == "json")).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains(&a.to_string()));
        // A valid but stale journal must not mask a surviving window mark.
        smooth_core::store::save(&path, &[(b, pid(other))]).unwrap();
        recover();
        assert!(shown(h) && !shown(other) && !path.exists());
        let log = home.join("recovery.log");
        let events = std::fs::read_to_string(&log).unwrap();
        assert!(events.ends_with(" workspace-start windows-restored -\n"));
        assert!(!events.contains("Shellite test"));
        // An old journal alone must never unhide an app's private window.
        _ = ShowWindow(h, SW_HIDE);
        smooth_core::store::save(&path, &[(a, pid(h))]).unwrap();
        recover();
        assert!(!shown(h) && !shown(other));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), events);
        println!("Passed: abrupt process exit, recovery and stale journal");
        _ = ShowWindow(h, SW_SHOWMAXIMIZED);
        let mut spaces = Workspaces::default();
        spaces.change(Create, &[a]).unwrap();
        assert!(!shown(h));
        std::fs::remove_file(&path).unwrap();
        drop(spaces);
        assert!(shown(h) && IsZoomed(h).as_bool() && !shown(other));
        println!("Passed: missing journal and maximized window");
        // The taskbar leaves dialogs out, but they go where their window goes.
        _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let dialog = CreateWindowExW(Default::default(), w!("STATIC"), w!("Dialog"), WS_POPUP | WS_CAPTION | WS_VISIBLE, 50, 50, 200, 100, Some(h), None, None, None).unwrap();
        let nested = CreateWindowExW(Default::default(), w!("STATIC"), w!("Nested"), WS_POPUP | WS_CAPTION | WS_VISIBLE, 60, 60, 200, 100, Some(dialog), None, None, None).unwrap();
        let closed = CreateWindowExW(Default::default(), w!("STATIC"), w!("Not open"), WS_POPUP | WS_CAPTION, 60, 60, 200, 100, Some(h), None, None, None).unwrap();
        let listed: Vec<_> = smooth_platform::wins::Lister::default().list().iter().map(|w| w.hwnd).collect();
        assert!(listed.contains(&a) && !listed.contains(&id(dialog)));
        let mut spaces = Workspaces::default();
        spaces.change(Create, &[a]).unwrap();
        println!("Away: window {}, dialog {}, nested {}", !shown(h), !shown(dialog), !shown(nested));
        assert!(!shown(h) && !shown(dialog) && !shown(nested));
        spaces.change(Left, &[]).unwrap();
        assert!(shown(h) && shown(dialog) && shown(nested) && !shown(closed));
        spaces.change(Right, &[a]).unwrap();
        drop(spaces);
        assert!(shown(h) && shown(dialog) && shown(nested) && !shown(closed));
        println!("Passed: dialogs");
        let mut spaces = Workspaces::default();
        _ = ShowWindow(other, SW_SHOWNOACTIVATE);
        spaces.change(MoveNew(a), &[a, b]).unwrap();
        assert_eq!(spaces.current(), 0);
        assert!(!shown(h) && !shown(dialog) && !shown(nested) && shown(other));
        assert_eq!(spaces.hidden().count(), 3);
        spaces.change(MoveNew(a), &[b]).unwrap();
        assert_eq!(spaces.current(), 0);
        assert!(spaces.groups()[1].is_empty());
        assert_eq!(spaces.groups()[2].len(), 3);
        assert!(!shown(h) && !shown(dialog) && !shown(nested) && shown(other));
        spaces.change(Move(a, 0), &[b]).unwrap();
        assert!(shown(h) && shown(dialog) && shown(nested) && shown(other) && !shown(closed));
        spaces.change(CloseAt(2), &[a, b]).unwrap();
        spaces.change(Move(a, 1), &[a, b]).unwrap();
        spaces.change(Select(1), &[b]).unwrap();
        assert!(shown(h) && shown(dialog) && shown(nested) && !shown(other));
        spaces.change(Move(a, 0), &[a]).unwrap();
        assert!(!shown(h) && !shown(dialog) && !shown(nested) && !shown(other));
        spaces.change(CloseAt(0), &[]).unwrap();
        assert_eq!(spaces.current(), 0);
        assert!(shown(h) && shown(dialog) && shown(nested) && shown(other) && !shown(closed));
        assert_eq!(spaces.hidden().count(), 0);
        drop(spaces);
        println!("Passed: overview moves, nested dialogs and closing an inactive desktop");
        DestroyWindow(other).unwrap();
        DestroyWindow(h).unwrap();
        CoUninitialize();
        if std::env::args().nth(1).as_deref() == Some("--workspace-actions") {
            std::fs::remove_file(log).unwrap();
            std::fs::remove_dir(&home).unwrap();
            return;
        }
        measure_desktops();
        // It waits a lot, and a thread that does so counts as hung: on one of its own, after the rest.
        let here = id(HWND(d.0));
        std::thread::spawn(move || menus_and_questions(here)).join().unwrap();
        std::fs::remove_file(log).unwrap();
        std::fs::remove_dir(&home).unwrap();
    }
}

fn recovery(exe: &str, home: &std::path::Path, watch: &PROCESS_INFORMATION, startup: bool) {
    unsafe {
        let host = FindWindowW(w!("SmoothShellHost"), &HSTRING::from(home.as_os_str())).expect("isolated host");
        let mut child = 0;
        let tid = GetWindowThreadProcessId(host, Some(&mut child));
        assert_ne!(child, 0);
        assert_eq!(pid(GetShellWindow()), child);
        let thread = Owned::new(OpenThread(THREAD_SUSPEND_RESUME, false, tid).unwrap());
        let process = Owned::new(OpenProcess(PROCESS_SYNCHRONIZE, false, child).unwrap());
        assert_ne!(SuspendThread(*thread), u32::MAX);
        let result = std::panic::catch_unwind(|| {
            if !startup {
                assert_eq!(code(&start(exe, "--quit"), 45), Some(0));
            }
            assert_eq!(code(watch, if startup { 40 } else { 5 }), Some(0));
            assert_eq!(WaitForSingleObject(*process, 0), WAIT_OBJECT_0);
        });
        if let Err(error) = result {
            ResumeThread(*thread);
            let _ = code(&start(exe, "--quit"), 10);
            std::panic::resume_unwind(error);
        }
        println!("Passed: blocked desktop {child} exited and supervisor requested Explorer");
        assert!(std::fs::read_to_string(home.join("recovery.log")).unwrap().ends_with(" desktop-stalled simulated -\n"));
    }
}

/// The same note a real trial leaves, a real crash, and the real guard and supervisor. Only going back is simulated.
fn display_trial(exe: &str, home: &std::path::Path) {
    use smooth_platform::displays::{pretend, Owner};
    let seen = |what: &str| std::fs::read_to_string(home.join("recovery.log")).unwrap_or_default().matches(what).count();
    // The lock file stays after the last holder leaves. Only the JSON note means a trial is pending.
    let note = || {
        std::fs::read_dir(home).into_iter().flatten().flatten().any(|f| {
            let name = f.file_name();
            let name = name.to_string_lossy();
            name.starts_with("display-trial-") && name.ends_with(".json")
        })
    };
    let owner = |p: HANDLE| Owner::of(p).expect("owner");
    // With Explorer: `--watch` is what stays of the guard.
    let crash = |of: Option<Owner>| unsafe {
        let p = start(r"C:\Windows\System32\ping.exe", "-n 60 127.0.0.1");
        let me = owner(p.hProcess);
        assert!(pretend(of.unwrap_or(me)));
        let guard = start(exe, &format!("--watch {}", p.dwProcessId));
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!((seen("display-"), code(&guard, 0)), (of.is_some() as usize, None), "nothing happens while it runs");
        TerminateProcess(p.hProcess, 77).unwrap();
        assert_eq!(code(&guard, 20), Some(0));
        me
    };
    let dead = crash(None);
    assert_eq!((seen(" guard-exit display-simulated 0x0000004D\n"), note()), (1, false));
    println!("Passed: the guard notices a crash during a trial");
    crash(Some(dead));
    assert_eq!((seen("display-"), note()), (1, true));
    println!("Passed: the guard leaves the note of somebody else alone");
    // Without Explorer.
    let watch = start(exe, "--shell");
    std::thread::sleep(Duration::from_secs(8));
    unsafe {
        let child = pid(GetShellWindow());
        assert_ne!(child, 0);
        let p = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, child).unwrap());
        assert!(pretend(owner(*p)));
        TerminateProcess(*p, 0xC000_0005).unwrap();
        std::thread::sleep(Duration::from_secs(8));
        assert_eq!((seen(" desktop-exit display-simulated 0xC0000005\n"), note()), (1, false));
        let next = pid(GetShellWindow());
        assert!(next != 0 && next != child, "the desktop is back as well");
    }
    println!("Passed: the supervisor notices a crash during a trial");
    assert_eq!((code(&start(exe, "--quit"), 15), code(&watch, 15)), (Some(0), Some(0)));
    assert_eq!(seen("display-"), 2);
    println!("Passed: an ordinary end leaves the screens alone");
}

fn main() {
    if matches!(std::env::args().nth(1).as_deref(), Some("--virtual-desktops" | "--workspace-actions")) {
        return std::thread::spawn(virtual_desktops).join().unwrap();
    }
    if std::env::args().nth(1).as_deref() == Some("--open") {
        return other(&std::env::args().nth(2).unwrap_or_default());
    }
    let folders = std::env::args().nth(2).as_deref() == Some("--folders");
    let exe = std::env::args().nth(1).expect("path of shellite.exe");
    let exe = std::fs::canonicalize(exe).unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let home = std::env::temp_dir().join(format!("smooth-isolated-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::env::set_var("SMOOTH_HOME", &home);
    std::env::set_var("SMOOTH_TEST", "1");
    // The file manager keeps its own things there.
    std::env::set_var("APPDATA", home.join("roaming"));
    std::env::set_var("LOCALAPPDATA", home.join("local"));
    let pause = |s| std::thread::sleep(Duration::from_secs(s));
    std::thread::spawn(move || unsafe {
        let d = CreateDesktopW(&HSTRING::from(NAME), None, None, Default::default(), GENERIC_ALL.0, None).expect("desktop");
        SetThreadDesktop(d).expect("thread");
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        assert!(GetShellWindow().is_invalid(), "there is no shell here yet");
        println!("start");
        if std::env::args().nth(2).as_deref() == Some("--sign-in") {
            // Older binaries reject this private switch instead of changing the user's Winlogon settings.
            let count = home.join("sign-in.txt");
            let once = count.with_extension("explorer-once");
            std::fs::create_dir_all(&home).unwrap();
            std::fs::write(&once, []).unwrap();
            assert_eq!(code(&start(&exe, "--test-sign-in"), 5), Some(0));
            assert!(!once.exists() && !count.exists() && GetShellWindow().is_invalid());
            let watch = start(&exe, "--test-sign-in");
            pause(6);
            assert_eq!(std::fs::read_to_string(&count).unwrap(), "1");
            assert_ne!(pid(GetShellWindow()), 0);
            assert_eq!(code(&watch, 60), None);
            let healthy = !count.exists();
            assert_eq!(code(&start(&exe, "--quit"), 15), Some(0));
            assert_eq!(code(&watch, 15), Some(0));
            assert!(healthy, "a healthy desktop must clear the sign-in attempt before quitting");
            assert!(!count.exists());
            std::fs::write(&count, "2").unwrap();
            assert_eq!(code(&start(&exe, "--test-sign-in"), 5), Some(0));
            assert!(GetShellWindow().is_invalid());
            let log = std::fs::read_to_string(home.join("recovery.log")).unwrap();
            let reasons: Vec<_> = log.lines().map(|line| line.split_once(' ').unwrap().1).collect();
            assert_eq!(reasons, ["explorer-once simulated -", "quit simulated 0x00000000", "sign-in-limit simulated -"]);
            std::fs::remove_dir_all(&home).unwrap();
            println!("Passed: one-time Explorer request, sign-in, healthy desktop, clean exit and fallback after two failed starts");
            return;
        }
        if std::env::args().nth(2).as_deref() == Some("--display-trial") {
            let done = std::panic::catch_unwind(|| display_trial(&exe, &home));
            if done.is_err() {
                println!("{}", std::fs::read_to_string(home.join("recovery.log")).unwrap_or_default());
                let _ = code(&start(&exe, "--quit"), 15);
            }
            let _ = std::fs::remove_dir_all(&home);
            if let Err(e) = done {
                std::panic::resume_unwind(e);
            }
            return;
        }
        let native = std::env::args().nth(2).as_deref() == Some("--native");
        // The other checks look into the view of Windows.
        std::env::set_var("SHELLITE_NATIVE_FILES", if native { "1" } else { "0" });
        if native {
            std::fs::create_dir_all(&home).unwrap();
            std::fs::write(home.join("desktop-view.json"), r#"{"size":"Large"}"#).unwrap();
        }
        let watch = start(&exe, "--shell");
        if native {
            pause(8);
            let own = |parent| FindWindowExW(Some(parent), None, w!("SysListView32"), None).ok();
            let mut view = None;
            while let Ok(v) = FindWindowExW(Some(GetShellWindow()), view, w!("STATIC"), None) {
                view = Some(v);
                if own(v).is_some() {
                    break;
                }
            }
            let list = view.and_then(own).expect("the native list");
            println!("  {} icons in the native list", SendMessageW(list, windows::Win32::UI::Controls::LVM_GETITEMCOUNT, None, None).0);
            shoot(GetShellWindow(), std::path::Path::new("isolated-native.png"));
            println!("quit: {:?}, watcher: {:?}", code(&start(&exe, "--quit"), 15), code(&watch, 15));
            println!("recovery.log: {}", std::fs::read_to_string(home.join("recovery.log")).unwrap_or_default());
            let _ = std::fs::remove_dir_all(&home);
            return;
        }
        if let Some(mode @ ("--recovery" | "--recovery-start")) = std::env::args().nth(2).as_deref() {
            let startup = mode == "--recovery-start";
            pause(if startup { 6 } else { 23 });
            recovery(&exe, &home, &watch, startup);
            let _ = std::fs::remove_dir_all(&home);
            return;
        }
        pause(6);
        let first = look(d, true);
        desktop(std::path::Path::new("isolated.png"));
        println!("icons and folders");
        icons(&home);
        if folders {
            println!("folders that others open");
            others(&exe);
        }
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
        pause(14);
        println!("  icons: {}", std::fs::read_to_string(home.join("desktop.json")).unwrap_or_default().split_whitespace().collect::<String>());
        desktop(std::path::Path::new("isolated-again.png"));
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
