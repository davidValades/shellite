//! Where the islands go: side by side, the whole row in the middle of the screen.

use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item<K> {
    pub kind: K,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<K> {
    pub kind: K,
    pub x: f32,
    pub w: f32,
}

/// A row of islands, centred as a whole.
pub fn row<K: Copy>(items: &[Item<K>], width: f32, gap: f32) -> Vec<Placed<K>> {
    let total = items.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let mut x = ((width - total) / 2.0).round();
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(Placed { kind: i.kind, x, w: i.w });
        x += i.w + gap;
    }
    out
}

/// One island of a row takes a different width and the others make room for it. `hold` says which
/// point of it stays where it was: 0 is the left edge, 1 the right one. Who no longer fits is left out.
pub fn grow<K: Copy + PartialEq>(row: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let (old, last) = (row[at], (width - margin - w).max(margin));
    let new = Placed { x: (old.x + (old.w - w) * hold).round().clamp(margin, last), w, ..old };
    let mut out = vec![new];
    let mut x = new.x;
    for p in row[..at].iter().rev() {
        x -= gap + p.w;
        if x < margin {
            break;
        }
        out.insert(0, Placed { x, ..*p });
    }
    let mut x = new.x + new.w + gap;
    for p in &row[at + 1..] {
        if x + p.w > width - margin {
            break;
        }
        out.push(Placed { x, ..*p });
        x += p.w + gap;
    }
    out
}

/// How many apps fit. With overflow one slot goes to the "more" button.
pub fn fit_apps(count: usize, slot: f32, pad: f32, room: f32) -> usize {
    let slots = ((room - pad) / slot).floor().max(1.0) as usize;
    if count <= slots {
        count
    } else {
        slots.saturating_sub(1)
    }
}

/// Where a dragged thing belongs, given the centres of all things in order (its own included).
/// A neighbour gives way only once the pointer passes its centre.
pub fn drop_index(centres: &[f32], from: usize, x: f32) -> usize {
    let mut i = from;
    while i + 1 < centres.len() && x > centres[i + 1] {
        i += 1;
    }
    while i > 0 && x < centres[i - 1] {
        i -= 1;
    }
    i
}

