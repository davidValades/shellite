//! A dialog that is clear while it is made must never stay so, also while the picker is busy with another one.
#![allow(unsafe_op_in_unsafe_fn)]
use std::{ptr::{null, null_mut}, time::{Duration, Instant}};
use windows_sys::{Win32::{Foundation::*, Security::SECURITY_ATTRIBUTES, System::{LibraryLoader::GetModuleHandleW, Pipes::CreatePipe, StationsAndDesktops::*, Threading::*}, UI::{Controls::{ICC_USEREX_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx}, WindowsAndMessaging::*}}, core::w};

fn pump(time: Duration) {
    let t = Instant::now();
    let mut m = MSG::default();
    while t.elapsed() < time {
        unsafe { while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&m); } }
        std::thread::sleep(Duration::from_millis(2));
    }
}
unsafe fn clear(h: HWND) -> bool {
    let mut alpha = 255u8;
    GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED != 0 && GetLayeredWindowAttributes(h, null_mut(), &mut alpha, null_mut()) != 0 && alpha == 0
}
/// Looks like the beginning of a dialog for files, and never becomes one.
unsafe fn dialog() -> HWND {
    let me = GetModuleHandleW(null());
    let h = CreateWindowExW(0, w!("#32770"), w!("half"), WS_POPUP | WS_CAPTION, 10, 10, 300, 200, null_mut(), null_mut(), me, null());
    assert!(!h.is_null());
    CreateWindowExW(0, w!("ComboBoxEx32"), null(), WS_CHILD, 0, 0, 100, 100, h, null_mut(), me, null());
    h
}

#[test]
#[ignore = "creates an isolated Windows desktop"]
fn a_half_made_dialog_comes_back() {
    std::thread::spawn(|| unsafe {
        // The only one on which the example answers dialogs.
        let name: Vec<u16> = "ShelliteDesk\0".encode_utf16().collect();
        let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
        assert!(!desktop.is_null() && SetThreadDesktop(desktop) != 0);
        InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_USEREX_CLASSES });
        // `Command` cannot choose a desktop, so this goes through the example, built next to the test.
        let exe = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("examples").join("dialog.exe");
        assert!(exe.exists(), "build the example dialog first");
        let mut line: Vec<u16> = format!("\"{}\" --picker\0", exe.display()).encode_utf16().collect();
        let (mut read, mut write) = (null_mut(), null_mut());
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: null_mut(), bInheritHandle: 1 };
        assert_ne!(CreatePipe(&mut read, &mut write, &sa, 0), 0);
        SetHandleInformation(write, HANDLE_FLAG_INHERIT, 0);
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: name.as_ptr() as _, dwFlags: STARTF_USESTDHANDLES, hStdInput: read, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        assert_ne!(CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 1, CREATE_NO_WINDOW, null(), null(), &si, &mut pi), 0);
        CloseHandle(read);
        pump(Duration::from_millis(1200));

        // Never shown: the timer gives up.
        let h = dialog();
        pump(Duration::from_millis(300));
        assert!(clear(h), "it is clear while it is made");
        pump(Duration::from_millis(3300));
        assert!(!clear(h), "and not for ever");
        DestroyWindow(h);

        // Shown, but not one of those that are answered.
        let h = dialog();
        pump(Duration::from_millis(200));
        assert!(clear(h));
        ShowWindow(h, SW_SHOWNOACTIVATE);
        pump(Duration::from_millis(500));
        assert!(!clear(h) && IsWindowVisible(h) != 0);
        DestroyWindow(h);

        // A program that hangs while it makes its dialog holds up nobody else, whichever came first.
        let other = |hang: u64| {
            let (tell, told) = std::sync::mpsc::channel();
            let desktop = desktop as usize;
            let thread = std::thread::spawn(move || {
                assert_ne!(SetThreadDesktop(desktop as HDESK), 0);
                let h = dialog();
                tell.send(h as usize).unwrap();
                std::thread::sleep(Duration::from_millis(hang));
                pump(Duration::from_millis(1000));
                assert!(!clear(h), "the one that hung comes back too");
                DestroyWindow(h);
            });
            told.recv().unwrap();
            thread
        };
        for first in [true, false] {
            let hung = first.then(|| other(2500));
            pump(Duration::from_millis(100));
            let h = dialog();
            pump(Duration::from_millis(200));
            assert!(clear(h), "it is not held up either");
            let hung = hung.unwrap_or_else(|| other(2500));
            pump(Duration::from_millis(100));
            ShowWindow(h, SW_SHOWNOACTIVATE);
            pump(Duration::from_millis(500));
            assert!(!clear(h) && IsWindowVisible(h) != 0, "seen while the other one hangs");
            hung.join().unwrap();
            DestroyWindow(h);
        }

        // The picker dies with two of them clear.
        let two = [dialog(), dialog()];
        pump(Duration::from_millis(300));
        assert!(two.iter().all(|h| clear(*h)));
        TerminateProcess(pi.hProcess, 1);
        pump(Duration::from_millis(700));
        assert!(two.iter().all(|h| !clear(*h)), "the second process brings back all of them");
        for h in two { DestroyWindow(h); }
        CloseHandle(write);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
        CloseDesktop(desktop);
    }).join().unwrap();
}
