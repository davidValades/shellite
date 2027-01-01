//! Pixel coordinates, including negative origins. Edges use the ABE_* ordering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Area(pub i32, pub i32, pub i32, pub i32);

impl Area {
    pub fn valid(self) -> bool {
        self.0 < self.2 && self.1 < self.3
    }

    pub fn depth(self, edge: u32) -> i32 {
        if edge.is_multiple_of(2) {
            self.2.saturating_sub(self.0)
        } else {
            self.3.saturating_sub(self.1)
        }
    }

    /// The bar and the remainder. Even a malformed request cannot consume the last pixel.
    pub fn take(self, edge: u32, size: i32) -> (Self, Self) {
        let n = size.max(0).min(self.depth(edge).saturating_sub(1).max(0));
        let (mut bar, mut rest) = (self, self);
        match edge {
            0 => {
                rest.0 += n;
                bar.2 = rest.0;
            }
            1 => {
                rest.1 += n;
                bar.3 = rest.1;
            }
            2 => {
                rest.2 -= n;
                bar.0 = rest.2;
            }
            3 => {
                rest.3 -= n;
                bar.1 = rest.3;
            }
            _ => return (Self::default(), self),
        }
        (bar, rest)
    }

    /// The work area left by the standard Windows 11 taskbar at handoff.
    /// Only recognise a single bottom inset. Registered bars are laid out separately.
    pub fn has_taskbar_inset(self, screen: Self, scale: f32) -> bool {
        let height = (48.0 * scale).round() as i32;
        height > 0 && height < screen.depth(3) && self == screen.take(3, height).1
    }

    /// Keep a change made by somebody else. Undo just the edges still at our last values.
    pub fn baseline(self, last: Self, current: Self) -> Self {
        let edge = |before, ours, now| if ours == now { before } else { now };
        Self(edge(self.0, last.0, current.0), edge(self.1, last.1, current.1), edge(self.2, last.2, current.2), edge(self.3, last.3, current.3))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dock {
    pub screen: isize,
    pub edge: u32,
    pub size: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Client {
    pub window: isize,
    pub pid: u32,
    pub callback: u32,
    pub dock: Option<Dock>,
    pub auto: Option<(isize, u32)>,
}

#[derive(Default)]
pub struct Bars(pub Vec<Client>);

impl Bars {
    pub fn register(&mut self, window: isize, pid: u32, callback: u32) -> bool {
        if pid == 0 || window == 0 || self.0.iter().any(|c| c.window == window) {
            return false;
        }
        self.0.push(Client { window, pid, callback, dock: None, auto: None });
        true
    }

    pub fn auto_owner(&self, screen: isize, edge: u32) -> isize {
        self.0.iter().find(|c| c.auto == Some((screen, edge))).map_or(0, |c| c.window)
    }

    pub fn auto(&mut self, window: isize, screen: isize, edge: u32, on: bool) -> bool {
        let owner = self.auto_owner(screen, edge);
        if edge > 3 || (owner != 0 && owner != window) || (!on && owner != window) {
            return false;
        }
        let Some(client) = self.0.iter_mut().find(|c| c.window == window) else { return false };
        client.auto = on.then_some((screen, edge));
        if on {
            client.dock = None;
        }
        true
    }

    /// Stable registration order prevents clients that re-query on every notification swapping places.
    pub fn available(&self, screen: isize, base: Area, before: Option<isize>) -> Area {
        self.0.iter().take_while(|c| Some(c.window) != before).filter_map(|c| c.dock).filter(|d| d.screen == screen).fold(base, |r, d| r.take(d.edge, d.size).1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn taskbar_inset_is_in_monitor_pixels_and_must_match_exactly() {
        let screen = Area(2560, -197, 3640, 1723);
        for (scale, height) in [(1.0, 48), (1.25, 60), (1.5, 72), (2.0, 96)] {
            assert!(screen.take(3, height).1.has_taskbar_inset(screen, scale));
            assert!(!screen.take(1, height).1.has_taskbar_inset(screen, scale));
            assert!(!screen.take(3, height + 1).1.has_taskbar_inset(screen, scale));
            assert!(!screen.take(3, height).1.take(0, 1).1.has_taskbar_inset(screen, scale));
        }
    }

    #[test]
    fn reservations_do_not_drift_or_cross_screens() {
        let mut bars = Bars::default();
        for w in 1..=3 {
            assert!(bars.register(w, 7, 1024));
        }
        assert!(!bars.register(1, 7, 1024));
        for (c, screen) in bars.0.iter_mut().zip([1, 2, 1]) {
            c.dock = Some(Dock { screen, edge: 1, size: 20 });
        }
        let screen = Area(-1600, -100, 0, 800);
        let work = screen.take(3, 60).1;
        assert_eq!(bars.available(1, work, Some(3)), Area(-1600, -80, 0, 740));
        assert_eq!(bars.available(1, work, None), Area(-1600, -60, 0, 740));
        assert_eq!(bars.available(2, screen, None), Area(-1600, -80, 0, 800));
        bars.0.remove(0);
        assert_eq!(bars.available(1, screen.take(1, 90).1, None), Area(-1600, 10, 0, 800));
    }

    #[test]
    fn release_preserves_external_changes_and_bounds() {
        let base = Area(-100, 0, 900, 700);
        let ours = base.take(0, 30).1.take(3, 50).1;
        assert_eq!(base.baseline(ours, Area(-70, 40, 900, 650)), Area(-100, 40, 900, 700));
        assert_eq!(base.baseline(ours, ours), base);
        for edge in 0..4 {
            assert_eq!(base.take(edge, -1).1, base);
            assert_eq!(base.take(edge, i32::MAX).1.depth(edge), 1);
        }
        assert_eq!(base.take(2, 100).0, Area(800, 0, 900, 700));
    }

    #[test]
    fn autohide_is_exclusive_per_monitor_and_edge() {
        let mut b = Bars::default();
        assert!(b.register(1, 2, 0) && b.register(2, 2, 0));
        assert!(b.auto(1, 3, 0, true));
        assert!(!b.auto(2, 3, 0, true));
        assert!(!b.auto(2, 3, 0, false));
        assert!(b.auto(2, 4, 0, true));
        assert!(b.auto(1, 3, 0, false));
        assert_eq!(b.auto_owner(4, 0), 2);
        assert_eq!(b.auto_owner(3, 0), 0);
    }
}