pub fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from != to && from < v.len() && to < v.len() {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Where a window of that size goes when it is dropped at a point: around it, but never over the
/// edges of `work`, and no larger than that.
pub fn land(size: (f32, f32), at: (f32, f32), work: Rect) -> Rect {
    let (w, h) = (size.0.min(work.w), size.1.min(work.h));
    let within = |v: f32, a: f32, b: f32| v.clamp(a, b.max(a)).round();
    rect(within(at.0 - w / 2.0, work.x, work.right() - w), within(at.1 - h / 2.0, work.y, work.bottom() - h), w, h)
}

/// How much of `r` is on a screen.
pub fn part(r: Rect, screen: Rect) -> f32 {
    let (w, h) = (r.right().min(screen.right()) - r.x.max(screen.x), r.bottom().min(screen.bottom()) - r.y.max(screen.y));
    w.max(0.0) * h.max(0.0)
}

/// Which screen a panel belongs to that lies across several. `at` says where it would be with the size it has on a
/// screen, and it only moves over when more of it is there both before and after the change of size. So it never
/// goes back and forth while the pointer stands still.
pub fn owner(now: usize, screens: &[Rect], at: impl Fn(usize) -> Rect) -> usize {
    let here = at(now);
    let more = |r: Rect, i: usize| part(r, screens[i]) > part(r, screens[now]);
    (0..screens.len()).filter(|i| *i != now && more(here, *i) && more(at(*i), *i)).max_by(|a, b| part(here, screens[*a]).total_cmp(&part(here, screens[*b]))).unwrap_or(now)
}

/// The nearest place for a panel where it can still be taken hold of: on one of the screens its header, `head` high,
/// shows in full height and at least `least` wide.
pub fn in_reach(r: Rect, head: f32, least: f32, screens: &[Rect]) -> Rect {
    let near = |s: &Rect| {
        let least = least.min(s.w).min(r.w);
        rect(r.x.max(s.x + least - r.w).min(s.right() - least), r.y.min(s.bottom() - head).max(s.y), r.w, r.h)
    };
    let far = |q: &Rect| (q.x - r.x).hypot(q.y - r.y);
    screens.iter().map(near).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(r)
}

/// Tight bounding box `(x, y, w, h)` covering `boxes`, clamped to `0..w` and `0..h`.
/// Empty input yields `(0, 0, 1, 1)` so an input window stays tiny and never spans the screen.
pub fn input_bounds(boxes: &[(i32, i32, i32, i32, i32)], w: i32, h: i32) -> (i32, i32, i32, i32) {
    let (mw, mh) = (w.max(0), h.max(0));
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(l, t, r, b, _) in boxes {
        let (l, t, r, b) = (l.clamp(0, mw), t.clamp(0, mh), r.clamp(0, mw), b.clamp(0, mh));
        if r > l && b > t {
            min_x = min_x.min(l);
            min_y = min_y.min(t);
            max_x = max_x.max(r);
            max_y = max_y.max(b);
        }
    }
    if min_x < max_x && min_y < max_y {
        (min_x, min_y, max_x - min_x, max_y - min_y)
    } else {
        (0, 0, 1, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 2560×1440, and to the right of it, 197 pixels higher, one that stands upright. A small one on the left.
    const DESK: [Rect; 3] = [rect(0.0, 0.0, 2560.0, 1440.0), rect(2560.0, -197.0, 1080.0, 1920.0), rect(-1440.0, -120.0, 1440.0, 1080.0)];
    #[test]
    fn the_header_can_always_be_reached() {
        let put = |x: f32, y: f32| {
            let r = in_reach(rect(x, y, 880.0, 620.0), 62.0, 120.0, &DESK);
            assert!(DESK.iter().any(|s| r.y >= s.y && r.y + 62.0 <= s.bottom() && r.right().min(s.right()) - r.x.max(s.x) >= 120.0), "{r:?}");
            (r.x, r.y)
        };
        // Halfway between two screens, and partly over the edge where there is none, it stays where it was let go.
        for p in [(2100.0, 300.0), (2100.0, -150.0), (-400.0, 200.0), (3500.0, 800.0), (900.0, 1300.0), (2100.0, 1375.0)] {
            assert_eq!(put(p.0, p.1), p);
        }
        // Above, below and beside all screens it comes back as far as needed.
        assert_eq!(put(800.0, -40.0), (800.0, 0.0));
        assert_eq!(put(800.0, 1800.0), (800.0, 1378.0));
        assert_eq!(put(3600.0, 1700.0), (3520.0, 1661.0));
        assert_eq!(put(-2300.0, -900.0), (-2200.0, -120.0));
        // Whatever happens to it, it is on some screen.
        for x in (-6000..6000).step_by(370) {
            for y in (-4000..4000).step_by(230) {
                put(x as f32, y as f32);
            }
        }
        // A screen narrower than the panel, or none at all.
        assert_eq!(in_reach(rect(900.0, 0.0, 880.0, 620.0), 62.0, 120.0, &[rect(0.0, 0.0, 100.0, 600.0)]).x, 0.0);
        assert_eq!(in_reach(rect(9.0, 9.0, 880.0, 620.0), 62.0, 120.0, &[]), rect(9.0, 9.0, 880.0, 620.0));
    }
    #[test]
    fn a_panel_belongs_to_the_screen_with_most_of_it() {
        // Held at the same point of its header, whatever its size: the scales are 1, 1 and 1.5.
        let at = |x: f32, y: f32| move |i: usize| if i == 2 { rect(x - 450.0, y - 30.0, 1320.0, 930.0) } else { rect(x - 300.0, y - 20.0, 880.0, 620.0) };
        assert_eq!(owner(0, &DESK, at(1000.0, 400.0)), 0);
        assert_eq!(owner(0, &DESK, at(2400.0, 400.0)), 0);
        assert_eq!(owner(0, &DESK, at(2500.0, 400.0)), 1);
        assert_eq!(owner(1, &DESK, at(2400.0, 400.0)), 0);
        assert_eq!(owner(0, &DESK, at(-900.0, 400.0)), 2);
        // Wherever the pointer stops, it comes to rest. From a screen that is not even next to it that can take two steps.
        for x in -1400..3600 {
            for now in 0..3 {
                let to = owner(owner(now, &DESK, at(x as f32, 300.0)), &DESK, at(x as f32, 300.0));
                assert_eq!(owner(to, &DESK, at(x as f32, 300.0)), to, "{x} from {now}");
            }
        }
    }
    #[test]
    fn a_dropped_window_stays_on_its_screen() {
        let work = rect(-1920.0, 360.0, 1920.0, 1040.0);
        assert_eq!(land((800.0, 600.0), (-960.0, 880.0), work), rect(-1360.0, 580.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1919.0, 361.0), work), rect(-1920.0, 360.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1.0, 1399.0), work), rect(-800.0, 800.0, 800.0, 600.0));
        assert_eq!(land((2560.0, 1400.0), (-5.0, 900.0), work), work);
    }
    fn it(k: char, w: f32) -> Item<char> {
        Item { kind: k, w }
    }
    fn even(p: &[Placed<char>]) -> bool {
        p.windows(2).all(|w| (w[1].x - w[0].x - w[0].w - 8.0).abs() < 1e-3)
    }
    #[test]
    fn the_row_is_centred_whatever_is_in_it() {
        for items in [vec![it('p', 230.0)], vec![it('s', 232.0), it('p', 230.0), it('a', 346.0), it('i', 96.0)], vec![it('p', 200.0), it('a', 300.0)]] {
            let p = row(&items, 1920.0, 8.0);
            let last = p.last().unwrap();
            assert!(even(&p) && p.len() == items.len(), "{p:?}");
            assert!((p[0].x - (1920.0 - last.x - last.w)).abs() <= 1.0, "{p:?}");
        }
    }
    #[test]
    fn neighbours_step_back_from_the_one_that_grows() {
        let r = row(&[it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1200.0, 8.0);
        let p = grow(&r, 'p', 400.0, 0.5, 1200.0, 8.0, 8.0);
        assert!(even(&p) && p.len() == 3);
        assert_eq!(p[1].x + 200.0, r[1].x + 100.0, "it stays over the same place");
        // The one at the end grows outwards and nobody has to move.
        let p = grow(&r, 's', 300.0, 1.0, 1200.0, 8.0, 8.0);
        assert_eq!((p[0].x + p[0].w, p[1], p[2]), (r[0].x + r[0].w, r[1], r[2]));
    }
    #[test]
    fn what_grows_stays_on_the_screen() {
        let r = row(&[it('w', 100.0), it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1000.0, 8.0);
        let p = grow(&r, 's', 400.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!(p[0], Placed { kind: 's', x: 8.0, w: 400.0 });
        assert!(even(&p) && p.last().unwrap().x + p.last().unwrap().w <= 992.0);
        assert_eq!(p.iter().map(|p| p.kind).collect::<String>(), "spa", "the outermost gives way");
    }
    #[test]
    fn overflow_keeps_room_for_more() {
        assert_eq!(fit_apps(5, 40.0, 10.0, 210.0), 5);
        assert_eq!(fit_apps(6, 40.0, 10.0, 210.0), 4);
        assert_eq!(fit_apps(3, 40.0, 10.0, 0.0), 0);
    }
    #[test]
    fn neighbours_wait_for_the_pointer() {
        let c = [20.0, 60.0, 100.0, 140.0];
        assert_eq!(drop_index(&c, 1, 95.0), 1);
        assert_eq!(drop_index(&c, 1, 101.0), 2);
        assert_eq!(drop_index(&c, 1, 500.0), 3);
        assert_eq!(drop_index(&c, 3, 19.0), 0);
        let mut v = vec![1, 2, 3, 4];
        move_item(&mut v, 0, 2);
        assert_eq!(v, [2, 3, 1, 4]);
    }
    #[test]
    fn input_bounds_tightly_wraps_active_regions() {
        assert_eq!(input_bounds(&[], 1920, 1080), (0, 0, 1, 1));
        assert_eq!(input_bounds(&[(500, 500, 500, 520, 0), (-50, -50, -10, -10, 0)], 1920, 1080), (0, 0, 1, 1));
        let bar_and_panel = [(400, 1020, 1520, 1080, 20), (760, 420, 1160, 1020, 24)];
        let b = input_bounds(&bar_and_panel, 1920, 1080);
        assert_eq!(b, (400, 420, 1120, 660));
        assert!(b.2 < 1920 && b.3 < 1080);
        assert_eq!(input_bounds(&[(-40, 1030, 2000, 1120, 18)], 1920, 1080), (0, 1030, 1920, 50));
    }
}
