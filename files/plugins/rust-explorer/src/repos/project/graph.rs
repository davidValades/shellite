//! The lines beside the history: which branch a commit is on, where branches part and where they meet.
use super::*;
use ui::mix;

/// A line on its way through a row: the lane it runs in, and its colour.
type Line = (usize, usize);

/// What to draw beside one commit.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Row {
    pub lane: usize,
    pub color: usize,
    pub through: Vec<Line>,
    /// From above into the commit: its children.
    pub above: Vec<Line>,
    /// Out of the commit: its parents.
    pub below: Vec<Line>,
}
impl Row {
    pub fn lanes(&self) -> usize {
        1 + self.through.iter().chain(&self.above).chain(&self.below).map(|l| l.0).max().unwrap_or(0).max(self.lane)
    }
}

/// The lanes in use between two commits. Each one waits for the commit it leads to.
#[derive(Default)]
pub(super) struct Lanes<'a> {
    open: Vec<Option<(&'a str, usize)>>,
    colors: usize,
}
impl<'a> Lanes<'a> {
    fn free(&mut self) -> usize {
        self.open.iter().position(Option::is_none).unwrap_or_else(|| { self.open.push(None); self.open.len() - 1 })
    }
    fn color(&mut self) -> usize { self.colors += 1; self.colors - 1 }
    fn lines(&self) -> Vec<Line> { self.open.iter().enumerate().filter_map(|(i, l)| Some((i, (*l)?.1))).collect() }

