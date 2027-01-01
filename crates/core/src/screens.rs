//! Sizes, rates and places of screens, and a change that takes itself back.
use std::sync::mpsc::Receiver;
use std::time::Duration;

/// How long a change of the screens waits for somebody to confirm it.
pub const TRIAL: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    /// As Windows lists it: 59 stands for 59.94 Hz.
    pub hz: u32,
}
/// Where a screen lies on the desktop, in pixels. The main one starts at 0, 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Place {
    fn right(&self) -> i32 {
        self.x + self.w
    }
    fn bottom(&self) -> i32 {
        self.y + self.h
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

/// The sizes to choose from, largest first. Programs need some room, and nobody reads a list of thirty.
pub fn sizes(modes: &[Mode], now: (u32, u32)) -> Vec<(u32, u32)> {
    let mut v: Vec<_> = modes.iter().map(|m| (m.w, m.h)).filter(|s| *s == now || s.0 >= 800 && s.1 >= 600).collect();
    v.sort_by_key(|s| std::cmp::Reverse((s.0 as u64 * s.1 as u64, s.0)));
    v.dedup();
    // The current one is always there.
    while v.len() > 14 {
        let last = v.iter().rposition(|s| *s != now).unwrap();
        v.remove(last);
    }
    v
}
/// The rates a size can have, fastest first.
pub fn rates(modes: &[Mode], size: (u32, u32)) -> Vec<u32> {
    let mut v: Vec<_> = modes.iter().filter(|m| (m.w, m.h) == size && m.hz > 1).map(|m| m.hz).collect();
    v.sort_by_key(|hz| std::cmp::Reverse(*hz));
    v.dedup();
    v
}
/// The rate for another size: the same one, or else the fastest.
pub fn rate_for(modes: &[Mode], size: (u32, u32), now: u32) -> Option<u32> {
    let v = rates(modes, size);
    v.iter().copied().find(|hz| *hz == now).or(v.first().copied())
}

/// The rates of television, which Windows lists rounded down: 59 is 60000/1001.
const TELEVISION: [u32; 5] = [23, 29, 59, 119, 239];
/// The exact rate behind one of the list, as a fraction.
pub fn exact(hz: u32) -> (u32, u32) {
    if TELEVISION.contains(&hz) {
        ((hz + 1) * 1000, 1001)
    } else {
        (hz, 1)
    }
}
/// The other way around: what the list calls a rate.
pub fn listed(numerator: u32, denominator: u32) -> u32 {
    let f = numerator as f64 / denominator.max(1) as f64;
    TELEVISION.into_iter().find(|hz| (f - (hz + 1) as f64 * 1000.0 / 1001.0).abs() < 0.015).unwrap_or(f.round() as u32)
}
/// The same rate among those of a list, which may have rounded it the other way.
pub fn among(rates: &[u32], hz: u32) -> u32 {
    [hz, hz + 1, hz.saturating_sub(1)].into_iter().find(|x| rates.contains(x)).unwrap_or(hz)
}
/// `59.94`, `144`.
pub fn rate_name(hz: u32) -> String {
    let (n, d) = exact(hz);
    if d == 1 {
        hz.to_string()
    } else {
        format!("{:.2}", n as f64 / d as f64)
    }
}

/// Give one screen another size. Those to the right of it and below it move along, so no gap opens and nothing overlaps.
pub fn resized(all: &[Place], i: usize, w: i32, h: i32) -> Vec<Place> {
    let old = all[i];
    let (dx, dy) = (w - old.w, h - old.h);
    let mut v = all.to_vec();
    for (k, p) in v.iter_mut().enumerate() {
        if k == i {
            (p.w, p.h) = (w, h);
        } else if p.x >= old.right() {
            p.x += dx;
        } else if p.y >= old.bottom() {
            p.y += dy;
        }
    }
    v
}
/// Put a screen on one side of all others, against the outermost of them.
pub fn beside(all: &[Place], i: usize, side: Side) -> Vec<Place> {
    let mut v = all.to_vec();
    let others = || all.iter().enumerate().filter(|(k, _)| *k != i).map(|x| *x.1);
    let out = match side {
        Side::Left => others().min_by_key(|p| p.x),
        Side::Right => others().max_by_key(|p| p.right()),
        Side::Above => others().min_by_key(|p| p.y),
        Side::Below => others().max_by_key(|p| p.bottom()),
    };
    let Some(o) = out else { return v };
    let p = &mut v[i];
    (p.x, p.y) = match side {
        Side::Left => (o.x - p.w, o.y),
        Side::Right => (o.right(), o.y),
        Side::Above => (o.x, o.y - p.h),
        Side::Below => (o.x, o.bottom()),
    };
    // The main screen stays the main one, and that is the one at 0, 0.
    let main = all.iter().position(|p| (p.x, p.y) == (0, 0)).unwrap_or(0);
    with_main(&v, main)
}
/// Make a screen the main one. Nothing moves in relation to the others.
pub fn with_main(all: &[Place], i: usize) -> Vec<Place> {
    let (x, y) = (all[i].x, all[i].y);
    all.iter().map(|p| Place { x: p.x - x, y: p.y - y, ..*p }).collect()
}
/// On which side of the main screen another one lies.
pub fn side(main: &Place, p: &Place) -> Option<Side> {
    if p.right() <= main.x {
        Some(Side::Left)
    } else if p.x >= main.right() {
        Some(Side::Right)
    } else if p.bottom() <= main.y {
        Some(Side::Above)
    } else if p.y >= main.bottom() {
        Some(Side::Below)
    } else {
        None
    }
}

/// Something that can be changed for a moment.
pub trait Stage {
    type Before;
    fn before(&mut self) -> Option<Self::Before>;
    /// Leave a note that a change is on trial, for whoever finds this process dead.
    fn mark(&mut self) -> bool;
    /// It is settled.
    fn unmark(&mut self);
    /// Change it without writing it down.
    fn change(&mut self, before: &Self::Before) -> bool;
    fn restore(&mut self, before: &Self::Before) -> bool;
    /// Write down what is there now.
    fn keep(&mut self) -> bool;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Kept,
    /// Nobody said yes in time, or somebody said no.
    Restored,
    /// Somebody said yes, but it could not be written down, so it was taken back.
    Unsaved,
    /// It never changed.
    Refused,
    /// It changed and could not be taken back.
    Stuck,
}
/// Change something and wait for an answer. Only a clear yes keeps it: a no, silence and an interface that is gone all
/// take it back.
pub fn trial<S: Stage>(s: &mut S, limit: Duration, answer: &Receiver<bool>, changed: impl FnOnce()) -> End {
    let Some(before) = s.before() else { return End::Refused };
    // Before anything changes: there is no moment at which nobody would know.
    if !s.mark() {
        return End::Refused;
    }
    if !s.change(&before) {
        // It may have got half way.
        if s.restore(&before) {
            s.unmark();
        }
        return End::Refused;
    }
    changed();
    // Silence and a closed channel both mean no.
    let yes = answer.recv_timeout(limit).unwrap_or_default();
    if yes && s.keep() {
        s.unmark();
        return End::Kept;
    }
    if s.restore(&before) {
        s.unmark();
        if yes {
            End::Unsaved
        } else {
            End::Restored
        }
    } else {
        // The note stays: when Shellite ends, somebody else tries.
        End::Stuck
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Instant;

    fn m(w: u32, h: u32, hz: u32) -> Mode {
        Mode { w, h, hz }
    }
    fn p(x: i32, y: i32, w: i32, h: i32) -> Place {
        Place { x, y, w, h }
    }
    #[test]
    fn modes_become_short_lists() {
        let v = [m(1920, 1080, 60), m(1920, 1080, 144), m(1920, 1080, 59), m(1280, 720, 60), m(640, 480, 60), m(1920, 1080, 60)];
        assert_eq!(sizes(&v, (1920, 1080)), [(1920, 1080), (1280, 720)]);
        assert_eq!(sizes(&v, (640, 480)), [(1920, 1080), (1280, 720), (640, 480)]);
        assert_eq!(rates(&v, (1920, 1080)), [144, 60, 59]);
        assert_eq!(rate_for(&v, (1920, 1080), 59), Some(59));
        assert_eq!(rate_for(&v, (1280, 720), 144), Some(60));
        assert_eq!(rate_for(&v, (1, 1), 60), None);
        let many: Vec<_> = (0..30).map(|i| m(1000 + i * 10, 800, 60)).collect();
        let v = sizes(&many, (1000, 800));
        assert_eq!((v.len(), v[0], v[13]), (14, (1290, 800), (1000, 800)));
    }
    #[test]
    fn rates_of_television_are_fractions() {
        assert_eq!((exact(59), exact(60), exact(144)), ((60000, 1001), (60, 1), (144, 1)));
        for hz in [23, 24, 25, 29, 30, 50, 59, 60, 75, 119, 120, 144, 165, 239, 240] {
            let (n, d) = exact(hz);
            assert_eq!(listed(n, d), hz);
        }
        // What monitors really report.
        assert_eq!((listed(143_981, 1000), listed(59940, 1000), listed(60, 0)), (144, 59, 60));
        assert_eq!((among(&[143, 60], 144), among(&[59, 60], 60), among(&[60], 59), among(&[75], 60)), (143, 60, 60, 60));
        assert_eq!((rate_name(59), rate_name(23), rate_name(144)), ("59.94".into(), "23.98".into(), "144".into()));
    }
    #[test]
    fn neighbours_make_room_for_another_size() {
        let all = [p(0, 0, 1920, 1080), p(1920, 0, 1920, 1080), p(0, 1080, 1280, 720), p(-800, 0, 800, 600)];
        assert_eq!(resized(&all, 0, 2560, 1440), [p(0, 0, 2560, 1440), p(2560, 0, 1920, 1080), p(0, 1440, 1280, 720), p(-800, 0, 800, 600)]);
    }
    #[test]
    fn a_screen_moves_to_the_other_side_and_the_main_one_stays() {
        let all = [p(0, 0, 1920, 1080), p(1920, 0, 1280, 720)];
        let sides = |v: &[Place]| side(&v[0], &v[1]);
        assert_eq!(sides(&all), Some(Side::Right));
        for (s, at) in [(Side::Left, (-1280, 0)), (Side::Above, (0, -720)), (Side::Below, (0, 1080)), (Side::Right, (1920, 0))] {
            let v = beside(&all, 1, s);
            assert_eq!(((v[1].x, v[1].y), (v[0].x, v[0].y), sides(&v)), (at, (0, 0), Some(s)));
        }
        // Moving the main one moves the others instead.
        let v = beside(&all, 0, Side::Right);
        assert_eq!(v, [p(0, 0, 1920, 1080), p(-1280, 0, 1280, 720)]);
        // With three it goes past both.
        let three = [p(0, 0, 100, 100), p(100, 0, 100, 100), p(200, 50, 100, 100)];
        assert_eq!(beside(&three, 1, Side::Left)[1], p(-100, 0, 100, 100));
        assert_eq!(beside(&three[..1], 0, Side::Left), three[..1]);
    }
    #[test]
    fn another_main_screen_moves_nothing() {
        let all = [p(0, 0, 1920, 1080), p(1920, 200, 1280, 720)];
        assert_eq!(with_main(&all, 1), [p(-1920, -200, 1920, 1080), p(0, 0, 1280, 720)]);
    }

    /// Screens that only exist here.
    #[derive(Default)]
    struct Fake {
        now: u32,
        saved: u32,
        refuses: bool,
        /// Notes cannot be written.
        mute: bool,
        /// It does not go back.
        sticks: bool,
        /// Windows does not write it down.
        forgets: bool,
        marked: bool,
        log: Vec<&'static str>,
    }
    impl Stage for Fake {
        type Before = u32;
        fn before(&mut self) -> Option<u32> {
            Some(self.now)
        }
        fn mark(&mut self) -> bool {
            self.marked = !self.mute;
            self.marked
        }
        fn unmark(&mut self) {
            self.marked = false;
        }
        fn change(&mut self, _: &u32) -> bool {
            assert!(self.marked, "a crash from here on has to be noticed");
            self.log.push("change");
            if !self.refuses {
                self.now = 7;
            }
            !self.refuses
        }
        fn restore(&mut self, before: &u32) -> bool {
            self.log.push("restore");
            if !self.sticks {
                self.now = *before;
            }
            !self.sticks
        }
        fn keep(&mut self) -> bool {
            self.log.push("keep");
            if !self.forgets {
                self.saved = self.now;
            }
            !self.forgets
        }
    }
    fn run(f: &mut Fake, limit: u64, answer: Option<bool>, hold: bool) -> (End, bool) {
        let (tx, rx) = channel();
        if let Some(a) = answer {
            tx.send(a).unwrap();
        }
        let held = hold.then_some(tx);
        let mut told = false;
        let e = trial(f, Duration::from_millis(limit), &rx, || told = true);
        drop(held);
        (e, told)
    }
    #[test]
    fn only_a_clear_yes_keeps_a_change() {
        let mut f = Fake { now: 1, saved: 1, ..Default::default() };
        assert_eq!(run(&mut f, 1000, Some(true), true), (End::Kept, true));
        assert!(!f.marked);
        assert_eq!((f.now, f.saved, f.log.as_slice()), (7, 7, ["change", "keep"].as_slice()));
        for (answer, hold) in [(Some(false), true), (None, false)] {
            let mut f = Fake { now: 1, saved: 1, ..Default::default() };
            assert_eq!(run(&mut f, 60_000, answer, hold), (End::Restored, true));
            assert!(!f.marked);
            assert_eq!((f.now, f.saved, f.log.as_slice()), (1, 1, ["change", "restore"].as_slice()));
        }
    }
    #[test]
    fn a_yes_that_cannot_be_written_down_is_not_a_no() {
        let mut f = Fake { now: 1, saved: 1, forgets: true, ..Default::default() };
        assert_eq!(run(&mut f, 1000, Some(true), true), (End::Unsaved, true));
        assert_eq!((f.now, f.saved, f.marked, f.log.as_slice()), (1, 1, false, ["change", "keep", "restore"].as_slice()));
        let mut f = Fake { now: 1, saved: 1, forgets: true, sticks: true, ..Default::default() };
        assert_eq!(run(&mut f, 1000, Some(true), true), (End::Stuck, true));
    }
    #[test]
    fn silence_takes_it_back_when_the_time_is_up() {
        let mut f = Fake { now: 1, saved: 1, ..Default::default() };
        let start = Instant::now();
        assert_eq!(run(&mut f, 80, None, true), (End::Restored, true));
        assert!(start.elapsed() >= Duration::from_millis(80));
        assert_eq!((f.now, f.saved), (1, 1));
        assert_eq!(TRIAL, Duration::from_secs(15));
    }
    #[test]
    fn what_windows_refuses_asks_nobody() {
        let mut f = Fake { now: 1, saved: 1, refuses: true, ..Default::default() };
        assert_eq!(run(&mut f, 1000, Some(true), true), (End::Refused, false));
        assert_eq!((f.now, f.saved, f.marked), (1, 1, false));
    }
    #[test]
    fn nothing_changes_without_a_note_and_the_note_stays_while_it_sticks() {
        let mut f = Fake { now: 1, saved: 1, mute: true, ..Default::default() };
        assert_eq!(run(&mut f, 1000, Some(true), true), (End::Refused, false));
        assert!(f.now == 1 && f.log.is_empty());
        let mut f = Fake { now: 1, saved: 1, sticks: true, ..Default::default() };
        assert_eq!(run(&mut f, 1000, Some(false), true), (End::Stuck, true));
        assert!(f.now == 7 && f.marked);
    }
}
