//! Data shown by the task manager. Never use a row number as a process identity.
use crate::basics::Window;
use std::collections::BTreeMap;

/// Logical dimensions of the standalone Task Manager. The smallest overview
/// still has space for its four metrics, three rows and the paging controls.
pub const MIN_WIDTH: f32 = 426.;
pub const MIN_HEIGHT: f32 = 394.;

pub struct Layout {
    pub title: crate::Rect,
    pub tabs: crate::Rect,
    pub cards: Option<[crate::Rect; 4]>,
    pub heading: crate::Rect,
    pub labels: crate::Rect,
    pub body: crate::Rect,
    pub footer: crate::Rect,
    pub row: f32,
    pub inline_io: bool,
    pub stacked: bool,
}

impl Layout {
    pub fn title_height(height: f32) -> f32 {
        if height < 546. {
            40.
        } else {
            58.
        }
    }

    pub fn new(bounds: crate::Rect, metrics: bool) -> Self {
        let stacked = bounds.w <= 570.;
        let inline_io = bounds.w <= 690.;
        let short = bounds.h < 546.;
        let mut a = bounds.inset(if inline_io { 14. } else { 20. }, 0.);
        let title = a.cut_top(Self::title_height(bounds.h));
        let footer = a.cut_bottom(if short { 34. } else { 52. });
        let tabs = a.cut_top(if short { 34. } else { 42. });
        let cards = metrics.then(|| {
            let gap = if short || stacked { 6. } else { 11. };
            a.cut_top(if short { 6. } else { 15. });
            let cols = if stacked { 2 } else { 4 };
            let width = (a.w + gap) / cols as f32 - gap;
            let height = match (stacked, short) {
                (true, true) => 54.,
                (true, false) => 72.,
                (false, true) => 85.,
                (false, false) => 125.,
            };
            let band = a.cut_top(if stacked { height * 2. + gap } else { height });
            std::array::from_fn(|i| crate::rect(band.x + (width + gap) * (i % cols) as f32, band.y + (height + gap) * (i / cols) as f32, width, height))
        });
        let heading = a.cut_top(if short { 35. } else { 59. });
        let labels = a.cut_top(if short { 23. } else { 28. });
        Self { title, tabs, cards, heading, labels, body: a, footer, row: if short { 36. } else { 45. }, inline_io, stacked }
    }
}

