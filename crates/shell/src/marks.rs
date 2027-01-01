//! What programs put on their buttons: progress, a small picture, buttons for the preview.
use crate::app::App;
use crate::state::*;
use crate::views::topic;
use smooth_compose::Bitmap;
use smooth_core::badges::{self, Button, Progress};
use smooth_core::i18n::tr;
use smooth_core::tasks::Task;
use smooth_platform::image::Pixels;
use smooth_platform::tray::{self, News};
use std::rc::Rc;

#[derive(Default)]
pub struct Mark {
    pub progress: Option<Progress>,
    pub badge: Option<Rc<Bitmap>>,
    pub text: String,
    pub buttons: Vec<Button<Rc<Bitmap>>>,
}
fn bitmap(p: &Pixels) -> Rc<Bitmap> {
    Bitmap::new(p.w, p.h, p.bgra.clone())
}

impl App {
    pub fn mark(&mut self, h: isize, news: News) {
        let m = self.st.marks.entry(h).or_default();
        match news {
            News::Progress(p) => m.progress = p,
            News::Badge(b) => m.badge = b.as_deref().map(bitmap),
            News::BadgeText(t) => m.text = t,
            News::Buttons(v) => m.buttons = v.into_iter().map(|b| b.map(|p| bitmap(&p))).collect(),
        }
        self.dirty |= topic::APPS;
    }
}

impl State {
    /// The list of windows has changed. New ones are told that they have a button.
    pub fn follow_marks(&mut self, before: &[smooth_platform::wins::Win]) {
        // One that is hidden or not listed yet comes with what it said.
        self.marks.retain(|h, _| smooth_platform::wins::exists(*h));
        for w in self.wins.iter().filter(|w| !before.iter().any(|b| b.hwnd == w.hwnd)) {
            tray::has_button(w.hwnd);
        }
    }
    pub fn progress(&self, t: &Task) -> Option<Progress> {
        badges::together(t.windows.iter().filter_map(|h| self.marks.get(h)?.progress))
    }
    /// The picture of the foremost window that has one.
    pub fn badge(&self, t: &Task) -> Option<&Mark> {
        t.windows.iter().filter_map(|h| self.marks.get(h)).find(|m| m.badge.is_some())
    }
    /// The buttons a window has in its preview.
    pub fn buttons(&self, h: isize) -> impl Iterator<Item = &Button<Rc<Bitmap>>> {
        self.marks.get(&h).into_iter().flat_map(|m| &m.buttons).filter(|b| !b.hidden())
    }
    /// The same in words.
    pub fn mark_text(&self, t: &Task) -> String {
        let progress = self.progress(t).map(|p| match p.phase {
            badges::Phase::Busy => tr("At work").to_string(),
            badges::Phase::Normal => format!("{}%", p.percent),
            badges::Phase::Paused => format!("{} {}%", tr("Paused"), p.percent),
            badges::Phase::Error => tr("Stopped by an error").to_string(),
        });
        let badge = self.badge(t).map(|m| m.text.clone()).filter(|t| !t.is_empty());
        progress.into_iter().chain(badge).map(|s| format!(", {s}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::badges::Phase;
    fn look() -> smooth_platform::util::SystemLook {
        smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None }
    }
    #[test]
    fn one_app_with_several_windows() {
        let mut st = State::new(Default::default(), look());
        let t = Task { id: "Mail".into(), windows: vec![1, 2, 3], pinned: false };
        assert_eq!((st.progress(&t), st.mark_text(&t).as_str()), (None, ""));
        let mark = |phase, percent| Mark { progress: Some(Progress { phase, percent }), ..Default::default() };
        st.marks.insert(1, mark(Phase::Normal, 80));
        st.marks.insert(2, Mark { badge: Some(Bitmap::new(1, 1, vec![255; 4])), text: "3 new".into(), ..mark(Phase::Normal, 25) });
        st.marks.insert(9, mark(Phase::Error, 5));
        assert_eq!(st.mark_text(&t), ", 25%, 3 new");
        st.marks.insert(3, mark(Phase::Paused, 50));
        assert_eq!(st.progress(&t), Some(Progress { phase: Phase::Paused, percent: 50 }));
        // A window that is gone takes along what it said.
        st.follow_marks(&[]);
        assert!(st.marks.is_empty());
    }
    #[test]
    fn hidden_buttons_are_left_out() {
        let mut st = State::new(Default::default(), look());
        st.marks.insert(1, Mark { buttons: vec![Button::new(1, "Play", None, 0), Button::new(2, "Mute", None, 8), Button::new(3, "Next", None, 1)], ..Default::default() });
        assert_eq!(st.buttons(1).map(|b| b.id).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(st.buttons(2).count(), 0);
    }
}
