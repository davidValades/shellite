//! Standalone Shell_TrayWnd. The tray answers synchronously from memory. Only the
//! existing taskbar worker writes the recovery journal and updates the work areas.
use super::*;
use crate::util::Monitor;
use smooth_core::appbar::{Area, Bars, Dock};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use windows::Win32::Graphics::Gdi::{MonitorFromRect, MonitorFromWindow, MONITOR_DEFAULTTONEAREST};

#[derive(Default)]
struct State {
    bars: Bars,
    positions: BTreeMap<isize, (isize, Dock, bool)>,
    strips: BTreeMap<isize, Dock>,
    bases: BTreeMap<isize, Area>,
    /// Screens whose area has been looked at without Explorer, by name. Only the first time can a strip be left over from its
    /// taskbar. Kept for as long as the process runs: neither another layout nor the way out is a new takeover.
    looked: BTreeSet<String>,
    full: Vec<isize>,
}

fn state() -> std::sync::MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn bounds(m: &Monitor) -> Area {
    Area(m.x, m.y, m.x + m.w, m.y + m.h)
}
fn rect(a: Area) -> RECT {
    RECT { left: a.0, top: a.1, right: a.2, bottom: a.3 }
}
fn area(r: RECT) -> Area {
    Area(r.left, r.top, r.right, r.bottom)
}

impl State {
    fn strip(&self, screen: isize) -> Option<Dock> {
        self.strips.values().find(|d| d.screen == screen).copied()
    }

    fn available(&self, screen: isize, base: Area, before: Option<isize>) -> Area {
        let base = self.strip(screen).map_or(base, |d| base.take(d.edge, d.size).1);
        self.bars.available(screen, base, before)
    }

    fn notify(&self, code: u32, except: isize) {
        for c in &self.bars.0 {
            if c.window == except || c.callback < WM_USER || window_pid(c.window) != c.pid {
                continue;
            }
            let full = code == ABN_FULLSCREENAPP && c.dock.map(|d| d.screen).or_else(|| c.auto.map(|a| a.0)).map_or(!self.full.is_empty(), |s| self.full.contains(&s));
            unsafe {
                let _ = PostMessageW(Some(hwnd(c.window)), c.callback, WPARAM(code as _), LPARAM(full as _));
            }
        }
    }

    /// The screens are others, or elsewhere.
    fn screens(&mut self, exists: impl Fn(isize) -> bool) {
        self.bases.clear();
        for c in &mut self.bars.0 {
            c.dock = c.dock.filter(|d| exists(d.screen));
            c.auto = c.auto.filter(|(id, _)| exists(*id));
        }
    }

    /// Nothing is reserved any more.
    fn end(&mut self) {
        *self = State { looked: std::mem::take(&mut self.looked), ..Default::default() };
    }

    fn change(&self, except: isize) {
        self.notify(ABN_POSCHANGED, except);
        schedule();
    }

    fn request(&mut self, message: u32, d: &mut AppBarDataV2, monitor: &Monitor, pid: u32) -> isize {
        let w = d.hwnd as i32 as isize;
        let screen = monitor.id;
        let edge = d.edge;
        match message {
            ABM_NEW => {
                self.bars.0.retain(|c| c.window != w || c.pid == pid);
                self.bars.register(w, pid, d.callback) as isize
            }
            ABM_REMOVE => {
                let n = self.bars.0.len();
                self.bars.0.retain(|c| c.window != w);
                if n != self.bars.0.len() {
                    self.change(w);
                }
                1
            }
            ABM_GETSTATE => (ABS_ALWAYSONTOP | if self.positions.get(&screen).is_some_and(|(_, _, auto)| *auto) { ABS_AUTOHIDE } else { 0 }) as isize,
            ABM_GETTASKBARPOS => {
                let Some(strip) = self.positions.get(&screen).map(|(_, d, _)| *d).or_else(|| self.strip(screen)) else { return 0 };
                d.edge = strip.edge;
                d.rect = rect(bounds(monitor).take(strip.edge, strip.size).0);
                1
            }
            ABM_GETAUTOHIDEBAR | ABM_GETAUTOHIDEBAREX => {
                if let Some((h, d, true)) = self.positions.get(&screen).copied() {
                    if d.screen == screen && d.edge == edge {
                        return h;
                    }
                }
                self.bars.auto_owner(screen, edge)
            }
            ABM_SETAUTOHIDEBAR | ABM_SETAUTOHIDEBAREX => {
                if d.param != 0 && self.positions.get(&screen).is_some_and(|(_, d, auto)| *auto && d.edge == edge) {
                    return 0;
                }
                let old = self.bars.auto_owner(screen, edge);
                if !self.bars.auto(w, screen, edge, d.param != 0) {
                    return 0;
                }
                if old != self.bars.auto_owner(screen, edge) {
                    self.change(w);
                }
                1
            }
            ABM_QUERYPOS | ABM_SETPOS if edge <= 3 => {
                let base = self.bases.get(&screen).copied().unwrap_or_else(|| bounds(monitor));
                let free = self.available(screen, base, Some(w));
                let size = area(d.rect).depth(edge);
                if size < 0 {
                    return 0;
                }
                let bar = free.take(edge, size).0;
                d.rect = rect(bar);
                if message == ABM_SETPOS {
                    let Some(c) = self.bars.0.iter_mut().find(|c| c.window == w && c.pid == pid) else { return 0 };
                    let dock = (c.auto.is_none() && bar.valid()).then_some(Dock { screen, edge, size: bar.depth(edge) });
                    if c.dock != dock {
                        c.dock = dock;
                        self.change(w);
                    }
                }
                1
            }
            ABM_ACTIVATE | ABM_WINDOWPOSCHANGED => 1,
            _ => 0,
        }
    }
}