    /// The next commit. Children have to come before their parents.
    pub fn next(&mut self, hash: &str, parents: &'a str) -> Row {
        let above: Vec<_> = self.open.iter().enumerate().filter_map(|(i, l)| l.filter(|l| l.0 == hash).map(|l| (i, l.1))).collect();
        for &(i, _) in &above { self.open[i] = None; }
        let (lane, color) = above.first().copied().unwrap_or_else(|| (self.free(), self.color()));
        let mut row = Row { lane, color, through: self.lines(), above, below: Vec::new() };
        for (n, parent) in parents.split_whitespace().enumerate() {
            let line = if n == 0 { (lane, color) }
                else if let Some(i) = self.open.iter().position(|l| l.is_some_and(|l| l.0 == parent)) { (i, self.open[i].map_or(color, |l| l.1)) }
                else { (self.free(), self.color()) };
            self.open[line.0] = Some((parent, line.1));
            if !row.below.contains(&line) { row.below.push(line); }
        }
        while self.open.last().is_some_and(Option::is_none) { self.open.pop(); }
        row
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind { Head, Branch, Remote, Tag }

/// The names on a commit, out of git's `%D` with full names.
pub(super) fn names(text: &str) -> Vec<(Kind, String)> {
    text.split(", ").filter_map(|name| {
        let (kind, name) = if name == "HEAD" { (Kind::Head, name) }
            else if let Some(branch) = name.strip_prefix("HEAD -> refs/heads/") { (Kind::Head, branch) }
            else if let Some(tag) = name.strip_prefix("tag: refs/tags/") { (Kind::Tag, tag) }
            else if let Some(branch) = name.strip_prefix("refs/heads/") { (Kind::Branch, branch) }
            // origin/HEAD only says which branch is the usual one there
            else { (Kind::Remote, name.strip_prefix("refs/remotes/").filter(|n| !n.ends_with("/HEAD"))?) };
        Some((kind, name.to_owned()))
    }).collect()
}

pub(super) fn ink(color: usize) -> u32 {
    use winrust_common::style::rgb;
    let light = winrust_common::style::style().light();
    match (color % 6, light) {
        (0, _) => view::link(),
        (1, true) => rgb(130, 80, 223), (1, false) => rgb(188, 140, 255),
        (2, true) => rgb(188, 76, 0), (2, false) => rgb(240, 136, 62),
        (3, true) => rgb(26, 127, 55), (3, false) => rgb(63, 185, 80),
        (4, true) => rgb(191, 57, 137), (4, false) => rgb(247, 120, 186),
        (_, true) => rgb(154, 103, 0), (_, false) => rgb(210, 153, 34),
    }
}

fn step() -> i32 { sc(14) }
/// How many lanes fit beside the text. Those beyond share the last one.
pub(super) fn shown(lanes: usize, width: i32) -> usize { lanes.min((width / 5 / step()).clamp(1, 12) as usize).max(1) }
/// Where the text starts, from the left edge of the row.
pub(super) fn width(shown: usize) -> i32 { sc(44) + step() * (shown as i32 - 1) }

/// `r` is the whole row: the lines of two rows have to touch.
pub(super) unsafe fn draw(dc: HDC, r: RECT, row: &Row, shown: usize, head: bool) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let argb = |c: u32| 0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    let x = |lane: usize| (r.left + sc(22) + step() * lane.min(shown - 1) as i32) as f32;
    let (top, bottom) = (r.top as f32, r.bottom as f32);
    let (cx, cy) = (x(row.lane), ((r.top + r.bottom) / 2) as f32);
    let (mut g, mut pen, mut brush): (*mut GpGraphics, *mut GpPen, *mut GpSolidFill) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() { return; }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    if GdipCreatePen1(argb(ink(row.color)), sc(2) as f32, UnitPixel, &mut pen) == 0 && !pen.is_null() {
        let line = |color, x1: f32, y1: f32, x2: f32, y2: f32| {
            GdipSetPenColor(pen, argb(ink(color)));
            let middle = (y1 + y2) / 2.0;
            if x1 == x2 { GdipDrawLine(g, pen, x1, y1, x2, y2); }
            else { GdipDrawBezier(g, pen, x1, y1, x1, middle, x2, middle, x2, y2); }
        };
        for &(lane, color) in &row.through { line(color, x(lane), top, x(lane), bottom); }
        for &(lane, color) in &row.above { line(color, x(lane), top, cx, cy); }
        for &(lane, color) in &row.below { line(color, cx, cy, x(lane), bottom); }
        GdipDeletePen(pen);
    }
    if GdipCreateSolidFill(argb(ink(row.color)), &mut brush) == 0 && !brush.is_null() {
        let dot = |color: u32, size: i32| {
            GdipSetSolidFillColor(brush, argb(color));
            let half = size as f32 / 2.0;
            GdipFillEllipse(g, brush as *mut GpBrush, cx - half, cy - half, size as f32, size as f32);
        };
        // Where one is, is a ring; a merge is a small dot, since its work is in the commits it brings together.
        dot(ink(row.color), sc(if head { 14 } else if row.below.len() > 1 { 8 } else { 10 }));
        if head { dot(mix(ui::listbg(), ink(row.color), 0.08), sc(8)); }
        GdipDeleteBrush(brush as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(commits: &[(&str, &'static str)]) -> Vec<Row> {
        let mut lanes = Lanes::default();
        let rows: Vec<_> = commits.iter().map(|(hash, parents)| lanes.next(hash, parents)).collect();
        // Whatever leaves a row at its lower edge enters the next one in the same lane and colour.
        for pair in rows.windows(2) {
            let edge = |a: &[Line], b: &[Line]| { let mut v = [a, b].concat(); v.sort_unstable(); v.dedup(); v };
            assert_eq!(edge(&pair[0].through, &pair[0].below), edge(&pair[1].through, &pair[1].above));
        }
        rows
    }

    #[test]
    fn a_single_branch_is_a_straight_line() {
        let rows = rows(&[("c", "b"), ("b", "a"), ("a", "")]);
        assert!(rows.iter().all(|r| r.lane == 0 && r.color == 0 && r.lanes() == 1 && r.through.is_empty()));
        assert!(rows[0].above.is_empty() && rows[2].below.is_empty());
    }

    #[test]
    fn a_merge_opens_a_lane_that_closes_where_the_branch_began() {
        let rows = rows(&[("m", "b f"), ("f", "a"), ("b", "a"), ("a", "")]);
        assert_eq!(rows[0].below, [(0, 0), (1, 1)]);
        assert_eq!((rows[1].lane, rows[1].through.as_slice()), (1, &[(0, 0)][..]));
        assert_eq!((rows[2].lane, rows[2].through.as_slice()), (0, &[(1, 1)][..]));
        assert_eq!((rows[3].lane, rows[3].above.as_slice()), (0, &[(0, 0), (1, 1)][..]));
    }

    #[test]
    fn another_tip_gets_its_own_colour_and_a_free_lane_is_used_again() {
        let rows = rows(&[("x", "b"), ("y", "b"), ("b", "a"), ("z", "a"), ("a", "")]);
        assert_eq!((rows[1].lane, rows[1].color, rows[1].above.len()), (1, 1, 0));
        assert_eq!((rows[3].lane, rows[3].color), (1, 2));
        assert_eq!(rows[4].above.len(), 2);
    }

    #[test]
    fn a_merge_into_a_lane_that_is_there_opens_no_other() {
        // y merges b, which x is already waiting for; three parents at once work, too.
        let rows = rows(&[("x", "b"), ("y", "c b"), ("o", "c b d"), ("c", "a"), ("d", "a"), ("b", "a"), ("a", "")]);
        assert_eq!(rows[1].below, [(1, 1), (0, 0)]);
        assert_eq!(rows[2].below.len(), 3);
        assert_eq!(rows[6].through, []);
    }

    #[test]
    fn names_are_told_apart() {
        let all = names("HEAD -> refs/heads/main, tag: refs/tags/v1, refs/remotes/origin/main, refs/remotes/origin/HEAD, refs/heads/a/b, refs/stash");
        let all: Vec<_> = all.iter().map(|(k, n)| (*k, n.as_str())).collect();
        assert_eq!(all, [(Kind::Head, "main"), (Kind::Tag, "v1"), (Kind::Remote, "origin/main"), (Kind::Branch, "a/b")]);
        assert_eq!(names("HEAD"), [(Kind::Head, "HEAD".into())]);
        assert!(names("").is_empty());
    }

    #[test]
    fn many_lanes_leave_room_for_the_text() {
        assert_eq!(shown(1, 100), 1);
        assert_eq!(shown(40, 5000), 12);
        assert!(width(shown(40, 420)) < 420 / 2);
    }
}
