//! With an effect chosen in Shellite, the picture of a new window comes out of its icon on the bar. Nobody else may see the window
//! before that, but it is open all the same: it has the keyboard and takes clicks. So it is as good as clear until Shellite says
//! that the picture lies over it. The other half is `crates/platform/src/arrive.rs`, with the same names and numbers.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

/// With nothing at all to see, clicks would go to the window below.
const BARELY: u8 = 1;
const COMING: WPARAM = 1;
const SEEN: WPARAM = 2;
/// The timer and the subclass.
const ID: usize = 0x5348;
/// Without an answer by then it is seen without an effect, and this much after the time in the answer.
const UNHEARD: u32 = 120;
const LATE: u32 = 200;

/// The window of Shellite that hears about it, if there is an effect to play.
pub(super) fn host() -> HWND {
    unsafe {
        let h = FindWindowW(w("SmoothShellHost").as_ptr(), ptr::null());
        if h.is_null() || GetPropW(h, w("ShelliteEffects").as_ptr()).is_null() { ptr::null_mut() } else { h }
    }
}
/// Before the window is shown, while nobody sees it yet: the layer that can be clear.
pub(super) unsafe fn prepare(h: HWND) {
    let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
    if ex & WS_EX_LAYERED as isize == 0 { SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize); }
    SetLayeredWindowAttributes(h, 0, BARELY, LWA_ALPHA);
}
/// The window is painted and no longer cloaked. Shellite takes it from here, or the timer does.
pub(super) unsafe fn announce(h: HWND, host: HWND) {
    let message = RegisterWindowMessageW(w("ShelliteArrives").as_ptr());
    // Shellite usually has fewer rights than a window that was started as administrator.
    ChangeWindowMessageFilterEx(h, message, MSGFLT_ALLOW, ptr::null_mut());
    if message == 0 || SetWindowSubclass(h, Some(proc), ID, message as usize) == 0 {
        frame::see_through(h);
        return;
    }
    if SetTimer(h, ID, UNHEARD, None) == 0 || PostMessageW(host, message, h as WPARAM, frame::opacity() as LPARAM) == 0 { done(h); }
}
unsafe fn done(h: HWND) {
    KillTimer(h, ID);
    RemoveWindowSubclass(h, Some(proc), ID);
    frame::see_through(h);
}
unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, message: usize) -> LRESULT {
    match m {
        _ if m as usize == message => {
            match wp {
                COMING => {
                    if SetTimer(h, ID, lp.clamp(0, 2000) as u32 + LATE, None) == 0 { done(h); }
                }
                SEEN => done(h),
                _ => {}
            }
            return 0;
        }
        WM_TIMER if wp == ID => { done(h); return 0; }
        WM_NCDESTROY => { RemoveWindowSubclass(h, Some(proc), ID); }
        _ => {}
    }
    DefSubclassProc(h, m, wp, lp)
}