pub(super) unsafe fn receive(msg: &mut AppBarMsg) -> LRESULT {
    if msg.data.size as usize != size_of::<AppBarDataV2>() {
        return LRESULT(0);
    }
    let output = matches!(msg.message, ABM_QUERYPOS | ABM_SETPOS | ABM_GETTASKBARPOS);
    let answer = if output {
        if !appbar_needs_remarshal(size_of::<AppBarMsg>() as _, msg) {
            return LRESULT(0);
        }
        let Some(s) = shared(msg) else { return LRESULT(0) };
        Some(s)
    } else {
        None
    };
    let d = &mut msg.data;
    let monitors = crate::util::monitors();
    let target = match msg.message {
        ABM_QUERYPOS | ABM_SETPOS | ABM_GETAUTOHIDEBAREX | ABM_SETAUTOHIDEBAREX => {
            let id = unsafe { MonitorFromRect(&d.rect, MONITOR_DEFAULTTONEAREST) }.0 as isize;
            monitors.iter().find(|m| m.id == id)
        }
        _ => monitors.iter().find(|m| m.primary),
    };
    let pid = window_pid(d.hwnd as i32 as isize);
    let result = target.map_or(0, |m| state().request(msg.message, d, m, pid));
    if let Some(s) = answer.filter(|_| result != 0) {
        unsafe { std::ptr::write_unaligned(s.at().cast::<AppBarDataV2>(), *d) };
    }
    LRESULT(result)
}

pub(crate) fn strip(window: isize, dock: Option<Dock>) {
    if crate::desktop::testing() {
        return;
    }
    let mut s = state();
    let old = match dock {
        Some(d) => s.strips.insert(window, d),
        None => s.strips.remove(&window),
    };
    if old != dock {
        s.change(0);
    } else {
        schedule();
    }
}

pub(crate) fn positions(next: BTreeMap<isize, (isize, Dock, bool)>) {
    let mut s = state();
    if s.positions != next {
        s.positions = next;
        s.notify(ABN_STATECHANGE, 0);
        s.notify(ABN_POSCHANGED, 0);
    }
}

pub(crate) fn fullscreen(screens: &[isize]) {
    if !crate::desktop::alone() {
        return;
    }
    let mut s = state();
    if s.full != screens {
        s.full.clear();
        s.full.extend_from_slice(screens);
        s.notify(ABN_FULLSCREENAPP, 0);
    }
}

pub(super) fn windows() -> Vec<isize> {
    state().bars.0.iter().map(|c| c.window).collect()
}
pub(super) fn prune() {
    let mut s = state();
    let old = s.bars.0.len();
    s.bars.0.retain(|c| window_pid(c.window) == c.pid);
    if s.bars.0.len() != old {
        s.change(0);
    }
}

pub(super) fn display() {
    let monitors = crate::util::monitors();
    let mut s = state();
    s.screens(|id| monitors.iter().any(|m| m.id == id));
    s.change(0);
}

pub(super) fn stop() {
    state().end();
    schedule();
}

pub(super) fn schedule() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if !cfg!(test) && !crate::desktop::testing() && !PENDING.swap(true, Relaxed) {
        crate::taskbar::ask(|| {
            PENDING.store(false, Relaxed);
            apply(false);
        });
    }
}

// Monitor bounds, original work area, last requested work area, previous request.
// A crash between journal replacement and SPI can leave either rectangle active.
type Saved = (Area, Area, Area, Area);
type Journal = BTreeMap<String, Saved>;

fn original(bounds: Area, current: Area, saved: Option<Saved>) -> Area {
    let Some((screen, base, last, prior)) = saved else { return current };
    if bounds != screen || !base.valid() || base.0 < bounds.0 || base.1 < bounds.1 || base.2 > bounds.2 || base.3 > bounds.3 {
        return current;
    }
    let restored = base.baseline(if current == prior { prior } else { last }, current);
    if restored.valid() {
        restored
    } else {
        current
    }
}

fn set(area: Area) -> bool {
    let mut r = rect(area);
    unsafe {
        // Queue the broadcast separately. A hung recipient must not block desktop recovery.
        if SystemParametersInfoW(SPI_SETWORKAREA, 0, Some((&mut r as *mut RECT).cast()), Default::default()).is_err() {
            return false;
        }
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(SPI_SETWORKAREA.0 as _), LPARAM(0));
    }
    true
}

