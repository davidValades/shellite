//! Where the window of each app was seen last, so that glass can set out for it before there is a window.
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// More apps than anybody uses, and still a small file.
const KEPT: usize = 120;
/// An app that takes longer than this is waited for in another way: a large empty pane is no help.
const SLOW: u32 = 1200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub app: String,
    /// Left, top, width and height on the desktop.
    pub at: [i32; 4],
    /// From the click to the window.
    pub ms: u32,
}

/// The last one used comes first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Places(Vec<Place>);

impl Places {
    pub fn remember(&mut self, app: &str, at: Rect, took: Duration) {
        self.0.retain(|p| p.app != app);
        let at = [at.x, at.y, at.w, at.h].map(|v| v.round() as i32);
        self.0.insert(0, Place { app: app.into(), at, ms: took.as_millis().min(60_000) as u32 });
        self.0.truncate(KEPT);
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Where its window will most likely be on this screen, and how long to believe in it.
    pub fn expect(&self, app: &str, screen: Rect) -> Option<(Rect, Duration)> {
        let p = self.0.iter().find(|p| p.app == app && p.ms <= SLOW)?;
        let [x, y, w, h] = p.at.map(|v| v as f32);
        let r = rect(x, y, w, h);
        // The screens may have changed since.
        let on = screen.contains(r.cx(), r.cy()) && w <= screen.w + 2.0 && h <= screen.h + 2.0 && w > 40.0 && h > 40.0;
        on.then(|| (r, Duration::from_millis((p.ms as u64 * 2 + 400).min(2000))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Rect = rect(0.0, 0.0, 1920.0, 1080.0);
    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_place_is_only_expected_where_it_can_be() {
        let mut p = Places::default();
        let r = rect(100.0, 80.0, 800.0, 600.0);
        assert_eq!(p.expect("a", SCREEN), None);
        p.remember("a", r, 300 * MS);
        assert_eq!(p.expect("a", SCREEN), Some((r, 1000 * MS)));
        assert_eq!(p.expect("a", rect(1920.0, 0.0, 1920.0, 1080.0)), None, "another screen");
        assert_eq!(p.expect("a", rect(0.0, 0.0, 700.0, 500.0)), None, "a smaller one");
    }
    #[test]
    fn slow_apps_are_not_waited_for_with_a_pane() {
        let mut p = Places::default();
        p.remember("a", rect(0.0, 0.0, 800.0, 600.0), 4000 * MS);
        assert_eq!(p.expect("a", SCREEN), None);
        p.remember("a", rect(0.0, 0.0, 800.0, 600.0), 1100 * MS);
        assert_eq!(p.expect("a", SCREEN).unwrap().1, 2000 * MS);
    }
    #[test]
    fn the_list_stays_short_and_forgets_the_oldest() {
        let mut p = Places::default();
        for i in 0..500 {
            p.remember(&format!("app {i}"), rect(0.0, 0.0, 800.0, 600.0), 100 * MS);
        }
        assert_eq!(p.0.len(), KEPT);
        assert!(p.expect("app 499", SCREEN).is_some() && p.expect("app 1", SCREEN).is_none());
        let text = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Places>(&text).unwrap(), p);
    }
}
