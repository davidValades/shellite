//! What plays when the window of a program opens, goes to the bar or comes back from it.
//!
//! The windows belong to other programs, so nothing here hides, moves or waits for one. Ours is drawn above them. With
//! no effect chosen, Windows is not even asked to tell us about new windows.
use crate::acts::At;
use crate::app::{file, App, Tick};
use crate::overlay::Slot;
use crate::state::*;
use smooth_compose::{Beside, Bitmap, Stage};
use smooth_core::config::{Edge, WindowEffect};
use smooth_core::places::Places;
use smooth_core::{rect, store, Rect};
use smooth_platform::{arrive, still, util, wins};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_TAB};

const MS: Duration = Duration::from_millis(1);
/// How long a drop waits above the icon for an app nobody knows the window of.
const WAIT: Duration = Duration::from_millis(4500);
/// A window that comes later than this has nothing to do with the click any more.
const LATE: Duration = Duration::from_secs(20);
/// Some programs show the same window twice, or change its size right after the first time.
const TWICE: Duration = Duration::from_millis(1500);
/// Windows tells us about a new window in two ways. One that the list has had for less than this is still news.
const NEWS: Duration = Duration::from_millis(500);
const SETTLE: Duration = Duration::from_millis(90);
/// Windows has long begun to minimise or restore by then, so its own movement may be on again.
const STILL: Duration = Duration::from_millis(700);
/// A program may ask before it closes, and the answer may be no.
const CLOSING: Duration = Duration::from_secs(3);
/// Smaller windows are dialogs and splash screens. In units of the interface.
const SMALL: (f32, f32) = (160.0, 100.0);

/// An app was started from here.
#[derive(Clone, Debug, PartialEq)]
struct Launch {
    app: String,
    at: Instant,
    monitor: isize,
    /// Where the glass came from, in pixels of the screen, and until when it waits.
    from: Rect,
    card: Option<(u32, Instant)>,
}

/// A window of the file manager that is as good as clear until its picture lies over it.
struct Waiting {
    window: isize,
    when: Instant,
    alpha: u8,
    monitor: isize,
    ticket: u32,
}

#[derive(Default)]
struct Launches(Vec<Launch>);
impl Launches {
    /// The launch a new window belongs to. Some programs hand over to another one, so soon after the click any window will do
    /// if only one thing was started.
    fn take(&mut self, app: Option<&str>, now: Instant) -> Option<Launch> {
        self.0.retain(|l| now - l.at < LATE);
        let alone = || (self.0.len() == 1 && now - self.0[0].at < WAIT).then_some(0);
        let i = self.0.iter().position(|l| app == Some(&l.app)).or_else(alone)?;
        Some(self.0.remove(i))
    }
    /// The cards that have waited long enough. Their launches are still remembered.
    fn overdue(&mut self, now: Instant) -> Vec<(isize, u32, Rect)> {
        let late = |l: &mut Launch| l.card.take_if(|c| c.1 <= now).map(|c| (l.monitor, c.0, l.from));
        self.0.iter_mut().filter_map(late).collect()
    }
    fn next(&self) -> Option<Instant> {
        self.0.iter().filter_map(|l| Some(l.card?.1)).min()
    }
}

/// The glass above a window that has just come, in case the window changes its mind about its place.
struct Follow {
    window: isize,
    monitor: isize,
    ticket: u32,
    at: Rect,
    when: Instant,
    /// It went in behind the window, and is only seen beside it.
    behind: bool,
}

/// What has happened since the last look, while a window is on its way.
#[derive(Clone, Copy, Default)]
struct Look {
    clicked: bool,
    tabbed: bool,
    /// The window below the pointer, and the one in front.
    under: isize,
    front: isize,
    /// The one in front is part of Shellite.
    ours: bool,
    /// The one that was in front before can still be seen.
    stands: bool,
}
/// A window whose picture is on its way.
struct Coming {
    window: isize,
    /// When the real one is to be there.
    when: Instant,
    front: isize,
    ours: bool,
    clicked: bool,
    tabbed: bool,
    /// The window somebody went to in the meantime.
    chosen: Option<isize>,
}
impl Coming {
    fn new(window: isize, when: Instant, front: isize, ours: bool) -> Coming {
        Coming { window, when, front, ours, clicked: false, tabbed: false, chosen: None }
    }
    /// Another window in front is not enough to say that somebody chose it: Windows takes the next one by itself when the
    /// one in front is minimised or closes. So it takes a click on that very window or the Tab key, and the one that was in
    /// front must still be there. A panel of ours closes with the same click, which says nothing.
    fn look(&mut self, l: Look) {
        self.clicked |= l.clicked;
        self.tabbed |= l.tabbed;
        if l.front == 0 || l.front == self.front {
            return;
        }
        let meant = self.clicked && l.under == l.front || self.tabbed;
        let free = !l.ours && l.front != self.window && (self.ours || l.stands);
        self.chosen = (meant && free).then_some(l.front);
        (self.front, self.ours) = (l.front, l.ours);
    }
}

