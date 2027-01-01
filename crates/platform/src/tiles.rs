//! Puts windows into halves and quarters of a screen, by keys or by dragging them to an edge, where no Explorer does it.
use crate::util::{hwnd, id, thread};
use crate::wins::{exists, frame, info, minimize, move_to, pid, Change, Landing};
use smooth_core::tiles::{at_edge, keep_in, step, Arrow, Spot, Step, Tile};
use smooth_core::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What a window was like before it was put somewhere: its outer size and place, and the scale they are for.
#[derive(Clone, Copy, Debug)]
struct Kept {
    pid: u32,
    tile: Tile,
    free: Rect,
    dpi: u32,
}
static KEPT: Mutex<Option<HashMap<isize, Kept>>> = Mutex::new(None);
fn kept(h: isize) -> Option<Kept> {
    KEPT.lock().unwrap().as_ref()?.get(&h).copied().filter(|k| k.pid == pid(hwnd(h)))
}
fn forget(h: isize) {
    if let Some(all) = KEPT.lock().unwrap().as_mut() {
        all.remove(&h);
    }
}

/// Each placing has a number, so that looking after the one before ends.
static LAST: AtomicU64 = AtomicU64::new(0);

fn has(w: HWND, style: WINDOW_STYLE) -> bool {
    unsafe { GetWindowLongPtrW(w, GWL_STYLE) as u32 & style.0 == style.0 }
}
fn seen(r: Rect, [l, t, right, b]: [f32; 4]) -> Rect {
    rect(r.x + l, r.y + t, r.w - l - right, r.h - t - b)
}
fn unseen(r: Rect, [l, t, right, b]: [f32; 4]) -> Rect {
    rect(r.x - l, r.y - t, r.w + l + right, r.h + t + b)
}
/// The last pixel of a frame is the line around it, which can be seen.
fn usual_edges(dpi: u32) -> [f32; 4] {
    let e = unsafe { GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) - 1 }.max(0) as f32;
    [e, 0.0, e, e]
}
fn spot(h: isize, work: Rect) -> Spot {
    let w = hwnd(h);
    if unsafe { IsZoomed(w) }.as_bool() {
        return Spot::Full;
    }
    let Some(at) = frame(w).map(|(r, e)| seen(r, e)) else { return Spot::Free };
    let big = || kept(h).map(|k| k.tile).filter(|t| t.holds_big(at, work));
    Tile::ALL.into_iter().find(|t| t.holds(at, work)).or_else(big).map_or(Spot::Free, Spot::In)
}

/// Win and an arrow.
pub fn snap(h: isize, a: Arrow) {
    let w = hwnd(h);
    let on = unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) };
    let Some((_, work, _)) = info(on) else { return };
    let show = |how| {
        let _ = unsafe { ShowWindowAsync(w, how) };
    };
    match step(spot(h, work), a) {
        Step::Stay => {}
        Step::Minimize => minimize(h),
        Step::Maximize if has(w, WS_MAXIMIZEBOX) => show(SW_MAXIMIZE),
        Step::Maximize => {}
        Step::Restore if unsafe { IsZoomed(w) }.as_bool() => show(SW_RESTORE),
        Step::Restore => restore(h, None),
        Step::Go(t) => put(h, on, t, None),
        Step::Over(right, t) => {
            let all = crate::util::monitors();
            let places: Vec<_> = all.iter().map(|m| rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32)).collect();
            let next = all.iter().position(|m| m.id == on.0 as isize).and_then(|i| smooth_core::session::beside(&places, i, right));
            put(h, next.map_or(on, |i| HMONITOR(all[i].id as _)), t, None)
        }
    }
}

