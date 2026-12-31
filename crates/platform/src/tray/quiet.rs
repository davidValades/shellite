//! The tray next to a stand-in for Explorer and a few programs, each a process of its own, on a private desktop.
use super::*;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::GENERIC_ALL;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const ROLE: &str = "SHELLITE_TEST_TRAY";
/// Orders for the stand-ins.
const FRONT: u32 = WM_APP + 1;
const TASKS: u32 = WM_APP + 2;
const END: u32 = WM_APP + 3;

struct Peer(Child);
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

unsafe extern "system" fn peer(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            FRONT => {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            TASKS => {
                let band = CreateWindowExW(Default::default(), w!("Static"), None, WS_CHILD, 0, 0, 0, 0, Some(h), None, None, None).unwrap();
                SetPropW(h, w!("TaskbandHWND"), Some(HANDLE(band.0))).unwrap();
            }
            END => {
                let _ = DestroyWindow(h);
            }
            // Longer than the first look after the news.
            WM_DESTROY => std::thread::sleep(Duration::from_millis(400)),
            _ if m == created() => {
                let _ = SetPropW(h, w!("Asked"), Some(HANDLE(1 as _)));
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}
fn play(role: &str) {
    unsafe {
        let class = if role == "bar" { w!("Shell_TrayWnd") } else { w!("ShelliteTestApp") };
        let wc = WNDCLASSW { lpfnWndProc: Some(peer), lpszClassName: class, ..Default::default() };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
        if role == "dock" {
            let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: WM_APP + 9, ..Default::default() };
            assert_ne!(SHAppBarMessage(ABM_NEW, &mut d), 0);
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

fn desktop_name(owner: u32, test: &str) -> HSTRING {
    HSTRING::from(format!("ShelliteTray-{owner}-{test}"))
}
fn launch(test: &str, role: &str) -> Peer {
    Peer(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("tray::quiet::{test}"), "--nocapture"])
            .env(ROLE, format!("{}:{role}", std::process::id()))
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .unwrap(),
    )
}
/// Run it on a desktop of its own, or play the part this process was started for.
fn on_private_desktop(test: &'static str, what: fn(&'static str)) {
    unsafe {
        if let Ok(value) = std::env::var(ROLE) {
            let (owner, role) = value.split_once(':').unwrap();
            let desk = OpenDesktopW(&desktop_name(owner.parse().unwrap(), test), Default::default(), false, GENERIC_ALL.0).unwrap();
            SetThreadDesktop(desk).unwrap();
            return play(role);
        }
        let desk = CreateDesktopW(&desktop_name(std::process::id(), test), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        let raw = desk.0 as isize;
        let outcome = std::thread::spawn(move || {
            SetThreadDesktop(HDESK(raw as _)).unwrap();
            what(test);
        })
        .join();
        let _ = CloseDesktop(desk);
        outcome.unwrap();
    }
}

/// Handle messages for so long, or until it is so. How many of them were timers?
fn pump(time: u64, done: &dyn Fn() -> bool) -> (bool, u32) {
    let end = Instant::now() + Duration::from_millis(time);
    let mut timers = 0;
    while Instant::now() < end {
        let mut m = MSG::default();
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            timers += u32::from(m.message == WM_TIMER);
            unsafe { DispatchMessageW(&m) };
        }
        if done() {
            return (true, timers);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    (false, timers)
}
fn until(time: u64, what: &str, done: impl Fn() -> bool) {
    assert!(pump(time, &done).0, "{what}");
}
fn windows(class: PCWSTR, peer: &Peer) -> Option<HWND> {
    let mut after = None;
    while let Ok(h) = unsafe { FindWindowExW(None, after, class, None) } {
        if window_pid(id(h)) == peer.0.id() {
            return Some(h);
        }
        after = Some(h);
    }
    None
}
fn find(class: PCWSTR, peer: &Peer) -> HWND {
    until(20_000, "the other process has its window", || windows(class, peer).is_some());
    windows(class, peer).unwrap()
}
fn order(h: HWND, m: u32) {
    unsafe { PostMessageW(Some(h), m, WPARAM(0), LPARAM(0)) }.unwrap();
}
fn icon(tray: HWND, what: u32, owner: HWND) {
    let mut b = vec![0u8; 8 + 956];
    let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    let picture = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap();
    for (at, v) in [(0, 0x3475_3423), (4, what), (12, id(owner) as u32), (16, 7), (20, (NIF_ICON | NIF_MESSAGE).0), (24, 1234), (28, picture.0 as usize as u32)] {
        put(at, v);
    }
    let c = COPYDATASTRUCT { dwData: 1, cbData: b.len() as u32, lpData: b.as_mut_ptr().cast() };
    let r = unsafe { SendMessageW(tray, WM_COPYDATA, None, Some(LPARAM(&raw const c as isize))) };
    assert_eq!(r.0, 1);
}
fn icons() -> Vec<isize> {
    HOST.with_borrow(|h| h.as_ref().unwrap().icons.iter().map(|i| i.hwnd).collect())
}
fn prop(h: HWND, name: PCWSTR) -> isize {
    unsafe { GetPropW(h, name) }.0 as isize
}
fn nothing_rings(when: &str) {
    pump(3_000, &|| false);
    assert_eq!(pump(5_000, &|| false).1, 0, "timers at rest {when}");
}

const TASKBAND: PCWSTR = w!("TaskbandHWND");
const APP: PCWSTR = w!("ShelliteTestApp");
const BAR: PCWSTR = w!("Shell_TrayWnd");

#[test]
fn stays_in_front_of_explorer_without_a_timer() {
    on_private_desktop("stays_in_front_of_explorer_without_a_timer", |test| {
        let explorer = |p: &Peer| crate::taskbar::STAND_IN.store(p.0.id(), std::sync::atomic::Ordering::SeqCst);
        let first_bar = launch(test, "bar");
        explorer(&first_bar);
        let bar = find(BAR, &first_bar);
        order(bar, TASKS);
        until(5_000, "its list of tasks", || prop(bar, TASKBAND) != 0);
        let seen = std::sync::Arc::new(Mutex::new(vec![]));
        let to = seen.clone();
        let post: Post<Event> = std::sync::Arc::new(move |e| {
            if let Event::Icons(i) = e {
                to.lock().unwrap().push(i.len());
            }
        });
        let tray = unsafe { open(post) }.unwrap();
        assert_eq!(watch::first(), Some(tray));
        assert_eq!(prop(tray, TASKBAND), prop(bar, TASKBAND));
        nothing_rings("after the start");

        // Explorer comes to the front, and at once again.
        for time in [1_000, 3_500] {
            order(bar, FRONT);
            until(1_000, "Explorer in front", || watch::first() == Some(bar));
            until(time, "ours in front again", || watch::first() == Some(tray));
        }

        // One program is ended, one takes its time to go.
        let (ended, slow) = (launch(test, "app"), launch(test, "app"));
        for p in [&ended, &slow] {
            icon(tray, ADD, find(APP, p));
        }
        assert_eq!(icons().len(), 2);
        let left = id(find(APP, &slow));
        drop(ended);
        until(1_500, "the icon of a program that was ended is gone", || icons() == [left]);
        order(hwnd(left), END);
        until(5_000, "the icon of a slow one is gone too", || icons().is_empty());
        assert_eq!(seen.lock().unwrap().last(), Some(&0));

        // Explorer starts again. A program takes its icon away meanwhile, and its new one never comes to us.
        let lost = launch(test, "app");
        let owner = find(APP, &lost);
        icon(tray, ADD, owner);
        drop(first_bar);
        icon(tray, DELETE, owner);
        until(3_000, "no list of tasks without Explorer", || prop(tray, TASKBAND) == 0);
        let second_bar = launch(test, "bar");
        explorer(&second_bar);
        let bar = find(BAR, &second_bar);
        order(tray, created());
        until(3_000, "ours in front of the new one", || watch::first() == Some(tray));
        // Later than its window, as Explorer does it.
        pump(1_000, &|| false);
        order(bar, TASKS);
        until(6_000, "the new list of tasks", || prop(tray, TASKBAND) != 0 && prop(tray, TASKBAND) == prop(bar, TASKBAND));
        until(8_000, "the program is asked for its icon", || prop(owner, w!("Asked")) != 0);
        nothing_rings("after Explorer started again");

        unsafe {
            let _ = DestroyWindow(tray);
            close();
        }
        assert!(!watch::knows(id(bar)));
    });
}

/// Without Explorer. `ALONE` holds for the whole process, so it gets one.
#[test]
fn space_of_a_program_that_ended_is_free_again_without_a_timer() {
    const ALONE: &str = "SHELLITE_TEST_TRAY_ALONE";
    let test = "space_of_a_program_that_ended_is_free_again_without_a_timer";
    if std::env::var_os(ROLE).is_none() && std::env::var_os(ALONE).is_none() {
        let done =
            Command::new(std::env::current_exe().unwrap()).args(["--exact", &format!("tray::quiet::{test}"), "--nocapture"]).env(ALONE, "1").creation_flags(CREATE_NO_WINDOW.0).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        return;
    }
    on_private_desktop(test, |test| {
        crate::desktop::ALONE.store(true, std::sync::atomic::Ordering::SeqCst);
        let tray = unsafe { open(std::sync::Arc::new(|_| {})) }.unwrap();
        assert_ne!(prop(tray, TASKBAND), 0, "a list of tasks of our own");
        let dock = launch(test, "dock");
        let h = id(find(APP, &dock));
        until(5_000, "it asks for space", || appbar::windows() == [h]);
        nothing_rings("with a program at the edge");
        drop(dock);
        until(1_500, "its space is free", || appbar::windows().is_empty());
        nothing_rings("after it ended");
        unsafe {
            let _ = DestroyWindow(tray);
            close();
        }
    });
}
