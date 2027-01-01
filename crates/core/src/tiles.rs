//! Halves and quarters of a screen: which one a window goes to next, and which one the pointer asks for.
use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Up,
    Right,
    Down,
}

/// Half of a screen, or a quarter with `top`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub left: bool,
    pub top: Option<bool>,
}
impl Tile {
    pub const ALL: [Tile; 6] = {
        const fn t(left: bool, top: Option<bool>) -> Tile {
            Tile { left, top }
        }
        [t(true, None), t(false, None), t(true, Some(true)), t(false, Some(true)), t(true, Some(false)), t(false, Some(false))]
    };
    /// Its place. Neighbours share an edge, whatever the size of the screen.
    pub fn place(self, work: Rect) -> Rect {
        let (w, h) = ((work.w / 2.0).floor(), (work.h / 2.0).floor());
        let (x, w) = if self.left { (work.x, w) } else { (work.x + w, work.w - w) };
        let (y, h) = match self.top {
            None => (work.y, work.h),
            Some(true) => (work.y, h),
            Some(false) => (work.y + h, work.h - h),
        };
        rect(x, y, w, h)
    }
    /// Whether a window is there.
    pub fn holds(self, seen: Rect, work: Rect) -> bool {
        let p = self.place(work);
        [seen.x - p.x, seen.y - p.y, seen.w - p.w, seen.h - p.h].iter().all(|d| d.abs() <= 2.0)
    }
    /// Whether a window is there that cannot be as small. It keeps to the same edges of the screen.
    pub fn holds_big(self, seen: Rect, work: Rect) -> bool {
        let p = self.place(work);
        let near = |a: f32, b: f32| (a - b).abs() <= 2.0;
        let side = if self.left { near(seen.x, work.x) } else { near(seen.right(), work.right()) };
        let end = match self.top {
            None | Some(true) => near(seen.y, work.y),
            Some(false) => near(seen.bottom(), work.bottom()),
        };
        side && end && seen.w >= p.w - 2.0 && seen.h >= p.h - 2.0
    }
}
/// A window that is bigger than its tile stays on the screen, at the edges the tile has there.
pub fn keep_in(size: (f32, f32), tile: Rect, work: Rect) -> Rect {
    let within = |v: f32, size: f32, a: f32, b: f32| v.min(b - size).max(a);
    rect(within(tile.x, size.0, work.x, work.right()), within(tile.y, size.1, work.y, work.bottom()), size.0, size.1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Free,
    Full,
    In(Tile),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Stay,
    Minimize,
    Maximize,
    /// As it was before it was put anywhere.
    Restore,
    Go(Tile),
    /// To the screen next to it on the right, or on the left.
    Over(bool, Tile),
}

/// What Win and an arrow do, by the rules of Windows.
pub fn step(now: Spot, a: Arrow) -> Step {
    let tile = |left, top| Tile { left, top };
    match (now, a) {
        (Spot::Free | Spot::Full, Arrow::Left | Arrow::Right) => Step::Go(tile(a == Arrow::Left, None)),
        (Spot::Free, Arrow::Up) => Step::Maximize,
        (Spot::Full, Arrow::Up) => Step::Stay,
        (Spot::Free, Arrow::Down) => Step::Minimize,
        (Spot::Full, Arrow::Down) => Step::Restore,
        (Spot::In(t), Arrow::Left | Arrow::Right) => match (t.left == (a == Arrow::Left), t.top) {
            (true, top) => Step::Over(!t.left, tile(!t.left, top)),
            (false, None) => Step::Restore,
            (false, top) => Step::Go(tile(!t.left, top)),
        },
        (Spot::In(t), Arrow::Up) => match t.top {
            None => Step::Go(tile(t.left, Some(true))),
            Some(true) => Step::Maximize,
            Some(false) => Step::Go(tile(t.left, None)),
        },
        (Spot::In(t), Arrow::Down) => match t.top {
            None => Step::Go(tile(t.left, Some(false))),
            Some(true) => Step::Go(tile(t.left, None)),
            Some(false) => Step::Minimize,
        },
    }
}

/// Where a dragged window goes when it is let go with the pointer at an edge of the screen: the whole of it at the top, half of
/// it at a side, a quarter near a corner. `reach`: how close to the edge counts.
pub fn at_edge(p: (f32, f32), screen: Rect, reach: f32) -> Option<Spot> {
    if !screen.contains(p.0, p.1) {
        return None;
    }
    let (left, right) = (p.0 < screen.x + reach, p.0 >= screen.right() - reach);
    let up = p.1 < screen.y + reach;
    let (side, end) = (reach * 8.0, screen.h / 6.0);
    if left || right {
        let top = if p.1 < screen.y + end {
            Some(true)
        } else if p.1 >= screen.bottom() - end {
            Some(false)
        } else {
            None
        };
        return Some(Spot::In(Tile { left, top }));
    }
    if !up {
        None
    } else if p.0 < screen.x + side {
        Some(Spot::In(Tile { left: true, top: Some(true) }))
    } else if p.0 >= screen.right() - side {
        Some(Spot::In(Tile { left: false, top: Some(true) }))
    } else {
        Some(Spot::Full)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Arrow::*;
    const L: Tile = Tile { left: true, top: None };
    const R: Tile = Tile { left: false, top: None };
    const TL: Tile = Tile { left: true, top: Some(true) };
    const TR: Tile = Tile { left: false, top: Some(true) };
    const BL: Tile = Tile { left: true, top: Some(false) };
    const BR: Tile = Tile { left: false, top: Some(false) };

    /// One screen: what goes over its edge comes back on the other side.
    fn walk(from: Spot, keys: &[Arrow]) -> Vec<Spot> {
        let mut now = from;
        keys.iter()
            .map(|k| {
                now = match step(now, *k) {
                    Step::Stay => now,
                    Step::Maximize => Spot::Full,
                    Step::Restore | Step::Minimize => Spot::Free,
                    Step::Go(t) | Step::Over(_, t) => Spot::In(t),
                };
                now
            })
            .collect()
    }

    #[test]
    fn arrows_one_after_the_other() {
        use Spot::*;
        assert_eq!(walk(Free, &[Left, Up, Right, Down, Down, Left]), [In(L), In(TL), In(TR), In(R), In(BR), In(BL)]);
        assert_eq!(walk(Free, &[Right, Up, Up, Down]), [In(R), In(TR), Full, Free]);
        assert_eq!(walk(Free, &[Left, Right]), [In(L), Free]);
        assert_eq!(walk(Full, &[Up, Left, Down, Up]), [Full, In(L), In(BL), In(L)]);
        assert_eq!(step(In(BL), Down), Step::Minimize);
        assert_eq!(step(Free, Down), Step::Minimize);
    }
    #[test]
    fn past_the_edge_is_the_next_screen() {
        assert_eq!(step(Spot::In(L), Left), Step::Over(false, R));
        assert_eq!(step(Spot::In(TL), Left), Step::Over(false, TR));
        assert_eq!(step(Spot::In(BR), Right), Step::Over(true, BL));
        assert_eq!(walk(Spot::Free, &[Left, Left, Left]), [Spot::In(L), Spot::In(R), Spot::Free]);
    }

    #[test]
    fn tiles_cover_a_screen_of_any_size() {
        for work in [rect(0.0, 0.0, 1920.0, 1032.0), rect(-2561.0, 37.0, 2561.0, 1391.0)] {
            let area = |t: [Tile; 4]| t.iter().map(|t| t.place(work)).map(|r| r.w * r.h).sum::<f32>();
            assert_eq!(area([TL, TR, BL, BR]), work.w * work.h);
            assert_eq!((TL.place(work).right(), TL.place(work).bottom()), (BR.place(work).x, BR.place(work).y));
            assert_eq!((R.place(work).right(), BR.place(work).bottom()), (work.right(), work.bottom()));
            for a in Tile::ALL {
                assert_eq!(Tile::ALL.iter().filter(|b| b.holds(a.place(work), work)).collect::<Vec<_>>(), [&a]);
            }
        }
    }
    #[test]
    fn a_window_that_cannot_be_that_small_stays_on_the_screen() {
        let work = rect(0.0, 0.0, 1280.0, 680.0);
        let r = keep_in((940.0, 500.0), BR.place(work), work);
        assert_eq!(r, rect(340.0, 180.0, 940.0, 500.0));
        assert!(BR.holds_big(r, work) && !BR.holds(r, work) && !TR.holds_big(r, work));
        assert_eq!(keep_in((2000.0, 900.0), BR.place(work), work), rect(0.0, 0.0, 2000.0, 900.0));
    }

    #[test]
    fn edges_and_corners_under_the_pointer() {
        let s = rect(1920.0, 0.0, 2560.0, 1440.0);
        let at = |x, y| at_edge((x, y), s, 5.0);
        assert_eq!(at(1920.0, 700.0), Some(Spot::In(L)));
        assert_eq!(at(4479.0, 700.0), Some(Spot::In(R)));
        assert_eq!(at(1920.0, 0.0), Some(Spot::In(TL)));
        assert_eq!(at(4479.0, 200.0), Some(Spot::In(TR)));
        assert_eq!(at(1922.0, 1439.0), Some(Spot::In(BL)));
        assert_eq!(at(4479.0, 1439.0), Some(Spot::In(BR)));
        assert_eq!(at(1950.0, 0.0), Some(Spot::In(TL)));
        assert_eq!(at(3000.0, 0.0), Some(Spot::Full));
        for (x, y) in [(3000.0, 1439.0), (3000.0, 700.0), (1919.0, 0.0), (1930.0, 700.0)] {
            assert_eq!(at(x, y), None);
        }
    }
}
