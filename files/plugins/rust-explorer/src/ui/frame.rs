#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};

// ---------- window frame ----------

/// Dark title bar in the bar's colours, rounded corners.
pub fn dark_title(h: HWND) {
    unsafe {
        let set = |attr: u32, v: i32| { DwmSetWindowAttribute(h, attr, &v as *const _ as _, 4); };
        set(20, !winrust_common::style::style().light() as i32); // immersive dark mode, except on the light style
        set(33, if winrust_common::style::style().square() { 1 } else { 2 }); // round corners, square in the terminal and tiling styles
        set(35, pal().bg as i32); // caption
        set(36, pal().text as i32); // caption text
        set(34, pal().line as i32); // border
        see_through(h);
    }
}

/// How opaque the whole window is, 0 to 255.
pub(super) fn opacity() -> u8 { (winrust_common::style::followed().unwrap_or(100).min(100) as u32 * 255 / 100) as u8 }

/// As clear as the glass of the bar was set to be. A window that is not does without the extra layer.
pub(super) unsafe fn see_through(h: HWND) {
    let alpha = opacity();
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
    let layered = ex & WS_EX_LAYERED as isize != 0;
    if alpha < 255 {
        if !layered { SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize); }
        SetLayeredWindowAttributes(h, 0, alpha, LWA_ALPHA);
    } else if layered {
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
    }
}

/// A live thumbnail can see the surface even while cloaked. Paint under the child controls
/// before Windows draws the first frame, while ShowWindow is still on the stack.
unsafe extern "system" fn first_frame(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
    if matches!(m, WM_NCPAINT | WM_ERASEBKGND | WM_ACTIVATE | WM_WINDOWPOSCHANGED) && IsWindowVisible(h) != 0 {
        RemoveWindowSubclass(h, Some(first_frame), id);
        // GetDC would respect WS_CLIPCHILDREN, leaving the unpainted list white.
        let dc = GetDCEx(h, ptr::null_mut(), DCX_CACHE);
        if !dc.is_null() {
            let mut r = RECT::default();
            if GetClientRect(h, &mut r) != 0 { fill_rect_solid(dc, &r, pal().bg); }
            ReleaseDC(h, dc);
        }
    }
    DefSubclassProc(h, m, wp, lp)
}

/// Shows a new window with `show`, but on screen only once it is painted: Windows puts a window up at once, and until its
/// first WM_PAINT what it had at its first size is plain white (#2552). Painting right after `show` is still too late now and
/// then; a cloaked window counts as visible, so it can paint before anyone sees it. The price is Windows' opening animation.
pub fn show_painted(h: HWND, show: impl FnOnce()) {
    unsafe {
        let cloak = |on: i32| { DwmSetWindowAttribute(h, DWMWA_CLOAK as u32, &on as *const _ as _, 4); };
        cloak(1);
        let host = arrive::host();
        if !host.is_null() { arrive::prepare(h); }
        SetWindowSubclass(h, Some(first_frame), 1, 0);
        show();
        RemoveWindowSubclass(h, Some(first_frame), 1);
        RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN | RDW_UPDATENOW);
        if host.is_null() { cloak(0); return; }
        // Whatever happened while it was shown may have made it opaque again.
        arrive::prepare(h);
        cloak(0);
        arrive::announce(h, host);
    }
}

/// Dark context menus / scrollbars for the whole process (uxtheme's unnamed exports 135 and 136). Missing = stays light.
pub fn dark_mode() {
    winrust_common::style::menus();
}

/// The WinRust style changed (the topbar's broadcast): the lists take the new colours and font, everything repaints.
pub unsafe fn restyle(h: HWND) {
    unsafe extern "system" fn each(c: HWND, _: LPARAM) -> i32 {
        let mut cls = [0u16; 32];
        let n = GetClassNameW(c, cls.as_mut_ptr(), 32).max(0) as usize;
        if String::from_utf16_lossy(&cls[..n]) == "SysListView32" {
            style_list(c);
        }
        1
    }
    NEW_W.set(0); // the New button is measured again with the new style's font
    let old_brush = BRUSH.replace(0);
    if old_brush != 0 { DeleteObject(old_brush as HGDIOBJ); }
    let (a, b) = FONTS.replace((0, 0)); // keep old fonts alive until the controls switch to their replacements
    let (list, glist, edit) = ST.with_borrow(|s| (s.main_list, s.glist, s.edit));
    if list.is_null() { EnumChildWindows(h, Some(each), 0); } // Recycle Bin owns its controls
    else {
        style_browser_list(list, edit);
        measure_columns(list, false);
        if ST.with_borrow(|s| s.thumbs && !s.grouped_icons) { if !viewmode::list() { thumb_spacing(list); } InvalidateRect(list, ptr::null(), 1); }
        if !glist.is_null() {
            style_browser_list(glist, edit);
            // a new style or DPI changes the row height (and the border's colour): re-fit the date group boxes
            resize_group_images();
            if ST.with_borrow(|s| s.grouped_icons) { thumb_spacing(glist); fit_group_metrics(glist); InvalidateRect(glist, ptr::null(), 0); }
        }
    }
    for f in [a, b].into_iter().filter(|&f| f != 0) {
        DeleteObject(f as HGDIOBJ);
    }
    dark_title(h);
    dark_mode();
    // the window class was registered with the old background brush (shows while a pane resizes)
    let old = SetClassLongPtrW(h, GCLP_HBRBACKGROUND, CreateSolidBrush(pal().bg) as isize);
    DeleteObject(old as HGDIOBJ);
    RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
}

/// Dark list: themed scrollbars and header, own colours and font, taller rows.
pub fn style_list(list: HWND) {
    style_list_with_font(list, BODY.create());
}

pub fn style_browser_list(list: HWND, edit: HWND) {
    let (body, _) = list_fonts();
    style_list_with_font(list, body);
    unsafe {
        SendMessageW(edit, WM_SETFONT, body as usize, 1);
        let hdr = SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND;
        if !hdr.is_null() { SetWindowSubclass(hdr, Some(hdr_sub), 2, 0); } // divider drags go through `resize_column`
    }
}

pub(crate) fn style_list_with_font(list: HWND, body: isize) {
    unsafe {
        let light = winrust_common::style::style().light(); // the dark scrollbar theme on a light list was #547
        SetWindowTheme(list, w(if light { "Explorer" } else { "DarkMode_Explorer" }).as_ptr(), ptr::null());
        let hdr = SendMessageW(list, LVM_GETHEADER, 0, 0) as HWND;
        SetWindowTheme(hdr, w(if light { "ItemsView" } else { "DarkMode_ItemsView" }).as_ptr(), ptr::null());
        for (m, c) in [(LVM_SETBKCOLOR, listbg()), (LVM_SETTEXTBKCOLOR, listbg()), (LVM_SETTEXTCOLOR, pal().text)] { SendMessageW(list, m, 0, c as isize); }
        SendMessageW(list, WM_SETFONT, body as usize, 1);
        row_height(list, SendMessageW(list, LVM_GETVIEW, 0, 0) == LV_VIEW_DETAILS as isize);
        SetWindowSubclass(list, Some(list_sub), 1, 0); // paints the column header (the theme alone leaves it dim)
    }
}
