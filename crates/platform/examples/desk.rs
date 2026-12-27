//! The icons of the desktop in a window of their own, with their menus: nothing of the desktop in use is touched, but what is
//! deleted there is deleted.
//!
//!     cargo run -p smooth-platform --example desk
//!     cargo run -p smooth-platform --example desk -- pictures C:\folder     on a desktop nobody sees, a picture of each menu
//!     cargo run -p smooth-platform --example desk -- drop C:\folder         the same for what is dropped and renamed. For a moment
//!                                                                         files called `shellite-try` lie on the real desktop
use shellite_look::{ask, Look};
use smooth_platform::util::{hwnd, id};
use smooth_platform::{desk_icons::Icons, desk_menu, image};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);
const CHOOSE: u32 = WM_APP + 1;
const QUESTION: u32 = WM_APP + 2;
const RENAME: u32 = WM_APP + 3;
const DROP: u32 = WM_APP + 4;
const NAME: u32 = WM_APP + 5;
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

fn desktop() -> std::path::PathBuf {
    unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) }.map(smooth_platform::util::take).expect("desktop").into()
}
fn tries() -> [String; 5] {
    ["", " (2)", " (3)", " (4)"].map(|n| format!("shellite-try{n}.txt")).into_iter().chain(["shellite-try.md".into()]).collect::<Vec<_>>().try_into().unwrap()
}
fn drop_file(p: &std::path::Path) {
    let _ = std::fs::remove_file(p);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let drop = args.first().is_some_and(|a| a == "drop");
    let pictures = (drop || args.first().is_some_and(|a| a == "pictures")).then(|| std::path::PathBuf::from(&args[1]));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let desk = pictures.as_ref().map(|_| {
            let d = CreateDesktopW(w!("ShelliteDesk"), None, None, Default::default(), 0x01FF, None).expect("desktop");
            SetThreadDesktop(d).expect("thread");
            id(HWND(d.0))
        });
        let _ = OleInitialize(None);
        if std::env::args().any(|a| a == "es") {
            smooth_core::i18n::set_language("es");
        }
        desk_menu::dress("Segoe UI Variable Text", Some(LOOK));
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
                let post = |h: HWND, m: u32, w: usize| {
                    let _ = PostMessageW(Some(h), m, WPARAM(w), LPARAM(0));
                    std::thread::sleep(Duration::from_millis(400));
                };
                if drop {
                    let on = |n: &str| std::fs::read_to_string(desktop().join(n)).ok();
                    let menu = |down: usize| {
                        let owner = FindWindowW(w!("STATIC"), w!("ShelliteMenu")).unwrap_or_default();
                        (0..down).for_each(|_| post(owner, WM_KEYDOWN, 0x28));
                        post(owner, WM_KEYDOWN, 0x0D);
                        std::thread::sleep(Duration::from_secs(2));
                    };
                    let answer = |down: usize| {
                        let q = FindWindowW(w!("ShelliteAsk"), None).unwrap_or_default();
                        println!("asked: {}", !q.is_invalid());
                        (0..down).for_each(|_| post(q, WM_KEYDOWN, 0x28));
                        post(q, WM_KEYDOWN, 0x0D);
                        std::thread::sleep(Duration::from_secs(2));
                    };
                    // On a folder: it goes in there.
                    let folder = desktop().join("shellite-try");
                    std::fs::create_dir(&folder).unwrap();
                    std::thread::sleep(Duration::from_secs(3));
                    post(hwnd(main), DROP, 1);
                    std::thread::sleep(Duration::from_secs(2));
                    println!("in the folder: {:?}", std::fs::read_to_string(folder.join(&tries()[0])));
                    let _ = std::fs::remove_dir_all(&folder);
                    std::thread::sleep(Duration::from_secs(1));
                    post(hwnd(main), DROP, 2);
                    std::thread::sleep(Duration::from_secs(2));
                    println!("with the left button: {:?}", on(&tries()[0]));
                    drop_file(&desktop().join(&tries()[0]));
                    std::thread::sleep(Duration::from_secs(1));
                    post(hwnd(main), DROP, 0);
                    look("dropped");
                    menu(1);
                    println!("copied: {:?}", on(&tries()[0]));
                    post(hwnd(main), DROP, 0);
                    std::thread::sleep(Duration::from_secs(1));
                    menu(1);
                    look("taken");
                    answer(2);
                    println!("both: {:?} {:?}", on(&tries()[0]), on(&tries()[1]));
                    for (n, to) in [&tries()[1], "shellite-try.md"].iter().enumerate() {
                        post(hwnd(main), NAME, 0);
                        std::thread::sleep(Duration::from_secs(1));
                        let edit = FindWindowExW(Some(list), None, w!("Edit"), None).unwrap_or_default();
                        let _ = SetWindowTextW(edit, &HSTRING::from(*to));
                        post(edit, WM_KEYDOWN, 0x0D);
                        look(&format!("renamed{n}"));
                        answer(0);
                    }
                    println!("names: {:?}", tries().iter().filter(|n| on(n).is_some()).collect::<Vec<_>>());
                    tries().iter().for_each(|n| drop_file(&desktop().join(n)));
                    std::process::exit(0);
                }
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
        let door = (drop || args.iter().any(|a| a == "own")).then(|| {
            let _ = RevokeDragDrop(icons.window);
            smooth_platform::desk_drop::door(&icons)
        });
        if drop {
            println!("takes what is dropped: {}", door.as_ref().is_some_and(Option::is_some));
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == CHOOSE {
                println!("chosen {:?}", icons.choose(0));
                continue;
            }
            if m.message == DROP {
                let from = std::env::temp_dir().join(&tries()[0]);
                std::fs::write(&from, "try").unwrap();
                let run = || -> Result<DROPEFFECT> {
                    let o: IDataObject = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(from.as_path()), None)?.BindToHandler(None, &BHID_DataObject)?;
                    let t = door.clone().flatten().ok_or(E_NOINTERFACE)?;
                    let (mut at, mut e) = (POINTL { x: 900, y: 650 }, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
                    let mut keys = MK_RBUTTON;
                    if m.wParam.0 == 1 {
                        let v: IFolderView = icons.view().cast()?;
                        let mut p = POINT::default();
                        for n in 0..v.ItemCount(SVGIO_ALLVIEW)? {
                            let i: IShellItem = v.cast::<IFolderView2>()?.GetItem(n)?;
                            if smooth_platform::util::take(i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?) == "shellite-try" {
                                p = v.GetItemPosition(v.Item(n)?)?;
                                println!("folder at {p:?}");
                            }
                        }
                        let _ = ClientToScreen(icons.window, &mut p);
                        (at, keys) = (POINTL { x: p.x + 24, y: p.y + 24 }, MK_LBUTTON | MK_CONTROL);
                    }
                    if m.wParam.0 == 2 {
                        keys = MK_LBUTTON | MK_CONTROL;
                    }
                    t.DragEnter(&o, keys, at, &mut e)?;
                    t.DragOver(keys, at, &mut e)?;
                    println!("offers {e:?}");
                    e = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
                    t.Drop(&o, keys & !(MK_LBUTTON | MK_RBUTTON), at, &mut e)?;
                    Ok(e)
                };
                println!("dropped {:?}", run());
                continue;
            }
            if m.message == NAME {
                let first = tries().into_iter().find(|n| desktop().join(n).exists()).unwrap_or_default();
                let run = || -> Result<()> {
                    let v: IFolderView2 = icons.view().cast()?;
                    for n in 0..v.ItemCount(SVGIO_ALLVIEW)? {
                        let i: IShellItem = v.GetItem(n)?;
                        if smooth_platform::util::take(i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?) == first {
                            v.SelectItem(n, (SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_DESELECTOTHERS.0) as u32)?;
                            return desk_menu::rename(&icons);
                        }
                    }
                    Err(E_FAIL.into())
                };
                println!("new name {:?}", run());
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
