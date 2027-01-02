//! The answer has to reach a program that calls into another apartment while it accepts the file (`--asks`). Windows refuses such
//! calls, with 0x8001010D, while the program handles a message that somebody else waits for.
use std::{env, fs, path::Path, ptr::null};
use windows_sys::Win32::{Foundation::*, System::{StationsAndDesktops::*, Threading::*}};

/// Runs the example on the desktop on which it answers dialogs.
fn dialog(args: &str) -> bool {
    let exe = env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("examples").join("dialog.exe");
    assert!(exe.exists(), "build the example dialog first");
    let exe = exe.display();
    let mut line: Vec<u16> = format!("\"{exe}\" {args} --with \"{exe}\"\0").encode_utf16().collect();
    let desktop: Vec<u16> = "ShelliteDesk\0".encode_utf16().collect();
    unsafe {
        let desk = CreateDesktopW(desktop.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
        assert!(!desk.is_null());
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: desktop.as_ptr() as _, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        assert_ne!(CreateProcessW(null(), line.as_mut_ptr(), null(), null(), 0, CREATE_NO_WINDOW, null(), null(), &si, &mut pi), 0);
        let mut code = 1;
        if WaitForSingleObject(pi.hProcess, 30_000) != WAIT_OBJECT_0 { TerminateProcess(pi.hProcess, 1); WaitForSingleObject(pi.hProcess, 5_000); }
        GetExitCodeProcess(pi.hProcess, &mut code);
        for h in [pi.hProcess, pi.hThread] { CloseHandle(h); }
        CloseDesktop(desk);
        code == 0
    }
}

/// It fails unless the program got the path `expect`.
fn answered(kind: &str, folder: &Path, say: &str, expect: &Path) -> bool {
    let name = if kind == "download" { "--name v1.html" } else { "" };
    let replace = if expect.exists() && kind == "download" { "--times 1 --replace" } else { "--times 2" };
    dialog(&format!("{kind} \"{}\" {name} --asks {replace} --say \"{say}\" --expect \"{}\"", folder.display(), expect.display()))
}

/// Many programs show their dialog a second time when they are idle, after it was hidden.
#[test]
#[ignore = "creates an isolated Windows desktop"]
fn the_dialog_of_windows_is_never_seen() {
    let folder = env::current_dir().unwrap(); // without a separator at the end, which would take the quote along
    let all = ["open", "many", "download", "open --busy", "open --busy-again --wait 900"].map(|kind| {
        let (kind, more) = kind.split_once(' ').unwrap_or((kind, ""));
        (kind, more, dialog(&format!("{kind} \"{}\" {more} --times 2 --unseen --say cancel", folder.display())))
    });
    let seen: Vec<_> = all.iter().filter(|a| !a.2).map(|a| (a.0, a.1)).collect();
    assert!(seen.is_empty(), "could be seen: {seen:?}");
}

#[test]
#[ignore = "creates an isolated Windows desktop"]
fn a_program_that_asks_elsewhere_gets_its_file() {
    let root = env::temp_dir().join(format!("shellite-answer-{}", std::process::id()));
    let other = root.join("other folder");
    fs::create_dir_all(&other).unwrap();
    let file = root.join("a.txt");
    fs::write(&file, "sample").unwrap();
    let full = other.join("new.html");
    let old = root.join("old.html");
    fs::write(&old, "sample").unwrap();
    let all = [
        ("a name", answered("download", &root, "new", &root.join("new.html"))),
        ("the proposed name", answered("download", &root, "accept", &root.join("v1.html"))),
        ("a full path", answered("download", &root, full.to_str().unwrap(), &full)),
        ("a file that is there already", answered("download", &root, "old.html", &old)),
        ("a file to open", answered("open", &root, "a.txt", &file)),
    ];
    fs::remove_dir_all(&root).unwrap();
    let lost: Vec<_> = all.iter().filter(|a| !a.1).map(|a| a.0).collect();
    assert!(lost.is_empty(), "did not arrive: {lost:?}");
}