/// `before`: where the window was before it was dragged here.
fn put(h: isize, to: HMONITOR, tile: Tile, before: Option<(Rect, u32)>) {
    let w = hwnd(h);
    // What cannot change its size would only hang over the edge.
    if !has(w, WS_THICKFRAME) {
        return;
    }
    let (Some((_, work, dpi)), Some((r, edges))) = (info(to), frame(w)) else { return };
    let big = unsafe { IsZoomed(w) }.as_bool();
    let own = unsafe { GetDpiForWindow(w) }.max(1);
    let now = info(unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) }).map_or(Spot::Free, |i| spot(h, i.1));
    let free = before.or(match now {
        Spot::Free => Some((r, own)),
        Spot::In(_) => None,
        Spot::Full => unsafe {
            // Maximised out of a tile, what Windows remembers is the tile.
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let normal = GetWindowPlacement(w, &mut p).ok().map(|_| crate::wins::from(p.rcNormalPosition));
            let tiled = |n: Rect| kept(h).is_some_and(|k| (unseen(k.tile.place(work), usual_edges(own)).w - n.w).abs() <= 2.0);
            normal.filter(|n| !tiled(*n)).map(|n| (n, own))
        },
    });
    let old = kept(h).map(|k| (k.free, k.dpi));
    let place = tile.place(work);
    let middle = (rect(work.x + work.w / 6.0, work.y + work.h / 6.0, work.w * 2.0 / 3.0, work.h * 2.0 / 3.0), dpi);
    let (free, free_dpi) = free.or(old).unwrap_or(middle);
    {
        let mut all = KEPT.lock().unwrap();
        let all = all.get_or_insert_default();
        all.retain(|h, _| exists(*h));
        all.insert(h, Kept { pid: pid(w), tile, free, dpi: free_dpi });
    }
    let k = dpi as f32 / own as f32;
    let edges = if big { usual_edges(dpi) } else { edges.map(|e| (e * k).round()) };
    if move_to(h, &Landing { monitor: to.0 as isize, seen: place, place: unseen(place, edges), maximized: false }) {
        settle(h, place, work);
    }
}

/// Windows are asked, not told, so nothing waits for one that hangs. One that is on its way to a screen with another scale, or
/// cannot be that small, ends up a little off. Look a few times and put that right.
fn settle(h: isize, place: Rect, work: Rect) {
    let mine = LAST.fetch_add(1, Relaxed) + 1;
    thread("tile", move || {
        let w = hwnd(h);
        let mut last = None;
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(30));
            if LAST.load(Relaxed) != mine || unsafe { IsZoomed(w).as_bool() || IsIconic(w).as_bool() } || moving(w) {
                return;
            }
            let Some((r, edges)) = frame(w) else { return };
            let at = seen(r, edges);
            // Wait until it stands still.
            if last.replace(at) != Some(at) {
                continue;
            }
            let Some(want) = correct(at, place, work) else { return };
            let to = unseen(want, edges);
            let _ = unsafe { SetWindowPos(w, None, to.x as i32, to.y as i32, to.w as i32, to.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
            last = None;
        }
    });
}
/// Where a window has to go that stands still at `at`; `None` if it is right.
fn correct(at: Rect, place: Rect, work: Rect) -> Option<Rect> {
    let near = |a: Rect, b: Rect| [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() < 1.5);
    let want = keep_in((at.w.max(place.w), at.h.max(place.h)), place, work);
    (!near(at, place) && !near(at, want)).then_some(want)
}
fn moving(w: HWND) -> bool {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(w, None), &mut g) }.is_ok() && g.flags.contains(GUI_INMOVESIZE)
}

/// Give a window back the size it had. `at`: the pointer, which keeps its place on the title bar.
fn restore(h: isize, at: Option<(f32, f32)>) {
    let w = hwnd(h);
    if unsafe { IsWindowArranged(w) }.as_bool() {
        // Windows put it there, and knows the way back.
        let _ = unsafe { ShowWindowAsync(w, SW_RESTORE) };
        return forget(h);
    }
    let (Some((_, work, dpi)), Some((now, _))) = (info(unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) }), frame(w)) else { return };
    let free = kept(h).map_or((rect(0.0, 0.0, work.w * 2.0 / 3.0, work.h * 2.0 / 3.0), dpi), |k| (k.free, k.dpi));
    let r = back(free, dpi, now, work, at);
    LAST.fetch_add(1, Relaxed);
    let _ = unsafe { SetWindowPos(w, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS) };
    forget(h);
}
fn back((free, was): (Rect, u32), dpi: u32, now: Rect, work: Rect, at: Option<(f32, f32)>) -> Rect {
    let k = dpi as f32 / was.max(1) as f32;
    let (w, h) = ((free.w * k).round(), (free.h * k).round());
    match at {
        // As far along the title bar as before.
        Some((x, _)) if now.w > 0.0 => rect((x - (x - now.x) / now.w * w).round(), now.y, w, h),
        _ if dpi == was && work.contains(free.cx(), free.cy()) => free,
        _ => smooth_core::layout::land((w, h), (work.cx(), work.cy()), work),
    }
}

/// How often the pointer is looked at while a window is dragged, in milliseconds.
const LOOK: u32 = 30;
/// How close to an edge counts, at 100 %.
const REACH: f32 = 5.0;

