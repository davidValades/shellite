//! What the tray has to notice: Explorer raised its own taskbar or started a new one, and a program went away without
//! taking its icon along. Windows reports all of it, so at rest there is nothing to look at.
use super::*;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};
use windows::Win32::UI::Accessibility::*;

/// One look for everything that is reported at once.
pub(super) const SOON: usize = 1;
/// Another look, only while something is unfinished.
pub(super) const SETTLE: usize = 2;
const SOON_MS: u32 = 60;
pub(super) const SETTLE_MS: u32 = 2000;
/// So many looks at something that does not come to an end, and no more until there is news.
const TRIES: u8 = 15;

#[derive(Default)]
struct Watch {
    /// Of the threads whose windows we know.
    ends: BTreeMap<u32, HWINEVENTHOOK>,
    /// Of the processes with a taskbar.
    order: BTreeMap<u32, HWINEVENTHOOK>,
    known: BTreeSet<isize>,
    /// Reported as gone. A program can take its time with the last steps.
    leaving: Vec<isize>,
    raised: Option<Instant>,
}
thread_local! {
    static WATCH: RefCell<Watch> = RefCell::default();
    static PENDING: Cell<usize> = const { Cell::new(0) };
    static TRIED: Cell<u8> = const { Cell::new(0) };
}

unsafe extern "system" fn news(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    let own = hwnd(WINDOW.load(Relaxed));
    let matters = match ev {
        EVENT_OBJECT_DESTROY => obj == OBJID_WINDOW.0 && child == 0 && WATCH.with_borrow_mut(|w| w.known.contains(&id(h)) && (w.leaving.push(id(h)), true).1),
        // Reported for the desktop, whichever of its windows it was.
        _ => h == unsafe { GetDesktopWindow() } && first() != Some(own),
    };
    if matters && !own.is_invalid() {
        soon(own);
    }
}

pub(super) fn first() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok()
}

fn later(h: HWND, timer: usize, ms: u32) {
    if PENDING.get() & timer == 0 && unsafe { SetTimer(Some(h), timer, ms, None) } != 0 {
        PENDING.set(PENDING.get() | timer);
    }
}
/// There is news.
pub(super) fn soon(h: HWND) {
    TRIED.set(0);
    later(h, SOON, SOON_MS);
}
/// Every timer runs once.
pub(super) fn rang(h: HWND, timer: usize) {
    unsafe {
        let _ = KillTimer(Some(h), timer);
    }
    PENDING.set(PENDING.get() & !timer);
}
pub(super) fn unfinished(h: HWND) {
    if TRIED.get() < TRIES && PENDING.get() & SETTLE == 0 {
        TRIED.set(TRIED.get() + 1);
        later(h, SETTLE, SETTLE_MS);
    }
}

/// Whoever is in front gets the icons. If another one insists on it too, we do not fight for it faster than this.
pub(super) fn raise(h: HWND, settle: bool) -> bool {
    if first() == Some(h) {
        return true;
    }
    if !settle && WATCH.with_borrow(|w| w.raised.is_some_and(|t| t.elapsed() < Duration::from_millis(SETTLE_MS as u64))) {
        return false;
    }
    unsafe {
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    WATCH.with_borrow_mut(|w| w.raised = Some(Instant::now()));
    first() == Some(h)
}

/// Whether something that said goodbye is still there.
pub(super) fn leaving() -> bool {
    WATCH.with_borrow_mut(|w| {
        w.leaving.retain(|h| unsafe { IsWindow(Some(hwnd(*h))) }.as_bool());
        !w.leaving.is_empty()
    })
}
pub(super) fn knows(window: isize) -> bool {
    WATCH.with_borrow(|w| w.known.contains(&window))
}

/// Listen to the owners of these windows and to every other taskbar, and to nobody else.
pub(super) fn follow(h: HWND, windows: impl Iterator<Item = isize>) {
    let owner = |w: isize| {
        let mut pid = 0;
        (unsafe { GetWindowThreadProcessId(hwnd(w), Some(&mut pid)) }, pid)
    };
    let mut known: BTreeSet<isize> = windows.filter(|w| *w != 0).collect();
    let mut bars = BTreeSet::new();
    let mut after = None;
    while let Ok(b) = unsafe { FindWindowExW(None, after, w!("Shell_TrayWnd"), None) } {
        let (_, pid) = owner(id(b));
        if b != h && pid != 0 {
            bars.insert(pid);
            known.insert(id(b));
        }
        after = Some(b);
    }
    let threads: BTreeSet<u32> = known.iter().map(|w| owner(*w).0).filter(|t| *t != 0).collect();
    let mut old = WATCH.with_borrow_mut(|w| {
        w.known.clone_from(&known);
        (std::mem::take(&mut w.ends), std::mem::take(&mut w.order))
    });
    let renew = |old: &mut BTreeMap<u32, HWINEVENTHOOK>, wanted: BTreeSet<u32>, ev: u32, thread: bool| -> BTreeMap<u32, HWINEVENTHOOK> {
        let listen = |n: u32| unsafe { SetWinEventHook(ev, ev, None, Some(news), if thread { 0 } else { n }, if thread { n } else { 0 }, WINEVENT_OUTOFCONTEXT) };
        let new = wanted.into_iter().map(|n| (n, old.remove(&n).unwrap_or_else(|| listen(n)))).filter(|(_, k)| !k.is_invalid()).collect();
        for (_, k) in std::mem::take(old) {
            unsafe {
                let _ = UnhookWinEvent(k);
            }
        }
        new
    };
    let ends = renew(&mut old.0, threads, EVENT_OBJECT_DESTROY, true);
    let order = renew(&mut old.1, bars, EVENT_OBJECT_REORDER, false);
    WATCH.with_borrow_mut(|w| (w.ends, w.order) = (ends, order));
    // Gone before we listened: nobody will tell.
    if known.iter().any(|w| !unsafe { IsWindow(Some(hwnd(*w))) }.as_bool()) {
        later(h, SOON, SOON_MS);
    }
}

pub(super) fn stop() {
    let w = WATCH.take();
    for k in w.ends.into_values().chain(w.order.into_values()) {
        unsafe {
            let _ = UnhookWinEvent(k);
        }
    }
    PENDING.set(0);
    TRIED.set(0);
}
