//! Left edge of the README / branches pane. The preference is in logical pixels
//! and survives switching between a project folder and the list of repositories.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

#[derive(Clone, Copy)]
struct Drag {
    offset: i32,
    before: Option<i32>,
}

thread_local! {
    static WIDTH: Cell<Option<i32>> = const { Cell::new(None) };
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
}

fn file() -> PathBuf { place_file().with_file_name("git-pane-width") }

pub(super) fn restore() {
    WIDTH.set(fs::read_to_string(file()).ok().and_then(|s| s.trim().parse().ok()).filter(|&w| w >= 300));
}

fn save() {
    let path = file();
    if let Some(width) = WIDTH.get() {
        if let Some(dir) = path.parent() { let _ = fs::create_dir_all(dir); }
        let _ = fs::write(path, width.to_string());
    } else { let _ = fs::remove_file(path); }
}

/// Preserve the automatic layout until the first drag. Never shrink the
/// neighbouring list below its usable width, even on a smaller monitor.
pub(super) fn width(space: i32, folder: bool) -> i32 {
    if space < sc(if folder { 760 } else { 700 }) { return 0; }
    match WIDTH.get() {
        Some(w) => sc(w).clamp(sc(300), space - sc(if folder { 360 } else { 340 })),
        None if folder => (space / 3).clamp(sc(300), sc(400)),
        None => (space * 2 / 5).clamp(sc(310), sc(430)),
    }
}

pub(super) fn edge(x: i32) -> bool { (0..sc(10)).contains(&x) }
pub(super) fn dragging() -> bool { DRAG.get().is_some() }
pub(super) fn reset() { DRAG.set(None); }

unsafe fn resize(h: HWND, width: Option<i32>) {
    if WIDTH.replace(width) != width {
        ui::relayout_pane(h);
        InvalidateRect(h, ptr::null(), 0);
    }
}

fn logical(px: i32) -> i32 { (px as f32 / ui::scale()).round() as i32 }

unsafe fn move_edge(h: HWND, x: i32, current: i32, drag: Drag) {
    // x is relative to the moving pane. Its right edge stays fixed.
    if x != drag.offset {
        resize(h, Some(logical(current + drag.offset - x).max(300)));
    }
}

pub(super) unsafe fn cancel(h: HWND) {
    if let Some(drag) = DRAG.take() {
        if GetCapture() == h { ReleaseCapture(); }
        resize(h, drag.before);
        InvalidateRect(h, ptr::null(), 0);
    }
}

pub(super) unsafe fn cursor(h: HWND) -> bool {
    let mut pt = POINT::default();
    if dragging() || (GetCursorPos(&mut pt) != 0 && ScreenToClient(h, &mut pt) != 0 && edge(pt.x)) {
        SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEWE));
        return true;
    }
    false
}

pub(super) unsafe fn mouse(h: HWND, m: u32, x: i32, current: i32) -> bool {
    match m {
        WM_LBUTTONDOWN if edge(x) => {
            SetCapture(h);
            if GetCapture() == h {
                DRAG.set(Some(Drag { offset: x, before: WIDTH.get() }));
                SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEWE));
                InvalidateRect(h, ptr::null(), 0);
            }
        }
        WM_LBUTTONDBLCLK if edge(x) => {
            resize(h, None);
            save();
        }
        WM_MOUSEMOVE | WM_LBUTTONUP if dragging() => {
            let Some(drag) = DRAG.get() else { return false };
            move_edge(h, x, current, drag);
            if m == WM_LBUTTONUP {
                DRAG.set(None);
                if GetCapture() == h { ReleaseCapture(); }
                if WIDTH.get() != drag.before {
                    // Save the width actually visible if the pointer went beyond the limit.
                    let mut r = RECT::default();
                    GetClientRect(h, &mut r);
                    WIDTH.set(Some(logical(r.right).max(300)));
                    save();
                }
                InvalidateRect(h, ptr::null(), 0);
            }
        }
        WM_CANCELMODE | WM_CAPTURECHANGED if dragging() => cancel(h),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_width_for_both_views_and_narrow_windows_do_not_overwrite_it() {
        WIDTH.set(Some(640));
        for folder in [true, false] {
            assert_eq!(width(690, folder), 0);
            assert_eq!(width(800, folder), if folder { 440 } else { 460 });
            assert_eq!(width(1200, folder), 640);
        }
        WIDTH.set(Some(i32::MAX));
        assert_eq!(width(1000, true), 640);
        WIDTH.set(None);
        assert_eq!(width(1200, false), 430);
        assert_eq!(width(1200, true), 400);
    }

    #[test]
    fn grip_is_separate_from_tab_buttons() {
        assert!(!edge(-1) && edge(0) && edge(9) && !edge(10) && !edge(16));
    }
}
