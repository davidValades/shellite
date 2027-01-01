//! The glass of what is chosen on the desktop, in place of the blue that Windows draws. Everything else about an icon is
//! still drawn by the list, and by the shell where the list is its own: pictures, overlays, names and where things can be
//! dropped. It is only told that the icon is neither chosen nor pointed at.
use crate::desk_widgets::high_contrast;
use crate::{desk_drop, desk_menu};
use shellite_look::glass::{self, Joined, Light, Sheet};
use std::cell::Cell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::DefSubclassProc;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    /// A contrast theme has colours of its own. Asked once for every time the list is painted.
    static PLAIN: Cell<bool> = const { Cell::new(false) };
    /// The keys were used last, not the mouse: only then a ring shows what they act on.
    static KEYS: Cell<bool> = const { Cell::new(false) };
    /// The icon that would take what is dragged, or -1. The bar puts its glass around it, see `desk_landing`.
    static TARGET: Cell<i32> = const { Cell::new(-1) };
}

/// Whether this icon would take what is dragged. False: the list has to show that itself.
pub(crate) fn target(list: HWND, n: i32, on: bool) -> bool {
    if high_contrast() {
        return false;
    }
    TARGET.set(if on { n } else { -1 });
    let _ = unsafe { InvalidateRect(Some(list), Some(&rect(list, n as usize, LVIR_BOUNDS)), false) };
    true
}
#[cfg(test)]
pub(crate) fn target_now() -> i32 {
    TARGET.get()
}

/// What the list gets, before it does. Nothing is kept from it.
pub(crate) unsafe fn message(list: HWND, m: u32, w: WPARAM) {
    let keys = match m {
        WM_KEYDOWN if w.0 != VK_CONTROL.0 as usize && w.0 != VK_SHIFT.0 as usize => true,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => false,
        _ => return,
    };
    if KEYS.replace(keys) != keys {
        unsafe {
            let at = SendMessageW(list, LVM_GETNEXTITEM, Some(WPARAM(usize::MAX)), Some(LPARAM(LVNI_FOCUSED as isize))).0;
            if at >= 0 {
                let _ = InvalidateRect(Some(list), Some(&rect(list, at as usize, LVIR_BOUNDS)), false);
            }
        }
    }
}

unsafe fn rect(list: HWND, n: usize, which: u32) -> RECT {
    let mut r = RECT { left: which as i32, ..Default::default() };
    unsafe { SendMessageW(list, LVM_GETITEMRECT, Some(WPARAM(n)), Some(LPARAM(&raw mut r as isize))) };
    r
}

