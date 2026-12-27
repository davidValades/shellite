//! Run with the path to the explorer. Uses a private desktop and disposable repositories.
//! To inspect an existing tree, set SHELLITE_REPOS to a folder containing a shellite checkout.
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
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
        GetWindowRect(d, &mut r).unwrap();
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, r.right - r.left, r.bottom - r.top);
        let old = SelectObject(dc, b.into());
        let ok = PrintWindow(d, dc, 2).as_bool();
        SelectObject(dc, old);
        let saved = smooth_platform::image::from_hbitmap(b).map(|p| smooth_platform::image::save_png(picture, &p).is_ok());
        let _ = (DeleteObject(b.into()), DeleteDC(dc), ReleaseDC(None, screen));
        assert!(ok && saved == Some(true), "could not capture {}", picture.display());
    }
}
fn main() {
    let exe = std::env::args().nth(1).expect("path to shellite-files.exe");
    let dir = std::env::current_dir().unwrap().join("target/repo-check");
    std::fs::create_dir_all(&dir).unwrap();
    if std::env::var_os("SHELLITE_REPOS").is_none() {
        let root = dir.join(format!("projects-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for project in ["shellite", "clean"] {
            let status = std::process::Command::new("git").args(["init", "-q", "-b", "main"]).arg(root.join(project)).status().unwrap();
            assert!(status.success());
        }
        let project = root.join("shellite");
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .current_dir(&project)
                .args(["-c", "core.hooksPath=NUL", "-c", "commit.gpgsign=false", "-c", "user.name=Shellite", "-c", "user.email=demo@example.invalid"])
                .args(args)
                .status()
                .unwrap();
            assert!(status.success());
        };
        std::fs::write(project.join("README.md"), "# Shellite\n").unwrap();
        git(&["add", "README.md"]);
        git(&["commit", "-qm", "Crear el proyecto"]);
        std::fs::create_dir(project.join("src")).unwrap();
        std::fs::write(project.join("src/main.rs"), "fn main() {\n    println!(\"Archivos\");\n}\n").unwrap();
        git(&["add", "src/main.rs"]);
        git(&["commit", "-qm", "Mostrar los archivos del proyecto"]);
        git(&["tag", "v0.1.0"]);
        // Branches that part, meet and stay open, for the lines beside the history.
        let commit = |file: &str, message: &str| {
            std::fs::write(project.join(file), format!("{message}\n")).unwrap();
            git(&["add", file]);
            git(&["commit", "-qm", message]);
        };
        git(&["switch", "-qc", "vista-rapida"]);
        commit("vista.md", "Abrir la vista rápida con Espacio");
        commit("fotos.md", "Enseñar fotos y PDF");
        git(&["switch", "-qc", "airdrop"]);
        commit("airdrop.md", "Buscar dispositivos cercanos");
        git(&["switch", "-q", "main"]);
        commit("barra.md", "Limpiar la barra de herramientas");
        git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(&["merge", "-q", "--no-ff", "-m", "Unir la vista rápida", "vista-rapida"]);
        commit("ajustes.md", "Reunir los ajustes en seis páginas");
        std::fs::write(project.join("README.md"), "# Shellite\n\nExplorador de archivos\n").unwrap();
        git(&["add", "README.md"]);
        std::fs::write(project.join("src/main.rs"), "fn main() {\n    println!(\"Archivos, Cambios e Historial\");\n}\n").unwrap();
        std::fs::write(project.join("notas locales.md"), "Example\n").unwrap();
        // A readable branch with an incomplete Git database must never appear clean.
        std::fs::create_dir_all(root.join("unavailable/.git")).unwrap();
        std::fs::write(root.join("unavailable/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::env::set_var("SHELLITE_REPOS", root);
    }
    std::env::set_var("APPDATA", dir.join("roaming"));
    std::env::set_var("LOCALAPPDATA", dir.join("local"));
    std::env::set_var("SMOOTH_HOME", dir.join("local/Shellite"));
    std::thread::spawn(move || unsafe {
        let d = CreateDesktopW(&HSTRING::from(NAME), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        SetThreadDesktop(d).unwrap();
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        assert!(GetShellWindow().is_invalid());
        let p = start(&exe, &format!("\"{}\" --new-window", dir.display()));
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        wait(2300);
        let win = FindWindowW(w!("RustExplorer"), None).expect("browser");
        assert_eq!(pid(win), p.dwProcessId);
        let action = |k, i| {
            PostMessageW(Some(win), WM_APP + 4, WPARAM(k), LPARAM(i)).unwrap();
            wait(500);
        };
        let child = || FindWindowExW(Some(win), None, w!("ShelliteRepositories"), None);
        let title = || {
            let mut b = [0u16; 512];
            let n = GetWindowTextW(win, &mut b);
            String::from_utf16_lossy(&b[..n as usize])
        };
        let test = std::panic::catch_unwind(|| {
            println!("base {}", title());
            let _ = MoveWindow(win, 50, 50, 1120, 760, true);
            wait(350);
            action(20, 2);
            wait(3100);
            let page = child().expect("inline panel");
            let list = FindWindowExW(Some(win), None, w!("SysListView32"), None).unwrap();
            assert!(IsWindowVisible(page).as_bool() && !IsWindowVisible(list).as_bool());
            println!("repos {}", title());
            shoot(win, &dir.join("repos.png"));
            let edit = FindWindowExW(Some(page), None, w!("EDIT"), None).unwrap();
            let q = w!("shellite");
            SendMessageW(edit, WM_SETTEXT, Some(WPARAM(0)), Some(LPARAM(q.as_ptr() as isize)));
            wait(450);
            shoot(win, &dir.join("filter.png"));
            PostMessageW(Some(edit), WM_KEYDOWN, WPARAM(13), LPARAM(0)).unwrap();
            wait(900);
            println!("opened {}", title());
            assert!(title().to_lowercase().ends_with("shellite") && child().is_err());
            shoot(win, &dir.join("opened.png"));
            let project = FindWindowExW(Some(win), None, w!("ShelliteGitProject"), None).expect("Git tabs");
            let click = |x: i32, y: i32| {
                let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(win) as i32;
                let point = ((y * dpi / 96) << 16) | (x * dpi / 96);
                PostMessageW(Some(project), WM_LBUTTONUP, WPARAM(0), LPARAM(point as isize)).unwrap();
                wait(700);
            };
            click(165, 22);
            assert!(!IsWindowVisible(list).as_bool());
            shoot(win, &dir.join("changes.png"));
            click(100, 120);
            shoot(win, &dir.join("diff.png"));
            click(22, 65);
            click(285, 22);
            shoot(win, &dir.join("history.png"));
            click(100, 78);
            shoot(win, &dir.join("commit.png"));
            click(22, 65);
            let _ = MoveWindow(win, 50, 50, 440, 620, true);
            wait(500);
            shoot(win, &dir.join("history-small.png"));
            let _ = MoveWindow(win, 50, 50, 1120, 760, true);
            click(55, 22);
            assert!(IsWindowVisible(list).as_bool());
            // A key that ends up in the list behind the tab must not touch its files: F2 would open a name box there.
            let key = |to: HWND, vk: usize| {
                PostMessageW(Some(to), WM_KEYDOWN, WPARAM(vk), LPARAM(0)).unwrap();
                wait(300);
            };
            let naming = || SendMessageW(list, windows::Win32::UI::Controls::LVM_GETEDITCONTROL, None, None).0 != 0;
            key(list, 0x28);
            key(list, 0x71);
            assert!(naming(), "F2 names a file in the list");
            key(HWND(SendMessageW(list, windows::Win32::UI::Controls::LVM_GETEDITCONTROL, None, None).0 as _), 0x1b);
            click(165, 22);
            key(list, 0x71);
            assert!(!naming(), "F2 reached the hidden list");
            // Another branch, then F5: the tab stays, with the new branch.
            let checkout = |branch: &str| {
                let to = std::path::PathBuf::from(title());
                assert!(std::process::Command::new("git").arg("-C").arg(to).args(["switch", "-q", "-C", branch]).status().unwrap().success());
            };
            if std::env::var_os("SHELLITE_REPOS").is_some_and(|r| std::path::Path::new(&r).starts_with(&dir)) {
                checkout("otra-rama");
                action(7, 0);
                wait(700);
                assert!(!IsWindowVisible(list).as_bool());
                shoot(win, &dir.join("branch.png"));
                checkout("main");
                action(7, 0);
                wait(700);
            }
            // Into a folder of the project: the tabs stay where they are, on Files.
            click(55, 22);
            key(list, 0x24);
            key(list, 0x0d);
            wait(500);
            assert!(title().ends_with("src"), "{}", title());
            assert_eq!(FindWindowExW(Some(win), None, w!("ShelliteGitProject"), None).ok(), Some(project), "the tabs were made again");
            shoot(win, &dir.join("inside.png"));
            action(4, 0);
            click(165, 22);
            action(4, 0);
            assert!(child().is_ok());
            assert!(FindWindowExW(Some(win), None, w!("ShelliteGitProject"), None).is_err());
            action(5, 0);
            assert!(child().is_err());
            action(4, 0);
            action(7, 0);
            assert!(child().is_ok());
            action(3, 0);
            action(2, 1);
            assert!(child().is_ok());
            let _ = MoveWindow(win, 50, 50, 450, 620, true);
            wait(650);
            shoot(win, &dir.join("small.png"));
            let _ = MoveWindow(win, 50, 50, 1120, 760, true);
            wait(200);
            println!("open, back, forward, refresh, tab and resize OK");
        });
        let _ = PostMessageW(Some(win), WM_CLOSE, WPARAM(0), LPARAM(0));
        let result = code(&p, 5);
        let _ = (CloseHandle(p.hThread), CloseHandle(p.hProcess));
        test.unwrap();
        assert_eq!(result, Some(0));
    })
    .join()
    .unwrap();
}