#[cfg(not(test))]
use crate::util::cursor as pointer;
#[cfg(test)]
thread_local! {
    static POINTER: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}
#[cfg(test)]
fn pointer() -> (i32, i32) {
    POINTER.get()
}

struct Drag {
    win: isize,
    timer: usize,
    start: Rect,
    dpi: u32,
    /// Maximised or put there by Windows: it changes its size as soon as it is dragged away.
    resized: bool,
    tile: Option<Tile>,
    /// Where it would go, for how many looks, and whether that is shown.
    aim: Option<(isize, Spot)>,
    shown: bool,
}
thread_local! {
    static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
    /// Windows was seen to do this by itself, at the corners and elsewhere.
    static NATIVE: Cell<[bool; 2]> = const { Cell::new([false; 2]) };
}
fn corner(s: Spot) -> bool {
    matches!(s, Spot::In(Tile { top: Some(_), .. }))
}
fn wanted() -> bool {
    let on = |what| {
        let mut v = BOOL(1);
        unsafe { SystemParametersInfoW(what, 0, Some(&mut v as *mut _ as _), Default::default()) }.is_err() || v.as_bool()
    };
    on(SPI_GETWINARRANGING) && on(SPI_GETDOCKMOVING)
}

/// Somebody has begun to move a window, or to change its size. Belongs on the thread that hears of it, which has messages.
pub(crate) fn begin(w: HWND) {
    end_look();
    if crate::desktop::alone() && has(w, WS_THICKFRAME) && wanted() {
        follow(w);
    }
}
fn follow(w: HWND) {
    let Some((start, edges)) = frame(w) else { return };
    let work = info(unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) }).map(|i| i.1);
    let tile = kept(id(w)).map(|k| k.tile).filter(|t| work.is_some_and(|work| t.holds(seen(start, edges), work) || t.holds_big(seen(start, edges), work)));
    let timer = unsafe { SetTimer(None, 0, LOOK, Some(look)) };
    let resized = unsafe { IsZoomed(w).as_bool() || IsWindowArranged(w).as_bool() };
    DRAG.set(Some(Drag { win: id(w), timer, start, dpi: unsafe { GetDpiForWindow(w) }, resized, tile, aim: None, shown: false }));
}
fn end_look() -> Option<Drag> {
    let d = DRAG.take()?;
    let _ = unsafe { KillTimer(None, d.timer) };
    if d.shown {
        crate::wins::tell(Change::Edge(None));
    }
    Some(d)
}
/// Moved, rather than made bigger at one side.
fn moved(start: Rect, now: Rect, same_scale: bool) -> bool {
    (start.x, start.y) != (now.x, now.y) && (!same_scale || (start.w, start.h) == (now.w, now.h))
}
impl Drag {
    fn aim(&self) -> Option<(HMONITOR, Spot)> {
        let w = hwnd(self.win);
        let (now, _) = frame(w)?;
        if !moved(self.start, now, !self.resized && unsafe { GetDpiForWindow(w) } == self.dpi) {
            return None;
        }
        let (x, y) = pointer();
        let m = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
        let (screen, _, dpi) = info(m)?;
        let s = at_edge((x as f32, y as f32), screen, REACH * dpi as f32 / 96.0)?;
        (s != Spot::Full || has(w, WS_MAXIMIZEBOX)).then_some((m, s))
    }
}
unsafe extern "system" fn look(_: HWND, _: u32, _: usize, _: u32) {
    let news = DRAG.with_borrow_mut(|d| {
        let d = d.as_mut()?;
        let aim = d.aim().filter(|a| !NATIVE.get()[corner(a.1) as usize]);
        let key = aim.map(|(m, s)| (m.0 as isize, s));
        if d.aim != key {
            // On the way to the screen behind it, the pointer only passes the edge.
            d.aim = key;
            return std::mem::take(&mut d.shown).then_some(None);
        }
        let (m, s) = aim.filter(|_| !d.shown)?;
        let work = info(m)?.1;
        d.shown = true;
        Some(Some((m.0 as isize, if let Spot::In(t) = s { t.place(work) } else { work })))
    });
    if let Some(at) = news {
        crate::wins::tell(Change::Edge(at));
    }
}
/// The window was let go.
pub(crate) fn end(w: HWND) {
    let Some(d) = end_look().filter(|d| d.win == id(w)) else { return };
    let native = || unsafe { IsWindowArranged(w).as_bool() || IsZoomed(w).as_bool() };
    let Some((m, s)) = d.aim() else {
        // Dragged out of its tile.
        let out = frame(w).is_some_and(|(now, _)| moved(d.start, now, unsafe { GetDpiForWindow(w) } == d.dpi));
        if d.tile.is_some() && out && !native() {
            let (x, y) = pointer();
            restore(d.win, Some((x as f32, y as f32)));
        }
        return;
    };
    if native() {
        let mut n = NATIVE.get();
        n[corner(s) as usize] = true;
        return NATIVE.set(n);
    }
    let before = kept(d.win).filter(|_| d.tile.is_some()).map_or((d.start, d.dpi), |k| (k.free, k.dpi));
    match s {
        Spot::In(t) => put(d.win, m, t, (!d.resized).then_some(before)),
        _ => unsafe {
            let _ = ShowWindowAsync(w, SW_MAXIMIZE);
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_move_a_real_window() {
        if !crate::away::away("arrows_move_a_real_window") {
            return;
        }
        use windows::core::w;
        unsafe extern "system" fn big(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe {
                // More than half of any screen, and never more than all of it.
                if m == WM_GETMINMAXINFO {
                    (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: GetSystemMetrics(SM_CXSCREEN) * 3 / 5, y: GetSystemMetrics(SM_CYSCREEN) * 3 / 5 };
                    return LRESULT(0);
                }
                DefWindowProcW(h, m, w, l)
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let c = WNDCLASSW { lpfnWndProc: Some(big), lpszClassName: w!("Big"), ..Default::default() };
            RegisterClassW(&c);
            let open = |class| id(CreateWindowExW(Default::default(), class, w!("Tile"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 120, 700, 400, None, None, None, None).unwrap());
            tx.send([open(w!("STATIC")), open(w!("Big"))]).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        });
        let [h, large] = rx.recv().unwrap();
        let place = |h| {
            // Until it stands still.
            let mut last = None;
            loop {
                std::thread::sleep(Duration::from_millis(150));
                let (r, e) = frame(hwnd(h)).unwrap();
                if last.replace(seen(r, e)) == Some(seen(r, e)) {
                    return seen(r, e);
                }
            }
        };
        let (_, work, _) = info(unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST) }).unwrap();
        let start = place(h);
        let t = |left, top| Tile { left, top };
        for (a, want) in [
            (Arrow::Left, Some(t(true, None))),
            (Arrow::Up, Some(t(true, Some(true)))),
            (Arrow::Right, Some(t(false, Some(true)))),
            (Arrow::Down, Some(t(false, None))),
            (Arrow::Down, Some(t(false, Some(false)))),
            (Arrow::Up, Some(t(false, None))),
            (Arrow::Left, None),
        ] {
            snap(h, a);
            assert_eq!(place(h), want.map_or(start, |t| t.place(work)), "{a:?} {want:?}");
        }
        // Maximised out of a tile, back into one, and then as it was at the beginning.
        for a in [Arrow::Left, Arrow::Up, Arrow::Up] {
            snap(h, a);
            place(h);
        }
        assert!(unsafe { IsZoomed(hwnd(h)) }.as_bool());
        snap(h, Arrow::Right);
        assert_eq!(place(h), t(false, None).place(work));
        snap(h, Arrow::Left);
        assert_eq!(place(h), start);
        snap(h, Arrow::Down);
        place(h);
        assert!(unsafe { IsIconic(hwnd(h)) }.as_bool());

        for (a, tile) in [(Arrow::Right, t(false, None)), (Arrow::Down, t(false, Some(false))), (Arrow::Left, t(true, Some(false)))] {
            snap(large, a);
            let at = place(large);
            assert!(tile.holds_big(at, work), "{a:?} {at:?}");
            assert!(at.x >= work.x && at.right() <= work.right() && at.y >= work.y && at.bottom() <= work.bottom(), "{a:?} {at:?}");
        }
    }
    #[test]
    fn dragging_to_an_edge_and_away_again() {
        if !crate::away::away("dragging_to_an_edge_and_away_again") {
            return;
        }
        use windows::core::w;
        // Windows moves a window only for a real mouse, so the test does what it would do.
        let w = unsafe { CreateWindowExW(Default::default(), w!("STATIC"), w!("Tile"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 120, 700, 400, None, None, None, None).unwrap() };
        let wait = |ms: u64| {
            let since = std::time::Instant::now();
            let mut m = MSG::default();
            while since.elapsed() < Duration::from_millis(ms) {
                while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&m) };
                }
                std::thread::sleep(Duration::from_millis(3));
            }
        };
        let news = std::sync::Arc::new(Mutex::new(vec![]));
        let hear = news.clone();
        crate::wins::hear(std::sync::Arc::new(move |c| hear.lock().unwrap().push(c)));
        let m = unsafe { MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) };
        let (screen, work, _) = info(m).unwrap();
        let at = || frame(w).map(|(r, e)| seen(r, e)).unwrap();
        let drag = |x: f32, y: f32, size: Option<(i32, i32)>| {
            follow(w);
            let (r, _) = frame(w).unwrap();
            let (cx, cy) = size.unwrap_or((r.w as i32, r.h as i32));
            let how = if size.is_some() { SWP_NOMOVE } else { Default::default() };
            unsafe { SetWindowPos(w, None, r.x as i32 + 40, r.y as i32 + 30, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE | how) }.unwrap();
            POINTER.set((x as i32, y as i32));
            wait(150);
            end(w);
            wait(300);
        };
        let start = at();
        let (right, low) = (screen.right() - 1.0, screen.bottom() - 1.0);
        let t = |left, top| Tile { left, top };
        let edge = |r| Change::Edge(Some((m.0 as isize, r)));
        for (x, y, tile) in [(right, low, t(false, Some(false))), (screen.x, screen.y, t(true, Some(true))), (screen.x, screen.cy(), t(true, None))] {
            drag(x, y, None);
            assert_eq!(at(), tile.place(work));
            assert_eq!(std::mem::take(&mut *news.lock().unwrap()), [edge(tile.place(work)), Change::Edge(None)]);
        }
        // Away from the edge it gets its size back.
        drag(screen.cx(), screen.cy(), None);
        assert_eq!((at().w, at().h), (start.w, start.h));
        // Making it bigger up to the corner is no drag, and neither is a click there.
        let before = at();
        drag(right, low, Some((800, 500)));
        assert_eq!((at().x, at().y), (before.x, before.y));
        follow(w);
        wait(100);
        end(w);
        assert_eq!((at().x, at().y), (before.x, before.y));
        assert!(news.lock().unwrap().is_empty());
        drag(screen.cx(), screen.y, None);
        assert!(unsafe { IsZoomed(w) }.as_bool());
    }
    #[test]
    fn a_window_comes_back_the_way_it_was() {
        let work = rect(1920.0, 0.0, 2560.0, 1400.0);
        let free = rect(2000.0, 100.0, 800.0, 600.0);
        let tile = Tile { left: true, top: None }.place(work);
        assert_eq!(back((free, 96), 96, tile, work, None), free);
        // Its screen is another one now, and that shows everything at 150 %.
        let r = back((rect(10.0, 10.0, 800.0, 600.0), 96), 144, tile, work, None);
        assert_eq!((r.w, r.h, r.cx(), r.cy()), (1200.0, 900.0, work.cx(), work.cy()));
        // Dragged: the pointer stays a quarter along the title bar.
        let r = back((free, 96), 96, rect(2100.0, 50.0, 1280.0, 1400.0), work, Some((2420.0, 60.0)));
        assert_eq!(r, rect(2220.0, 50.0, 800.0, 600.0));
    }
    #[test]
    fn only_moving_counts_as_dragging() {
        let r = rect(10.0, 10.0, 400.0, 300.0);
        assert!(moved(r, rect(0.0, 5.0, 400.0, 300.0), true));
        assert!(!moved(r, r, true));
        assert!(!moved(r, rect(0.0, 10.0, 410.0, 300.0), true));
        assert!(!moved(r, rect(10.0, 10.0, 500.0, 300.0), false));
        // It grows on its way to a screen with another scale.
        assert!(moved(r, rect(-500.0, 5.0, 600.0, 450.0), false));
    }
    #[test]
    fn what_ends_up_wrong_is_put_right_once() {
        let work = rect(0.0, 0.0, 1280.0, 680.0);
        let place = Tile { left: false, top: Some(false) }.place(work);
        assert_eq!(correct(place, place, work), None);
        // The size of the screen it came from.
        assert_eq!(correct(rect(place.x, place.y, 400.0, 200.0), place, work), Some(place));
        // It cannot be that small, so it moves in, and stays there.
        let want = correct(rect(place.x, place.y, 940.0, 500.0), place, work).unwrap();
        assert_eq!(want, rect(340.0, 180.0, 940.0, 500.0));
        assert_eq!(correct(want, place, work), None);
    }
}
