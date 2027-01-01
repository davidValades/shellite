//! Dragging a rectangle over the desktop to choose icons. The list would draw that rectangle itself, in the blue of Windows.
//! It asks first, and then this chooses the icons and tells the interface where the rectangle is; that draws it in glass.
use crate::util::id;
use crate::{desk_menu, Post};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_RBUTTON};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::DefSubclassProc;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The rectangle in pixels of the desktop: `left, top, right, bottom`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    pub rect: (i32, i32, i32, i32),
    /// The window of the desktop, which stays below the glass.
    pub desktop: isize,
}

static TELL: Mutex<Option<Post<()>>> = Mutex::new(None);
static NOW: Mutex<Option<Band>> = Mutex::new(None);
static TOLD: AtomicBool = AtomicBool::new(false);
/// To the list, from itself: the way is free for a rectangle of ours.
const START: u32 = WM_APP + 0x542;

/// Whoever draws the rectangle. Without one, Windows goes on drawing its own.
pub fn on_change(tell: Post<()>) {
    *TELL.lock().unwrap_or_else(|e| e.into_inner()) = Some(tell);
}
/// Where it is now. One message stands for any number of movements until this is asked.
pub fn now() -> Option<Band> {
    TOLD.store(false, SeqCst);
    *NOW.lock().unwrap_or_else(|e| e.into_inner())
}
/// Whether somebody draws it.
pub(crate) fn drawn() -> bool {
    TELL.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}
pub(crate) fn show(band: Option<Band>) {
    if std::mem::replace(&mut *NOW.lock().unwrap_or_else(|e| e.into_inner()), band) == band || TOLD.swap(true, SeqCst) {
        return;
    }
    let tell = TELL.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(tell) = tell {
        tell(());
    }
}
/// The same from a rectangle within a window of the desktop.
pub(crate) fn show_in(h: HWND, r: RECT) {
    unsafe {
        let mut p = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
        MapWindowPoints(Some(h), None, &mut p);
        show(Some(Band { rect: (p[0].x, p[0].y, p[1].x, p[1].y), desktop: id(GetAncestor(h, GA_ROOT)) }));
    }
}

struct Icon {
    /// The picture and the name. What lies between them and the next icon does not count.
    parts: [RECT; 2],
    before: bool,
    now: bool,
}
struct Drag {
    from: POINT,
    right: bool,
    /// Ctrl turns over what is inside, Shift adds it. Otherwise only that is chosen.
    ctrl: bool,
    shift: bool,
    icons: Vec<Icon>,
    moved: bool,
    /// Icons have come or been moved since their places were read.
    stale: bool,
}
thread_local! {
    static PRESSED: RefCell<Option<(POINT, bool)>> = const { RefCell::new(None) };
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
}

fn band(a: POINT, b: POINT) -> RECT {
    RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x) + 1, bottom: a.y.max(b.y) + 1 }
}
fn touch(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}
fn wanted(inside: bool, before: bool, ctrl: bool, shift: bool) -> bool {
    match (ctrl, shift) {
        (true, _) => inside != before,
        (_, true) => inside || before,
        _ => inside,
    }
}
fn point(l: LPARAM) -> POINT {
    POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 }
}

/// The list is about to draw a rectangle. `true`: it must not.
pub(crate) unsafe fn begins(l: LPARAM) -> bool {
    unsafe {
        let header = &*(l.0 as *const NMHDR);
        if header.code != LVN_MARQUEEBEGIN || !drawn() || crate::desk_widgets::high_contrast() || PRESSED.with_borrow(Option::is_none) {
            return false;
        }
        // It is in the middle of handling the click, and would take the mouse back.
        PostMessageW(Some(header.hwndFrom), START, WPARAM(0), LPARAM(0)).is_ok()
    }
}

