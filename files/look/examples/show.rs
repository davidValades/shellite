//! Shows a question or a menu, to look at: `show ask|grave|list|live|menu [light]`.
use shellite_look::{Look, ask::{Event, *}, menu};
use windows::{Win32::{Foundation::*, UI::WindowsAndMessaging::*}, core::*};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut look = Look::default();
    if args.iter().any(|a| a == "light") { look = Look { light: true, bg: 0xFAF7F6, line: 0xE6E0DE, hover: 0xEDE8E6, active: 0xE0DAD8, accent: 0xE06A2F, text: 0x201A18, dim: 0x6E6562 }; }
    let face = "Segoe UI Variable Text";
    let what = args.first().map_or("ask", |s| s.as_str());
    let a = match what {
        "grave" => Ask { head: "Empty the Recycle Bin?", text: "12 items, 3.4 GB. This cannot be undone.", glyph: Some('\u{E74D}'), grave: true, buttons: &[("Empty", Kind::Danger), ("Cancel", Kind::Normal)], first: 1, ..Default::default() },
        "list" => Ask { head: "The file is already there", text: r"C:\Users\ada\Pictures\Holidays\coast.jpg", glyph: Some('\u{E7BA}'), buttons: &[("Skip", Kind::Main), ("Replace", Kind::Normal), ("Cancel", Kind::Normal)], list: true, tick: Some("Do the same for the others"), ..Default::default() },
        _ => Ask { head: "Move “notes.txt” to the Recycle Bin?", glyph: Some('\u{E74D}'), buttons: &[("Move", Kind::Main), ("Cancel", Kind::Normal)], ..Default::default() },
    };
    if what == "live" {
        let begin = std::time::Instant::now();
        let first = Ask { head: "Calculating the checksum…", text: "holidays.zip", glyph: Some('\u{E928}'), buttons: &[("Cancel", Kind::Normal)], progress: Some(0.0), width: 620.0, ..Default::default() };
        let then = |e| match (e, begin.elapsed().as_secs_f32() / 3.0) {
            (Event::Moment, v) if v < 1.0 => Next::Progress(v),
            (Event::Moment, _) => Next::Turn(Ask { head: "SHA-256 checksum", text: "holidays.zip\n\nba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", glyph: Some('\u{E928}'), buttons: &[("Copy", Kind::Main), ("Close", Kind::Normal)], width: 620.0, ..Default::default() }),
            _ => Next::Close,
        };
        return println!("{:?}", live(0, look, face, &first, false, then));
    }
    if what != "menu" { return println!("{:?}", ask(0, look, face, &a)); }
    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if m == WM_INITMENUPOPUP {
                menu::opened(HMENU(w.0 as _), LOOK.get(), "Segoe UI Variable Text", |id| [None, Some('\u{E8C6}'), Some('\u{E8C8}'), Some('\u{E8AC}'), Some('\u{E74D}'), Some('\u{E946}')].get(id as usize).copied().flatten());
            }
            menu::message(m, w, l).unwrap_or_else(|| DefWindowProcW(h, m, w, l))
        }
    }
    thread_local! { static LOOK: std::cell::Cell<Look> = std::cell::Cell::new(Look::default()); }
    LOOK.set(look);
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("ShowMenu"), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, w!("ShowMenu"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
        let (m, sub) = (CreatePopupMenu().unwrap(), CreatePopupMenu().unwrap());
        for (i, s) in [w!("Folder"), w!("Shortcut"), w!("Text document")].iter().enumerate() { AppendMenuW(sub, MF_STRING, 20 + i, *s).unwrap(); }
        AppendMenuW(m, MF_POPUP, sub.0 as usize, w!("&New")).unwrap();
        AppendMenuW(m, MF_SEPARATOR, 0, None).unwrap();
        AppendMenuW(m, MF_STRING, 1, w!("Cu&t\tCtrl+X")).unwrap();
        AppendMenuW(m, MF_STRING, 2, w!("&Copy\tCtrl+C")).unwrap();
        AppendMenuW(m, MF_STRING | MF_GRAYED, 9, w!("Paste\tCtrl+V")).unwrap();
        AppendMenuW(m, MF_SEPARATOR, 0, None).unwrap();
        AppendMenuW(m, MF_STRING, 3, w!("Rena&me\tF2")).unwrap();
        AppendMenuW(m, MF_STRING, 4, w!("&Delete\tDel")).unwrap();
        AppendMenuW(m, MF_STRING | MF_CHECKED, 8, w!("Snap to the grid")).unwrap();
        AppendMenuW(m, MF_SEPARATOR, 0, None).unwrap();
        AppendMenuW(m, MF_STRING, 5, w!("P&roperties")).unwrap();
        let _ = SetForegroundWindow(h);
        println!("{}", TrackPopupMenu(m, TPM_RETURNCMD, 80, 60, None, h, None).0);
        menu::closed();
    }
}