#[test]
fn task_window_fits_while_crossing_each_breakpoint() {
    for w in [MIN_WIDTH, 570., 571., 690., 691., 900., 1920.] {
        for h in [MIN_HEIGHT, 545., 546., 710.] {
            for metrics in [false, true] {
                let v = Layout::new(crate::rect(0., 0., w, h), metrics);
                assert!(v.body.h >= 3. * v.row, "{w} x {h}");
                assert_eq!(v.body.bottom(), v.footer.y);
                assert_eq!(v.footer.bottom(), h);
                if let Some(cards) = v.cards {
                    assert_eq!(cards[0].y == cards[2].y, w > 570.);
                    for (i, c) in cards.iter().enumerate() {
                        assert!(c.x >= 0. && c.right() <= w && c.y >= v.tabs.bottom() && c.bottom() <= v.heading.y);
                        for other in &cards[..i] {
                            assert!(other.right() <= c.x || other.bottom() <= c.y);
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Id {
    pub pid: u32,
    pub started: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub id: Id,
    pub exe: String,
    pub name: String,
    pub windows: Vec<Window>,
    pub count: usize,
    /// CPU fraction, private bytes, read and write bytes/second. No baseline is not zero.
    pub values: [Option<f64>; 4],
}

impl Row {
    pub fn matches(&self, query: &str) -> bool {
        query.is_empty() || self.name.to_lowercase().contains(query) || self.exe.rsplit('\\').next().unwrap_or("").to_lowercase().contains(query) || self.id.pid.to_string().contains(query)
    }

    pub fn can_end(&self, windows: &str) -> bool {
        self.id.pid > 4 && self.id.started != 0 && !crate::basics::protected(&self.exe.to_lowercase(), &windows.to_lowercase())
    }
}

/// A program may own several windows and many processes with no windows.
/// Keep only the windows seen at the time of the selection for a normal close.
pub fn applications(rows: &[Row]) -> Vec<Row> {
    let mut groups = BTreeMap::<String, Row>::new();
    for row in rows.iter().filter(|r| !r.windows.is_empty()) {
        let group = groups.entry(row.exe.to_lowercase()).or_insert_with(|| Row { id: row.id, exe: row.exe.clone(), name: row.name.clone(), values: [Some(0.); 4], ..Row::default() });
        group.windows.extend(&row.windows);
        group.id = group.id.min(row.id);
    }
    for r in rows {
        if let Some(group) = groups.get_mut(&r.exe.to_lowercase()) {
            group.count += 1;
            for (sum, v) in group.values.iter_mut().zip(r.values) {
                *sum = sum.zip(v).map(|(a, b)| a + b);
            }
        }
    }
    groups.into_values().collect()
}

#[derive(Clone, Copy, Debug)]
pub struct Order {
    pub column: usize,
    pub reverse: bool,
}

impl Default for Order {
    fn default() -> Self {
        Self { column: 1, reverse: true }
    }
}

impl Order {
    pub fn select(&mut self, column: usize) {
        self.reverse = if column == self.column { !self.reverse } else { column != 0 };
        self.column = column;
    }

    pub fn sort(&self, rows: &mut [Row]) {
        use std::cmp::Ordering::*;
        if self.column == 0 {
            rows.sort_by_cached_key(|row| (row.name.to_lowercase(), row.id));
            if self.reverse {
                rows.reverse()
            }
            return;
        }
        rows.sort_by(|a, b| {
            let cmp = match (a.values[self.column - 1], b.values[self.column - 1]) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => return Less,
                (None, Some(_)) => return Greater,
                _ => Equal,
            };
            (if self.reverse { cmp.reverse() } else { cmp }).then_with(|| a.id.cmp(&b.id))
        });
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Counters {
    pub used: u64,
    pub io: Option<[u64; 2]>,
}

pub fn rates(now: Counters, before: Option<Counters>, ticks: u64, seconds: f64) -> [Option<f64>; 3] {
    let mut values = [None; 3];
    let Some(old) = before.filter(|_| seconds > 0. && seconds < 3.) else { return values };
    if ticks > 0 {
        values[0] = now.used.checked_sub(old.used).map(|n| (n as f64 / ticks as f64).min(1.));
    }
    if let Some((a, b)) = now.io.zip(old.io) {
        for i in 0..2 {
            values[i + 1] = a[i].checked_sub(b[i]).map(|n| n as f64 / seconds);
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(pid: u32, path: &str, visible: bool) -> Row {
        Row {
            id: Id { pid, started: 44 },
            exe: path.into(),
            count: 1,
            windows: if visible { vec![Window { hwnd: 1, pid, started: 44 }] } else { vec![] },
            values: [Some(0.2), Some(pid as f64), None, Some(0.)],
            ..Row::default()
        }
    }
    #[test]
    fn only_windowed_apps_include_matching_helpers() {
        let mut rows = vec![row(10, r"C:\A\app.exe", true), row(11, r"c:\a\APP.exe", false), row(12, r"C:\B\app.exe", false)];
        let apps = applications(&rows);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].values, [Some(0.4), Some(21.), None, Some(0.)]);
        assert_eq!(apps[0].windows.len(), 1);
        assert_eq!(apps[0].count, 2);
        rows[1].values[1] = None;
        let mut order = Order::default();
        order.select(2);
        order.sort(&mut rows);
        assert_eq!(rows[0].id.pid, 12);
        order.select(2);
        order.sort(&mut rows);
        assert_eq!(rows[0].id.pid, 10);
        assert_eq!(rows[2].id.pid, 11);
        assert!(rows[2].matches("11") && rows[2].matches("app.exe"));
    }
    #[test]
    fn protect_desktop_and_unknown_identity() {
        for file in [r"C:\Windows\system32\winlogon.exe", r"C:\bin\Shellite.exe", r"C:\bin\shellite-files.exe"] {
            assert!(!row(33, file, true).can_end(r"C:\Windows"));
        }
        let mut r = row(33, r"C:\app.exe", true);
        assert!(r.can_end(r"C:\Windows"));
        r.id.started = 0;
        assert!(!r.can_end(r"C:\Windows"));
    }
    #[test]
    fn samples_need_a_recent_matching_baseline() {
        let a = Counters { used: 5, io: Some([10, 8]) };
        let b = Counters { used: 10, io: Some([22, 7]) };
        assert_eq!(rates(b, Some(a), 20, 2.), [Some(0.25), Some(6.), None]);
        assert_eq!(rates(b, None, 20, 2.), [None; 3]);
        assert_eq!(rates(b, Some(a), 20, 10.), [None; 3]);
    }
}