pub struct Effects {
    pub places: Places,
    launches: Launches,
    coming: Option<Coming>,
    /// Windows without the movement of Windows, and until when.
    still: Vec<(isize, Instant)>,
    recent: Vec<(isize, Instant)>,
    follow: Vec<Follow>,
    /// Asked to close: where they were.
    closing: Vec<(isize, Instant, isize, Rect, Option<String>)>,
    /// Windows shown until then were only hidden by us, on another desktop.
    quiet: Option<Instant>,
    /// Windows in the list, since when, and when each was seen for the first time.
    since: HashMap<isize, Instant>,
    known: HashMap<isize, Instant>,
    /// Windows of ours that wait for their picture: until when, how opaque they will be, and where the picture is.
    waiting: Vec<Waiting>,
    ticket: u32,
}
impl Effects {
    pub fn new() -> Effects {
        Effects {
            places: store::load(&file("places.json")),
            launches: Launches::default(),
            coming: None,
            still: vec![],
            recent: vec![],
            follow: vec![],
            closing: vec![],
            quiet: None,
            since: HashMap::new(),
            known: wins::cloaked_ones().into_iter().zip(std::iter::repeat(Instant::now())).collect(),
            waiting: vec![],
            ticket: 0,
        }
    }
    fn ticket(&mut self) -> u32 {
        self.ticket = self.ticket.wrapping_add(1);
        self.ticket
    }
    /// Another look at the windows.
    pub fn listed(&mut self, now: Instant, all: impl Iterator<Item = isize> + Clone) {
        let there: HashSet<isize> = all.clone().collect();
        self.since.retain(|h, _| there.contains(h));
        for h in all {
            self.since.entry(h).or_insert(now);
        }
        for h in there {
            self.known.entry(h).or_insert(now);
        }
        if self.known.len() > 1000 {
            self.known.retain(|h, _| wins::exists(*h));
        }
    }
    pub fn closing(&self) -> bool {
        !self.closing.is_empty()
    }
    /// What we hid ourselves comes back now, and that is no news.
    pub fn hush(&mut self) {
        self.quiet = Some(Instant::now() + 600 * MS);
    }
}

/// A line as wide as the window, where the bar is: a blind comes out of it and goes back there.
fn rail(screen: (f32, f32), window: Rect, strip: f32, thick: f32, top: bool) -> Rect {
    let y = if top { strip } else { screen.1 - strip - thick };
    rect(window.x, y, window.w, thick)
}
/// Above the icon, where a drop waits.
fn waits_at(icon: Rect, top: bool) -> Rect {
    let up = icon.h * 1.35;
    icon.offset(0.0, if top { up } else { -up })
}

fn ours(h: isize) -> bool {
    wins::pid(util::hwnd(h)) == std::process::id()
}

impl App {
    /// The effect for a window that opens. Only what covers the screen and less movement turn it off, not a battery that runs low.
    fn opening(&self, monitor: isize) -> Option<WindowEffect> {
        let e = self.st.cfg.look.window_effect;
        let off = e == WindowEffect::None || self.motion.reduced || self.game || self.covered.contains(&monitor);
        (!off && self.screen(monitor).is_some()).then_some(e)
    }
    /// The same for one that goes to the bar, comes back or closes.
    fn effect(&self, monitor: isize) -> Option<WindowEffect> {
        self.opening(monitor).filter(|_| !self.st.battery.is_some_and(|b| b.saver))
    }
    /// Have Windows tell us about new windows only while that is of use.
    pub fn listen_for_windows(&mut self) {
        let on = self.st.cfg.look.window_effect != WindowEffect::None && !self.motion.reduced;
        if on && self.st.cfg.look.window_effect != WindowEffect::Halo {
            for s in &mut self.screens {
                s.thumbs.prepare();
            }
        }
        wins::OPENED.store(on, Relaxed);
        arrive::listen(self.host, on);
    }
    /// Minimising and restoring always go together for the funnel.
    fn goes_with_the_bar(&self) -> bool {
        self.st.cfg.look.effect_minimise || self.st.cfg.look.window_effect == WindowEffect::Funnel
    }
    fn badge(&self, id: Option<&str>) -> Option<Rc<Bitmap>> {
        self.st.icons.borrow().get(id?).cloned().flatten()
    }
    /// The place of a window on a screen of ours, in pixels of that screen.
    fn spot_of(&self, h: isize) -> Option<(isize, Rect)> {
        let (monitor, r) = wins::seen(h)?;
        let s = self.screen(monitor)?;
        let big = r.w >= SMALL.0 * s.scale && r.h >= SMALL.1 * s.scale;
        big.then(|| (monitor, r.offset(-s.m.x as f32, -s.m.y as f32)))
    }
    fn rail_on(&self, monitor: isize, window: Rect) -> Rect {
        let Some(s) = self.screen(monitor) else { return window };
        rail((s.m.w as f32, s.m.h as f32), window, crate::layout::STRIP * s.scale, (3.0 * s.scale).round(), self.st.cfg.bar.edge == Edge::Top)
    }

    /// An app is being started: glass may set out for the place its window had the last time.
    pub fn launching(&mut self, id: &str, new_window: bool, at: Option<At>) {
        self.finish_coming();
        let monitor = at.map_or_else(|| self.here(), |a| a.monitor);
        let Some(effect) = self.opening(monitor) else { return };
        let s = self.screen(monitor).unwrap();
        let icon = s.icon(&self.st, Some(id));
        // What was clicked: the icon on the bar, or a tile of Start.
        let tile = at.filter(|a| matches!(a.slot, Slot::Sheet | Slot::Pop | Slot::Bar(smooth_core::config::Island::Pill)) && a.from.w > 0.0);
        let mut from = tile.map_or(icon, |a| {
            let k = s.scale;
            let (x, y) = a.from.center_point();
            rect(x * k - icon.w / 2.0, y * k - icon.h / 2.0, icon.w, icon.h)
        });
        let screen = rect(s.m.x as f32, s.m.y as f32, s.m.w as f32, s.m.h as f32);
        let known = self.fx.places.expect(id, screen).map(|(r, t)| (r.offset(-screen.x, -screen.y), t));
        // An app that is open already may only come to the front, and then nothing would arrive.
        // Our file manager says itself when its window is there.
        let alone = (new_window || !self.st.owner.values().any(|o| o == id)) && !smooth_platform::apps::folder_launcher(id);
        let way = match (effect, known) {
            _ if !alone => None,
            (WindowEffect::Drop, Some((to, patience))) => Some((to, patience, true)),
            (WindowEffect::Drop, None) => Some((waits_at(icon, self.st.cfg.bar.edge == Edge::Top), WAIT, true)),
            (WindowEffect::Flight, Some((to, patience))) => Some((to, patience, false)),
            (WindowEffect::Mist, Some((to, patience))) => {
                from = to;
                Some((to, patience, false))
            }
            (WindowEffect::Blind, Some((to, patience))) => {
                from = self.rail_on(monitor, to);
                Some((to, patience, false))
            }
            _ => None,
        };
        let now = Instant::now();
        let mut card = None;
        if let Some((to, patience, badge)) = way {
            let (ticket, picture) = (self.fx.ticket(), badge.then(|| self.badge(Some(id))).flatten());
            // It is told to go back at the end of its patience, so it has to live a little longer.
            let waits = effect == WindowEffect::Mist;
            if self.play(monitor, ticket, false, |st, _| if waits { st.wait(to, patience + 300 * MS) } else { st.send(picture.as_deref(), from, to, patience + 300 * MS) }.map(Some)) {
                card = Some((ticket, now + patience));
            }
        }
        // The same app again: the first glass is of no use.
        if let Some(old) = self.fx.launches.take(Some(id), now) {
            self.turn_back(&old);
        }
        self.fx.launches.0.push(Launch { app: id.into(), at: now, monitor, from, card });
        self.plan_effects();
    }
    fn turn_back(&mut self, l: &Launch) {
        if let Some((ticket, _)) = l.card {
            self.steer(l.monitor, ticket, |p, st| p.turn_back(st, l.from));
        }
    }

