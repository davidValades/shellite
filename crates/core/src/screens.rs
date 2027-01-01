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
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    /// How much of the height two screens have in common. Negative: how far they are apart.
    fn level(&self, o: &Place) -> i32 {
        self.bottom().min(o.bottom()) - self.y.max(o.y)
    }
    /// The same for the width.
    fn upright(&self, o: &Place) -> i32 {
        self.right().min(o.right()) - self.x.max(o.x)
    }
    fn overlaps(&self, o: &Place) -> bool {
        self.level(o) > 0 && self.upright(o) > 0
    }
    /// The pointer can go from one to the other.
    fn touches(&self, o: &Place) -> bool {
        self.upright(o) == 0 && self.level(o) > 0 || self.level(o) == 0 && self.upright(o) > 0
    }
}
/// How a screen stands, as Windows names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turn {
    #[default]
    Wide,
    Tall,
    WideFlipped,
    TallFlipped,
}
impl Turn {
    pub const ALL: [Turn; 4] = [Turn::Wide, Turn::Tall, Turn::WideFlipped, Turn::TallFlipped];
    pub fn upright(self) -> bool {
        matches!(self, Turn::Tall | Turn::TallFlipped)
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
/// The main screen stays the main one.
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
    with_main(&v, main(all))
}
/// The main screen is the one at 0, 0.
fn main(all: &[Place]) -> usize {
    all.iter().position(|p| (p.x, p.y) == (0, 0)).unwrap_or(0)
}
/// Put a screen on one side of all others, against the outermost of them. It keeps its height, or how far it is to the
/// side, as long as the two still touch.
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
    let (x, y) = (if p.upright(&o) > 0 { p.x } else { o.x }, if p.level(&o) > 0 { p.y } else { o.y });
    (p.x, p.y) = match side {
        Side::Left => (o.x - p.w, y),
        Side::Right => (o.right(), y),
        Side::Above => (x, o.y - p.h),
        Side::Below => (x, o.bottom()),
    };
    with_main(&v, main(all))
}
/// The same places after a change, with the main screen of before at 0, 0.
pub fn normal(before: &[Place], after: &[Place]) -> Vec<Place> {
    with_main(after, main(before))
}
/// Windows allows no gaps and nothing that overlaps.
fn sound(all: &[Place]) -> bool {
    if all.iter().enumerate().any(|(i, p)| all[i + 1..].iter().any(|o| p.overlaps(o))) {
        return false;
    }
    let mut seen = vec![0];
    for at in 0..all.len() {
        let Some(&from) = seen.get(at) else { return false };
        let next: Vec<_> = (0..all.len()).filter(|k| !seen.contains(k) && all[*k].touches(&all[from])).collect();
        seen.extend(next);
    }
    true
}
/// Put a screen where somebody has let go of it, or as near to that as it can be. Within `reach` its edges line up with
/// those of the others, from side to side and up and down. The others stay where they are, so the main one may no longer
/// be at 0, 0.
pub fn dropped(all: &[Place], i: usize, (x, y): (i32, i32), reach: (i32, i32)) -> Vec<Place> {
    let p = all[i];
    let others = || all.iter().enumerate().filter(|(k, _)| *k != i).map(|x| *x.1);
    // Along the edge of another screen: in line with one of them, if that is near.
    let along = |want: i32, size: i32, reach: i32, (from, to): (i32, i32), lines: &dyn Fn(&Place) -> (i32, i32)| {
        let near = others().flat_map(|o| {
            let (a, b) = lines(&o);
            [a, b - size]
        });
        let want = near.filter(|v| (v - want).abs() <= reach).min_by_key(|v| (v - want).abs()).unwrap_or(want);
        // A corner alone is no way for the pointer.
        let least = size.min(to - from).min(48);
        want.clamp(from - size + least, to - least)
    };
    let mut best: Option<((bool, i64), Vec<Place>)> = None;
    for o in others() {
        let (left, top) = (along(x, p.w, reach.0, (o.x, o.right()), &|o| (o.x, o.right())), along(y, p.h, reach.1, (o.y, o.bottom()), &|o| (o.y, o.bottom())));
        for (px, py) in [(o.x - p.w, top), (o.right(), top), (left, o.y - p.h), (left, o.bottom())] {
            let mut v = all.to_vec();
            (v[i].x, v[i].y) = (px, py);
            if others().any(|o| o.overlaps(&v[i])) {
                continue;
            }
            let (dx, dy) = ((px - x) as i64, (py - y) as i64);
            // One that stood between two others may leave a gap. Windows closes it.
            let cost = (!sound(&v), dx * dx + dy * dy);
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, v));
            }
        }
    }
    best.map_or_else(|| all.to_vec(), |b| b.1)
}
/// The same while somebody drags it. Moved straight to one side it keeps its height, and straight up or down its distance
/// to the side, however crooked those are.
pub fn carried(all: &[Place], i: usize, (x, y): (i32, i32), reach: i32) -> Vec<Place> {
    let hold = |want: i32, was: i32| if (want - was).abs() <= reach { (was, 0) } else { (want, reach) };
    let ((x, rx), (y, ry)) = (hold(x, all[i].x), hold(y, all[i].y));
    dropped(all, i, (x, y), (rx, ry))
}
/// Two numbers that somebody has typed, such as `1920, -197`.
pub fn read_place(s: &str) -> Option<(i32, i32)> {
    let mut n = s.split(|c: char| !c.is_ascii_digit() && c != '-' && c != '−').filter(|s| !s.is_empty()).map(|s| s.replace('−', "-").parse::<i32>().ok().filter(|n| n.abs() <= 32_767));
    let at = (n.next()??, n.next()??);
    n.next().is_none().then_some(at)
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

/// What came of taking something back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Done,
    /// Nobody can now, as while the computer is locked. That ends by itself, so it counts as nothing.
    Later,
    /// Refused although nothing was in the way.
    Refused,
    /// Somebody has set it up in another way meanwhile. That is theirs, and stays.
    Theirs,
}
/// How often in a row it may be refused before it is given up.
pub const TRIES: u32 = 10;
/// Take something back, as often as it takes. `pause` waits before the next time.
pub fn take_back(mut attempt: impl FnMut() -> Back, mut pause: impl FnMut()) -> Back {
    let mut refused = 0;
    loop {
        match attempt() {
            Back::Later => refused = 0,
            Back::Refused if refused + 1 < TRIES => refused += 1,
            end => return end,
        }
        pause();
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
    /// Take it back. Asked again and again until it is settled.
    fn restore(&mut self, before: &Self::Before) -> Back;
    /// Wait before asking again.
    fn pause(&mut self);
    /// It was refused too often. Whatever is still to be put back must outlive the next trial.
    fn give_up(&mut self);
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
    /// Somebody set it up in another way before it could be taken back.
    Theirs,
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
        return match undone(s, &before) {
            Back::Done => End::Refused,
            Back::Theirs => End::Theirs,
            _ => End::Stuck,
        };
    }
    changed();
    // Silence and a closed channel both mean no.
    let yes = answer.recv_timeout(limit).unwrap_or_default();
    if yes && s.keep() {
        s.unmark();
        return End::Kept;
    }
    match undone(s, &before) {
        Back::Done if yes => End::Unsaved,
        Back::Done => End::Restored,
        Back::Theirs => End::Theirs,
        _ => End::Stuck,
    }
}
/// The note stays until it is settled. If that does not happen, the stage sees to it that somebody tries later.
fn undone<S: Stage>(s: &mut S, before: &S::Before) -> Back {
    // Both need the stage, one after the other.
    let s = std::cell::RefCell::new(s);
    let end = take_back(|| s.borrow_mut().restore(before), || s.borrow_mut().pause());
    if matches!(end, Back::Done | Back::Theirs) {
        s.borrow_mut().unmark();
    } else {
        s.borrow_mut().give_up();
    }
    end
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
    /// One that lies, and to the right of it one that stands and begins higher.
    const DESK: [Place; 2] = [Place { x: 0, y: 0, w: 1920, h: 1080 }, Place { x: 1920, y: -197, w: 1080, h: 1920 }];
    #[test]
    fn the_height_of_a_neighbour_survives() {
        let v = resized(&DESK, 0, 1280, 720);
        assert_eq!((v[1].x, v[1].y), (1280, -197));
        let v = resized(&DESK, 1, 1920, 1080);
        assert_eq!((v[1].x, v[1].y), (1920, -197));
        let v = beside(&DESK, 1, Side::Left);
        assert_eq!((v[0], v[1].x, v[1].y), (DESK[0], -1080, -197));
        assert_eq!(beside(&v, 1, Side::Right), DESK);
        assert_eq!(beside(&DESK, 1, Side::Right), DESK);
        let v = beside(&DESK, 1, Side::Above);
        assert_eq!((v[1].x, v[1].y), (0, -1920));
        let v = with_main(&DESK, 1);
        assert_eq!((v[0].x, v[0].y, v[1].x, v[1].y), (-1920, 197, 0, 0));
    }
    #[test]
    fn the_main_screen_stays_it_when_one_before_it_changes() {
        for (x, y, to) in [(-1920, 0, (-1080, 0)), (0, -1080, (0, -1920))] {
            let all = [p(0, 0, 1920, 1080), p(x, y, 1920, 1080)];
            let v = resized(&all, 1, 1080, 1920);
            assert_eq!((v[0], (v[1].x, v[1].y)), (all[0], to));
            assert!(sound(&v));
        }
    }
    #[test]
    fn a_dropped_screen_finds_an_edge() {
        let at = |x, y, reach| {
            let v = dropped(&DESK, 1, (x, y), (reach, reach));
            assert!(sound(&v) && v[0] == DESK[0], "{v:?}");
            (v[1].x, v[1].y)
        };
        // Exactly where it is said, pixel by pixel.
        for y in [-197, -196, 0, 300] {
            assert_eq!(at(1920, y, 0), (1920, y));
        }
        // Near the edge of the other, at the same height; with a magnet, in line with its top or its bottom.
        assert_eq!((at(1990, -150, 40), at(1990, -20, 40), at(1800, -820, 40)), ((1920, -150), (1920, 0), (1920, -840)));
        assert_eq!((at(-1300, 10, 0), at(-1300, 10, 40)), ((-1080, 10), (-1080, 0)));
        assert_eq!(at(400, -2500, 0), (400, -1920));
        assert_eq!(at(400, 1500, 0), (400, 1080));
        // Dropped on top of the other, or far away.
        assert_eq!(at(1000, 0, 0), (1920, 0));
        assert_eq!(at(9000, 9000, 0), (1920 - 48, 1080));
        // The main one can be moved, too.
        let v = dropped(&DESK, 0, (3100, 0), (0, 0));
        assert_eq!((v[0].x, v[0].y, v[1]), (3000, 0, DESK[1]));
        assert_eq!(dropped(&DESK[..1], 0, (50, 50), (0, 0)), DESK[..1]);
    }
    #[test]
    fn a_crooked_screen_keeps_its_height_on_the_way() {
        // Higher by less than the magnet reaches.
        let all = [p(0, 0, 2560, 1440), p(2560, -60, 1080, 1920)];
        let to = |x, y| {
            let v = carried(&all, 1, (x, y), 100);
            (v[1].x, v[1].y)
        };
        assert_eq!((to(2600, -90), to(-900, 20), to(-900, 90)), ((2560, -60), (-1080, -60), (-1080, 0)));
    }
    #[test]
    fn a_dropped_screen_never_lands_on_a_third() {
        let all = [p(0, 0, 100, 100), p(100, 0, 100, 100), p(200, 0, 100, 100)];
        for x in (-300..500).step_by(7) {
            for y in (-300..300).step_by(7) {
                for i in 0..3 {
                    let v = dropped(&all, i, (x, y), (10, 10));
                    assert!(sound(&v), "{i} at {x}, {y}: {v:?}");
                }
            }
        }
    }
    #[test]
    fn places_are_typed_as_two_numbers() {
        assert_eq!(["1920, -197", " -1080 0 ", "x: 5, y: 6", "(0; −20)"].map(read_place), [Some((1920, -197)), Some((-1080, 0)), Some((5, 6)), Some((0, -20))]);
        assert!(["", "5", "1 2 3", "99999, 0", "--5 2", "a, b"].iter().all(|s| read_place(s).is_none()));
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
        /// What comes of each attempt to take it back. The last one stays so.
        back: Vec<Back>,
        pauses: u32,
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
        fn restore(&mut self, before: &u32) -> Back {
            assert!(self.marked, "the note stays until it is settled");
            self.log.push("restore");
            let b = if self.back.len() > 1 { self.back.remove(0) } else { self.back.first().copied().unwrap_or(Back::Done) };
            if b == Back::Done {
                self.now = *before;
            }
            b
        }
        fn pause(&mut self) {
            self.pauses += 1;
        }
        fn give_up(&mut self) {
            self.log.push("give up");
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
        let mut f = Fake { now: 1, saved: 1, forgets: true, back: vec![Back::Refused], ..Default::default() };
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
        let mut f = Fake { now: 1, saved: 1, back: vec![Back::Refused], ..Default::default() };
        assert_eq!(run(&mut f, 1000, Some(false), true), (End::Stuck, true));
        assert!(f.now == 7 && f.marked);
        assert_eq!((f.log.len() as u32, f.pauses), (2 + TRIES, TRIES - 1), "only after it was refused again and again");
        assert_eq!(f.log.last(), Some(&"give up"));
        // A change that got half way and cannot be taken back is no mere refusal.
        let mut f = Fake { now: 1, saved: 1, refuses: true, back: vec![Back::Refused], ..Default::default() };
        assert_eq!(run(&mut f, 1000, Some(true), true), (End::Stuck, false));
        assert_eq!((f.marked, f.log.last()), (true, Some(&"give up")));
        let mut f = Fake { now: 1, saved: 1, refuses: true, back: vec![Back::Theirs], ..Default::default() };
        assert_eq!((run(&mut f, 1000, Some(true), true).0, f.marked), (End::Theirs, false));
    }
    #[test]
    fn what_cannot_go_back_now_goes_back_later() {
        // Once in the way, or for hours.
        for locked in [1, 20_000] {
            let mut f = Fake { now: 1, saved: 1, back: [vec![Back::Later; locked], vec![Back::Done]].concat(), ..Default::default() };
            assert_eq!(run(&mut f, 1, None, true), (End::Restored, true));
            assert_eq!((f.now, f.marked, f.pauses as usize), (1, false, locked));
        }
        // Refused a few times on the way, never often enough in a row.
        let few = [vec![Back::Refused; TRIES as usize - 1], vec![Back::Later]].concat();
        let mut f = Fake { now: 1, saved: 1, back: [few.repeat(5), vec![Back::Refused, Back::Done]].concat(), ..Default::default() };
        assert_eq!((run(&mut f, 1, Some(false), true).0, f.now, f.marked), (End::Restored, 1, false));
        // What somebody chose in the meantime stays.
        let mut f = Fake { now: 1, saved: 1, back: vec![Back::Later, Back::Theirs], ..Default::default() };
        assert_eq!((run(&mut f, 1, None, true).0, f.now, f.marked), (End::Theirs, 7, false));
        // The same where the change itself went wrong half way.
        let mut f = Fake { now: 1, saved: 1, refuses: true, back: vec![Back::Later, Back::Done], ..Default::default() };
        assert_eq!((run(&mut f, 1, None, true), f.marked), ((End::Refused, false), false));
    }
}