unsafe fn set(list: HWND, n: usize, on: bool) {
    let i = LVITEMW { stateMask: LVIS_SELECTED, state: if on { LVIS_SELECTED } else { Default::default() }, ..Default::default() };
    unsafe { SendMessageW(list, LVM_SETITEMSTATE, Some(WPARAM(n)), Some(LPARAM(&raw const i as isize))) };
}
unsafe fn is_set(list: HWND, n: usize) -> bool {
    unsafe { SendMessageW(list, LVM_GETITEMSTATE, Some(WPARAM(n)), Some(LPARAM(LVIS_SELECTED.0 as isize))) }.0 != 0
}
unsafe fn parts(list: HWND, n: usize) -> [RECT; 2] {
    [LVIR_ICON, LVIR_LABEL].map(|which| {
        let mut r = RECT { left: which as i32, ..Default::default() };
        let ok = unsafe { SendMessageW(list, LVM_GETITEMRECT, Some(WPARAM(n)), Some(LPARAM(&raw mut r as isize))) }.0 != 0;
        if ok {
            r
        } else {
            RECT::default()
        }
    })
}
unsafe fn start(list: HWND) {
    unsafe {
        let Some((from, right)) = PRESSED.take() else { return };
        // It may have been let go before this came.
        if !desk_menu::held(if right { VK_RBUTTON } else { VK_LBUTTON }) {
            return;
        }
        let n = SendMessageW(list, LVM_GETITEMCOUNT, None, None).0.max(0) as usize;
        let icons = (0..n)
            .map(|i| {
                let before = is_set(list, i);
                Icon { parts: parts(list, i), before, now: before }
            })
            .collect();
        DRAG.set(Some(Drag { from, right, ctrl: desk_menu::held(VK_CONTROL), shift: desk_menu::held(VK_SHIFT), icons, moved: false, stale: false }));
        SetCapture(list);
        // Moved already, or the list would not have asked.
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_ok() && ScreenToClient(list, &mut p).as_bool() {
            follow(list, p);
        }
    }
}
unsafe fn follow(list: HWND, to: POINT) {
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(list, &mut r);
        let to = POINT { x: to.x.clamp(r.left, (r.right - 1).max(r.left)), y: to.y.clamp(r.top, (r.bottom - 1).max(r.top)) };
        if let Some(n) = DRAG.with_borrow_mut(|d| d.as_mut().and_then(|d| std::mem::take(&mut d.stale).then_some(d.icons.len()))) {
            let now: Vec<_> = (0..n).map(|n| (parts(list, n), is_set(list, n))).collect();
            DRAG.with_borrow_mut(|d| {
                for (i, now) in d.iter_mut().flat_map(|d| &mut d.icons).zip(now) {
                    (i.parts, i.now) = now;
                }
            });
        }
        // Changing an icon sends messages, so nothing may be borrowed meanwhile.
        let Some((r, change)) = DRAG.with_borrow_mut(|d| {
            let d = d.as_mut()?;
            d.moved = true;
            let r = band(d.from, to);
            let (ctrl, shift) = (d.ctrl, d.shift);
            let change = d.icons.iter_mut().enumerate().filter_map(|(n, i)| {
                let on = wanted(i.parts.iter().any(|p| touch(p, &r)), i.before, ctrl, shift);
                (std::mem::replace(&mut i.now, on) != on).then_some((n, on))
            });
            Some((r, change.collect::<Vec<_>>()))
        }) else {
            return;
        };
        for (n, on) in change {
            set(list, n, on);
        }
        show_in(list, r);
    }
}
/// `keep`: what was chosen stays. Escape brings back what was before.
unsafe fn finish(list: HWND, keep: bool) -> Option<Drag> {
    unsafe {
        let d = DRAG.take()?;
        show(None);
        if !keep {
            for (n, i) in d.icons.iter().enumerate().filter(|(_, i)| i.now != i.before) {
                set(list, n, i.before);
            }
        }
        if GetCapture() == list {
            let _ = ReleaseCapture();
        }
        Some(d)
    }
}