    /// A window was shown (`uncovered`: by taking a cover off, as with apps from the Store).
    pub fn opened(&mut self, h: isize, uncovered: bool) {
        // Our file manager has told us, or is about to.
        if arrive::waits(h) {
            return;
        }
        let now = Instant::now();
        self.fx.recent.retain(|r| now < r.1);
        let old = self.fx.recent.iter().any(|r| r.0 == h) || self.fx.since.get(&h).is_some_and(|t| now - *t > NEWS);
        // Going to another desktop uncovers everything there. Only apps from the Store come that way for the first time.
        let first = wins::from_store(h) && now - *self.fx.known.entry(h).or_insert(now) < NEWS;
        if old || self.fx.quiet.is_some_and(|q| now < q) || uncovered && !first && self.fx.launches.0.is_empty() {
            return;
        }
        if wins::minimized(h) || wins::fullscreen(h).is_some() {
            return;
        }
        let Some((monitor, at)) = self.spot_of(h) else { return };
        let Some(effect) = self.opening(monitor) else { return };
        self.fx.recent.push((h, now + TWICE));
        self.windows();
        let id = self.st.owner.get(&h).cloned();
        let launch = self.fx.launches.take(id.as_deref(), now);
        if let Some(l) = &launch {
            let s = self.screen(monitor).unwrap();
            let there = at.offset(s.m.x as f32, s.m.y as f32);
            self.fx.places.remember(&l.app, there, now - l.at);
            self.unsaved.places = true;
            self.after(Tick::Save, 2000);
        }
        // Nobody can hide the window for a moment, so only what lay over its place before may cover it. Coming later it would be
        // a flash: the window, glass, and the window again. What comes later goes in behind the window.
        let (ticket, behind) = match launch.and_then(|l| Some((l.card?.0, l))) {
            Some((ticket, l)) if l.monitor == monitor => {
                let (mut covered, fog) = (false, effect == WindowEffect::Mist);
                let meet = |p: &mut smooth_compose::Passage, st: &Stage| {
                    covered = p.covers(at, Instant::now());
                    if covered {
                        p.arrive(st, at)
                    } else {
                        p.slip_behind(st, at, fog)
                    }
                };
                if !self.steer(monitor, ticket, meet) {
                    return self.comes_beside(h, monitor, at, effect, id.as_deref());
                }
                (ticket, !covered)
            }
            other => {
                if let Some((_, l)) = &other {
                    // It waits on another screen.
                    self.turn_back(l);
                }
                return self.comes_beside(h, monitor, at, effect, id.as_deref());
            }
        };
        self.fx.follow.push(Follow { window: h, monitor, ticket, at, when: now + SETTLE, behind });
        self.plan_effects();
    }
    /// The effect for a window that can be seen already. It comes out of the bar all the same, and goes in behind the window.
    fn comes_beside(&mut self, h: isize, monitor: isize, at: Rect, effect: WindowEffect, id: Option<&str>) {
        let icon = self.screen(monitor).unwrap().icon(&self.st, id);
        let (ticket, rail, badge) = (self.fx.ticket(), self.rail_on(monitor, at), self.badge(id));
        let ok = match effect {
            WindowEffect::None => false,
            WindowEffect::Halo => self.play(monitor, ticket, false, |st, _| st.halo(Some(icon.center_point()), at, false).map(Some)),
            WindowEffect::Mist => self.play(monitor, ticket, false, |st, t| st.beside(t, Beside::Fog, h, icon, at, None)),
            WindowEffect::Drop => self.play(monitor, ticket, false, |st, t| st.beside(t, Beside::Glass, h, icon, at, badge.as_deref())),
            WindowEffect::Blind => self.play(monitor, ticket, false, |st, t| st.beside(t, Beside::Glass, h, rail, at, None)),
            WindowEffect::Flight => self.play(monitor, ticket, false, |st, t| st.beside(t, Beside::Picture, h, icon, at, None)),
            WindowEffect::Funnel => self.play(monitor, ticket, false, |st, t| st.beside(t, Beside::Funnel, h, icon, at, None)),
        };
        // A protected window may refuse a thumbnail. Glass needs no access to its contents.
        let ok = ok || matches!(effect, WindowEffect::Flight | WindowEffect::Funnel) && self.play(monitor, ticket, false, |st, t| st.beside(t, Beside::Glass, h, icon, at, None));
        self.reveal(Instant::now());
        if ok && effect != WindowEffect::Halo {
            self.fx.follow.push(Follow { window: h, monitor, ticket, at, when: Instant::now() + SETTLE, behind: true });
            self.plan_effects();
        }
    }

