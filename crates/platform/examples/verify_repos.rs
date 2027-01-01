//! Run with the path to the explorer. Uses a private desktop and disposable repositories.
//! Append `--demo en` or `--demo es` for screenshots with matching sample text and interface.
//! To inspect an existing tree, set SHELLITE_REPOS to a folder containing a shellite checkout.
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "verify_repos/demo.rs"]
mod demo;

fn start(exe: &str, args: &str, desktop: &str) -> PROCESS_INFORMATION {
    let mut line: Vec<u16> = format!("\"{exe}\" {args}").encode_utf16().chain([0]).collect();
    let mut desk: Vec<u16> = format!("WinSta0\\{desktop}").encode_utf16().chain([0]).collect();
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
    // Started by the explorer in the place of an editor: note down what it was given.
    if let (Some(out), Some(project)) = (std::env::var_os("SHELLITE_OPENED"), std::env::args().nth(1).filter(|a| std::path::Path::new(a).is_dir())) {
        return std::fs::write(out, format!("{project}\n{}", std::env::current_dir().unwrap().display())).unwrap();
    }
    let exe = std::env::args().nth(1).expect("path to shellite-files.exe");
    let filming = std::env::args().nth(2).as_deref() == Some("--demo");
    let language = match (filming, std::env::args().nth(3).as_deref()) {
        (true, Some("en")) => "en",
        (true, Some("es")) => "es",
        _ => "", // Follow Windows, as in the original demo.
    };
    let english = language == "en";
    let say = |es: &'static str, en: &'static str| if english { en } else { es };
    if filming {
        assert!(std::env::var_os("SHELLITE_REPOS").is_none(), "demo requires disposable repositories");
    }
    let dir = std::env::current_dir().unwrap().join("target").join("repo-check");
    std::fs::create_dir_all(&dir).unwrap();
    if std::env::var_os("SHELLITE_REPOS").is_none() {
        let root = dir.join(format!("projects-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for project in ["shellite", "clean"] {
            if filming && project == "clean" {
                continue; // Empty repositories show their absolute path instead of a commit message.
            }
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
        git(&["commit", "-qm", say("Crear el proyecto", "Create the project")]);
        std::fs::create_dir(project.join("src")).unwrap();
        std::fs::write(project.join("src/main.rs"), say("fn main() {\n    println!(\"Archivos\");\n}\n", "fn main() {\n    println!(\"Files\");\n}\n")).unwrap();
        git(&["add", "src/main.rs"]);
        git(&["commit", "-qm", say("Mostrar los archivos del proyecto", "Show the files of the project")]);
        git(&["tag", "v0.1.0"]);
        // Branches that part, meet and stay open, for the lines beside the history.
        let commit = |file: &str, message: &str| {
            std::fs::write(project.join(file), format!("{message}\n")).unwrap();
            git(&["add", file]);
            git(&["commit", "-qm", message]);
        };
        git(&["switch", "-qc", say("vista-rapida", "quick-look")]);
        commit(say("vista.md", "look.md"), say("Abrir la vista rápida con Espacio", "Open the quick look with Space"));
        commit(say("fotos.md", "photos.md"), say("Enseñar fotos y PDF", "Show photos and PDF"));
        git(&["switch", "-qc", "airdrop"]);
        commit("airdrop.md", say("Buscar dispositivos cercanos", "Look for devices nearby"));
        git(&["switch", "-q", "main"]);
        commit(say("barra.md", "bar.md"), say("Limpiar la barra de herramientas", "Tidy the toolbar"));
        git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        git(&["merge", "-q", "--no-ff", "-m", say("Unir la vista rápida", "Merge the quick look"), say("vista-rapida", "quick-look")]);
        std::fs::write(project.join("README.md"), say("# Shellite\n\nExplorador de proyectos\n", "# Shellite\n\nProject explorer\n")).unwrap();
        let code = if english {
            "fn main() {\n    println!(\"Projects\");\n}\n"
        } else if filming {
            "fn main() {\n    println!(\"Proyectos\");\n}\n"
        } else {
            "fn main() {\n    println!(\"Archivos y ajustes\");\n}\n"
        };
        std::fs::write(project.join("src/main.rs"), code).unwrap();
        git(&["add", "README.md", "src/main.rs"]);
        commit(say("ajustes.md", "settings.md"), say("Reunir los ajustes en seis páginas", "Bring the settings together in six pages"));
        std::fs::write(project.join("README.md"), say("# Trabajo guardado\n", "# Saved work\n")).unwrap();
        git(&["stash", "push", "-q", "-m", say("Borrador del README", "README draft")]);
        let readme = if filming { say(demo::README, demo::README_EN) } else { "# Shellite\n\nExplorador de archivos\n" };
        std::fs::write(project.join("README.md"), readme).unwrap();
        git(&["add", "README.md"]);
        std::fs::write(project.join("src/main.rs"), say("fn main() {\n    println!(\"Archivos, Cambios e Historial\");\n}\n", "fn main() {\n    println!(\"Files, Changes and History\");\n}\n"))
            .unwrap();
        std::fs::write(project.join(say("notas locales.md", "local notes.md")), "Example\n").unwrap();
        // Others, at rest or not, for the order of the list.
        for (group, name, message, days, change) in [
            ("personal", say("api-pedidos", "orders-api"), say("Valida las direcciones de envío", "Check the delivery addresses"), 1, true),
            ("personal", say("recetas", "recipes"), say("Lista de la compra", "Shopping list"), 2, false),
            (say("trabajo", "work"), say("panel-clientes", "customer-panel"), say("Filtro por provincia", "Filter by region"), 3, false),
            (say("trabajo", "work"), say("informes", "reports"), say("Gráfica de ventas por semana", "Chart of sales by week"), 6, false),
            ("personal", say("mapa-rutas", "route-map"), say("Guarda el mapa sin conexión", "Keep the map offline"), 12, false),
        ] {
            let there = root.join(group).join(name);
            let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() - days * 86_400 - 9000;
            let git = |args: &[&str]| {
                let status = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&there)
                    .args(["-c", "core.hooksPath=NUL", "-c", "commit.gpgsign=false", "-c", "user.name=Ada", "-c", "user.email=demo@example.invalid"])
                    .args(args)
                    .envs([("GIT_AUTHOR_DATE", format!("{when} +0100")), ("GIT_COMMITTER_DATE", format!("{when} +0100"))])
                    .status()
                    .unwrap();
                assert!(status.success());
            };
            std::fs::create_dir_all(&there).unwrap();
            git(&["init", "-q", "-b", "main"]);
            std::fs::write(there.join("README.md"), format!("# {name}\n")).unwrap();
            git(&["add", "README.md"]);
            git(&["commit", "-qm", message]);
            if name == say("informes", "reports") {
                git(&["config", "remote.origin.url", "https://example.invalid/informes"]);
                git(&["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"]);
                git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
                git(&["branch", "-q", "--set-upstream-to=origin/main"]);
                git(&["commit", "-q", "--allow-empty", "-m", message]);
            }
            if change {
                std::fs::write(there.join(say("notas.md", "notes.md")), "x\n").unwrap();
            }
        }
        // A readable branch with an incomplete Git database must never appear clean.
        if !filming {
            std::fs::create_dir_all(root.join("unavailable/.git")).unwrap();
            std::fs::write(root.join("unavailable/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        std::env::set_var("SHELLITE_REPOS", root);
    }
    std::env::set_var("APPDATA", dir.join("roaming"));
    std::env::set_var("LOCALAPPDATA", dir.join("local"));
    std::env::set_var("SMOOTH_HOME", dir.join("local/Shellite"));
    std::env::set_var("SHELLITE_OPENED", dir.join("opened.txt"));
    // Exercise the graph even when the disposable project has a README.
    std::fs::create_dir_all(dir.join("roaming/rust-explorer")).unwrap();
    std::fs::write(dir.join("roaming/rust-explorer/git-pane-branches"), "").unwrap();
    std::fs::create_dir_all(dir.join("local/Shellite")).unwrap();
    std::fs::write(dir.join("local/Shellite/folder-language.txt"), language).unwrap();
    let _ = std::fs::remove_file(dir.join("roaming/WinRust/repo-editor.txt"));
    let _ = std::fs::remove_file(dir.join("roaming/WinRust/repo-pending.txt"));
    std::thread::spawn(move || unsafe {
        let desktop = format!("ShelliteRepositoryTest-{}", std::process::id());
        let d = CreateDesktopW(&HSTRING::from(&desktop), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        SetThreadDesktop(d).unwrap();
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        assert!(GetShellWindow().is_invalid());
        let p = start(&exe, &format!("\"{}\" --new-window", dir.display()), &desktop);
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        // The preloaded window shares the class and can be first in Z order.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let win = 'ready: loop {
            let mut last = None;
            while let Ok(h) = FindWindowExW(None, last, w!("RustExplorer"), None) {
                if pid(h) == p.dwProcessId && IsWindowVisible(h).as_bool() {
                    break 'ready h;
                }
                last = Some(h);
            }
            if let Some(exit) = code(&p, 0) {
                panic!("file manager exited before showing its window ({exit})");
            }
            if std::time::Instant::now() >= deadline {
                let _ = TerminateProcess(p.hProcess, 1);
                panic!("file manager did not show a window within 10 seconds");
            }
            wait(50);
        };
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
            action(31, 0);
            wait(if filming { 6500 } else { 3100 });
            let page = child().expect("inline panel");
            let list = FindWindowExW(Some(win), None, w!("SysListView32"), None).unwrap();
            assert!(IsWindowVisible(page).as_bool() && !IsWindowVisible(list).as_bool());
            println!("repos {}", title());
            shoot(win, &dir.join("repos.png"));
            // One click shows the graph beside the list, two go in, and a commit leads to itself.
            let side = FindWindowExW(Some(win), None, w!("ShelliteRepositorySide"), None).expect("the graph beside the list");
            assert!(IsWindowVisible(side).as_bool());
            if filming {
                return demo::capture(win, page, &dir, english);
            }
            let at = |to: HWND, message: u32, x: i32, y: i32| {
                let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(win) as i32;
                PostMessageW(Some(to), message, WPARAM(0), LPARAM((((y * dpi / 96) << 16) | (x * dpi / 96)) as isize)).unwrap();
                wait(700);
            };
            // This very program is the editor from now on.
            let choice = dir.join("roaming/WinRust/repo-editor.txt");
            std::fs::write(&choice, std::env::current_exe().unwrap().to_string_lossy().as_bytes()).unwrap();
            at(page, WM_LBUTTONUP, 80, 68 + 34 + 54 + 27);
            assert!(child().is_ok(), "one click stays in the list");
            shoot(win, &dir.join("selected.png"));
            at(page, WM_LBUTTONDBLCLK, 80, 68 + 34 + 27);
            wait(400);
            assert!(child().is_err(), "two clicks go into the project");
            let inside = title();
            action(4, 0);
            wait(2500);
            let page = child().expect("back in the list");
            let side = FindWindowExW(Some(win), None, w!("ShelliteRepositorySide"), None).unwrap();
            shoot(win, &dir.join("back.png"));
            // The chosen editor gets the folder, and starts in it.
            let opened = dir.join("opened.txt");
            let _ = std::fs::remove_file(&opened);
            let mut area = RECT::default();
            GetClientRect(side, &mut area).unwrap();
            let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(win) as i32;
            at(side, WM_LBUTTONUP, area.right * 96 / dpi / 2 - 20, area.bottom * 96 / dpi - 30);
            wait(1500);
            let told = std::fs::read_to_string(&opened).expect("the editor was started");
            let told: Vec<_> = told.lines().collect();
            assert_eq!(told, [inside.as_str(), inside.as_str()]);
            at(side, WM_LBUTTONUP, 200, 114 + 44 + 34 + 26);
            wait(900);
            assert_eq!(title(), inside);
            assert!(!IsWindowVisible(list).as_bool(), "the commit is shown, not the files");
            shoot(win, &dir.join("commit-from-list.png"));
            action(4, 0);
            wait(1500);
            let page = child().unwrap_or(page);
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
            // Beside the files of a project is its graph, without the list of projects being open.
            let beside = || FindWindowExW(Some(win), None, w!("ShelliteRepositorySide"), None).ok().filter(|h| IsWindowVisible(*h).as_bool());
            let side = beside().expect("the graph beside the files");
            let edges = |h: HWND| {
                let mut r = RECT::default();
                GetWindowRect(h, &mut r).unwrap();
                r
            };
            assert!(IsWindowVisible(list).as_bool() && edges(list).right <= edges(side).left, "the files keep their place");
            let tabs = || FindWindowExW(Some(win), None, w!("ShelliteGitProject"), None).is_ok_and(|h| IsWindowVisible(h).as_bool());
            assert!(!tabs() && edges(list).top == edges(side).top, "the folder looks like any other");
            action(32, 0);
            assert!(beside().is_none(), "switched off");
            action(32, 0);
            assert!(beside().is_some(), "and on again");
            let _ = MoveWindow(win, 50, 50, 700, 620, true);
            wait(400);
            assert!(beside().is_none() && !tabs(), "no room for both");
            action(32, 0);
            assert!(tabs() && !IsWindowVisible(list).as_bool(), "the history instead of the files");
            PostMessageW(Some(list), WM_KEYDOWN, WPARAM(0x1b), LPARAM(0)).unwrap();
            wait(400);
            assert!(!tabs() && IsWindowVisible(list).as_bool(), "and back");
            let _ = MoveWindow(win, 50, 50, 1120, 760, true);
            wait(700);
            let side = beside().expect("there is room again");
            at(side, WM_LBUTTONUP, 60, 114 + 44 + 14);
            assert!(tabs() && beside().is_none(), "the references link opens the history");
            let history = FindWindowExW(Some(win), None, w!("ShelliteGitProject"), None).unwrap();
            for c in "borrador".chars() {
                PostMessageW(Some(history), WM_CHAR, WPARAM(c as usize), LPARAM(0)).unwrap();
            }
            wait(350);
            shoot(win, &dir.join("refs-search.png"));
            PostMessageW(Some(history), WM_KEYDOWN, WPARAM(13), LPARAM(0)).unwrap();
            wait(950);
            shoot(win, &dir.join("stash.png"));
            at(history, WM_LBUTTONUP, 55, 22);
            let side = beside().expect("back at the graph");
            let area = edges(side);
            let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(win) as i32;
            at(side, WM_LBUTTONUP, 40, (area.bottom - area.top) * 96 / dpi - 30);
            assert!(!IsWindowVisible(list).as_bool() && beside().is_none(), "the first button leads to the changes");
            assert!(tabs(), "with the tabs");
            let project = FindWindowExW(Some(win), None, w!("ShelliteGitProject"), None).expect("Git tabs");
            at(project, WM_LBUTTONUP, 55, 22);
            assert!(IsWindowVisible(list).as_bool() && beside().is_some() && !tabs(), "back at the files");
            let click = |x: i32, y: i32| {
                let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(win) as i32;
                let point = ((y * dpi / 96) << 16) | (x * dpi / 96);
                PostMessageW(Some(project), WM_LBUTTONUP, WPARAM(0), LPARAM(point as isize)).unwrap();
                wait(700);
            };
            click(165, 22);
            assert!(!IsWindowVisible(list).as_bool());
            shoot(win, &dir.join("changes.png"));
            let message = FindWindowExW(Some(project), None, w!("EDIT"), None).expect("commit message");
            let draft = w!("Actualizar la guía del proyecto");
            // EM_REPLACESEL simulates typing, including EN_CHANGE on a multiline edit.
            SendMessageW(message, 0x00c2, Some(WPARAM(1)), Some(LPARAM(draft.as_ptr() as isize)));
            wait(350);
            shoot(win, &dir.join("commit-draft.png"));
            click(100, 200);
            assert!(!IsWindowVisible(message).as_bool(), "the preview has no commit controls");
            shoot(win, &dir.join("diff.png"));
            click(22, 65);
            assert!(IsWindowVisible(message).as_bool(), "the editor returns after the preview");
            let mut text = [0u16; 128];
            let n = SendMessageW(message, WM_GETTEXT, Some(WPARAM(text.len())), Some(LPARAM(text.as_mut_ptr() as isize))).0;
            assert_eq!(String::from_utf16_lossy(&text[..n as usize]), "Actualizar la guía del proyecto");
            click(285, 22);
            shoot(win, &dir.join("history.png"));
            // Select a branch without switching HEAD, then get the unfiltered graph back.
            click(60, 125 + 2 * 30 + 15);
            shoot(win, &dir.join("branch-filter.png"));
            click(60, 125 + 15);
            at(project, WM_MOUSEMOVE, 155, 64);
            shoot(win, &dir.join("pull-hover.png"));
            click(360, 44 + 44 + 37 + 26);
            shoot(win, &dir.join("commit.png"));
            let diff_key = |vk| {
                PostMessageW(Some(project), WM_KEYDOWN, WPARAM(vk), LPARAM(0)).unwrap();
                wait(350);
            };
            diff_key(0x44);
            shoot(win, &dir.join("split.png"));
            diff_key(9);
            diff_key(0x23);
            diff_key(0x0d);
            shoot(win, &dir.join("split-file.png"));
            diff_key(0x57);
            wait(500);
            diff_key(0x72);
            let _ = MoveWindow(win, 50, 50, 640, 620, true);
            diff_key(9);
            shoot(win, &dir.join("commit-small.png"));
            diff_key(0x1b);
            let _ = MoveWindow(win, 50, 50, 1120, 760, true);
            click(22, 65);
            if std::env::var_os("SHELLITE_REPOS").is_some_and(|r| std::path::Path::new(&r).starts_with(&dir)) {
                diff_key(0x28); // previous commit
                diff_key(0x4d); // mark the base
                diff_key(0x26);
                diff_key(0x43); // compare with the current row
                wait(700);
                shoot(win, &dir.join("compare.png"));
                click(22, 65);
                for vk in [0x42, 0x54] {
                    diff_key(vk);
                    // The hidden draft and the temporary reference editor are siblings.
                    let first = FindWindowExW(Some(project), None, w!("EDIT"), None).unwrap();
                    let name = if first == message { FindWindowExW(Some(project), Some(first), w!("EDIT"), None).expect("reference name") } else { first };
                    assert!(IsWindowVisible(name).as_bool() && name != message);
                    shoot(win, &dir.join(if vk == 0x42 { "branch-name.png" } else { "tag-name.png" }));
                    PostMessageW(Some(name), WM_KEYDOWN, WPARAM(0x1b), LPARAM(0)).unwrap();
                    wait(300);
                    assert!(!IsWindowVisible(name).as_bool(), "Esc cancels reference creation");
                }
            }
            let _ = MoveWindow(win, 50, 50, 440, 620, true);
            wait(500);
            shoot(win, &dir.join("history-small.png"));
            click(90, 101);
            shoot(win, &dir.join("references-small.png"));
            click(90, 101);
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
            // Into a folder of the project: it stays the same project.
            click(55, 22);
            key(list, 0x24);
            key(list, 0x0d);
            wait(500);
            assert!(title().ends_with("src"), "{}", title());
            assert_eq!(FindWindowExW(Some(win), None, w!("ShelliteGitProject"), None).ok(), Some(project), "the project was opened again");
            assert!(beside().is_some(), "a folder further in belongs to it, too");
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
