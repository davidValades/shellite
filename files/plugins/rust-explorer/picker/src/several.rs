//! Whether a dialog of Windows takes several files. Its window does not tell, but its list says so to whoever reads the screen
//! aloud, and that can be asked from outside.
//!
//! That takes a moment, more so while the program is still filling its list. So it is asked on a thread of its own, and our
//! window, which is open by then, is told. Until then it lets choose one file.
use std::{sync::mpsc::{Sender, channel}, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        UI::{Accessibility::*, WindowsAndMessaging::{FindWindowExW, IsWindow, PostMessageW}},
    },
    core::*,
};

/// Without an answer after this it stays at one file, and the dialog of Windows is a click away.
const LIMIT: Duration = Duration::from_secs(10);

/// The dialog, and our window that stands in for it.
pub(crate) struct Several(Sender<(isize, isize)>);
impl Several {
    pub(crate) fn new() -> Several {
        let (send, all) = channel::<(isize, isize)>();
        std::thread::spawn(move || {
            let mut uia = None;
            for (dialog, ours) in all {
                let ours = HWND(ours as _);
                if uia.is_none() { uia = unsafe { begin() }.ok(); }
                if uia.as_ref().is_some_and(|u| unsafe { wait(u, HWND(dialog as _), ours) }) { let _ = unsafe { PostMessageW(Some(ours), crate::SEVERAL, Default::default(), Default::default()) }; }
            }
        });
        Several(send)
    }
    pub(crate) fn ask(&self, dialog: isize, ours: isize) { let _ = self.0.send((dialog, ours)); }
}

unsafe fn begin() -> Result<IUIAutomation> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let u: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        // Left alone it would wait for seconds for a program that is busy.
        let two: IUIAutomation2 = u.cast()?;
        two.SetConnectionTimeout(300)?;
        two.SetTransactionTimeout(300)?;
        Ok(u)
    }
}
/// The list may come a moment after the window.
unsafe fn wait(u: &IUIAutomation, dialog: HWND, ours: HWND) -> bool {
    let begun = Instant::now();
    loop {
        if let Ok(many) = unsafe { ask(u, dialog) } { return many; }
        if begun.elapsed() > LIMIT || [dialog, ours].iter().any(|h| !unsafe { IsWindow(Some(*h)) }.as_bool()) { return false; }
        std::thread::sleep(Duration::from_millis(20));
    }
}
unsafe fn ask(u: &IUIAutomation, dialog: HWND) -> Result<bool> {
    unsafe {
        // Straight to the window that is the list: from above there is no way to what is hidden.
        let view = below(dialog, 0).ok_or_else(Error::empty)?;
        let list = FindWindowExW(Some(view), None, w!("DirectUIHWND"), None)?;
        Ok(u.ElementFromHandle(list)?.GetCurrentPatternAs::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)?.CurrentCanSelectMultiple()?.as_bool())
    }
}
/// The part of the dialog that shows the files.
unsafe fn below(h: HWND, depth: u32) -> Option<HWND> {
    unsafe {
        if let Ok(v) = FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None) { return Some(v); }
        let mut child = FindWindowExW(Some(h), None, None, None).ok();
        while let Some(c) = child.filter(|_| depth < 6) {
            if let Some(v) = below(c, depth + 1) { return Some(v); }
            child = FindWindowExW(Some(h), Some(c), None, None).ok();
        }
        None
    }
}
