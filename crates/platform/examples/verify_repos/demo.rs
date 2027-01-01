//! Real explorer frames for docs/demo. Only entered with a fresh disposable fixture.
use super::*;
use std::path::Path;

pub const README: &str = "# Shellite\n\nTu escritorio de Windows 11, en Rust.\n\n## Repositorios\n\n- Explora las ramas\n- Compara dos commits\n- Prepara tus cambios\n\n## Atajos\n\n| Tecla | Acción |\n| --- | --- |\n| D | Dividir la vista |\n| F3 | Siguiente bloque |\n| M | Marcar commit |\n";

pub const README_EN: &str = "# Shellite\n\nYour Windows 11 desktop, in Rust.\n\n## Repositories\n\n- Explore the branches\n- Compare two commits\n- Prepare your changes\n\n## Shortcuts\n\n| Key | Action |\n| --- | --- |\n| D | Split the view |\n| F3 | Next block |\n| M | Mark a commit |\n";

pub unsafe fn capture(win: HWND, page: HWND, dir: &Path, english: bool) {
    unsafe {
        assert_eq!(windows::Win32::UI::HiDpi::GetDpiForWindow(win), 96, "capture at 100% scaling");
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        let snap = |name: &str| shoot(win, &dir.join(format!("{name}.png")));
        let mouse = |to, msg, x: i32, y: i32| {
            PostMessageW(Some(to), msg, WPARAM(0), LPARAM(((y << 16) | x) as isize)).unwrap();
            wait(750);
        };
        // The list gains group headings as repositories finish loading. Open by name.
        let search = FindWindowExW(Some(page), None, w!("EDIT"), None).unwrap();
        SendMessageW(search, WM_SETTEXT, Some(WPARAM(0)), Some(LPARAM(w!("shellite").as_ptr() as isize)));
        wait(450);
        PostMessageW(Some(search), WM_KEYDOWN, WPARAM(13), LPARAM(0)).unwrap();
        wait(1200);
        let mut title = [0u16; 512];
        let len = GetWindowTextW(win, &mut title);
        assert!(String::from_utf16_lossy(&title[..len as usize]).to_lowercase().ends_with("shellite"), "unexpected project");
        let side = FindWindowExW(Some(win), None, w!("ShelliteRepositorySide"), None).unwrap();
        wait(900);
        snap("folder");
        mouse(side, WM_LBUTTONUP, 60, 172);
        let panel = FindWindowExW(Some(win), None, w!("ShelliteGitProject"), None).unwrap();
        let key = |vk| {
            PostMessageW(Some(panel), WM_KEYDOWN, WPARAM(vk), LPARAM(0)).unwrap();
            wait(220);
        };
        let click = |x, y| mouse(panel, WM_LBUTTONUP, x, y);
        key(0x1b);
        wait(1800);
        snap("history");
        click(60, 200);
        wait(1000);
        snap("filter");
        click(60, 140);
        wait(1000);
        key(0x28);
        key(0x4d);
        snap("marked");
        key(0x26);
        snap("target");
        key(0x5d); // Applications key. Native popup menus have a separate window.
        wait(350);
        let popup = FindWindowExW(None, None, w!("#32768"), None).expect("commit actions");
        assert_eq!(pid(popup), pid(win));
        shoot(popup, &dir.join("menu.png"));
        PostMessageW(Some(win), WM_CANCELMODE, WPARAM(0), LPARAM(0)).unwrap();
        wait(350);
        assert!(!IsWindowVisible(popup).as_bool());
        key(0x43);
        wait(900);
        snap("unified");
        key(0x44);
        snap("split");
        key(9);
        key(0x23);
        key(0x0d);
        snap("file");
        click(22, 65);
        click(165, 22);
        let edit = FindWindowExW(Some(panel), None, w!("EDIT"), None).unwrap();
        assert!(IsWindowVisible(edit).as_bool());
        key(9);
        snap("changes");
        let parts = if english { ["Up", "da", "te ", "the ", "guide ", "to ", "Git"] } else { ["Act", "ual", "izar ", "la ", "guía ", "de ", "Git"] };
        for (i, part) in parts.iter().enumerate() {
            let s = HSTRING::from(*part);
            SendMessageW(edit, 0x00c2, Some(WPARAM(1)), Some(LPARAM(s.as_ptr() as isize)));
            wait(80);
            snap(&format!("typing{i}"));
        }
        click(52, 22);
        wait(800);
        let side = FindWindowExW(Some(win), None, w!("ShelliteRepositorySide"), None).unwrap();
        mouse(side, WM_LBUTTONUP, 48, 92);
        snap("reader");
        println!("demo frames ready");
    }
}
