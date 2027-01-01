//! Our file manager lets its picture come out of the icon before its window is seen. The window is open all the time: it has the
//! keyboard and takes clicks, but it is as good as clear (`BARELY`). It tells the shell that it is there, and the shell makes it
//! as opaque as it wants to be once the picture lies over it. Without an answer the window does that itself.
//!
//! The other half is `files/plugins/rust-explorer/src/ui/arrive.rs`, with the same names and numbers.
use crate::util::hwnd;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// On the window of the shell that hears about it, for as long as an effect is chosen.
const LISTENS: PCWSTR = w!("ShelliteEffects");
/// With nothing at all of it to see, clicks would go to the window below.
const BARELY: u8 = 1;
/// What the shell says to the window: how long it will take, and that it can be seen now.
const COMING: usize = 1;
const SEEN: usize = 2;

pub fn message() -> u32 {
    static MESSAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("ShelliteArrives")) })
}
pub fn listen(host: isize, on: bool) {
    unsafe {
        if on {
            let _ = SetPropW(hwnd(host), LISTENS, Some(HANDLE(1 as _)));
        } else {
            let _ = RemovePropW(hwnd(host), LISTENS);
        }
    }
}
/// A window of the file manager that waits for its picture.
pub fn waits(h: isize) -> bool {
    let (mut alpha, mut how) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    let asked = unsafe { GetLayeredWindowAttributes(hwnd(h), None, Some(&mut alpha), Some(&mut how)) };
    asked.is_ok() && how.contains(LWA_ALPHA) && alpha == BARELY && matches!(crate::wins::class(hwnd(h)).as_str(), "RustExplorer" | "RxBin")
}
fn tell(h: isize, what: usize, ms: isize) {
    let _ = unsafe { PostMessageW(Some(hwnd(h)), message(), WPARAM(what), LPARAM(ms)) };
}
pub fn answer(h: isize, wait: Duration) {
    tell(h, COMING, wait.as_millis() as isize);
}
/// It can be seen now, as opaque as it asked for. This does not wait for the program, which may be busy with its folder.
pub fn reveal(h: isize, alpha: u8) {
    if waits(h) {
        let _ = unsafe { SetLayeredWindowAttributes(hwnd(h), COLORREF(0), alpha.max(BARELY), LWA_ALPHA) };
    }
    tell(h, SEEN, 0);
}
