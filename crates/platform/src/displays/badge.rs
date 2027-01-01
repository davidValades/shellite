//! A large number on every screen for a moment, so that somebody sees which is which.
use crate::util::{monitors, thread};
use std::cell::RefCell;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const SHOWN: u32 = 3000;
thread_local!(static TEXTS: RefCell<Vec<(isize, String)>> = const { RefCell::new(vec![]) });

/// `all`: the handles of the monitors and what to write on each.
pub fn show(all: Vec<(isize, String)>) {
    thread("screen numbers", move || {
        run(all, SHOWN);
    });
}
/// How many there were.
fn run(all: Vec<(isize, String)>, time: u32) -> usize {
    let mut windows = vec![];
    for m in monitors() {
        let Some((_, text)) = all.iter().find(|x| x.0 == m.id) else { continue };
        let (size, gap) = ((180.0 * m.scale) as i32, (32.0 * m.scale) as i32);
        if let Ok(h) = open(m.x + gap, m.y + m.h - size - gap, size) {
            TEXTS.with_borrow_mut(|t| t.push((h.0 as isize, text.clone())));
            unsafe {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            windows.push(h);
        }
    }
    if windows.is_empty() {
        return 0;
    }
    unsafe {
        // Without a window the timer belongs to this thread, and so does its message.
        let timer = SetTimer(None, 0, time, None);
        let mut m = MSG::default();
        while timer != 0 && GetMessageW(&mut m, None, 0, 0).as_bool() && !(m.hwnd.is_invalid() && m.message == WM_TIMER) {
            DispatchMessageW(&m);
        }
        let _ = KillTimer(None, timer);
        for h in &windows {
            let _ = DestroyWindow(*h);
        }
    }
    windows.len()
}
fn open(x: i32, y: i32, size: i32) -> windows::core::Result<HWND> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: w!("ShelliteNumber"), ..Default::default() };
        // The second time it is there already.
        RegisterClassW(&class);
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let h = CreateWindowExW(style, class.lpszClassName, w!(""), WS_POPUP, x, y, size, size, None, None, Some(hi.into()), None)?;
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 235, LWA_ALPHA);
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        Ok(h)
    }
}
extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m != WM_PAINT {
        return unsafe { DefWindowProcW(h, m, w, l) };
    }
    let text = TEXTS.with_borrow(|t| t.iter().find(|x| x.0 == h.0 as isize).map(|x| x.1.clone())).unwrap_or_default();
    unsafe {
        let mut p = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut p);
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        FillRect(dc, &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        let font = CreateFontW(-r.bottom * 3 / 5, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let old = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0xff_ffff));
        let mut text: Vec<u16> = HSTRING::from(text).to_vec();
        DrawTextW(dc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
        let _ = EndPaint(h, &p);
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a desktop of its own, so nobody sees them.
    #[test]
    fn numbers_come_and_go() {
        if !crate::away::away("numbers_come_and_go") {
            return;
        }
        let all: Vec<_> = monitors().iter().enumerate().map(|(i, m)| (m.id, (i + 1).to_string())).collect();
        let there = || unsafe { FindWindowW(w!("ShelliteNumber"), None) }.is_ok();
        let n = all.len();
        let other = std::thread::spawn(move || run(all, 400));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(there());
        assert_eq!(other.join().unwrap(), n);
        assert!(!there());
        assert_eq!(run(vec![(0, "1".into())], 10), 0);
    }
}