pub(crate) fn apply(recover: bool) {
    if cfg!(test) || crate::desktop::testing() {
        return;
    }
    let file = crate::util::data_dir().join("appbars.json");
    // Both the shell and the taskbars must have gone before taking over a strip.
    // Next to Explorer it can be gone for a moment, when it starts anew. Nothing is taken over then.
    let ours = || (recover || crate::desktop::alone()) && !crate::desktop::explorer_is_shell() && crate::taskbar::explorer_bars().is_empty();
    let read = |id| crate::taskbar::work_area(id).map(|(x, y, r, b)| Area(x, y, r, b));
    let monitors = crate::util::monitors();
    let bars = |id| {
        crate::taskbar::explorer_bars().into_iter().filter(move |h| unsafe { MonitorFromWindow(*h, MONITOR_DEFAULTTONEAREST) }.0 as isize == id).filter_map(|h| {
            let mut r = RECT::default();
            unsafe { GetWindowRect(h, &mut r) }.ok().map(|()| area(r))
        })
    };
    let write = |next: Area| {
        let Some(m) = monitors.iter().find(|m| bounds(m).0 <= next.0 && next.2 <= bounds(m).2 && bounds(m).1 <= next.1 && next.3 <= bounds(m).3) else { return set(next) };
        let next = if recover { read(m.id).map_or(next, |now| spare(bounds(m), now, next, bars(m.id))) } else { next };
        set(next)
    };
    reconcile(&file, recover, monitors.clone(), read, write, ours);
}

/// An edge with a taskbar of Explorer is for Explorer to say: an old journal of ours may be about the same strip.
fn spare(screen: Area, now: Area, mut next: Area, bars: impl Iterator<Item = Area>) -> Area {
    for bar in bars {
        let lies = bar.2 - bar.0 >= bar.3 - bar.1;
        // One that hides itself lies outside, but for a line. It reserves nothing.
        let (thick, seen) = if lies { (bar.3 - bar.1, bar.3.min(screen.3) - bar.1.max(screen.1)) } else { (bar.2 - bar.0, bar.2.min(screen.2) - bar.0.max(screen.0)) };
        if seen * 2 < thick {
            continue;
        }
        if lies {
            if bar.1 + bar.3 < screen.1 + screen.3 {
                next.1 = now.1;
            } else {
                next.3 = now.3;
            }
        } else if bar.0 + bar.2 < screen.0 + screen.2 {
            next.0 = now.0;
        } else {
            next.2 = now.2;
        }
    }
    next
}

/// The reserved areas of these screens are ours, so what they go back to is the whole screen. Returns who has answered.
fn claim<'a>(log: &mut Journal, monitors: impl IntoIterator<Item = &'a Monitor>, read: impl Fn(isize) -> Option<Area>) -> Vec<String> {
    let mut seen = vec![];
    for m in monitors {
        let screen = bounds(m);
        let Some(now) = read(m.id).filter(|now| now.valid()) else { continue };
        if now != screen && !log.contains_key(&m.name) {
            log.insert(m.name.clone(), (screen, screen, now, now));
        }
        seen.push(m.name.clone());
    }
    seen
}

/// A screen that was away when the journal was found damaged, such as that of a docked laptop, comes back with a strip nobody
/// remembers. `appbars.seen` is there from the damage on and lists the screens that have been looked at. Any other one is
/// claimed once, when it appears. With Explorer back in between the area is Explorer's, and there is nothing left to claim.
fn returned(file: &std::path::Path, log: &mut Journal, monitors: &[Monitor], read: impl Fn(isize) -> Option<Area>, ours: impl Fn() -> bool) {
    let list = file.with_extension("seen");
    let Some(mut seen) = std::fs::read(&list).ok().and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok()) else { return };
    let new: Vec<_> = monitors.iter().filter(|m| !seen.contains(&m.name)).collect();
    if new.is_empty() {
        return;
    }
    if !ours() {
        let _ = std::fs::remove_file(list);
        return;
    }
    let before = log.len();
    let answered = claim(log, new, read);
    // Not looked at until it is written down whose the strip is.
    if answered.is_empty() || log.len() != before && smooth_core::store::save(file, log).is_err() {
        return;
    }
    seen.extend(answered);
    let _ = smooth_core::store::save(&list, &seen);
}

/// Without Explorer every reservation goes through this tray, so the whole screen is the area to go back to. That is written
/// down before the damaged journal is gone, or a second crash would take the reserved area for the original one.
fn rebuild(file: &std::path::Path, monitors: &[Monitor], read: impl Fn(isize) -> Option<Area>, ours: bool) -> std::io::Result<Journal> {
    // Only to look at later. Without it the areas still have to come back.
    let _ = std::fs::copy(file, file.with_extension("bad"));
    let mut log = Journal::new();
    let seen = file.with_extension("seen");
    if ours {
        // First, or a crash in between would forget that a screen may be away. While the journal is damaged this starts over.
        let _ = smooth_core::store::save(&seen, &claim(&mut log, monitors, read));
    } else {
        let _ = std::fs::remove_file(seen);
    }
    if log.is_empty() {
        std::fs::remove_file(file)?;
    } else {
        smooth_core::store::save(file, &log)?;
    }
    crate::recovery::record("area-journal-damaged", if ours { "rebuilt" } else { "set-aside" }, None);
    Ok(log)
}