    /// A window of our file manager is open, and as good as clear until its picture is there.
    pub fn arrives(&mut self, h: isize, alpha: u8) {
        if !arrive::waits(h) {
            // The file manager's timeout may have won the race.
            if wins::stands(h) && matches!(wins::class(util::hwnd(h)).as_str(), "RustExplorer" | "RxBin") {
                self.opened(h, false);
            }
            return;
        }
        let now = Instant::now();
        self.fx.recent.retain(|r| now < r.1);
        self.fx.recent.push((h, now + TWICE));
        let ticket = self.fx.ticket();
        // Acknowledge before asking DWM for the picture. Files still recovers if the compositor stalls.
        arrive::answer(h, 400 * MS);
        match self.comes_out(h, ticket, alpha as f32 / 255.0) {
            Some((monitor, _)) if !arrive::waits(h) => {
                // Files recovered while DWM was preparing the picture. Never cover it again.
                if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == monitor) {
                    s.discard_passage(ticket);
                }
                if let Some((m, at)) = self.spot_of(h).filter(|_| wins::stands(h)) {
                    if let Some(effect) = self.opening(m) {
                        let id = self.st.owner.get(&h).cloned();
                        self.comes_beside(h, m, at, effect, id.as_deref());
                    }
                }
            }
            Some((monitor, wait)) => {
                arrive::answer(h, wait);
                self.fx.waiting.push(Waiting { window: h, when: Instant::now() + wait, alpha, monitor, ticket });
            }
            None => arrive::reveal(h, alpha),
        }
        self.reveal(Instant::now());
        self.plan_effects();
    }
    fn comes_out(&mut self, h: isize, ticket: u32, solid: f32) -> Option<(isize, Duration)> {
        if wins::minimized(h) || wins::fullscreen(h).is_some() {
            return None;
        }
        let (monitor, at) = self.spot_of(h)?;
        let effect = self.opening(monitor)?;
        let id = self.st.owner.get(&h).or_else(|| self.st.pins().iter().find(|id| smooth_platform::apps::folder_launcher(id))).cloned();
        if let Some(l) = self.fx.launches.take(id.as_deref(), Instant::now()) {
            self.turn_back(&l);
        }
        let icon = self.screen(monitor)?.icon(&self.st, id.as_deref());
        let (rail, badge) = (self.rail_on(monitor, at), self.badge(id.as_deref()));
        let mut wait = Duration::ZERO;
        let mut there = |p: Option<(smooth_compose::Passage, Duration)>| {
            p.map(|(p, t)| {
                wait = t;
                p
            })
        };
        let ok = match effect {
            WindowEffect::None => false,
            WindowEffect::Halo => self.play(monitor, ticket, false, |st, _| st.halo(Some(icon.center_point()), at, false).map(Some)),
            WindowEffect::Mist => self.play(monitor, ticket, false, |st, t| Ok(there(st.turning(solid).condense(t, h, at)?))),
            WindowEffect::Drop => self.play(monitor, ticket, false, |st, t| Ok(there(st.turning(solid).fly(t, h, icon, at, false, true, badge.as_deref())?))),
            WindowEffect::Blind => self.play(monitor, ticket, false, |st, t| Ok(there(st.turning(solid).fly(t, h, rail, at, false, true, None)?))),
            WindowEffect::Flight => self.play(monitor, ticket, false, |st, t| Ok(there(st.turning(solid).fly(t, h, icon, at, false, false, None)?))),
            WindowEffect::Funnel => {
                self.play(monitor, ticket, false, |st, t| Ok(there(st.turning(solid).funnel(t, h, icon, at, false)?)))
                    || self.play(monitor, ticket, false, |st, t| Ok(there(st.turning(solid).fly(t, h, icon, at, false, false, None)?)))
            }
        };
        let when = Instant::now() + wait;
        (ok && !wait.is_zero() && self.screens.iter_mut().any(|s| s.m.id == monitor && s.keep_through(ticket, when))).then_some((monitor, wait))
    }
    /// Windows of ours whose picture is there, or has had to make way for others.
    fn reveal(&mut self, now: Instant) {
        let gone = |w: &Waiting| !self.screens.iter().any(|s| s.m.id == w.monitor && s.plays(w.ticket));
        let (due, later) = std::mem::take(&mut self.fx.waiting).into_iter().partition::<Vec<_>, _>(|w| w.when <= now || gone(w));
        self.fx.waiting = later;
        for w in due {
            arrive::reveal(w.window, w.alpha);
        }
    }

    /// Minimise a window, which goes where the effect takes it.
    pub fn put_away(&mut self, h: isize) {
        self.finish_coming();
        if !self.play_away(h) {
            // It may still be without the movement of Windows, from the last time.
            self.move_again(h);
        }
        wins::minimize(h);
    }
    /// Returns whether the movement of Windows is not wanted.
    fn play_away(&mut self, h: isize) -> bool {
        if !self.goes_with_the_bar() || wins::minimized(h) || wins::fullscreen(h).is_some() {
            return false;
        }
        let Some((monitor, at)) = self.spot_of(h) else { return false };
        let Some(effect) = self.effect(monitor) else { return false };
        let id = self.st.owner.get(&h).cloned();
        let icon = self.screen(monitor).unwrap().icon(&self.st, id.as_deref());
        let (ticket, rail) = (self.fx.ticket(), self.rail_on(monitor, at));
        let badge = self.badge(id.as_deref());
        let ok = match effect {
            WindowEffect::None => false,
            WindowEffect::Halo => {
                self.play(monitor, ticket, false, |st, _| st.halo(Some(icon.center_point()), at, true).map(Some));
                return false;
            }
            WindowEffect::Mist => self.play(monitor, ticket, false, |st, t| st.dissolve(t, h, at, true)),
            WindowEffect::Drop => self.play(monitor, ticket, false, |st, t| Ok(st.fly(t, h, icon, at, true, true, badge.as_deref())?.map(|p| p.0))),
            WindowEffect::Blind => self.play(monitor, ticket, false, |st, t| Ok(st.fly(t, h, rail, at, true, true, None)?.map(|p| p.0))),
            WindowEffect::Flight => self.play(monitor, ticket, false, |st, t| Ok(st.fly(t, h, icon, at, true, false, None)?.map(|p| p.0))),
            WindowEffect::Funnel => {
                self.play(monitor, ticket, false, |st, t| Ok(st.funnel(t, h, icon, at, true)?.map(|p| p.0)))
                    || self.play(monitor, ticket, false, |st, t| Ok(st.fly(t, h, icon, at, true, false, None)?.map(|p| p.0)))
            }
        };
        if ok {
            self.hold_still(h);
        }
        ok
    }

    /// Bring a window to the front. One that is minimised comes out of its icon, and is there when its picture is.
    pub fn bring(&mut self, h: isize) {
        let on_its_way = self.fx.coming.as_ref().is_some_and(|c| c.window == h);
        self.finish_coming();
        if on_its_way {
            return;
        }
        match self.play_back(h) {
            Some(when) if when > Instant::now() => {
                let front = wins::root_owner(wins::foreground());
                self.fx.coming = Some(Coming::new(h, when, front, ours(front)));
                still::coming(h, true);
                // Only what is pressed from now on counts.
                for k in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_TAB] {
                    util::struck(k);
                }
                self.plan_effects();
            }
            _ => wins::activate(h),
        }
    }
    fn play_back(&mut self, h: isize) -> Option<Instant> {
        if !self.goes_with_the_bar() || !wins::minimized(h) {
            return None;
        }
        let (monitor, at) = self.spot_of(h)?;
        let effect = self.effect(monitor)?;
        let id = self.st.owner.get(&h).cloned();
        let icon = self.screen(monitor)?.icon(&self.st, id.as_deref());
        let (ticket, rail) = (self.fx.ticket(), self.rail_on(monitor, at));
        let badge = self.badge(id.as_deref());
        let mut wait = Duration::ZERO;
        let mut there = |p: Option<(smooth_compose::Passage, Duration)>| {
            p.map(|(p, t)| {
                wait = t;
                p
            })
        };
        let ok = match effect {
            WindowEffect::None => false,
            WindowEffect::Halo => {
                self.play(monitor, ticket, false, |st, _| st.halo(Some(icon.center_point()), at, false).map(Some));
                return None;
            }
            WindowEffect::Mist => self.play(monitor, ticket, false, |st, t| st.dissolve(t, h, at, false)),
            WindowEffect::Drop => self.play(monitor, ticket, false, |st, t| Ok(there(st.fly(t, h, icon, at, false, true, badge.as_deref())?))),
            WindowEffect::Blind => self.play(monitor, ticket, false, |st, t| Ok(there(st.fly(t, h, rail, at, false, true, None)?))),
            WindowEffect::Flight => self.play(monitor, ticket, false, |st, t| Ok(there(st.fly(t, h, icon, at, false, false, None)?))),
            WindowEffect::Funnel => {
                self.play(monitor, ticket, false, |st, t| Ok(there(st.funnel(t, h, icon, at, false)?)))
                    || self.play(monitor, ticket, false, |st, t| Ok(there(st.fly(t, h, icon, at, false, false, None)?)))
            }
        };
        let when = Instant::now() + wait;
        if !ok || !self.screens.iter_mut().any(|s| s.m.id == monitor && s.keep_through(ticket, when)) {
            self.move_again(h);
            return None;
        }
        self.hold_still(h);
        Some(when)
    }
    /// Another window has come to the front.
    pub fn front_changed(&mut self) {
        let Some(c) = &mut self.fx.coming else { return };
        let front = wins::root_owner(wins::foreground());
        let (x, y) = util::cursor();
        let clicked = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(util::struck);
        c.look(Look { clicked, tabbed: util::struck(VK_TAB), under: wins::root_owner(wins::at(x, y)), front, ours: ours(front), stands: c.front == 0 || wins::stands(c.front) });
    }
    /// Whatever else happens now, the window somebody asked for comes first. If they went to another one in the meantime, it
    /// comes back behind that one.
    pub fn finish_coming(&mut self) {
        self.front_changed();
        let Some(c) = self.fx.coming.take().filter(|c| wins::exists(c.window)) else { return };
        match c.chosen {
            Some(front) => wins::restore_behind(c.window, front),
            None => wins::activate(c.window),
        }
        still::coming(c.window, false);
    }

    /// Somebody closes this window from here.
    pub fn closes(&mut self, h: isize) {
        self.finish_coming();
        if self.st.overview.is_some() || wins::minimized(h) {
            return;
        }
        let Some((monitor, at)) = self.spot_of(h) else { return };
        if self.effect(monitor) == Some(WindowEffect::Halo) {
            let id = self.st.owner.get(&h).cloned();
            self.fx.closing.push((h, Instant::now() + CLOSING, monitor, at, id));
            self.plan_effects();
        }
    }
    /// The light goes back once the window is really gone.
    pub fn closed(&mut self) {
        for (h, until, monitor, at, id) in std::mem::take(&mut self.fx.closing) {
            if wins::exists(h) && self.st.wins.iter().any(|w| w.hwnd == h) {
                self.fx.closing.push((h, until, monitor, at, id));
            } else if self.effect(monitor) == Some(WindowEffect::Halo) {
                let icon = self.screen(monitor).unwrap().icon(&self.st, id.as_deref());
                let ticket = self.fx.ticket();
                self.play(monitor, ticket, false, |st, _| st.halo(Some(icon.center_point()), at, true).map(Some));
            }
        }
    }

    /// Show what was just chosen in the settings, with the settings themselves or the window behind them.
    pub fn show_effect(&mut self) {
        let Some(monitor) = self.shown.panel.as_ref().filter(|p| matches!(p.what, What::Settings(_))).map(|p| p.monitor) else { return };
        let Some(effect) = self.effect(monitor) else { return };
        let s = self.screen(monitor).unwrap();
        let Some(panel) = s.sheet() else { return };
        let icon = s.icon(&self.st, None);
        let rail = self.rail_on(monitor, panel);
        let front = self.st.wins.iter().filter(|w| !w.minimized && w.monitor == monitor).find_map(|w| Some((w.hwnd, self.spot_of(w.hwnd)?.1)));
        // The last one may still be playing.
        for s in &mut self.screens {
            s.end_passages();
        }
        let ticket = self.fx.ticket();
        let glass = |from: Rect| move |st: &smooth_compose::Stage, _: &mut smooth_compose::Thumbs| st.send(None, from, panel, 600 * MS).map(Some);
        let ok = match (effect, front) {
            (WindowEffect::Halo, _) => self.play(monitor, ticket, true, |st, _| st.halo(Some(icon.center_point()), panel, false).map(Some)),
            (WindowEffect::Drop, _) => self.play(monitor, ticket, true, glass(icon)) && self.steer(monitor, ticket, |p, st| p.arrive(st, panel)),
            (WindowEffect::Blind, _) => self.play(monitor, ticket, true, glass(rail)) && self.steer(monitor, ticket, |p, st| p.arrive(st, panel)),
            (WindowEffect::Flight, Some((h, at))) => self.play(monitor, ticket, true, |st, t| Ok(st.fly(t, h, icon, at, false, false, None)?.map(|p| p.0))),
            (WindowEffect::Funnel, Some((h, at))) => self.play(monitor, ticket, true, |st, t| Ok(st.funnel(t, h, icon, at, true)?.map(|p| p.0))),
            _ => false,
        };
        if !ok {
            self.play(monitor, ticket, true, |st, _| st.mist(panel).map(Some));
        }
    }

    fn play(
        &mut self,
        monitor: isize,
        ticket: u32,
        above: bool,
        make: impl FnOnce(&smooth_compose::Stage, &mut smooth_compose::Thumbs) -> windows::core::Result<Option<smooth_compose::Passage>>,
    ) -> bool {
        let Some(s) = self.screens.iter_mut().find(|s| s.m.id == monitor) else { return false };
        s.play(&self.st, self.motion, ticket, above, make)
    }
    fn steer(&mut self, monitor: isize, ticket: u32, f: impl FnOnce(&mut smooth_compose::Passage, &smooth_compose::Stage) -> windows::core::Result<()>) -> bool {
        let Some(s) = self.screens.iter_mut().find(|s| s.m.id == monitor) else { return false };
        s.steer(&self.st, self.motion, ticket, f)
    }
    /// Without the movement of Windows for a moment, since ours takes its place.
    fn hold_still(&mut self, h: isize) {
        self.fx.still.retain(|s| s.0 != h);
        still::hold(h);
        self.fx.still.push((h, Instant::now() + STILL));
        self.plan_effects();
    }
    fn move_again(&mut self, h: isize) {
        if self.fx.still.iter().any(|s| s.0 == h) {
            self.fx.still.retain(|s| s.0 != h);
            still::release(h);
        }
    }

    /// One appointment for whatever comes first, and none when there is nothing to do.
    fn plan_effects(&mut self) {
        let fx = &self.fx;
        let times = fx
            .coming
            .iter()
            .map(|c| c.when)
            .chain(fx.still.iter().map(|s| s.1))
            .chain(fx.follow.iter().map(|f| f.when))
            .chain(fx.closing.iter().map(|c| c.1))
            .chain(fx.launches.next())
            .chain(fx.waiting.iter().map(|w| w.when));
        if let Some(t) = times.min() {
            self.cancel(Tick::Effects);
            self.at(Tick::Effects, t);
        }
    }
    #[cfg(test)]
    fn effects_due_now(&mut self) {
        // Without its main loop nobody takes the appointment away.
        self.cancel(Tick::Effects);
        self.effects_due();
    }
    pub fn effects_due(&mut self) {
        let now = Instant::now();
        if self.fx.coming.as_ref().is_some_and(|c| c.when <= now) {
            self.finish_coming();
        }
        self.reveal(now);
        self.fx.still.retain(|(h, t)| {
            if *t <= now {
                still::release(*h);
            }
            now < *t
        });
        for (monitor, ticket, from) in self.fx.launches.overdue(now) {
            self.steer(monitor, ticket, |p, st| p.turn_back(st, from));
        }
        let (due, later) = std::mem::take(&mut self.fx.follow).into_iter().partition(|f| f.when <= now);
        self.fx.follow = later;
        for f in due {
            // It was maximised, or put where it had been the last time.
            let Some((_, at)) = self.spot_of(f.window).filter(|(m, at)| *m == f.monitor && *at != f.at) else { continue };
            let fog = self.st.cfg.look.window_effect == WindowEffect::Mist;
            self.steer(f.monitor, f.ticket, |p, st| if f.behind { p.slip_behind(st, at, fog) } else { p.arrive(st, at) });
        }
        self.fx.closing.retain(|c| now < c.1);
        self.plan_effects();
    }
    /// Leave every window as it was found.
    pub fn end_effects(&mut self) {
        self.finish_coming();
        for (h, _) in std::mem::take(&mut self.fx.still) {
            still::release(h);
        }
        for w in std::mem::take(&mut self.fx.waiting) {
            arrive::reveal(w.window, w.alpha);
        }
        wins::OPENED.store(false, Relaxed);
        arrive::listen(self.host, false);
    }
}