/// What the list gets. `Some`: it needs to know nothing about it.
pub(crate) unsafe fn message(list: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    unsafe {
        match m {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN if DRAG.with_borrow(Option::is_none) => {
                PRESSED.set(Some((point(l), m == WM_RBUTTONDOWN)));
                // The list only comes back when the button is up, or it has asked for a rectangle.
                let r = DefSubclassProc(list, m, w, l);
                return Some(r);
            }
            START => start(list),
            WM_DESTROY => {
                finish(list, true);
                return None;
            }
            _ if DRAG.with_borrow(Option::is_none) => return None,
            WM_MOUSEMOVE => {
                let button = DRAG.with_borrow(|d| if d.as_ref().is_some_and(|d| d.right) { MK_RBUTTON } else { MK_LBUTTON });
                if w.0 as u32 & button.0 != 0 {
                    follow(list, point(l));
                } else {
                    // It was let go where nobody told the list.
                    finish(list, true);
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let right = m == WM_RBUTTONUP;
                if DRAG.with_borrow(|d| d.as_ref().is_some_and(|d| d.right == right && d.stale)) {
                    follow(list, point(l));
                }
                if DRAG.with_borrow(|d| d.as_ref().is_some_and(|d| d.right == right)) && finish(list, true).is_some() && right {
                    let mut p = point(l);
                    let _ = ClientToScreen(list, &mut p);
                    let at = LPARAM((p.x & 0xffff | p.y << 16) as isize);
                    if let Ok(view) = GetParent(list) {
                        let _ = PostMessageW(Some(view), WM_CONTEXTMENU, WPARAM(list.0 as usize), at);
                    }
                }
            }
            // The other button in the middle of it.
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK => {}
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => {
                finish(list, false);
            }
            // Icons come and go by themselves. Those behind them get other numbers.
            LVM_INSERTITEMW | LVM_DELETEITEM | LVM_DELETEALLITEMS => {
                let r = DefSubclassProc(list, m, w, l);
                DRAG.with_borrow_mut(|d| {
                    let Some(d) = d else { return };
                    match m {
                        LVM_INSERTITEMW if r.0 >= 0 => d.icons.insert((r.0 as usize).min(d.icons.len()), Icon { parts: Default::default(), before: false, now: false }),
                        LVM_DELETEITEM if r.0 != 0 && w.0 < d.icons.len() => drop(d.icons.remove(w.0)),
                        LVM_DELETEALLITEMS if r.0 != 0 => d.icons.clear(),
                        _ => {}
                    }
                    d.stale = true;
                });
                return Some(r);
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                finish(list, true);
                return None;
            }
            // They can also be moved, or get another size or name.
            LVM_SETITEMPOSITION | LVM_SETITEMPOSITION32 | LVM_ARRANGE | LVM_SETICONSPACING | LVM_SETIMAGELIST | LVM_SETITEMW | LVM_SETITEMTEXTW | LVM_SCROLL => {
                DRAG.with_borrow_mut(|d| d.iter_mut().for_each(|d| d.stale = true));
                return None;
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}

/// Where the rectangle is belongs to the whole program, so its tests take turns.
#[cfg(test)]
pub(crate) static TURN: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use std::sync::Arc;
    use windows::core::*;
    use windows::Win32::System::StationsAndDesktops::*;
    use windows::Win32::System::SystemServices::*;
    use windows::Win32::UI::Shell::SetWindowSubclass;

    #[test]
    fn keys_add_to_what_was_chosen_or_turn_it_over() {
        for (inside, before) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(wanted(inside, before, false, false), inside);
            assert_eq!(wanted(inside, before, false, true), inside || before);
            assert_eq!(wanted(inside, before, true, false), inside != before);
        }
    }

    unsafe extern "system" fn under(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        unsafe { message(h, m, w, l).unwrap_or_else(|| DefSubclassProc(h, m, w, l)) }
    }

    unsafe extern "system" fn parent(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        unsafe {
            if m == WM_NOTIFY && begins(l) {
                return LRESULT(1);
            }
            DefSubclassProc(h, m, w, l)
        }
    }

    #[test]
    fn a_rectangle_chooses_icons_on_a_private_desktop() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteSelect-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            assert!(GetShellWindow().is_invalid());
            crate::away::newer_controls();
            let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES });
            let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 40, 30, 800, 600, None, None, None, None).unwrap();
            let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(LVS_ICON);
            let list = CreateWindowExW(Default::default(), WC_LISTVIEWW, None, style, 0, 0, 800, 600, Some(root), None, None, None).unwrap();
            let _ = SetWindowSubclass(list, Some(under), 9, 0);
            for n in 0..3 {
                let mut name: Vec<u16> = format!("icon {n}\0").encode_utf16().collect();
                let i = LVITEMW { mask: LVIF_TEXT, iItem: n, pszText: PWSTR(name.as_mut_ptr()), ..Default::default() };
                assert_eq!(SendMessageW(list, LVM_INSERTITEMW, None, Some(LPARAM(&raw const i as isize))).0, n as isize);
                let at = POINT { x: 100 + 200 * n, y: 100 };
                SendMessageW(list, LVM_SETITEMPOSITION32, Some(WPARAM(n as usize)), Some(LPARAM(&raw const at as isize)));
            }
            let chosen = || (0..3).map(|n| SendMessageW(list, LVM_GETITEMSTATE, Some(WPARAM(n)), Some(LPARAM(LVIS_SELECTED.0 as isize))).0 != 0).collect::<Vec<_>>();
            let told = Arc::new(AtomicU32::new(0));
            let count = told.clone();
            on_change(Arc::new(move |()| {
                count.fetch_add(1, SeqCst);
            }));
            // The list itself asks: a button that is down as far as this thread knows, and a pointer that has moved away.
            let _ = SetWindowSubclass(root, Some(parent), 9, 0);
            let mut keys = [0u8; 256];
            keys[VK_LBUTTON.0 as usize] = 0x80;
            SetKeyboardState(&keys).unwrap();
            let _ = PostMessageW(Some(list), WM_MOUSEMOVE, WPARAM(1), LPARAM(300 | 300 << 16));
            // The list waits for a movement, and on a busy computer it may not get the first one. Then it would wait for ever.
            let (done, wait) = std::sync::mpsc::channel::<()>();
            let (to, there) = (id(list), desk.0 as usize);
            let mover = std::thread::spawn(move || {
                let _ = SetThreadDesktop(HDESK(there as _));
                while wait.recv_timeout(std::time::Duration::from_millis(500)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    let _ = PostMessageW(Some(crate::util::hwnd(to)), WM_MOUSEMOVE, WPARAM(1), LPARAM(300 | 300 << 16));
                }
            });
            SendMessageW(list, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(LPARAM(20 | 20 << 16)));
            drop(done);
            mover.join().unwrap();
            SetKeyboardState(&keys).unwrap();
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            assert!(DRAG.with_borrow(|d| d.as_ref().is_some_and(|d| d.from == POINT { x: 20, y: 20 })), "the list asked, and ours began");
            assert_eq!(GetCapture(), list);
            SendMessageW(list, WM_LBUTTONUP, None, Some(LPARAM(300 | 300 << 16)));
            assert!(now().is_none() && GetCapture() != list);
            SetKeyboardState(&[0; 256]).unwrap();
            (0..3).for_each(|n| set(list, n, false));
            told.store(0, SeqCst);
            // The rest starts where `start` would have left it.
            let drag_with = |right, ctrl, shift| {
                let icons = (0..3)
                    .map(|n| {
                        let mut r = RECT { left: LVIR_LABEL as i32, ..Default::default() };
                        SendMessageW(list, LVM_GETITEMRECT, Some(WPARAM(n)), Some(LPARAM(&raw mut r as isize)));
                        let before = chosen()[n];
                        Icon { parts: [r; 2], before, now: before }
                    })
                    .collect();
                DRAG.set(Some(Drag { from: POINT { x: 20, y: 20 }, right, ctrl, shift, icons, moved: false, stale: false }));
                SetCapture(list);
            };
            let drag = |ctrl, shift| drag_with(false, ctrl, shift);
            let with = |keys: MODIFIERKEYS_FLAGS, m, x: i32, y: i32| SendMessageW(list, m, Some(WPARAM(keys.0 as usize)), Some(LPARAM((x & 0xffff | y << 16) as isize)));
            let to = |m, x, y| with(if m == WM_MOUSEMOVE { MK_LBUTTON } else { Default::default() }, m, x, y);
            drag(false, false);
            to(WM_MOUSEMOVE, 200, 300);
            assert_eq!(chosen(), [true, false, false]);
            assert_eq!(now(), Some(Band { rect: (60, 50, 241, 331), desktop: id(root) }));
            to(WM_MOUSEMOVE, 400, 300);
            to(WM_MOUSEMOVE, 420, 300);
            assert_eq!(chosen(), [true, true, false]);
            assert_eq!(told.load(SeqCst), 2, "movements nobody has looked at are one message");
            // Beyond the edge it stays on the desktop.
            to(WM_MOUSEMOVE, 2000, -50);
            assert_eq!(now().unwrap().rect, (60, 30, 840, 51));
            to(WM_MOUSEMOVE, 200, 300);
            to(WM_LBUTTONUP, 200, 300);
            assert_eq!((chosen(), now()), (vec![true, false, false], None));
            assert!(GetCapture() != list && DRAG.with_borrow(Option::is_none));
            // Ctrl turns over, and Escape takes everything back.
            drag(true, false);
            to(WM_MOUSEMOVE, 420, 300);
            assert_eq!(chosen(), [false, true, false]);
            SendMessageW(list, WM_KEYDOWN, Some(WPARAM(VK_ESCAPE.0 as usize)), None);
            assert_eq!((chosen(), now()), (vec![true, false, false], None));
            // The button was let go and nobody told the list: the next movement ends it, and what was chosen stays.
            for (right, own, other) in [(false, MK_LBUTTON, MK_RBUTTON), (true, MK_RBUTTON, MK_LBUTTON)] {
                drag_with(right, false, false);
                with(own, WM_MOUSEMOVE, 420, 300);
                assert_eq!((chosen(), now().is_some()), (vec![true, true, false], true));
                with(other, WM_MOUSEMOVE, 700, 300);
                assert_eq!((chosen(), now()), (vec![true, true, false], None));
                assert!(GetCapture() != list && DRAG.with_borrow(Option::is_none));
            }
            (0..3).for_each(|n| set(list, n, n == 0));
            // Icons that move meanwhile are chosen where they are now, also when the pointer does not move again.
            let place = |n: usize, x: i32| {
                let at = POINT { x, y: 100 };
                SendMessageW(list, LVM_SETITEMPOSITION32, Some(WPARAM(n)), Some(LPARAM(&raw const at as isize)));
            };
            drag(false, false);
            to(WM_MOUSEMOVE, 200, 300);
            assert_eq!(chosen(), [true, false, false]);
            place(0, 600);
            place(2, 100);
            to(WM_MOUSEMOVE, 201, 300);
            assert_eq!(chosen(), [false, false, true]);
            place(2, 500);
            place(0, 100);
            to(WM_LBUTTONUP, 201, 300);
            assert_eq!(chosen(), [true, false, false]);
            // Icons come and go meanwhile, in the middle of the others, and it goes on.
            let insert = |n: i32, x: i32| {
                let i = LVITEMW { mask: LVIF_TEXT, iItem: n, pszText: PWSTR(w!("new").as_ptr().cast_mut()), ..Default::default() };
                assert_eq!(SendMessageW(list, LVM_INSERTITEMW, None, Some(LPARAM(&raw const i as isize))).0, n as isize);
                place(n as usize, x);
            };
            let all = || {
                (0..SendMessageW(list, LVM_GETITEMCOUNT, None, None).0 as usize)
                    .map(|n| SendMessageW(list, LVM_GETITEMSTATE, Some(WPARAM(n)), Some(LPARAM(LVIS_SELECTED.0 as isize))).0 != 0)
                    .collect::<Vec<_>>()
            };
            [100, 300, 500].into_iter().enumerate().for_each(|(n, x)| place(n, x));
            (0..3).for_each(|n| set(list, n, n == 2));
            drag(true, false);
            to(WM_MOUSEMOVE, 200, 300);
            assert_eq!(all(), [true, false, true]);
            insert(1, 100);
            assert!(now().is_some() && GetCapture() == list, "a new icon ends it");
            to(WM_MOUSEMOVE, 201, 300);
            assert_eq!(all(), [true, true, false, true]);
            SendMessageW(list, LVM_DELETEITEM, Some(WPARAM(0)), None);
            assert!(now().is_some() && GetCapture() == list, "an icon that goes ends it");
            to(WM_MOUSEMOVE, 400, 300);
            assert_eq!(all(), [true, true, true]);
            // Somebody else has changed one of them. It is still chosen by where it is.
            set(list, 1, false);
            place(1, 300);
            to(WM_MOUSEMOVE, 401, 300);
            assert_eq!(all(), [true, true, true]);
            SendMessageW(list, WM_KEYDOWN, Some(WPARAM(VK_ESCAPE.0 as usize)), None);
            assert_eq!((all(), now()), (vec![false, false, true], None), "each as it was");
            // All of them go, and one is there again.
            drag(false, false);
            to(WM_MOUSEMOVE, 420, 300);
            SendMessageW(list, LVM_DELETEALLITEMS, None, None);
            insert(0, 100);
            to(WM_LBUTTONUP, 200, 300);
            assert_eq!((all(), now()), (vec![true], None));
            assert!(GetCapture() != list && DRAG.with_borrow(Option::is_none));
            *TELL.lock().unwrap() = None;
            let _ = DestroyWindow(root);
        })
        .join()
        .unwrap();
    }
}