fn reconcile(file: &std::path::Path, recover: bool, monitors: Vec<Monitor>, read: impl Fn(isize) -> Option<Area>, write: impl Fn(Area) -> bool, ours: impl Fn() -> bool) {
    // Never replace a temporarily unreadable recovery record with a new baseline.
    // In particular, do not hold up the supervisor's recovery of hidden windows.
    let mut log: Journal = match std::fs::read(file) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(journal) => journal,
            Err(_) => match rebuild(file, &monitors, &read, ours()) {
                Ok(journal) => journal,
                Err(_) => return,
            },
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Journal::new(),
        Err(_) => return,
    };
    returned(file, &mut log, &monitors, &read, &ours);
    if recover && log.is_empty() {
        return;
    }
    let alone = std::cell::LazyCell::new(ours);
    let mut dirty = false;
    for m in monitors {
        let Some(current) = read(m.id) else { continue };
        let screen = bounds(&m);
        if !current.valid() || current.0 < screen.0 || current.1 < screen.1 || current.2 > screen.2 || current.3 > screen.3 {
            continue;
        }
        let saved = log.get(&m.name).copied();
        let base = original(screen, current, saved);
        // Explorer can leave its work area behind. Older journals also saved that
        // area as the baseline. Only take it over at the first look without Explorer:
        // never on a later SPI change, another layout or the way out, where it is
        // somebody else's, nor in the supervisor, which may be going back to Explorer.
        let first = !recover && !state().looked.contains(&m.name) && *alone;
        let inherited = first && base.has_taskbar_inset(screen, m.scale) && saved.is_none_or(|(was, old, last, prior)| was == screen && old == base && (current == last || current == prior));
        let base = if inherited { screen } else { base };
        let next = if recover {
            base
        } else {
            let mut s = state();
            s.bases.insert(m.id, base);
            if first {
                s.looked.insert(m.name.clone());
            }
            s.available(m.id, base, None)
        };
        // The new strip can be exactly as tall as the inherited one. Even
        // without an SPI write the supervisor must know what to give back.
        if next != base && (next != current || inherited) {
            let mut pending = log.clone();
            pending.insert(m.name.clone(), (screen, base, next, current));
            if smooth_core::store::save(file, &pending).is_err() {
                continue;
            }
            log = pending;
        }
        if next != current && !write(next) {
            continue;
        }
        // The previous request protects the gap between saving and setting.
        // Once Windows accepted the change, another program may legitimately
        // request that same area again. Retire it in the final, batched save.
        if next != base && current != base && next != current {
            log.insert(m.name.clone(), (screen, base, next, next));
            dirty = true;
        }
        if next == base && log.remove(&m.name).is_some() {
            dirty = true;
        }
    }
    if dirty {
        if log.is_empty() {
            let _ = std::fs::remove_file(file);
        } else {
            let _ = smooth_core::store::save(file, &log);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_is_repeatable_and_never_uses_an_old_resolution() {
        let b = Area(-1920, 0, 0, 1080);
        let first = b.take(1, 35).1;
        let last = b.take(3, 60).1;
        let saved = Some((b, b, last, first));
        assert_eq!(original(b, first, saved), b);
        assert_eq!(original(b, last, saved), b);
        assert_eq!(original(b, b, saved), b);
        assert_eq!(original(b, Area(-1900, 0, 0, 1020), saved), Area(-1900, 0, 0, 1080));
        assert_eq!(original(Area(-1920, 0, 0, 1200), last, saved), last);
    }
}

#[cfg(test)]
mod protocol {
    use super::*;
    use windows::Win32::System::StationsAndDesktops::*;

    fn screen() -> Monitor {
        Monitor { id: 8, name: "secondary".into(), x: -1600, y: -100, w: 1600, h: 900, scale: 1.5, primary: false }
    }

    fn data() -> AppBarDataV2 {
        AppBarDataV2 { size: 40, hwnd: 31, callback: 0, edge: ABE_TOP, rect: rect(Area(-1600, -100, 0, -60)), param: 0 }
    }

    #[test]
    fn register_query_set_repeat_move_remove() {
        let mut s = State::default();
        let mut d = data();
        let m = screen();
        s.strips.insert(77, Dock { screen: m.id, edge: ABE_TOP, size: 60 });
        assert_eq!(s.request(ABM_SETPOS, &mut d, &m, 1), 0);
        assert_eq!(s.request(ABM_NEW, &mut d, &m, 1), 1);
        assert_eq!(s.request(ABM_NEW, &mut d, &m, 1), 0);
        assert_eq!(s.request(ABM_QUERYPOS, &mut d, &m, 1), 1);
        assert_eq!(area(d.rect), Area(-1600, -40, 0, 0));
        assert_eq!(s.available(8, bounds(&m), None).1, -40);
        for _ in 0..2 {
            assert_eq!(s.request(ABM_SETPOS, &mut d, &m, 1), 1);
            assert_eq!(s.available(8, bounds(&m), None).1, 0);
        }
        let other = Monitor { id: 9, x: 0, ..m.clone() };
        assert_eq!(s.request(ABM_SETPOS, &mut d, &other, 1), 1);
        assert_eq!(s.available(8, bounds(&m), None).1, -40);
        assert_eq!(s.available(9, bounds(&other), None).1, -60);
        assert_eq!(s.request(ABM_REMOVE, &mut d, &other, 1), 1);
        assert_eq!(s.available(9, bounds(&other), None), bounds(&other));
        assert_eq!(s.request(ABM_GETTASKBARPOS, &mut d, &m, 1), 1);
        assert_eq!(area(d.rect), Area(-1600, -100, 0, -40));
    }

    #[test]
    fn autohide_reports_position_without_reserving_space() {
        let m = screen();
        let mut s = State::default();
        let mut d = data();
        s.positions.insert(m.id, (100, Dock { screen: m.id, edge: ABE_TOP, size: 75 }, true));
        assert_eq!(s.request(ABM_GETSTATE, &mut d, &m, 1), (ABS_ALWAYSONTOP | ABS_AUTOHIDE) as isize);
        assert_eq!(s.request(ABM_GETAUTOHIDEBAREX, &mut d, &m, 1), 100);
        assert_eq!(s.request(ABM_GETTASKBARPOS, &mut d, &m, 1), 1);
        assert_eq!(area(d.rect), Area(-1600, -100, 0, -25));
        assert_eq!(s.available(m.id, bounds(&m), None), bounds(&m));
    }

    #[test]
    fn failed_restore_is_retried_without_rewriting_restored_screens() {
        let file = std::env::temp_dir().join(format!("shellite-areas-{}-{}.json", std::process::id(), crate::util::now()));
        let m = screen();
        let base = bounds(&m);
        let last = base.take(3, 60).1;
        let mut log = Journal::new();
        log.insert(m.name.clone(), (base, base, last, base));
        smooth_core::store::save(&file, &log).unwrap();
        reconcile(&file, true, vec![m.clone()], |_| Some(last), |_| false, || panic!("readable"));
        assert!(file.is_file());
        let current = std::cell::Cell::new(last);
        reconcile(
            &file,
            true,
            vec![m.clone()],
            |_| Some(current.get()),
            |a| {
                current.set(a);
                true
            },
            || panic!("readable"),
        );
        assert_eq!(current.get(), base);
        assert!(!file.exists());
        reconcile(&file, true, vec![m], |_| Some(base), |_| panic!("already restored"), || panic!("missing"));
    }

    #[test]
    fn a_damaged_journal_is_given_up_even_without_a_copy() {
        let dir = std::env::temp_dir().join(format!("shellite-no-copy-{}", std::process::id()));
        let file = dir.join("appbars.json");
        std::fs::create_dir_all(dir.join("appbars.bad")).unwrap();
        std::fs::write(&file, b"broken").unwrap();
        let m = screen();
        let now = std::cell::Cell::new(bounds(&m).take(3, 60).1);
        let write = |a| {
            now.set(a);
            true
        };
        reconcile(&file, true, vec![m.clone()], |_| Some(now.get()), write, || true);
        assert_eq!(now.get(), bounds(&m));
        assert!(!file.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recovery_leaves_the_edge_of_explorers_taskbar_alone() {
        let b = bounds(&screen());
        let with = |edge: u32, size| b.take(edge, size).0;
        let none = std::iter::empty;
        let now = b.take(3, 48).1;
        assert_eq!(spare(b, now, b, none()), b);
        assert_eq!(spare(b, now, b, [with(3, 48)].into_iter()), now);
        let hidden = Area(b.0, b.3 - 2, b.2, b.3 + 46);
        assert_eq!(spare(b, b.take(3, 58).1, b, [hidden].into_iter()), b);
        // Ours was at the top, Explorer's is at the bottom: only the top comes back.
        let both = b.take(1, 58).1.take(3, 48).1;
        assert_eq!(spare(b, both, b, [with(3, 48)].into_iter()), now);
        for edge in 0..4 {
            let kept = b.take(edge, 40).1;
            assert_eq!(spare(b, kept, b, [with(edge, 40)].into_iter()), kept, "{edge}");
        }
    }

    #[test]
    fn a_damaged_journal_is_set_aside_once_and_never_shrinks_the_area_twice() {
        let file = std::env::temp_dir().join(format!("shellite-damaged-{}.json", std::process::id()));
        let bad = file.with_extension("bad");
        let m = screen();
        let base = bounds(&m);
        let reserved = base.take(3, 60).1;
        // Next to Explorer the area belongs to its taskbar.
        std::fs::write(&file, b"broken").unwrap();
        reconcile(&file, true, vec![m.clone()], |_| Some(reserved), |_| panic!("Explorer's area"), || false);
        assert!(!file.exists());
        assert_eq!(std::fs::read(&bad).unwrap(), b"broken");
        // Alone, a failed write leaves a journal that the next attempt can use.
        std::fs::write(&file, b"[[").unwrap();
        reconcile(&file, true, vec![m.clone()], |_| Some(reserved), |_| false, || true);
        assert_eq!(std::fs::read(&bad).unwrap(), b"[[");
        let now = std::cell::Cell::new(reserved);
        let write = |a| {
            now.set(a);
            true
        };
        reconcile(&file, true, vec![m.clone()], |_| Some(now.get()), write, || panic!("asked twice"));
        assert_eq!(now.get(), base);
        assert!(!file.exists());
        // Nothing to go back to: the damaged one must not stay either.
        std::fs::write(&file, b"").unwrap();
        reconcile(&file, true, vec![m], |_| Some(base), |_| panic!("already whole"), || true);
        assert!(!file.exists());
        std::fs::remove_file(bad).unwrap();
        std::fs::remove_file(file.with_extension("seen")).unwrap();
    }

    /// The areas that Windows would hold, and a journal of its own. Nothing here asks Windows.
    struct Desk {
        file: std::path::PathBuf,
        areas: std::cell::RefCell<BTreeMap<isize, Area>>,
        works: std::cell::Cell<bool>,
    }
    impl Desk {
        fn new(what: &str) -> Desk {
            let dir = std::env::temp_dir().join(format!("shellite-areas-{what}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Desk { file: dir.join("appbars.json"), areas: Default::default(), works: true.into() }
        }
        fn put(&self, m: &Monitor, a: Area) {
            self.areas.borrow_mut().insert(m.id, a);
        }
        fn at(&self, m: &Monitor) -> Area {
            self.areas.borrow()[&m.id]
        }
        fn run(&self, recover: bool, screens: &[&Monitor], ours: bool) {
            let write = |a: Area| {
                let m = screens.iter().find(|m| bounds(m).0 <= a.0 && a.2 <= bounds(m).2).unwrap();
                if self.works.get() {
                    self.put(m, a);
                }
                self.works.get()
            };
            reconcile(&self.file, recover, screens.iter().map(|m| (*m).clone()).collect(), |id| self.areas.borrow().get(&id).copied(), write, || ours);
        }
        /// The journal was damaged while only these screens were there.
        fn damaged(&self, screens: &[&Monitor], ours: bool) {
            std::fs::write(&self.file, b"broken").unwrap();
            self.run(true, screens, ours);
        }
    }
    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.file.parent().unwrap());
        }
    }
    fn laptop() -> Monitor {
        Monitor { id: 901, name: "laptop".into(), x: 0, y: 0, w: 1920, h: 1080, scale: 1.25, primary: true }
    }
    fn docked() -> Monitor {
        Monitor { id: 902, name: "docked".into(), x: 1920, y: 0, w: 2560, h: 1440, scale: 1.0, primary: false }
    }

    #[test]
    fn maximised_windows_meet_the_islands_after_an_upgrade() {
        let d = Desk::new("islands");
        let a = Monitor { id: 931, name: "DISPLAY3".into(), x: 0, y: 0, w: 2560, h: 1440, scale: 1.0, primary: true };
        let b = Monitor { id: 932, name: "DISPLAY2".into(), x: 2560, y: -197, w: 1080, h: 1920, scale: 1.0, primary: false };
        let mut log = Journal::new();
        for m in [&a, &b] {
            let screen = bounds(m);
            let old = screen.take(ABE_BOTTOM, 48).1;
            let both = old.take(ABE_BOTTOM, 58).1;
            log.insert(m.name.clone(), (screen, old, both, old));
            d.put(m, both);
            state().strips.insert(m.id, Dock { screen: m.id, edge: ABE_BOTTOM, size: 54 });
        }
        smooth_core::store::save(&d.file, &log).unwrap();
        d.run(false, &[&a], true);
        assert_eq!(d.at(&a), Area(0, 0, 2560, 1386));
        assert_eq!(d.at(&b), Area(2560, -197, 3640, 1617));
        d.run(false, &[&a, &b], true);
        assert_eq!(d.at(&b), Area(2560, -197, 3640, 1669));
        d.run(true, &[&a, &b], true);
        for m in [&a, &b] {
            assert_eq!(d.at(m), bounds(m));
            state().strips.remove(&m.id);
            state().bases.remove(&m.id);
        }
        assert!(!d.file.exists());
    }

    #[test]
    fn takeover_keeps_registered_bars_and_later_changes() {
        let d = Desk::new("takeover");
        let m = Monitor { id: 933, name: "takeover".into(), ..laptop() };
        let full = bounds(&m);
        let old = full.take(ABE_BOTTOM, 60).1;
        d.put(&m, old);
        {
            let mut s = state();
            s.strips.insert(m.id, Dock { screen: m.id, edge: ABE_TOP, size: 68 });
            assert!(s.bars.register(m.id, 12, 0));
            s.bars.0.last_mut().unwrap().dock = Some(Dock { screen: m.id, edge: ABE_BOTTOM, size: 60 });
        }
        d.run(false, &[&m], true);
        let top = full.take(ABE_TOP, 68).1;
        assert_eq!(d.at(&m), top.take(ABE_BOTTOM, 60).1);
        state().bars.0.retain(|c| c.window != m.id);
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), top);
        // A later change of the same size is not part of the handoff.
        d.put(&m, top.take(ABE_BOTTOM, 60).1);
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), top.take(ABE_BOTTOM, 60).1);
        state().strips.remove(&m.id);
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), old);
        state().bases.remove(&m.id);
    }

    #[test]
    fn a_later_spi_reservation_survives_display_change_and_exit() {
        let d = Desk::new("later-spi");
        let m = Monitor { id: 936, name: "later-spi".into(), ..docked() };
        let screen = bounds(&m);
        let other = screen.take(ABE_BOTTOM, 48).1;
        d.put(&m, screen);
        state().strips.insert(m.id, Dock { screen: m.id, edge: ABE_BOTTOM, size: 54 });
        d.run(false, &[&m], true);
        d.put(&m, other);
        d.run(false, &[&m], true);
        let both = other.take(ABE_BOTTOM, 54).1;
        assert_eq!(d.at(&m), both);
        // A display change invalidates the layout cache, even on unchanged screens.
        state().bases.remove(&m.id);
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), both);
        state().bases.remove(&m.id);
        state().strips.remove(&m.id);
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), other);
        state().bases.remove(&m.id);
    }

    #[test]
    fn a_look_while_explorer_is_still_there_is_not_the_takeover() {
        let d = Desk::new("still-there");
        let m = Monitor { id: 937, name: "still-there".into(), ..docked() };
        let screen = bounds(&m);
        let old = screen.take(ABE_BOTTOM, 48).1;
        d.put(&m, old);
        state().strips.insert(m.id, Dock { screen: m.id, edge: ABE_BOTTOM, size: 54 });
        for _ in 0..2 {
            d.run(false, &[&m], false);
            assert_eq!(d.at(&m), old.take(ABE_BOTTOM, 54).1, "its taskbar is above ours");
        }
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), screen.take(ABE_BOTTOM, 54).1);
        // That was the takeover. The same strip is somebody else's from now on.
        d.put(&m, old);
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), old.take(ABE_BOTTOM, 54).1);
        state().strips.remove(&m.id);
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), old);
        state().bases.remove(&m.id);
    }

    #[test]
    fn another_layout_and_the_way_out_are_no_new_takeover() {
        let mut s = State::default();
        for w in [1, 2] {
            assert!(s.bars.register(w, 7, 0));
            s.bars.0.last_mut().unwrap().dock = Some(Dock { screen: w, edge: ABE_TOP, size: 30 });
            s.bases.insert(w, bounds(&screen()));
        }
        s.looked.insert("one".into());
        s.screens(|id| id == 1);
        assert!(s.bases.is_empty() && s.looked.contains("one"));
        assert_eq!(s.bars.0.iter().map(|c| c.dock.is_some()).collect::<Vec<_>>(), [true, false]);
        s.strips.insert(1, Dock { screen: 1, edge: ABE_BOTTOM, size: 54 });
        s.end();
        assert!(s.bars.0.is_empty() && s.strips.is_empty() && s.looked.contains("one"));
    }

    #[test]
    fn takeover_records_a_strip_even_if_it_did_not_move() {
        let d = Desk::new("same-height");
        let m = Monitor { id: 935, name: "same-height".into(), ..docked() };
        let screen = bounds(&m);
        let old = screen.take(ABE_BOTTOM, 48).1;
        d.put(&m, old);
        state().strips.insert(m.id, Dock { screen: m.id, edge: ABE_BOTTOM, size: 48 });
        d.run(false, &[&m], true);
        assert_eq!(d.at(&m), old);
        state().strips.remove(&m.id);
        state().bases.remove(&m.id);
        d.run(true, &[&m], true);
        assert_eq!(d.at(&m), screen);
    }

    #[test]
    fn takeover_needs_a_matching_screen_and_absent_explorer() {
        let d = Desk::new("owned");
        let m = Monitor { id: 934, name: "owned".into(), ..docked() };
        let screen = bounds(&m);
        let old = screen.take(ABE_BOTTOM, 48).1;
        let both = old.take(ABE_BOTTOM, 58).1;
        let log = Journal::from([(m.name.clone(), (screen, old, both, old))]);
        d.put(&m, old);
        d.run(false, &[&m], false);
        assert_eq!(d.at(&m), old);
        state().bases.remove(&m.id);
        smooth_core::store::save(&d.file, &log).unwrap();
        d.put(&m, both);
        d.run(true, &[&m], false);
        assert_eq!(d.at(&m), old);
        smooth_core::store::save(&d.file, &log).unwrap();
        let taller = Monitor { h: 1600, ..m.clone() };
        d.put(&taller, both);
        d.run(true, &[&taller], true);
        assert_eq!(d.at(&taller), both);
    }

    #[test]
    fn a_screen_that_was_away_gets_its_whole_area_back_once() {
        let d = Desk::new("back");
        let (a, b) = (laptop(), docked());
        d.put(&a, bounds(&a).take(3, 60).1);
        d.put(&b, bounds(&b).take(3, 48).1);
        d.damaged(&[&a], true);
        assert_eq!(d.at(&a), bounds(&a));
        assert_eq!(d.at(&b), bounds(&b).take(3, 48).1, "it is not there to be asked");
        // It comes back with the strip of before: that is ours, not where the screen ends.
        d.run(true, &[&a, &b], true);
        assert_eq!(d.at(&b), bounds(&b));
        // What another program takes from now on is its own.
        for m in [&a, &b] {
            d.put(m, bounds(m).take(0, 90).1);
        }
        d.run(true, &[&a, &b], true);
        assert_eq!((d.at(&a), d.at(&b)), (bounds(&a).take(0, 90).1, bounds(&b).take(0, 90).1));
    }

    #[test]
    fn a_screen_that_comes_back_does_not_lose_the_strip_twice() {
        let d = Desk::new("strip");
        let (a, b) = (laptop(), docked());
        let reserved = bounds(&b).take(3, 48).1;
        d.put(&a, bounds(&a));
        d.put(&b, reserved);
        d.damaged(&[&a], true);
        // The bar is there again, as high as before. Nothing has to be written, but it must be known whose it is.
        state().strips.insert(9020, Dock { screen: b.id, edge: ABE_BOTTOM, size: 48 });
        d.run(false, &[&a, &b], true);
        assert_eq!(d.at(&b), reserved);
        assert_eq!(state().bases.get(&b.id), Some(&bounds(&b)));
        state().strips.remove(&9020);
        d.run(false, &[&a, &b], true);
        state().bases.remove(&b.id);
        assert_eq!(d.at(&b), bounds(&b));
    }

    #[test]
    fn a_returned_screen_is_tried_again_until_windows_takes_it() {
        let d = Desk::new("again");
        let (a, b) = (laptop(), docked());
        d.put(&a, bounds(&a));
        d.put(&b, bounds(&b).take(1, 30).1);
        d.damaged(&[&a], true);
        d.works.set(false);
        d.run(true, &[&a, &b], true);
        assert_eq!(d.at(&b), bounds(&b).take(1, 30).1);
        d.works.set(true);
        d.run(true, &[&a, &b], true);
        assert_eq!(d.at(&b), bounds(&b));
    }

    #[test]
    fn next_to_explorer_a_returned_screen_is_not_ours() {
        let d = Desk::new("explorer");
        let (a, b) = (laptop(), docked());
        let taskbar = bounds(&b).take(3, 48).1;
        d.put(&a, bounds(&a));
        d.put(&b, taskbar);
        // Damaged while alone, back when Explorer has the desktop: that settles it for later, too.
        d.damaged(&[&a], true);
        d.run(true, &[&a, &b], false);
        d.run(true, &[&a, &b], true);
        assert_eq!(d.at(&b), taskbar);
        // Damaged while Explorer had it.
        d.damaged(&[&a], false);
        d.run(true, &[&a, &b], true);
        assert_eq!(d.at(&b), taskbar);
    }

    #[test]
    fn a_readable_journal_says_nothing_about_new_screens() {
        let d = Desk::new("readable");
        let (a, b) = (laptop(), docked());
        let theirs = bounds(&b).take(2, 200).1;
        d.put(&a, bounds(&a));
        d.put(&b, theirs);
        d.run(false, &[&a, &b], true);
        d.run(true, &[&a, &b], true);
        assert_eq!(d.at(&b), theirs);
    }

    // Only the read-only query goes through shell32. No SPI, registration, input or desktop switch.
    #[test]
    #[ignore = "real shell32 wire format on an isolated desktop"]
    fn private_desktop_query() {
        unsafe extern "system" fn capture(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe {
                if m == WM_COPYDATA {
                    let c = &*(l.0 as *const COPYDATASTRUCT);
                    if c.dwData == 0 && c.cbData as usize == size_of::<AppBarMsg>() && !c.lpData.is_null() {
                        let mut msg = std::ptr::read_unaligned(c.lpData.cast::<AppBarMsg>());
                        if msg.message == ABM_QUERYPOS {
                            return receive(&mut msg);
                        }
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(h, m, w, l)
            }
        }
        unsafe {
            let name = HSTRING::from(format!("ShelliteDeskAppBar{}", std::process::id()));
            let desk = CreateDesktopW(&name, None, None, Default::default(), 0x01ff, None).unwrap();
            let raw = desk.0 as isize;
            let outcome = std::thread::spawn(move || {
                SetThreadDesktop(HDESK(raw as _)).unwrap();
                let class = WNDCLASSW { lpfnWndProc: Some(capture), lpszClassName: w!("Shell_TrayWnd"), ..Default::default() };
                assert_ne!(RegisterClassW(&class), 0);
                let h = CreateWindowExW(Default::default(), class.lpszClassName, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
                assert_eq!(FindWindowW(class.lpszClassName, None).unwrap(), h);
                let m = crate::util::monitors().into_iter().find(|m| m.primary).unwrap();
                state().strips.insert(1, Dock { screen: m.id, edge: ABE_TOP, size: 73 });
                let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as _, hWnd: h, uEdge: ABE_TOP, rc: rect(bounds(&m).take(ABE_TOP, 37).0), ..Default::default() };
                let ok = SHAppBarMessage(ABM_QUERYPOS, &mut d);
                state().strips.clear();
                // Native callback delivery, confined to this hidden test window.
                let mut local = State::default();
                let key = id(h);
                let callback = WM_APP + 47;
                assert!(local.bars.register(key, window_pid(key), callback));
                local.full.push(m.id);
                local.notify(ABN_FULLSCREENAPP, 0);
                let mut event = MSG::default();
                assert!(PeekMessageW(&mut event, Some(h), callback, callback, PM_REMOVE).as_bool());
                assert_eq!((event.wParam.0, event.lParam.0), (ABN_FULLSCREENAPP as usize, 1));
                local.notify(ABN_POSCHANGED, key);
                assert!(!PeekMessageW(&mut event, Some(h), callback, callback, PM_REMOVE).as_bool());
                let _ = DestroyWindow(h);
                let _ = UnregisterClassW(class.lpszClassName, None);
                assert_ne!(ok, 0);
                let result = d.rc;
                assert_eq!(area(result), bounds(&m).take(ABE_TOP, 73).1.take(ABE_TOP, 37).0);
            })
            .join();
            let _ = CloseDesktop(desk);
            outcome.unwrap();
        }
    }
}
