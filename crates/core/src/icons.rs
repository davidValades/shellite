//! Where icons go on the desktop when they do not just stay where they are: in line, in order, or a step further.
use crate::widgets::{Area, Point};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}
impl Size {
    pub const ALL: [Size; 3] = [Size::Large, Size::Medium, Size::Small];
    /// At 96 dpi, as Windows has them.
    pub fn pixels(self) -> i32 {
        match self {
            Size::Small => 32,
            Size::Medium => 48,
            Size::Large => 96,
        }
    }
    pub fn step(self, larger: bool) -> Size {
        match (self, larger) {
            (Size::Small, true) | (Size::Large, false) => Size::Medium,
            (_, true) => Size::Large,
            (_, false) => Size::Small,
        }
    }
}

/// What the user has chosen for the icons.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub size: Size,
    /// They stand in line.
    pub grid: bool,
    /// And without gaps, one after the other.
    pub auto: bool,
}
impl Default for Look {
    fn default() -> Self {
        Look { size: Size::default(), grid: true, auto: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Name,
    Size,
    Kind,
    Date,
}
impl By {
    pub const ALL: [By; 4] = [By::Name, By::Size, By::Kind, By::Date];
}

/// What icons are sorted by.
#[derive(Clone, Debug, Default)]
pub struct Detail {
    /// This computer, the bin and the like.
    pub system: bool,
    pub folder: bool,
    pub name: String,
    pub size: u64,
    pub kind: String,
    pub date: u64,
}

/// The new order. The system comes first and folders before files, whichever way round. The largest and the newest are
/// the ones that somebody looks for, so `back` begins with the smallest and the oldest.
pub fn order(items: &[Detail], by: By, back: bool, names: impl Fn(&str, &str) -> Ordering) -> Vec<usize> {
    let mut all: Vec<usize> = (0..items.len()).collect();
    all.sort_by(|a, b| {
        let (a, b) = (&items[*a], &items[*b]);
        let what = match by {
            By::Name => names(&a.name, &b.name),
            By::Size => b.size.cmp(&a.size),
            By::Kind => names(&a.kind, &b.kind),
            By::Date => b.date.cmp(&a.date),
        };
        let what = if back { what.reverse() } else { what };
        b.system.cmp(&a.system).then(b.folder.cmp(&a.folder)).then(what).then_with(|| names(&a.name, &b.name))
    });
    all
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Up,
    Right,
    Down,
}

/// The places on all screens: down each column, then the next column, then the next screen.
#[derive(Clone, Debug, Default)]
pub struct Grid {
    cells: Vec<Point>,
    size: (i32, i32),
}

fn far(a: Point, b: Point) -> i64 {
    let (x, y) = ((a.0 - b.0) as i64, (a.1 - b.1) as i64);
    x * x + y * y
}

impl Grid {
    /// `inset`: from the corner of a cell to that of the picture.
    pub fn new(areas: &[Area], cell: (i32, i32), inset: Point) -> Grid {
        let mut cells = vec![];
        if cell.0 > 0 && cell.1 > 0 {
            for a in areas {
                for col in 0..a.w / cell.0 {
                    cells.extend((0..a.h / cell.1).map(|row| (a.x + col * cell.0 + inset.0, a.y + row * cell.1 + inset.1)));
                }
            }
        }
        Grid { cells, size: cell }
    }
    fn index(&self, p: Point) -> Option<usize> {
        (0..self.cells.len()).min_by_key(|i| far(self.cells[*i], p))
    }
    pub fn nearest(&self, p: Point) -> Point {
        self.index(p).map_or(p, |i| self.cells[i])
    }
    /// The nearest place that nobody has. With none left, somebody else's.
    pub fn free(&self, p: Point, taken: &HashSet<Point>) -> Point {
        self.cells.iter().filter(|c| !taken.contains(c)).min_by_key(|c| far(**c, p)).copied().unwrap_or_else(|| self.nearest(p))
    }
    /// The first place that nobody has.
    pub fn next(&self, taken: &HashSet<Point>) -> Option<Point> {
        self.cells.iter().find(|c| !taken.contains(c)).or(self.cells.last()).copied()
    }
    /// So many, one after the other. What does not fit lies on the last place.
    pub fn row(&self, n: usize) -> Vec<Point> {
        self.cells.iter().chain(std::iter::repeat_n(self.cells.last(), n).flatten()).take(n).copied().collect()
    }

    /// Bring them into line. Those that are already in place stay there.
    pub fn align(&self, now: &[Point]) -> Vec<Point> {
        let mut taken = HashSet::new();
        let stays: Vec<bool> = now.iter().map(|p| self.nearest(*p) == *p && taken.insert(*p)).collect();
        now.iter()
            .zip(stays)
            .map(|(p, stays)| {
                if stays {
                    return *p;
                }
                let to = self.free(*p, &taken);
                taken.insert(to);
                to
            })
            .collect()
    }
    /// Close the gaps without changing the order.
    pub fn close(&self, now: &[Point]) -> Vec<Point> {
        let mut order: Vec<usize> = (0..now.len()).collect();
        order.sort_by_cached_key(|i| self.index(now[*i]));
        self.seat(&order)
    }
    /// One after the other, in this order.
    pub fn seat(&self, order: &[usize]) -> Vec<Point> {
        let mut out = vec![Point::default(); order.len()];
        for (i, to) in order.iter().zip(self.row(order.len())) {
            out[*i] = to;
        }
        out
    }
    /// These are dropped so much further. Nobody is pushed away for it.
    pub fn dropped(&self, now: &[Point], moved: &[usize], by: Point) -> Vec<Point> {
        self.dropped_among(now, moved, by, self.others(now, moved))
    }
    /// For each place, whether one of those that stay has it. It is the same wherever the others are dropped.
    pub fn others(&self, now: &[Point], moved: &[usize]) -> Vec<bool> {
        let mut taken = vec![false; self.cells.len()];
        let moved: HashSet<usize> = moved.iter().copied().collect();
        for i in (0..now.len()).filter(|i| !moved.contains(i)).filter_map(|i| self.index(now[i])) {
            taken[i] = true;
        }
        taken
    }
    /// `dropped`, when `others` is known. It is asked for at every movement of the pointer.
    pub fn dropped_among(&self, now: &[Point], moved: &[usize], by: Point, mut taken: Vec<bool>) -> Vec<Point> {
        let mut out = now.to_vec();
        for i in moved {
            let Some(p) = now.get(*i).map(|p| (p.0 + by.0, p.1 + by.1)) else { continue };
            let free = (0..self.cells.len()).filter(|c| !taken[*c]).min_by_key(|c| far(self.cells[*c], p));
            out[*i] = match free.or_else(|| self.index(p)) {
                Some(c) => {
                    taken[c] = true;
                    self.cells[c]
                }
                None => p,
            };
        }
        out
    }
    /// The same without gaps: they go in between where they are dropped.
    pub fn inserted(&self, now: &[Point], moved: &[usize], at: Point) -> Vec<Point> {
        let mut order: Vec<usize> = (0..now.len()).collect();
        order.sort_by_cached_key(|i| self.index(now[*i]));
        let (mine, mut others): (Vec<usize>, Vec<usize>) = order.into_iter().partition(|i| moved.contains(i));
        let to = self.index(at).unwrap_or(0).min(others.len());
        others.splice(to..to, mine);
        self.seat(&others)
    }
    fn beside(&self, p: Point, way: Way) -> Option<Point> {
        let (w, h) = self.size;
        let ahead = |c: &Point| {
            let (x, y) = (c.0 - p.0, c.1 - p.1);
            // Forward, to the side, and how wide the lane is.
            let (on, off, lane) = match way {
                Way::Left => (-x, y, h),
                Way::Right => (x, y, h),
                Way::Up => (-y, x, w),
                Way::Down => (y, x, w),
            };
            (on > 0 && off.abs() < lane).then_some((on, off.abs()))
        };
        self.cells.iter().filter_map(|c| ahead(c).map(|d| (d, *c))).min_by_key(|(d, _)| *d).map(|(_, c)| c)
    }
    /// Move these by one place. Whoever stands there takes a place that has become free. `None`: one of them is at the edge.
    pub fn step(&self, now: &[Point], moved: &[usize], way: Way) -> Option<Vec<Point>> {
        let mut out = now.to_vec();
        let from: Vec<Point> = moved.iter().map(|i| now.get(*i).map(|p| self.nearest(*p))).collect::<Option<_>>()?;
        let to: Vec<Point> = from.iter().map(|p| self.beside(*p, way)).collect::<Option<_>>()?;
        let mut left: Vec<Point> = from.into_iter().filter(|p| !to.contains(p)).collect();
        for (i, p) in now.iter().enumerate() {
            if !moved.contains(&i) && to.contains(&self.nearest(*p)) {
                if let Some(n) = (0..left.len()).min_by_key(|n| far(left[*n], *p)) {
                    out[i] = left.swap_remove(n);
                }
            }
        }
        for (i, p) in moved.iter().zip(to) {
            out[*i] = p;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two screens: three columns of four, and further right and lower two of two.
    fn grid() -> Grid {
        let area = |x, y, w, h| Area { x, y, w, h, dpi: 96 };
        Grid::new(&[area(0, 0, 350, 410), area(350, 200, 200, 210)], (100, 100), (10, 2))
    }
    #[test]
    fn places_go_down_the_columns_of_each_screen() {
        let g = grid();
        assert_eq!(g.cells.len(), 16);
        assert_eq!(g.row(5), [(10, 2), (10, 102), (10, 202), (10, 302), (110, 2)]);
        assert_eq!((g.row(13)[12], g.row(20)[19]), ((360, 202), (460, 302)));
        assert_eq!(g.nearest((340, 250)), (360, 202), "the next screen is nearer");
        let none = Grid::new(&[], (100, 100), (0, 0));
        assert!(none.row(3).is_empty() && none.next(&HashSet::new()).is_none());
        assert_eq!((none.nearest((5, 6)), none.align(&[(5, 6)])), ((5, 6), vec![(5, 6)]));
    }
    #[test]
    fn in_line_without_sharing_a_place() {
        let g = grid();
        assert_eq!(g.align(&[(20, 90), (10, 102), (15, 120)]), [(10, 2), (10, 102), (10, 202)]);
        assert_eq!(g.align(&[(10, 2), (10, 2)]), [(10, 2), (10, 102)]);
        assert_eq!(g.next(&[(10, 2), (10, 102)].into()), Some((10, 202)));
        assert_eq!(g.close(&[(210, 302), (10, 102), (110, 2)]), [(10, 202), (10, 2), (10, 102)]);
    }
    #[test]
    fn dropping_takes_a_free_place() {
        let g = grid();
        let now = [(10, 2), (10, 102), (110, 2)];
        assert_eq!(g.dropped(&now, &[0], (0, 110)), [(10, 202), (10, 102), (110, 2)], "taken: the next one");
        assert_eq!(g.dropped(&now, &[0, 1], (195, 3)), [(210, 2), (210, 102), (110, 2)]);
        let full = g.row(16);
        assert_eq!(g.dropped(&full, &[3], (0, 0)), full);
        assert_eq!(g.inserted(&g.row(4), &[0], (10, 202)), [(10, 202), (10, 2), (10, 102), (10, 302)]);
        assert_eq!(g.inserted(&g.row(3), &[1], (460, 302)), [(10, 2), (10, 202), (10, 102)], "far away: at the end");
    }
    #[test]
    fn what_is_dropped_takes_the_nearest_free_places_in_turn() {
        let g = grid();
        for count in [3, 9, 16, 18] {
            let now = g.row(count);
            for by in (-4..8).flat_map(|x| (-4..8).map(move |y| (x * 47, y * 39))) {
                let moved: &[usize] = if count == 3 { &[1, 2] } else { &[1, 2, count - 1] };
                let (mut out, mut taken) = (now.clone(), HashSet::new());
                taken.extend((0..count).filter(|i| !moved.contains(i)).map(|i| now[i]));
                for &i in moved {
                    out[i] = g.free((now[i].0 + by.0, now[i].1 + by.1), &taken);
                    taken.insert(out[i]);
                }
                assert_eq!(g.dropped(&now, moved, by), out, "{count} by {by:?}");
            }
        }
        assert_eq!(Grid::default().dropped(&[(1, 2)], &[0], (3, 4)), [(4, 6)], "no screen");
    }
    #[test]
    fn a_step_changes_places_and_ends_at_the_edge() {
        let g = grid();
        let now = [(10, 2), (10, 102), (10, 202)];
        assert_eq!(g.step(&now, &[0], Way::Down).unwrap(), [(10, 102), (10, 2), (10, 202)]);
        assert_eq!(g.step(&now, &[0, 1], Way::Down).unwrap(), [(10, 102), (10, 202), (10, 2)]);
        assert_eq!(g.step(&now, &[1], Way::Right).unwrap()[1], (110, 102));
        assert_eq!(g.step(&now, &[0], Way::Up), None);
        assert_eq!(g.step(&now, &[0, 1], Way::Left), None);
        // To the other screen and back, but not where it has no place.
        assert_eq!(g.step(&[(210, 202)], &[0], Way::Right).unwrap(), [(360, 202)]);
        assert_eq!(g.step(&[(360, 202)], &[0], Way::Left).unwrap(), [(210, 202)]);
        assert_eq!(g.step(&[(210, 2)], &[0], Way::Right), None);
    }
    #[test]
    fn sorted_with_the_system_and_folders_first() {
        let d = |name: &str, folder, size, date| Detail { system: name.starts_with(':'), folder, name: name.into(), size, kind: if folder { "Folder" } else { "Text" }.into(), date };
        let all = [d("b", false, 5, 1), d("a", false, 9, 2), d("z", true, 0, 9), d(":bin", true, 0, 0)];
        let go = |by, back| order(&all, by, back, |a, b| a.cmp(b));
        assert_eq!(go(By::Name, false), [3, 2, 1, 0]);
        assert_eq!(go(By::Name, true), [3, 2, 0, 1]);
        assert_eq!((go(By::Size, false), go(By::Size, true)), (vec![3, 2, 1, 0], vec![3, 2, 0, 1]));
        assert_eq!((go(By::Date, true), go(By::Kind, true)), (vec![3, 2, 0, 1], vec![3, 2, 1, 0]));
    }
    #[test]
    fn choices_survive_an_older_file() {
        assert_eq!(serde_json::from_str::<Look>("{}").unwrap(), Look::default());
        let l = Look { size: Size::Large, grid: false, auto: true };
        assert_eq!(serde_json::from_str::<Look>(&serde_json::to_string(&l).unwrap()).unwrap(), l);
        assert_eq!([Size::Small.step(true), Size::Medium.step(true), Size::Large.step(true), Size::Small.step(false)], [Size::Medium, Size::Large, Size::Large, Size::Small]);
    }
}