#[cfg(test)]
mod film;
#[cfg(test)]
mod tests {
    use super::*;

    fn launch(app: &str, at: Instant, card: Option<(u32, Instant)>) -> Launch {
        Launch { app: app.into(), at, monitor: 1, from: rect(0.0, 0.0, 44.0, 44.0), card }
    }
    #[test]
    fn a_window_belongs_to_the_launch_of_its_app() {
        let t = Instant::now();
        let mut l = Launches(vec![launch("a", t, None), launch("b", t, None)]);
        assert_eq!(l.take(Some("c"), t), None);
        assert_eq!(l.take(None, t), None, "it could be either");
        assert_eq!(l.take(Some("b"), t).unwrap().app, "b");
        assert_eq!(l.take(None, t).unwrap().app, "a");
        l.0.push(launch("a", t, None));
        assert_eq!(l.take(Some("other"), t + WAIT), None);
        assert_eq!(l.take(Some("a"), t + LATE), None, "too late to have anything to do with it");
        l.0.push(launch("launcher", t, None));
        assert_eq!(l.take(Some("game"), t + MS).unwrap().app, "launcher");
    }
    #[test]
    fn glass_that_waited_in_vain_goes_back_once() {
        let t = Instant::now();
        let mut l = Launches(vec![launch("a", t, Some((7, t + WAIT))), launch("b", t, None)]);
        assert_eq!(l.next(), Some(t + WAIT));
        assert!(l.overdue(t).is_empty());
        assert_eq!(l.overdue(t + WAIT), [(1, 7, rect(0.0, 0.0, 44.0, 44.0))]);
        assert!(l.overdue(t + WAIT).is_empty() && l.next().is_none(), "nothing keeps the timer going");
        // The window may still come, and its place is worth knowing.
        assert!(l.take(Some("a"), t + WAIT).is_some());
    }
    #[test]
    fn a_blind_comes_out_next_to_the_bar() {
        let w = rect(100.0, 80.0, 800.0, 600.0);
        assert_eq!(rail((1920.0, 1080.0), w, 60.0, 3.0, false), rect(100.0, 1017.0, 800.0, 3.0));
        assert_eq!(rail((1920.0, 1080.0), w, 60.0, 3.0, true), rect(100.0, 60.0, 800.0, 3.0));
        let icon = rect(500.0, 1030.0, 40.0, 40.0);
        assert!(waits_at(icon, false).bottom() < icon.y && waits_at(rect(500.0, 10.0, 40.0, 40.0), true).y > 50.0);
    }

