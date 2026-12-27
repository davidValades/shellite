//! Questions and menus with somebody who answers them. They show windows, so they refuse to run where the user would see them:
//!
//!     cargo test -p rust-explorer --no-run
//!     desk on C:\pictures <the test program> tries:: --ignored --test-threads=1 --nocapture     (`desk`: crates/platform/examples)
use std::{path::PathBuf, ptr, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::*, System::{StationsAndDesktops::*, Threading::GetCurrentThreadId}, UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*}};
use crate::w;

fn hidden() {
    let mut name = [0u16; 64];
    unsafe { GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()) as _, UOI_NAME, name.as_mut_ptr().cast(), 128, ptr::null_mut()) };
    let name = String::from_utf16_lossy(&name);
    assert!(name.starts_with("ShelliteDesk"), "only on a desktop nobody sees, not on {name}");
}
fn rest(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
fn find(class: &str) -> Option<isize> {
    let h = unsafe { FindWindowW(w(class).as_ptr(), ptr::null()) };
    (!h.is_null() && unsafe { IsWindowVisible(h) } != 0).then_some(h as isize)
}
fn until<T>(f: impl Fn() -> Option<T>) -> T {
    let begin = Instant::now();
    loop {
        if let Some(v) = f() { return v; }
        assert!(begin.elapsed() < Duration::from_secs(20), "it does not come");
        rest(50);
    }
}
fn says(h: isize) -> String {
    let mut t = [0u16; 1024];
    let n = unsafe { GetWindowTextW(h as _, t.as_mut_ptr(), 1024) };
    String::from_utf16_lossy(&t[..n.max(0) as usize])
}
fn key(h: isize, k: VIRTUAL_KEY) {
    unsafe { PostMessageW(h as _, WM_KEYDOWN, k as usize, 1) };
    rest(150);
}
/// Enter on this button of the question.
fn press(q: isize, button: i32) {
    rest(900); // long enough for a picture
    key(unsafe { GetDlgItem(q as _, 100 + button) } as isize, VK_RETURN);
}
fn gone(h: isize) { until(|| (unsafe { IsWindow(h as _) } == 0).then_some(())); }

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("shellite-tries-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
}
impl Drop for Tmp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

#[test]
#[ignore = "shows windows"]
fn a_checksum() {
    hidden();
    let d = Tmp::new("sum");
    let small = d.0.join("abc.txt");
    std::fs::write(&small, "abc").unwrap();
    crate::checksum::start(small);
    let q = until(|| find("ShelliteAsk"));
    println!("{}", says(q));
    assert!(says(q).contains("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    press(q, 1);
    gone(q);
    // One that takes a while: how far it is, the end of it in the same window, and once more to stop it.
    let large = d.0.join("large.bin");
    std::fs::File::create(&large).unwrap().set_len(400 << 20).unwrap();
    crate::checksum::start(large.clone());
    let q = until(|| find("ShelliteAsk"));
    let first = says(q);
    println!("{first}");
    until(|| (says(q) != first).then_some(()));
    println!("{}", says(q));
    assert!(says(q).split_whitespace().any(|s| s.len() == 64));
    press(q, 1);
    gone(q);
    crate::checksum::start(large.clone());
    let q = until(|| find("ShelliteAsk"));
    key(unsafe { GetDlgItem(q as _, 100) } as isize, VK_RETURN);
    gone(q);
    // Nothing holds the file any more.
    until(|| std::fs::remove_file(&large).ok());
    crate::checksum::start(d.0.join("nothing.txt"));
    let q = until(|| find("ShelliteAsk"));
    println!("{}", says(q));
    press(q, 0);
    gone(q);
}

/// Only looked at: nothing here carries out what was chosen.
#[test]
#[ignore = "shows windows"]
fn the_box_for_shutting_down() {
    hidden();
    for esc in [false, true] {
        let t = std::thread::spawn(crate::power::show);
        let q = until(|| find("ShelliteAsk"));
        println!("{}", says(q));
        if esc { key(unsafe { GetDlgItem(q as _, 100) } as isize, VK_ESCAPE); } else { press(q, 4); }
        assert!(t.join().unwrap().is_none());
    }
}

#[test]
#[ignore = "shows windows"]
fn the_menu_after_a_drag_with_the_right_button() {
    hidden();
    for (down, want) in [(1, 1), (2, 2), (3, 3), (4, 4), (5, 5), (0, 0)] {
        let (tx, rx) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || unsafe {
            unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                unsafe { if matches!(m, WM_DRAWITEM | WM_MEASUREITEM) && crate::menu::message(h, m, l) { 1 } else { DefWindowProcW(h, m, w, l) } }
            }
            let class = w("ShelliteTry");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
            let h = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_POPUP, 0, 0, 10, 10, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null());
            tx.send(h as isize).unwrap();
            let id = crate::sh::folder_menu(h as isize, &windows::Win32::Foundation::POINTL { x: 300, y: 300 });
            DestroyWindow(h);
            id
        });
        let h = rx.recv().unwrap();
        until(|| find("#32768"));
        rest(700);
        for _ in 0..down { key(h, VK_DOWN); }
        key(h, if down == 0 { VK_ESCAPE } else { VK_RETURN });
        assert_eq!(t.join().unwrap(), want, "{down} steps down");
    }
}
