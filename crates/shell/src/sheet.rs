//! The settings, wherever somebody puts them: on one screen or across several.
//!
//! One screen has them, paints them and keeps everything about them: what is scrolled, pointed at or typed. The others
//! they reach over to show a live picture of that on glass of their own, and hand on what the pointer does there.
use crate::app::App;
use crate::input::Grab;
use crate::overlay::{Panel, Slot};
use crate::state::*;
use crate::views::settings::HEAD;
use crate::win;
use smooth_core::layout::{in_reach, owner, part};
use smooth_core::{rect, Rect};
use smooth_motion::Spring;
use smooth_platform::wins;
use windows::core::Result;

/// So much of the title can always be taken hold of, in units of the interface.
const HOLD: f32 = 120.0;
/// Their shadow reaches so much further.
const SHADOW: f32 = 42.0;

/// What is known about the open settings when the screens change.
pub struct Open {
    pub(crate) what: What,
    scroll: f32,
    /// What Windows calls that screen. Its number may belong to another one afterwards.
    monitor: String,
    place: Rect,
    /// They had the keyboard.
    active: bool,
}

impl App {
    pub(crate) fn cancel_sheet_resume(&mut self) {
        if let Some(n) = self.host() {
            self.screens[n].resume_settings = None;
        }
    }
    /// The screen that has the settings, if they are open.
    pub fn host(&self) -> Option<usize> {
        let p = self.shown.panel.as_ref().filter(|p| matches!(p.what, What::Settings(_)))?;
        self.screens.iter().position(|s| s.m.id == p.monitor)
    }
    fn areas(&self) -> Vec<Rect> {
        self.screens.iter().map(|s| rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32)).collect()
    }
    /// Is anything of the settings on this screen?
    pub fn part_on(&self, n: usize) -> bool {
        let (Some(host), Some(what)) = (self.host(), self.panel()) else { return false };
        let (s, m) = (&self.screens[host], &self.screens[n].m);
        let far = -(SHADOW * s.scale).round();
        host == n || part(s.sheet_place(&self.st, what).inset(far, far), rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32)) > 0.0
    }

    /// Every other screen the settings reach over to shows its part.
    pub fn share(&mut self, spring: Option<Spring>) -> Result<()> {
        let Some(n) = self.host() else {
            for s in &mut self.screens {
                s.leave_guest(&self.st, self.motion.popover().mul_f32(0.8))?;
            }
            return Ok(());
        };
        let (left, rest) = self.screens.split_at_mut(n);
        let (host, right) = rest.split_first_mut().unwrap();
        let fresh = host.just_opened();
        let Some(sheet) = host.surface(Slot::Sheet) else { return Ok(()) };
        let at = (host.m.x, host.m.y);
        let far = -(SHADOW * host.scale).round();
        let area = crate::surface::px(sheet.rect, host.scale).offset(at.0 as f32, at.1 as f32).inset(far, far);
        for s in left.iter_mut().chain(right) {
            let m = &s.m;
            if part(area, rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32)) > 0.0 {
                s.visit(&self.st, self.motion, (sheet, host.scale, at), fresh, spring)?;
            } else {
                s.leave_guest(&self.st, Default::default())?;
            }
        }
        Ok(())
    }

    /// Whose pointer it is at this point: over a part of the settings it is that of the screen that has them.
    pub fn across(&self, h: isize, n: usize, sx: i32, sy: i32) -> (isize, usize) {
        let s = &self.screens[n];
        let Some(host) = self.host().filter(|_| s.guest().is_some()) else { return (h, n) };
        let (x, y) = s.desktop_point(sx, sy);
        match s.hit(&self.st, x, y) {
            Some((Slot::Sheet, _)) => (self.screens[host].input, host),
            _ => (h, n),
        }
    }
    /// A place on a screen as the screen has it where it can be seen. They differ when it is on the far part of the settings.
    pub fn seen_on(&self, monitor: isize, r: Rect) -> (isize, Rect) {
        if self.host().is_none() {
            return (monitor, r);
        }
        let Some(s) = self.screen(monitor) else { return (monitor, r) };
        let k = s.scale;
        let (x, y) = (s.m.x as f32 + r.cx() * k, s.m.y as f32 + r.cy() * k);
        let there = self.screens.iter().zip(self.areas()).find(|(_, a)| a.contains(x, y)).map(|(t, _)| t);
        match there.filter(|t| t.m.id != monitor) {
            Some(t) => {
                let to = |v: f32, from: i32, at: i32| (v * k + (from - at) as f32) / t.scale;
                (t.m.id, rect(to(r.x, s.m.x, t.m.x), to(r.y, s.m.y, t.m.y), r.w * k / t.scale, r.h * k / t.scale))
            }
            None => (monitor, r),
        }
    }

    /// The pointer moves with the settings, which it holds at `grip`. Nothing is painted again, unless they come to belong
    /// to a screen of another scale.
    pub fn drag_sheet(&mut self, grip: (f32, f32), sx: i32, sy: i32) {
        let Some(n) = self.host().filter(|n| self.screens[*n].sheet().is_some()) else { return };
        let Some(what) = self.panel().cloned() else { return };
        let size = |i: usize| self.screens[i].sheet_size(&self.st, &what);
        // On a narrow screen they are narrower, and held at the same part of their width.
        let hold = |i: usize| (grip.0 * size(i).0 / size(n).0, grip.1);
        let at = |i: usize| {
            let (k, (w, h), (gx, gy)) = (self.screens[i].scale, size(i), hold(i));
            rect((sx as f32 - gx * k).round(), (sy as f32 - gy * k).round(), w * k, h * k)
        };
        let to = owner(n, &self.areas(), at);
        let (place, held) = (at(to), hold(to));
        let to_there = (place.x, place.y);
        if to == n {
            if self.screens[n].place_sheet(&self.st, self.motion, &what, to_there, None).is_err() {
                self.dirty |= crate::views::topic::VIEW;
            }
        } else {
            let scale = self.screens[n].scale;
            let Some(s) = self.screens[n].give_sheet(&self.st) else { return };
            if self.screens[to].take_sheet(&self.st, self.motion, s, scale, to_there).is_err() {
                self.dirty |= crate::views::topic::VIEW;
            }
            let (from, now, monitor) = (self.screens[n].input, self.screens[to].input, self.screens[to].m.id);
            if let Some(p) = &mut self.shown.panel {
                p.monitor = monitor;
            }
            self.st.monitor = monitor;
            self.grab = Grab::Sheet(held.0, held.1);
            (self.hover, self.pointer) = (None, None);
            if let Some(f) = self.focus.as_mut().filter(|f| f.0 == from && f.1 == Slot::Sheet) {
                f.0 = now;
            }
        }
        if self.share(None).is_err() {
            self.dirty |= crate::views::topic::VIEW;
        }
        self.aside();
    }
    /// They are let go, or taken from the pointer. They stay there, unless nobody could take hold of them again.
    pub fn drop_sheet(&mut self) {
        let Some(n) = self.host().filter(|n| self.screens[*n].sheet().is_some()) else { return };
        let Some(what) = self.panel().cloned() else { return };
        let (k, was) = (self.screens[n].scale, self.screens[n].sheet_place(&self.st, &what));
        let to = in_reach(was, (HEAD * k).round(), (HOLD * k).round(), &self.areas());
        if (to.x, to.y) != (was.x, was.y) {
            let spring = self.motion.follow();
            let _ = self.screens[n].place_sheet(&self.st, self.motion, &what, (to.x, to.y), spring);
            let _ = self.share(spring);
            self.aside();
        }
        // The keyboard comes along to the screen that has them now.
        let h = self.screens[n].input;
        if wins::foreground() != h && self.screens.iter().any(|s| s.input == wins::foreground()) {
            self.keep_open(h);
        }
        crate::uia::publish(self);
    }

    pub fn settings_open(&self) -> Option<Open> {
        let (n, what) = (self.host()?, self.panel()?.clone());
        let front = wins::foreground();
        Some(Open {
            scroll: self.screens[n].sheet_scrolled(),
            place: self.screens[n].sheet_place(&self.st, &what),
            monitor: self.screens[n].m.name.clone(),
            active: self.screens.iter().any(|s| s.input == front),
            what,
        })
    }
    /// The screens are others now. The settings are there again, whole and in the middle of the one they were on, or of
    /// the nearest. They do not take the keyboard from a program that had it.
    pub fn bring_back(&mut self, was: Open) {
        let names: Vec<_> = self.screens.iter().map(|s| s.m.name.as_str()).collect();
        let Some(monitor) = same_or_near(&was.monitor, was.place, &names, &self.areas()).map(|n| self.screens[n].m.id) else { return };
        if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == monitor) {
            s.expect_sheet(was.scroll);
        }
        if was.active {
            return self.open(was.what, Some(monitor), None);
        }
        self.prepare(&was.what);
        self.shown.panel = Some(Panel { what: was.what, monitor, from: Rect::default() });
        self.st.monitor = monitor;
        self.dirty |= crate::views::topic::VIEW;
        win::nudge(self.screens[0].input);
    }
}

fn same_or_near(name: &str, place: Rect, names: &[&str], areas: &[Rect]) -> Option<usize> {
    let far = |r: &Rect| (r.cx() - place.cx()).hypot(r.cy() - place.cy());
    names.iter().position(|n| *n == name).or_else(|| (0..areas.len()).min_by(|a, b| far(&areas[*a]).total_cmp(&far(&areas[*b]))))
}

#[cfg(test)]
thread_local! {
    static MADE_UP: std::cell::RefCell<Option<Vec<smooth_platform::util::Monitor>>> = const { std::cell::RefCell::new(None) };
}
/// Screens that are not there, for a check on a desktop nobody sees.
#[cfg(test)]
pub fn made_up() -> Option<Vec<smooth_platform::util::Monitor>> {
    MADE_UP.with_borrow(|m| m.clone())
}

#[cfg(test)]
mod tests;