    #[test]
    fn only_a_window_somebody_went_to_keeps_the_keyboard() {
        const ASKED: isize = 1;
        const OURS: isize = 9;
        let chosen = |before: isize, looks: &[Look]| {
            let mut c = Coming::new(ASKED, Instant::now(), before, before == OURS);
            looks.iter().for_each(|l| c.look(Look { ours: l.front == OURS, ..*l }));
            c.chosen
        };
        let other = Look { front: 3, under: 3, stands: true, ..Default::default() };
        let clicked = Look { clicked: true, ..other };
        assert_eq!(chosen(2, &[clicked]), Some(3));
        assert_eq!(chosen(2, &[Look { tabbed: true, under: 7, ..other }]), Some(3));
        assert_eq!(chosen(2, &[clicked, other]), Some(3), "it is still in front when the picture lands");
        assert_eq!(chosen(OURS, &[Look { stands: false, ..clicked }]), Some(3), "a panel of ours goes away with the click");
        // Nobody chose these.
        assert_eq!(chosen(2, &[]), None);
        assert_eq!(chosen(2, &[other]), None, "the front changed by itself");
        assert_eq!(chosen(OURS, &[other]), None, "a panel closed");
        assert_eq!(chosen(2, &[Look { stands: false, ..clicked }]), None, "the one in front was minimised or closed with a click");
        assert_eq!(chosen(2, &[Look { under: 7, ..clicked }]), None, "the click was somewhere else");
        assert_eq!(chosen(2, &[Look { front: 2, under: 2, ..clicked }]), None, "it was in front all the time");
        assert_eq!(chosen(2, &[Look { front: OURS, under: OURS, ..clicked }]), None);
        assert_eq!(chosen(2, &[Look { front: ASKED, under: ASKED, ..clicked }]), None);
        assert_eq!(chosen(2, &[Look { front: 0, ..clicked }]), None, "nothing is in front for a moment");
        assert_eq!(chosen(2, &[clicked, Look { front: 4, under: 4, stands: false, ..clicked }]), None, "the chosen one is gone again");
    }