/// `NM_CUSTOMDRAW` of the desktop's list, sent to its parent `h`. None: nothing to change.
pub(crate) unsafe fn draw(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    unsafe {
        let hdr = (l.0 as *const NMHDR).as_ref()?;
        if hdr.code != NM_CUSTOMDRAW || desk_menu::list(h) != Some(hdr.hwndFrom) {
            return None;
        }
        let (list, d) = (hdr.hwndFrom, l.0 as *mut NMCUSTOMDRAW);
        let stage = (*d).dwDrawStage;
        if stage == CDDS_PREPAINT {
            PLAIN.set(high_contrast());
        }
        if PLAIN.get() {
            return None;
        }
        let n = (*d).dwItemSpec;
        // While a list shows its selection without the keyboard, it says `CDIS_SELECTED` of every item.
        let is = |state: LIST_VIEW_ITEM_STATE_FLAGS| SendMessageW(list, LVM_GETITEMSTATE, Some(WPARAM(n)), Some(LPARAM(state.0 as isize))).0 != 0;
        let ringed = || KEYS.get() && GetFocus() == list && is(LVIS_FOCUSED);
        let scale = || GetDpiForWindow(list).max(96) as f32 / 96.0;
        match stage {
            CDDS_PREPAINT => Some(LRESULT(DefSubclassProc(h, m, w, l).0 | CDRF_NOTIFYITEMDRAW as isize)),
            // Something is being dragged over it: the list shows that.
            CDDS_ITEMPREPAINT if !is(LVIS_DROPHILITED) => {
                let result = DefSubclassProc(h, m, w, l).0;
                let chosen = is(LVIS_SELECTED);
                let hot = SendMessageW(list, LVM_GETHOTITEM, None, None).0 == n as isize && !desk_menu::held(VK_LBUTTON);
                // What is dragged has its glass where it is going to be.
                if (chosen || hot) && !desk_drop::busy() && TARGET.get() != n as i32 {
                    plate((*d).hdc, rect(list, n, LVIR_SELECTBOUNDS), rect(list, n, LVIR_LABEL), chosen, hot, scale());
                }
                (*d).uItemState = NMCUSTOMDRAW_DRAW_STATE_FLAGS((*d).uItemState.0 & !(CDIS_SELECTED.0 | CDIS_HOT.0 | CDIS_FOCUS.0));
                Some(LRESULT(result | if ringed() { CDRF_NOTIFYPOSTPAINT as isize } else { 0 }))
            }
            CDDS_ITEMPOSTPAINT if ringed() => {
                let result = DefSubclassProc(h, m, w, l);
                glass::draw((*d).hdc, Sheet::ring(light()), rect(list, n, LVIR_SELECTBOUNDS), Joined::default(), scale(), 1.0);
                Some(result)
            }
            _ => None,
        }
    }
}
/// The names are white on every wallpaper, whatever the theme is.
fn light() -> Light {
    let (accent, strength) = desk_menu::tinted();
    Light { light: false, accent, text: 0xffffff, strength }
}
unsafe fn plate(dc: HDC, r: RECT, name: RECT, chosen: bool, hot: bool, scale: f32) {
    let sheet = match (chosen, hot) {
        (true, true) => Sheet::chosen(light()).lit(),
        (true, false) => Sheet::chosen(light()),
        _ => Sheet::pointed(light()),
    };
    unsafe { glass::draw_on_wallpaper(dc, sheet, r, name.top, scale) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk_icons::native;
    use windows::core::*;
    use windows::Win32::System::Ole::OleInitialize;

    unsafe extern "system" fn wall(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        unsafe {
            if matches!(m, WM_ERASEBKGND | WM_PRINTCLIENT) {
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                for (part, c) in [(0, 0xffffff), (1, 0xd8a860), (2, 0x402818), (3, 0x000000)] {
                    shellite_look::paint::fill(HDC(w.0 as _), &RECT { top: r.bottom * part / 4, bottom: r.bottom * (part + 1) / 4, ..r }, c);
                }
                // A patterned band checks letters across a sharp change in brightness.
                for x in (0..r.right).step_by(4) {
                    let top = r.bottom / 4 + (x / 4 % 12) * 3;
                    shellite_look::paint::fill(HDC(w.0 as _), &RECT { left: x, right: x + 4, top, bottom: top + 44 }, 0xf3ebdf);
                }
                return LRESULT(1);
            }
            DefSubclassProc(h, m, w, l)
        }
    }

    #[test]
    #[ignore = "writes a picture of chosen icons: SHELLITE_DESK_PICTURE=out.png"]
    fn desk_glass_picture() {
        if !crate::away::away("desk_glass_picture --ignored") {
            return;
        }
        let out = std::env::var("SHELLITE_DESK_PICTURE").unwrap();
        let dir = std::env::temp_dir().join(format!("shellite-glass-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.clone();
        std::thread::spawn(move || unsafe {
            OleInitialize(None).unwrap();
            crate::away::newer_controls();
            let names = [
                "Informe.txt",
                "Notas del viaje a la montaña.txt",
                "Fotos",
                "Presupuesto.txt",
                "Receta.txt",
                "Plano.txt",
                "Lista.txt",
                "Ideas.txt",
                "Agenda.txt",
                "Carta.txt",
                "Curso.txt",
                "Mapa.txt",
            ];
            names.iter().for_each(|n| std::fs::write(path.join(n), n).unwrap());
            let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN, 0, 0, 420, 420, None, None, None, None).unwrap();
            let _ = windows::Win32::UI::Shell::SetWindowSubclass(root, Some(wall), 77, 0);
            let icons = native::create_for_test(root, &path).unwrap();
            desk_menu::begin(&icons);
            let _ = windows::Win32::UI::Shell::SetWindowSubclass(icons.window, Some(wall), 77, 0);
            desk_menu::dress("Segoe UI", Some("light=0\nopacity=90\nbg=13141a\nline=2a2b32\nhover=2a2b32\nactive=35363d\naccent=2dd4bf\ntext=f1f2f6\ndim=a5a8b4\n"));
            let pump = |ms: u64| {
                let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
                while std::time::Instant::now() < end {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&m);
                        DispatchMessageW(&m);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            };
            pump(1500);
            let list = desk_menu::list(icons.window).unwrap();
            let count = SendMessageW(list, LVM_GETITEMCOUNT, None, None).0 as usize;
            for n in (0..count).filter(|n| n % 4 != 3) {
                let i = LVITEMW { stateMask: LVIS_SELECTED, state: LVIS_SELECTED, ..Default::default() };
                SendMessageW(list, LVM_SETITEMSTATE, Some(WPARAM(n)), Some(LPARAM(&raw const i as isize)));
            }
            pump(500);
            let dc = GetDC(Some(root));
            let (memory, bitmap) = (CreateCompatibleDC(Some(dc)), CreateCompatibleBitmap(dc, 420, 420));
            let old = SelectObject(memory, bitmap.into());
            windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);
            let _ = PrintWindow(root, memory, 2);
            SelectObject(memory, old);
            crate::image::save_png(std::path::Path::new(&out), &crate::image::from_hbitmap(bitmap).unwrap()).unwrap();
            DestroyWindow(root).unwrap();
        })
        .join()
        .unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
