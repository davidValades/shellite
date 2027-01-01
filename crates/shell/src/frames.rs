//! Which windows of other programs get our line and colours around them. How that is done, and undone: `platform/frames.rs`.
use crate::app::App;
use smooth_core::color::Color;
use smooth_platform::frames::{self, Paint, Wanted};
use smooth_platform::wins;
use std::time::Duration;

/// The thread that does it, only while it is switched on, and what it was told last.
#[derive(Default)]
pub struct Frames(Option<(frames::Frames, Option<Wanted>)>);

/// As Windows wants it.
fn colour(c: Color) -> u32 {
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
    b(c.b) << 16 | b(c.g) << 8 | b(c.r)
}

impl App {
    /// Called when a window came, went, was minimised or got the keyboard, and when the settings or the colours changed.
    pub fn dress_windows(&mut self) {
        // Somebody who only tries Shellite keeps their windows as they are. So does everybody while a check runs.
        let on = self.st.cfg.look.window_frames && if self.run.hands_off { frames::unseen() } else { !self.run.trial };
        if !on {
            // The thread gives everything back by itself. A program that does not answer cannot hold us up.
            self.frames.0 = None;
            return;
        }
        let want = self.dressed();
        let (thread, last) = self.frames.0.get_or_insert_with(|| (frames::Frames::start(), None));
        if last.as_ref() != Some(&want) {
            thread.dress(want.clone());
            *last = Some(want);
        }
    }
    pub fn dressed(&self) -> Wanted {
        let [active, other, title, text] = self.st.pal.frames().map(colour);
        let mut windows: Vec<_> = self.st.wins.iter().filter(|w| self.dresses(w)).map(|w| (w.hwnd, w.minimized)).collect();
        // A dialog is not on the bar. It goes with the windows of its program.
        let mut front = wins::foreground();
        if self.screens.iter().any(|s| s.input == front) {
            // While one of our panels has the keyboard, nothing changes.
            front = self.before;
        }
        let before = self.frames.0.iter().filter_map(|f| f.1.as_ref()).flat_map(|w| w.windows.iter().map(|w| w.0));
        let pid = |h: isize| wins::pid(smooth_platform::util::hwnd(h));
        for h in before.chain([front]) {
            // It stays dressed while another window is in front.
            let listed = self.st.wins.iter().any(|w| w.hwnd == h) || windows.iter().any(|w| w.0 == h);
            if !listed && wins::has_title(h) && windows.iter().any(|w| pid(w.0) == pid(h)) {
                windows.push((h, false));
            }
        }
        // The order on the screen says nothing here, and would be news with every change of window.
        windows.sort_unstable();
        Wanted { paint: Paint { active, other, title, text }, windows, front }
    }
    /// Never a game, nor what fills a screen, nor what somebody has left out.
    fn dresses(&self, w: &wins::Win) -> bool {
        let left_out = self.st.owner.get(&w.hwnd).is_some_and(|id| self.st.cfg.look.frames_except.contains(id));
        !left_out && !crate::app::game_exe(&self.st, &w.exe) && wins::fullscreen(w.hwnd).is_none()
    }
    /// On the way out, when nobody is left to do it afterwards.
    pub fn undress_windows(&mut self) {
        if let Some((thread, _)) = self.frames.0.take() {
            thread.finish(Duration::from_secs(1));
        }
    }
}