    /// The whole shell, on a desktop nobody sees, with windows of its own.
    #[test]
    #[ignore = "needs SMOOTH_HOME to be an empty folder, and to run alone"]
    fn every_effect_on_a_private_desktop() {
        use crate::app::Run;
        use smooth_core::config::Hide;
        use smooth_platform::util::{hwnd, id};
        use windows::core::*;
        use windows::Win32::Foundation::GENERIC_ALL;
        use windows::Win32::System::StationsAndDesktops::*;
        use windows::Win32::System::WinRT::*;
        use windows::Win32::UI::WindowsAndMessaging::*;

        let home = std::path::PathBuf::from(std::env::var_os("SMOOTH_HOME").expect("SMOOTH_HOME"));
        assert!(!home.join("config.toml").exists(), "somebody lives there");
        let mut cfg = smooth_core::config::Config::default();
        (cfg.general.welcomed, cfg.general.updates, cfg.home.notifications, cfg.feeds.clipboard) = (true, false, false, false);
        cfg.save(&home.join("config.toml")).unwrap();
        std::thread::spawn(move || unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteAll-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
            let _queue =
                CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })
                    .unwrap();
            // A program: it answers for itself, as real ones do.
            let (say, hear) = std::sync::mpsc::channel();
            let to = desk.0 as usize;
            let program = std::thread::spawn(move || {
                SetThreadDesktop(HDESK(to as _)).unwrap();
                let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Program"), WS_OVERLAPPEDWINDOW, 200, 100, 700, 420, None, None, None, None).unwrap();
                let other = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Other"), WS_OVERLAPPEDWINDOW | WS_VISIBLE | WINDOW_STYLE(0x100), 200, 100, 700, 420, None, None, None, None).unwrap();
                say.send((id(h), id(other))).unwrap();
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_APP {
                    DispatchMessageW(&m);
                }
                DestroyWindow(h).unwrap();
                DestroyWindow(other).unwrap();
            });
            let (h, other) = hear.recv().unwrap();
            let wait = |what: &str, ok: &dyn Fn() -> bool| {
                let t = Instant::now();
                while !ok() {
                    assert!(t.elapsed() < Duration::from_secs(3), "{what}");
                    std::thread::sleep(5 * MS);
                }
            };
            let mut a = App::new(Run { trial: true, hands_off: true, screens: 1 }).unwrap();
            let playing = |a: &App| a.screens[0].playing();
            let settle = |a: &mut App| {
                let t = Instant::now();
                while a.waiting(Tick::Effects) || playing(a) > 0 {
                    assert!(t.elapsed() < Duration::from_secs(8), "it never ends");
                    a.effects_due_now();
                    let (st, m) = (&a.st, a.motion);
                    for s in &mut a.screens {
                        s.tick(Instant::now(), st, m);
                    }
                    std::thread::sleep(2 * MS);
                }
            };
            assert!(a.st.cfg.look.window_effect == WindowEffect::None && !wins::OPENED.load(Relaxed), "nothing is asked of Windows");
            if a.motion.reduced {
                a.motion.reduced = false;
            }
            for hide in [Hide::Never, Hide::Always] {
                a.set(|c| c.bar.hide = hide);
                a.look_around();
                a.aside();
                for &effect in WindowEffect::ALL {
                    a.set(|c| c.look.window_effect = effect);
                    a.motion.reduced = false;
                    a.listen_for_windows();
                    assert_eq!(wins::OPENED.load(Relaxed), effect != WindowEffect::None);
                    let none = effect == WindowEffect::None;
                    // Opening.
                    let _ = ShowWindow(hwnd(h), SW_HIDE);
                    a.windows();
                    a.fx.recent.clear();
                    // The window is faster than the glass, and has its effect all the same.
                    let waits = matches!(effect, WindowEffect::Mist | WindowEffect::Drop | WindowEffect::Blind | WindowEffect::Flight);
                    a.launching("app", true, None);
                    assert_eq!(playing(&a), waits as usize, "{effect:?}");
                    let _ = ShowWindow(hwnd(h), SW_SHOWNOACTIVATE);
                    let t = Instant::now();
                    a.opened(h, false);
                    let took = t.elapsed();
                    assert_eq!(playing(&a), !none as usize, "{effect:?}");
                    let beside = !none && effect != WindowEffect::Halo;
                    assert!(a.fx.follow.len() == beside as usize && a.fx.follow.iter().all(|f| f.behind), "{effect:?} goes in behind it");
                    a.opened(h, false);
                    assert!(playing(&a) <= 1, "once is enough");
                    println!("{hide:?} {effect:?}: opened in {:.2} ms", took.as_secs_f32() * 1000.0);
                    settle(&mut a);
                    // And the glass that is.
                    let _ = ShowWindow(hwnd(h), SW_HIDE);
                    a.windows();
                    a.fx.recent.clear();
                    a.launching("app", true, None);
                    std::thread::sleep(350 * MS);
                    let _ = ShowWindow(hwnd(h), SW_SHOWNOACTIVATE);
                    a.opened(h, false);
                    assert!(a.fx.follow.len() == beside as usize && a.fx.follow.iter().all(|f| f.behind != waits), "{effect:?} arrives");
                    settle(&mut a);
                    // Away and back.
                    let t = Instant::now();
                    a.put_away(h);
                    let took = t.elapsed();
                    assert_eq!(playing(&a) == 0, none, "{effect:?} away");
                    wait("it is minimised", &|| wins::minimized(h));
                    settle(&mut a);
                    let t = Instant::now();
                    a.bring(h);
                    // On a busy computer the picture may come too late, and then the window comes back without.
                    let (back, late) = (t.elapsed(), t.elapsed() > 150 * MS && playing(&a) == 0);
                    println!("  away {:.2} ms, back {:.2} ms, the window follows after {:?}", took.as_secs_f32() * 1000.0, back.as_secs_f32() * 1000.0, a.fx.coming.as_ref().map(|c| c.when - t));
                    assert_eq!(playing(&a) == 0, none || late, "{effect:?} back");
                    // Only a picture travelling from the bar needs a head start. Mist must restore immediately.
                    let travels = matches!(effect, WindowEffect::Drop | WindowEffect::Blind | WindowEffect::Flight | WindowEffect::Funnel);
                    assert_eq!(a.fx.coming.is_some(), travels && !late, "{effect:?}");
                    if !none {
                        settle(&mut a);
                    }
                    wait("it is back", &|| !wins::minimized(h));
                    assert!(a.fx.still.is_empty() && a.fx.coming.is_none() && a.fx.follow.is_empty());
                    // Here Windows brings it to the front in its own time, and would undo what comes next.
                    std::thread::sleep(200 * MS);
                    // Another window is asked for while this one is on its way.
                    a.put_away(h);
                    wait("it is minimised again", &|| wins::minimized(h));
                    a.bring(h);
                    a.finish_coming();
                    wait("it is back at once", &|| !wins::minimized(h));
                    settle(&mut a);
                    if !none {
                        // Somebody went to another one in the meantime: that one keeps its place.
                        std::thread::sleep(200 * MS);
                        a.put_away(h);
                        wait("it is minimised once more", &|| wins::minimized(h));
                        a.bring(h);
                        a.front_changed();
                        let flies = a.fx.coming.is_some();
                        if let Some(c) = &mut a.fx.coming {
                            assert_eq!(c.chosen, None, "nobody touched anything");
                            let _ = SetWindowPos(hwnd(other), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                            assert_eq!(wins::at(400, 300), other, "clicks go through our picture");
                            c.chosen = Some(other);
                        }
                        settle(&mut a);
                        wait("it is back behind the other", &|| !wins::minimized(h));
                        std::thread::sleep(200 * MS);
                        assert!(!flies || wins::at(400, 300) == other, "{effect:?}");
                    }
                }
            }
            // An app that never shows a window gets its glass back.
            a.set(|c| c.look.window_effect = WindowEffect::Drop);
            a.motion.reduced = false;
            a.launching("nobody", true, None);
            assert_eq!(playing(&a), 1);
            settle(&mut a);
            // A game or a battery that runs low: nothing at all.
            a.game = true;
            a.launching("nobody", true, None);
            a.put_away(h);
            assert_eq!(playing(&a), 0);
            a.game = false;
            wait("minimised in a game as well", &|| wins::minimized(h));
            a.bring(h);
            a.end_effects();
            assert!(a.fx.still.is_empty() && !wins::OPENED.load(Relaxed));
            wait("nobody is left in the bar", &|| !wins::minimized(h));
            a.save();
            assert!(!store::load::<Places>(&home.join("places.json")).is_empty(), "places are kept for the next time");
            let _ = PostMessageW(Some(hwnd(h)), WM_APP, Default::default(), Default::default());
            program.join().unwrap();
        })
        .join()
        .unwrap();
    }
}
