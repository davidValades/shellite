#![allow(unused)]
use smooth_platform::util::{hwnd, id, text};
use smooth_platform::wins::{snap, throw, Arrow};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const NAME: &str = "ShelliteRepositoryTest";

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
windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);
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
fn main() {
    let exe = std::env::args().nth(1).unwrap();
    let dir = std::env::current_dir().unwrap().join("target/repo-check");
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("APPDATA",dir.join("roaming"));
    std::env::set_var("LOCALAPPDATA",dir.join("local"));
    std::env::set_var("SMOOTH_HOME",dir.join("local/Shellite"));
    std::thread::spawn(move || unsafe {
        let d = CreateDesktopW(&HSTRING::from(NAME),None,None,Default::default(),GENERIC_ALL.0,None).unwrap();
        SetThreadDesktop(d).unwrap();
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        assert!(GetShellWindow().is_invalid());
        let p = start(&exe, r"C:\repos\personales\shellite --new-window");
        let wait = |ms|std::thread::sleep(Duration::from_millis(ms));
        wait(2300);
        let win = FindWindowW(w!("RustExplorer"),None).expect("browser");
        assert_eq!(pid(win),p.dwProcessId);
        let action = |k,i| {PostMessageW(Some(win),WM_APP+4,WPARAM(k),LPARAM(i)).unwrap();wait(500);};
        let child = ||FindWindowExW(Some(win),None,w!("ShelliteRepositories"),None);
        let title=||{let mut b=[0u16;512];let n=GetWindowTextW(win,&mut b);String::from_utf16_lossy(&b[..n as usize])};
        let test = std::panic::catch_unwind(||{
            println!("base {}",title());
            action(20,2);
            wait(3100);
            let page=child().expect("inline panel");
            println!("repos {}",title());
            shoot(win,&dir.join("repos.png"));
            let edit=FindWindowExW(Some(page),None,w!("EDIT"),None).unwrap();
            let q=w!("shellite");
            SendMessageW(edit,WM_SETTEXT,Some(WPARAM(0)),Some(LPARAM(q.as_ptr() as isize)));
            wait(450);
            shoot(win,&dir.join("filter.png"));
            PostMessageW(Some(edit),WM_KEYDOWN,WPARAM(13),LPARAM(0)).unwrap();
            wait(900);
            println!("opened {}",title());
            assert!(title().to_lowercase().ends_with("shellite") && child().is_err());
            action(4,0);
            assert!(child().is_ok());
            action(5,0);
            assert!(child().is_err());
            action(4,0);
            action(7,0);
            assert!(child().is_ok());
            action(3,0);
            action(2,1);
            assert!(child().is_ok());
            let _=MoveWindow(win,50,50,450,620,true);
            wait(650);
            shoot(win,&dir.join("small.png"));
            println!("open, back, forward, refresh, tab and resize OK");
        });
        let _=PostMessageW(Some(win),WM_CLOSE,WPARAM(0),LPARAM(0));
        println!("quit {:?}",code(&p,5));
        test.unwrap();
    }).join().unwrap();
}
