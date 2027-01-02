//! One screen: its two windows, the islands and whatever is open above them.
mod sheet;
use crate::clips::Flight;
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassStyle, Layer, Passage, Shape, Stage, Thumbs};
use smooth_core::config::{Edge, Island};
use smooth_core::desktops::Command;
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Spring};
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// How many of them may play at the same time.
const PASSAGES: usize = 3;
/// The size of an icon on the bar, as good as.
const ICON: f32 = 44.0;

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

impl Panel {
    pub fn dismiss_on_blur(&self, monitor: isize, soft: bool, overview: bool) -> bool {
        // Settings and Alt+Tab can stay up without the keyboard. Win+Tab needs it.
        // The emojis never had it.
        self.monitor == monitor && (overview || !soft && !in_the_middle(&self.what) && self.what != What::Emoji)
    }
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, w: &What) -> Option<Island> {
    if st.cfg.bar.floating_panels {
        None
    } else {
        panel_owner(w)
    }
}

/// The island that normally expands, even when the panel is set to float.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        What::Home | What::Start | What::Code | What::Clips | What::Emoji | What::Shot | What::Update => Some(Island::Pill),
        What::Quick(_) => Some(Island::Status),
        _ => None,
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher)
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only the pill, because it has something to say.
    Pill,
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    pub news: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news => Side::Pill,
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::Pill => i == Island::Pill,
            Side::Panel | Side::Gone => false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    /// An island under the pointer while it is being dragged, and the pointer's place.
    pub held: Option<(Island, f32)>,
    pub cargo: Option<Cargo>,
    pub drop_bar: Option<Panel>,
    /// A window of another program is dragged to an edge of this screen, and would get this part of the desktop.
    pub edge: Option<(isize, Rect)>,
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    Toast,
    Sheet,
    Pop,
    Bar(Island),
}

/// The part of the settings that reaches over from another screen: glass of its own, with a live picture of what is
/// painted there.
struct Guest {
    glass: Glass,
    /// What it shows, and how large that is painted.
    of: ContainerVisual,
    scale: f32,
    /// All of it, in pixels of this screen.
    rect: Rect,
    radius: f32,
}

struct Leaving {
    surface: Surface,
    carrier: Option<Carrier>,
    until: Option<Instant>,
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    pub input_bounds: (i32, i32, i32, i32),
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// What plays above the windows of programs, the islands, and what opens above them.
    effects: ContainerVisual,
    bars: ContainerVisual,
    panels: ContainerVisual,
    passages: Vec<(u32, Passage)>,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    pub(crate) thumbs: Thumbs,
    thumbs_at: Option<Instant>,
    thumbs_for: Vec<(isize, Rect)>,
    strip: Option<Strip>,
    strip_at: Option<Instant>,
    pub bar: Vec<(Island, Surface)>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    sheet: Option<Surface>,
    pub(crate) resume_settings: Option<f32>,
    /// How far from the middle somebody moved the settings. Until Shellite ends or the screens change.
    aside: (f32, f32),
    /// They have just been opened, so their other part comes the same way.
    opened: bool,
    guest: Option<Guest>,
    guests_gone: Vec<Glass>,
    menu: Option<Surface>,
    tip: Option<Surface>,
    /// A notification at the top centre, dropping down like a notch.
    toast: Option<(Surface, Carrier)>,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<Leaving>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot can own the pill. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    hide_at: Option<Instant>,
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (effects, bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal.accent;
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&effects)?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            input,
            input_bounds: (0, 0, 1, 1),
            gfx: gfx.clone(),
            _target: target,
            effects,
            passages: vec![],
            bars,
            panels,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st))?,
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            thumbs_at: None,
            thumbs_for: vec![],
            strip: None,
            strip_at: None,
            bar: vec![],
            carriers: vec![],
            pop: None,
            sheet: None,
            resume_settings: None,
            aside: (0.0, 0.0),
            opened: false,
            guest: None,
            guests_gone: vec![],
            menu: None,
            tip: None,
            toast: None,
            cargo: None,
            target: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: Side::Here,
            alone: false,
            unseen: false,
            kept_off: false,
            hide_at: None,
        };
        win::visible(show, true);
        win::visible(input, true);
        Ok(o)
    }
    fn shadow(st: &State) -> f32 {
        if st.pal.dark {
            1.0
        } else {
            0.55
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }
    /// Pixels of the desktop as units of the interface on this screen.
    pub fn desktop_point(&self, sx: i32, sy: i32) -> (f32, f32) {
        self.point(sx - self.m.x, sy - self.m.y)
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>) -> Result<()> {
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                Backdrop::Wallpaper(brush)
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st))?;
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.toast.as_mut().map(|t| &mut t.0))
            .chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            s.redo(&cx, &self.style)?;
        }
        self.target = None;
        // It is made again with the next refresh.
        self.leave_guest(st, Duration::ZERO)?;
        Ok(())
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.strip = None;
            self.strip_at = None;
            return;
        }
        let height = (layout::STRIP * self.scale).round() as i32;
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, st.cfg.bar.edge == Edge::Top, height);
        self.strip_at = Some(Instant::now());
    }
    /// Re-apply the reserved strip if Explorer dropped it from this screen's work area.
    pub fn check_strip(&mut self, st: &State) {
        if self.strip.is_none() || self.strip_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let height = (layout::STRIP * self.scale).round() as i32;
        let top = st.cfg.bar.edge == Edge::Top;
        if smooth_platform::taskbar::work_area(self.m.id).is_some_and(|w| smooth_platform::taskbar::strip_uncovered(w, &self.m, top, height)) {
            self.reserve(st, true);
        }
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let r = smooth_platform::taskbar::strip_rect(&self.m, st.cfg.bar.edge == Edge::Top, (layout::STRIP * self.scale).round() as i32);
        (r.left, r.top, r.right, r.bottom)
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
        self.strip_at = None;
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.drop_bar).or_else(|| mine(&shown.picker)).or_else(|| mine(&shown.tip)));
        let grown = panel.as_ref().and_then(|p| Some((grows_from(st, &p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        let mut places = layout::islands(st, &sh, &mut self.ctx, grown);
        // Adding a pin changes the width of the whole bar. Keep the switches under the pointer.
        if matches!(panel.as_ref().map(|p| &p.what), Some(What::Quick(Quick::Tray))) {
            let old = self.surface(Slot::Bar(Island::Status)).filter(|s| s.what == What::Quick(Quick::Tray));
            if let (Some(old), Some((_, new))) = (old, places.iter().find(|p| p.0 == Island::Status)) {
                let dx = old.rect.x - new.x;
                places.retain_mut(|(i, r)| {
                    r.x += dx;
                    *i == Island::Status || (r.x >= layout::MARGIN && r.right() <= self.ctx.w - layout::MARGIN)
                });
            }
        }
        if self.alone {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1.x = ((self.ctx.w - p.1.w) / 2.0).round();
            }
        }
        if let Some((i, x)) = shown.held {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                p.1.x = x - p.1.w / 2.0;
            }
        }
        let bottom = st.cfg.bar.edge == Edge::Bottom;
        let edge = if bottom { (0.5, 1.0) } else { (0.5, 0.0) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        let unseen = std::mem::take(&mut self.unseen);

        let mut old = std::mem::take(&mut self.bar);
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = shown.held.is_some_and(|h| h.0 == *i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    // Growing swings a little, going back does not.
                    let spring = match panel {
                        _ if held || unseen => None,
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    s.update(&cx, &what, *r, dirty, spring)?;
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps {
                        s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    if first || !self.side.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        for (i, s) in old {
            s.glass.pop_out(motion.popover())?;
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            self.leaving.push(Leaving { surface: s, carrier: c, until: None });
        }

        if first {
            self.carry(st, motion, None, |i| self.side.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let aside = self.aside;
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                What::Performance(i) | What::Widget(i) if i.metric() => {
                    let owner = st.cfg.bar.leader(*i);
                    let from = places.iter().find(|(kind, _)| *kind == owner).map_or(p.from, |(_, r)| *r);
                    layout::above(st, cx.ctx, from, s, 10.)
                }
                What::Arrange(pick) => pick.rect(cx.ctx, s, p.from),
                What::Settings(_) => layout::middle(cx.ctx, s).offset(aside.0, aside.1),
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                What::Menu(_) => layout::at(st, cx.ctx, p.from.x, p.from.y, s),
                // Magnified apps reach above the bar.
                What::Tip(_) => layout::above(st, cx.ctx, p.from, s, if apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 19.0 } else { 9.0 }),
                w if st.cfg.bar.floating_panels && panel_owner(w).is_some() => layout::popover(st, cx.ctx, p.from, s),
                _ => layout::above(st, cx.ctx, p.from, s, 10.0),
            }
        };
        let slots = [(&mut self.pop, floating(&panel, false), edge), (&mut self.sheet, floating(&panel, true), (0.5, 0.5)), (&mut self.menu, menu, (0.0, 0.0)), (&mut self.tip, tip, edge)];
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let r = rect_of(&p);
                    if matches!(s.what, What::Arrange(_)) || matches!(p.what, What::Arrange(_)) {
                        s.glass.set_notch(crate::arrange::ear(&p.what, self.scale))?;
                    }
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    // From one app to the next the pointer is waiting for the pictures.
                    let quick = s.what == p.what || matches!((&s.what, &p.what), (What::Windows(_), What::Windows(_)));
                    s.update(&cx, &p.what, r, dirty, if jump { None } else { motion.follow().filter(|_| quick).or(motion.panel()) })?;
                }
                (None, Some(p)) => {
                    let r = rect_of(&p);
                    let mut s = Surface::new(&cx, &self.style, size, &p.what, r, anchor)?;
                    if matches!(p.what, What::Arrange(_)) {
                        s.glass.set_notch(crate::arrange::ear(&p.what, self.scale))?;
                    }
                    if matches!(p.what, What::Settings(_)) {
                        if let Some(at) = self.resume_settings.take() {
                            s.scroll_to(&cx, at)?;
                        }
                    }
                    self.opened |= matches!(p.what, What::Settings(_));
                    self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        _ if anchor == (0.5, 0.5) => (r.cx(), r.cy()),
                        _ => (p.from.cx(), if bottom { r.bottom() } else { r.y }),
                    };
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.6) } else { motion.popover() };
                    s.glass.pop_in((at.0 * self.scale, at.1 * self.scale), time)?;
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    if matches!(s.what, What::Settings(_)) {
                        s.glass.centre()?;
                    }
                    s.glass.pop_out(motion.popover().mul_f32(0.8))?;
                    self.leaving.push(Leaving { surface: s, carrier: None, until: None });
                }
                (None, None) => {}
            }
        }
        let want_toast = !self.kept_off && st.has_toast();
        let bar_at_top = self.side == Side::Here || self.side == Side::Pill;
        let attached = layout::toast_attached(st, bar_at_top);
        let ear = if attached { views::bar::TOAST_EAR * self.scale } else { 0.0 };
        match (self.toast.as_mut(), want_toast) {
            (Some((s, _)), true) => {
                let r = layout::toast(st, cx.ctx, views::size(st, &sh, cx.ctx, &What::Toast), bar_at_top);
                s.glass.set_notch(ear)?;
                s.update(&cx, &What::Toast, r, dirty, motion.panel())?;
            }
            (None, true) => {
                let r = layout::toast(st, cx.ctx, views::size(st, &sh, cx.ctx, &What::Toast), bar_at_top);
                let s = Surface::new(&cx, &self.style, size, &What::Toast, r, (0.5, 0.0))?;
                s.glass.set_notch(ear)?;
                let c = Carrier::new(&self.gfx, &s.glass)?;
                match &self.menu {
                    Some(m) => self.panels.Children()?.InsertBelow(&c.visual, &m.glass.root)?,
                    None => self.panels.Children()?.InsertAtTop(&c.visual)?,
                }
                s.glass.show()?;
                c.stow()?;
                if attached {
                    c.enter_drop(-8.0 * self.scale, motion.emerge(1.0), motion.emerge(0.6), motion.content_out())?;
                } else {
                    let dy = -(r.bottom() + 24.0) * self.scale;
                    c.enter(Away { x: 0.0, y: dy, scale: 0.62 }, motion.emerge(1.0), Duration::ZERO, motion.content_out())?;
                }
                self.toast = Some((s, c));
            }
            (Some(_), false) => {
                let (s, c) = self.toast.take().unwrap();
                let out = motion.popover();
                if out.is_zero() {
                    let _ = self.panels.Children().and_then(|k| k.Remove(&c.visual));
                } else {
                    if s.rect.y <= 0.5 {
                        c.leave_drop(-8.0 * self.scale, motion.sink(), out)?;
                    } else {
                        let dy = -(s.rect.bottom() + 24.0) * self.scale;
                        c.leave(Away { x: 0.0, y: dy, scale: 0.68 }, motion.sink(), Duration::ZERO, out)?;
                    }
                    self.leaving.push(Leaving { surface: s, carrier: Some(c), until: Some(Instant::now() + out + Duration::from_millis(60)) });
                }
            }
            (None, false) => {}
        }
        self.haul(st, motion, shown.cargo.as_ref(), shown.edge, dirty)?;
        if self.cargo.is_none() {
            self.pictures(motion);
        }
        self.mask(st);
        Ok(())
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, edge: Option<(isize, Rect)>, dirty: u32) -> Result<()> {
        if cargo.is_none() && edge.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0))?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push(Leaving { surface: s, carrier: None, until: None });
                self.thumbs.clear();
                self.thumbs_for.clear();
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            self.thumbs_at = None;
            self.thumbs_for.clear();
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }

        let k = self.scale;
        let to = edge.or_else(|| cargo.and_then(|c| c.to).map(|l| (l.monitor, l.seen))).filter(|l| l.0 == self.m.id).map(|l| l.1.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let r = if st.cfg.bar.edge == Edge::Bottom { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// Drop the thumbnail composition device after a display or graphics reset and refresh any open preview.
    pub fn recover_thumbs(&mut self) {
        self.end_passages();
        self.thumbs.recover();
        self.thumbs_for.clear();
        let list = self.wanted_pictures();
        if list.is_empty() {
            self.thumbs_at = None;
        } else {
            self.thumbs_for = list;
            self.thumbs_at = Some(Instant::now());
        }
    }
    /// Rebuild thumbnails only when their composition device has been lost.
    pub fn check_thumbs(&mut self) {
        if !self.thumbs.healthy() {
            self.recover_thumbs();
        }
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand. They
    /// cannot travel with it: they go when it sets out, and come when it is there.
    fn pictures(&mut self, motion: Motion) {
        let list = self.wanted_pictures();
        let now = Instant::now();
        let there = self.pop.as_ref().map_or(Duration::ZERO, |s| s.glass.left(now));
        let delay = if self.sheet.is_some() { motion.content_out() / 2 } else { motion.popover().max(there) };
        match plan_thumbs(&list, self.thumbs.shows(&list), self.thumbs_at, &self.thumbs_for, now, delay) {
            ThumbPlan::Clear => {
                self.thumbs.clear();
                self.thumbs_at = None;
                self.thumbs_for.clear();
            }
            ThumbPlan::Shown => {
                self.thumbs_at = None;
                self.thumbs_for.clear();
            }
            ThumbPlan::Keep => {}
            ThumbPlan::Wait(at) => {
                if !self.thumbs.any(&list) {
                    // The windows of another app, whose panel this was a moment ago.
                    self.thumbs.clear();
                }
                self.thumbs_for = list;
                self.thumbs_at = Some(at);
            }
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        // DWM draws above our entire composition tree, including context menus.
        let menu = self.menu.as_ref().map(|m| m.rect);
        [&self.sheet, &self.pop, &self.cargo]
            .into_iter()
            .flatten()
            .flat_map(|s| {
                s.page.out.thumbs.iter().filter_map(move |(h, r)| {
                    let r = r.offset(s.rect.x, s.rect.y);
                    let covered = menu.is_some_and(|m| r.x < m.right() && m.x < r.right() && r.y < m.bottom() && m.y < r.bottom());
                    (!covered).then(|| (*h, px(r, k)))
                })
            })
            .collect()
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.side != Side::Here && !self.kept_off {
            // A thread at the edge brings the bar back.
            let strip = (2.0 * k).round().max(2.0) as i32;
            let y = if st.cfg.bar.edge == Edge::Bottom { self.m.h - strip } else { 0 };
            v.push((0, y, self.m.w, y + strip, 0));
        }
        let resting: Vec<Rect> = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| self.to_the_edge(st, b.0, b.1.rect)).collect();
        for r in resting {
            let r = px(r, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain(self.toast.as_ref().map(|t| &t.0)).chain([&self.pop, &self.sheet, &self.menu].into_iter().flatten()) {
            let r = px(s.rect, k);
            let q = if s.what == What::Toast && s.rect.y <= 0.5 { 0 } else { (views::radius(&s.what, s.rect.h) * k) as i32 };
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, q));
        }
        if let Some(g) = &self.guest {
            let r = g.rect;
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, g.radius as i32));
        }
        if v != self.region {
            let bounds = smooth_core::layout::input_bounds(&v, self.m.w, self.m.h);
            if bounds != self.input_bounds {
                win::place(self.input, self.m.x + bounds.0, self.m.y + bounds.1, bounds.2, bounds.3);
                self.input_bounds = bounds;
            }
            win::region(self.input, (bounds.0, bounds.1), &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar. The button for the
    /// desktop has all of its corner.
    fn to_the_edge(&self, st: &State, i: Island, r: Rect) -> Rect {
        let corner = i == Island::ShowDesktop && r.right() > self.ctx.w - layout::MARGIN - 1.0;
        let r = if corner { rect(r.x, r.y, self.ctx.w - r.x, r.h) } else { r };
        match st.cfg.bar.edge {
            Edge::Bottom => rect(r.x, r.cy(), r.w, self.ctx.h - r.cy()),
            Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        if let Some((s, _)) = &mut self.toast {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Toast);
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Toast => self.toast.as_ref().map(|t| &t.0),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Toast => self.toast.as_mut().map(|t| &mut t.0),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        Some(f(&cx, surface))
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        let slots = [Slot::Menu, Slot::Toast, Slot::Sheet, Slot::Pop];
        // An open panel covers its neighbours.
        let bar = |island| self.bar.iter().filter(move |b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_)) == island).map(|b| Slot::Bar(b.0));
        slots.into_iter().chain(bar(false)).chain(bar(true)).find_map(|s| {
            if s == Slot::Sheet && self.guest.as_ref().is_some_and(|g| g.rect.contains(x * self.scale, y * self.scale)) {
                return Some((s, None));
            }
            let f = self.surface(s)?;
            let below = || {
                let What::Island(i) = f.what else { return None };
                self.to_the_edge(st, i, f.rect).contains(x, y).then(|| ((x - f.rect.x).min(f.rect.w - 1.0), f.rect.h / 2.0))
            };
            let (lx, ly) = f.local(x, y).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    /// Dropping on a tile's close button still moves the window to that desktop.
    /// Only the create button can target the position past the last desktop.
    pub fn desktop_target(&self, st: &State, x: f32, y: f32) -> Option<usize> {
        let view = st.overview.as_ref()?;
        let (Slot::Sheet, Some(place)) = self.hit(st, x, y)? else { return None };
        match self.spot(Slot::Sheet, place)?.0.act {
            Act::Workspace(Command::Select(i) | Command::CloseAt(i)) if i != view.drag.as_ref().map_or(view.current, |d| view.source(d.window)) && i < view.groups.len() => Some(i),
            Act::Workspace(Command::Create) => Some(view.groups.len()),
            _ => None,
        }
    }

    pub fn overview_menu_anchor(&self, window: isize) -> Option<Rect> {
        let sheet = self.sheet.as_ref()?;
        let button = sheet.page.out.spots.iter().find(|s| matches!(s.act, Act::Open(What::Menu(Menu::MoveWindow(h, _))) if h == window))?;
        Some(button.r.offset(sheet.rect.x, sheet.rect.y))
    }

    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_wave())
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.ctx.w / 2.0);
        let dy = if st.cfg.bar.edge == Edge::Bottom { 76.0 } else { -76.0 } * self.scale;
        // The pill alone comes out from below itself.
        let far = |r: Rect| if self.alone { 0.0 } else { (r.x - x).max(x - r.right()).max(0.0) };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let f = far(s.rect);
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let _ = if on {
                let after = motion.wave(f - first);
                if i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                let near = (1.0 - f / 600.0).max(0.0);
                c.enter(Away { x: pull, y: dy, scale: 0.66 - 0.36 * near }, motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                c.leave(Away { x: pull * 0.6, y: dy, scale: 0.72 }, motion.sink(), after, motion.popover())
            };
        }
        longest + motion.popover()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        if side.shows(Island::Pill) {
            let alone = side == Side::Pill;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            self.alone = alone;
        }
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i)));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            let playing = self.passages.iter().map(|p| p.1.until()).max();
            self.hide_at = playing.max(Some(Instant::now() + time + Duration::from_millis(60)));
            if !self.kept_off {
                win::raise(self.input);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there.
    pub fn keep_off(&mut self, st: &State, on: bool) -> bool {
        let changed = std::mem::replace(&mut self.kept_off, on) != on;
        if changed {
            self.mask(st);
        }
        changed
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, st: &State, motion: Motion, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side == Side::Here {
            return;
        }
        if self.side == Side::Gone {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let _ = self.touch.at(x * self.scale, if st.cfg.bar.edge == Edge::Bottom { self.m.h as f32 } else { 0.0 }, time);
    }
    /// An island rises to meet the pointer.
    pub fn lift(&self, st: &State, i: Island, up: bool, motion: Motion) {
        let Some(s) = self.surface(Slot::Bar(i)).filter(|s| i != Island::Apps && (!up || matches!(s.what, What::Island(_)))) else { return };
        let dy = if st.cfg.bar.edge == Edge::Bottom { -3.0 } else { 3.0 } * self.scale;
        let _ = s.glass.lift(if up && !motion.reduced { dy.round() } else { 0.0 }, motion.follow());
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something of the stash hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, b: &Bitmap, size: (f32, f32), at: (i32, i32), lean: f32) -> Result<()> {
        let k = self.scale;
        if self.held.is_none() {
            if !self.touches(size, at) {
                return Ok(());
            }
            let (w, h) = ((size.0 * k).round(), (size.1 * k).round());
            // By its lower part, so that the place it goes to can be seen.
            let v = Held::new(&self.gfx, b, (w, h), (w / 2.0, h * 0.86), k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_ref().unwrap();
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(lean, motion.swing())
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into the pill. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        if st.pill() != Pill::Shot {
            return None;
        }
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let pill = self.surface(Slot::Bar(Island::Pill)).filter(|s| !time.is_zero() && self.side.shows(Island::Pill) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st)?.offset(pill.x, pill.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
    }

    // Windows of programs that open, go and come back.

    /// Let something play above the windows, or (`above`) above our own panels too. Returns whether it does.
    pub fn play(&mut self, st: &State, motion: Motion, ticket: u32, above: bool, make: impl FnOnce(&Stage, &mut Thumbs) -> Result<Option<Passage>>) -> bool {
        // More at once is only confusing.
        while self.passages.len() >= PASSAGES {
            self.passages.remove(0).1.end(&mut self.thumbs);
        }
        let stage = stage(&self.gfx, &self.style, st, motion, &self.m, self.scale);
        let Ok(Some(p)) = make(&stage, &mut self.thumbs) else { return false };
        let host = if above { &self.panels } else { &self.effects };
        if host.Children().and_then(|c| c.InsertAtTop(&p.root)).is_err() {
            p.end(&mut self.thumbs);
            return false;
        }
        let until = p.until();
        self.passages.push((ticket, p));
        self.stay(until);
        true
    }
    /// Making the picture can itself take longer than its lifetime under load. Never leave a window
    /// waiting for a picture that will already be gone when it comes back.
    pub fn keep_through(&mut self, ticket: u32, when: Instant) -> bool {
        let Some(i) = self.passages.iter().position(|p| p.0 == ticket) else { return false };
        if self.passages[i].1.until() > when {
            return true;
        }
        self.passages.remove(i).1.end(&mut self.thumbs);
        false
    }
    /// Tell one that is playing how it ends. `false` if it is over.
    pub fn steer(&mut self, st: &State, motion: Motion, ticket: u32, f: impl FnOnce(&mut Passage, &Stage) -> Result<()>) -> bool {
        let Some((_, p)) = self.passages.iter_mut().find(|p| p.0 == ticket) else { return false };
        let stage = stage(&self.gfx, &self.style, st, motion, &self.m, self.scale);
        let ok = f(p, &stage).is_ok();
        let until = p.until();
        self.stay(until);
        ok
    }
    /// Be on the screen until then, even if the bar is not.
    fn stay(&mut self, until: Instant) {
        if self.side != Side::Gone {
            return win::raise(self.show);
        }
        let until = self.hide_at.map_or(until, |t| t.max(until));
        self.wake();
        self.hide_at = Some(until);
    }
    pub fn plays(&self, ticket: u32) -> bool {
        self.passages.iter().any(|p| p.0 == ticket)
    }
    pub fn discard_passage(&mut self, ticket: u32) {
        if let Some(i) = self.passages.iter().position(|p| p.0 == ticket) {
            self.passages.remove(i).1.end(&mut self.thumbs);
        }
    }
    pub fn end_passages(&mut self) {
        for (_, p) in std::mem::take(&mut self.passages) {
            p.end(&mut self.thumbs);
        }
    }
    #[cfg(test)]
    pub fn playing(&self) -> usize {
        self.passages.len()
    }
    /// Where the icon of an app is, in pixels. Without one, the middle of the apps or of the edge has to do.
    pub fn icon(&self, st: &State, id: Option<&str>) -> Rect {
        let k = self.scale;
        if self.side.shows(Island::Apps) {
            if let Some(s) = self.surface(Slot::Bar(Island::Apps)) {
                if let Some(r) = id.and_then(|id| s.page.sprite(id)) {
                    return px(r.offset(s.rect.x, s.rect.y), k);
                }
                return px(s.rect.center(ICON, ICON), k);
            }
        }
        let y = if st.cfg.bar.edge == Edge::Bottom { self.ctx.h - ICON / 2.0 } else { -ICON / 2.0 };
        px(rect((self.ctx.w - ICON) / 2.0, y, ICON, ICON), k)
    }
    /// Where the settings are held, when that is a part to move them by.
    pub fn grip(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let s = self.sheet.as_ref().filter(|s| matches!(s.what, What::Settings(_)))?;
        let at = (x - s.rect.x, y - s.rect.y);
        (0.0..views::settings::HEAD).contains(&at.1).then_some(at)
    }

    /// The panel in the middle of the screen, in pixels.
    pub fn sheet(&self) -> Option<Rect> {
        Some(px(self.sheet.as_ref()?.rect, self.scale))
    }

    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant, st: &State, motion: Motion) -> Option<Instant> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        for s in self
            .bar
            .iter_mut()
            .map(|b| &mut b.1)
            .chain(self.toast.as_mut().map(|t| &mut t.0))
            .chain([&mut self.pop, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.cargo].into_iter().flatten())
        {
            soon(s.tick(now));
            soon(s.finish_glyphs(&cx, now));
        }
        self.leaving.retain_mut(|l| {
            let t = l.surface.tick(now);
            soon(t);
            soon(l.until.filter(|u| *u > now));
            // A surface on its way out lives until its glass or carrier has finished leaving.
            let keep = l.surface.glass.leaving() || l.until.is_some_and(|u| now < u);
            if !keep {
                let visual: Option<Visual> = match &l.carrier {
                    Some(c) => c.visual.cast().ok(),
                    None => l.surface.glass.root.cast().ok(),
                };
                if let Some(v) = visual {
                    if let Ok(parent) = v.Parent() {
                        let _ = parent.Children().and_then(|k| k.Remove(&v));
                    }
                }
            }
            keep
        });
        if self.thumbs_at.is_some_and(|t| now >= t) {
            self.thumbs_at = None;
            self.thumbs_for.clear();
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale);
        }
        soon(self.thumbs_at);
        let panels = &self.panels;
        self.guests_gone.retain(|g| {
            soon(g.tick(now).ok().flatten());
            if !g.leaving() {
                let _ = panels.Children().and_then(|c| c.Remove(&g.root));
            }
            g.leaving()
        });
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        while let Some(i) = self.passages.iter().position(|p| p.1.until() <= now) {
            self.passages.remove(i).1.end(&mut self.thumbs);
        }
        soon(self.passages.iter().map(|p| p.1.until()).min());
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            win::visible(self.show, false);
        }
        soon(self.hide_at);
        next
    }
    pub fn raise(&self) {
        if self.side != Side::Gone {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.kept_off {
            win::raise(self.input);
        }
    }
}

fn stage<'a>(gfx: &'a Rc<Gfx>, style: &'a GlassStyle, st: &'a State, motion: Motion, m: &Monitor, scale: f32) -> Stage<'a> {
    Stage { gfx, style, pal: &st.pal, motion, size: (m.w as f32, m.h as f32), scale, top: st.cfg.bar.edge == Edge::Top, solid: None }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.end_passages();
        self.thumbs.clear();
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

#[derive(Debug, PartialEq)]
enum ThumbPlan {
    Clear,
    Shown,
    Keep,
    Wait(Instant),
}

/// Decide whether live window previews need a new reveal timer. Repeated refreshes while a popover
/// is still opening must keep the first deadline instead of pushing it forward indefinitely.
fn plan_thumbs(list: &[(isize, Rect)], shown: bool, pending_at: Option<Instant>, pending_for: &[(isize, Rect)], now: Instant, delay: Duration) -> ThumbPlan {
    if list.is_empty() {
        return ThumbPlan::Clear;
    }
    if shown {
        return ThumbPlan::Shown;
    }
    if pending_at.is_some() && pending_for == list {
        return ThumbPlan::Keep;
    }
    ThumbPlan::Wait(now + delay)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Once for all tests, which share the process.
    fn classes() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| win::register().unwrap());
    }

    #[test]
    fn overview_only_closes_when_its_own_screen_loses_focus() {
        let panel = Panel { what: What::Switcher, monitor: 2, from: Rect::default() };
        assert!(!panel.dismiss_on_blur(1, false, true));
        assert!(panel.dismiss_on_blur(2, false, true));
        assert!(!panel.dismiss_on_blur(2, false, false)); // Alt+Tab
    }

    #[test]
    fn overview_on_private_desktop_with_mixed_dpi() {
        use smooth_platform::util::{hwnd as handle, id};
        use windows::Win32::Foundation::{GENERIC_ALL, LPARAM};
        use windows::Win32::System::StationsAndDesktops::*;
        use windows::Win32::System::WinRT::*;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
        use windows::Win32::UI::WindowsAndMessaging::*;

        // A fresh thread must join the private desktop before creating any windows.
        let desk = std::thread::spawn(|| unsafe {
            let name = HSTRING::from(format!("ShelliteOverview-{}", std::process::id()));
            let desk = CreateDesktopW(&name, None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            assert!(GetShellWindow().is_invalid());
            let _queue =
                CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })
                    .unwrap();
            classes();
            let gfx = Gfx::new().unwrap();
            let source = CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!("Test"), WS_OVERLAPPEDWINDOW, 0, 0, 400, 300, None, None, None, None).unwrap();
            let hwnd = id(source);
            win::visible(hwnd, true);
            let look = smooth_platform::util::SystemLook { dark: true, transparency: false, animations: false, h24: true, language: "en", accent: None };
            let mut st = State::new(Default::default(), look);
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Test".into(), aumid: String::new(), exe: String::new(), pid: std::process::id(), minimized: false, monitor: 1 });
            st.switch.push(hwnd);
            st.overview = Some(Overview { groups: vec![vec![], vec![]], ..Default::default() });
            let motion = Motion { reduced: true, ..Default::default() };
            let primary = Monitor { id: 1, name: "Primary".into(), x: 0, y: 0, w: 1280, h: 720, scale: 1.0, primary: true };
            let left = Monitor { id: 2, name: "Left".into(), x: -1440, y: -120, w: 1440, h: 1080, scale: 1.5, primary: false };
            let mut shown = Shown { panel: Some(Panel { what: What::Switcher, monitor: left.id, from: Rect::default() }), ..Default::default() };
            {
                let mut other = Overlay::new(&gfx, &st, &primary).unwrap();
                other.refresh(&st, motion, &shown, views::topic::ALL).unwrap();
                assert!(other.sheet.is_none() && other.wanted_pictures().is_empty());
                let m = left;
                let mut screen = Overlay::new(&gfx, &st, &m).unwrap();
                screen.refresh(&st, motion, &shown, views::topic::ALL).unwrap();
                // SetFocus stays on this thread. The normal foreground helper sends input.
                for input in [other.input, screen.input] {
                    win::visible(input, true);
                    let _ = SetFocus(Some(handle(input)));
                    assert_eq!(GetFocus(), handle(input));
                }
                let events: Vec<_> = std::iter::from_fn(win::next).collect();
                assert!(events.contains(&win::Ev::Active(other.input, false)));
                assert!(events.contains(&win::Ev::Active(screen.input, true)));
                let pictures = screen.wanted_pictures();
                assert_eq!(pictures.len(), 1);
                screen.tick(Instant::now(), &st, motion);
                assert!(screen.thumbs.any(&pictures));
                let point = |r: Rect| screen.desktop_point(m.x + r.cx().round() as i32, m.y + r.cy().round() as i32);
                let hit = |r: Rect| {
                    let (x, y) = point(r);
                    let (Slot::Sheet, Some(place)) = screen.hit(&st, x, y).unwrap() else { panic!("missed sheet") };
                    screen.spot(Slot::Sheet, place).unwrap().0.act.clone()
                };
                assert!(matches!(hit(pictures[0].1), Act::Window(h) if h == hwnd));
                let sheet = screen.sheet.as_ref().unwrap();
                let mut targets = vec![];
                for spot in &sheet.page.out.spots {
                    if let Act::Workspace(command) = spot.act {
                        let r = px(spot.r.offset(sheet.rect.x, sheet.rect.y), screen.scale);
                        assert!(matches!(hit(r), Act::Workspace(c) if c == command));
                        let (x, y) = point(r);
                        targets.push((command, screen.desktop_target(&st, x, y)));
                    }
                }
                assert_eq!(targets, [(Command::Select(0), None), (Command::CloseAt(0), None), (Command::Select(1), Some(1)), (Command::CloseAt(1), Some(1)), (Command::Create, Some(2)),]);
                // A captured move over the primary screen still arrives at the left input window.
                win::capture(Some(screen.input));
                assert!(win::captured());
                let dx = 30 - m.x - screen.input_bounds.0;
                let dy = 50 - m.y - screen.input_bounds.1;
                SendMessageW(handle(screen.input), WM_MOUSEMOVE, None, Some(LPARAM(((dy << 16) | dx) as isize)));
                assert_eq!(win::next(), Some(win::Ev::Move(screen.input, 30, 50)));
                let (x, y) = screen.desktop_point(30, 50);
                assert_eq!(screen.desktop_target(&st, x, y), None);
                SendMessageW(handle(screen.input), WM_CANCELMODE, None, None);
                assert!(!win::captured());
                assert!(std::iter::from_fn(win::next).any(|e| e == win::Ev::Lost));
                let at = screen.overview_menu_anchor(hwnd).unwrap();
                assert!(matches!(hit(px(at, screen.scale)), Act::Open(What::Menu(Menu::MoveWindow(h, 0))) if h == hwnd));
                shown.menu = Some(Panel { what: What::Menu(Menu::MoveWindow(hwnd, 0)), monitor: m.id, from: rect(at.cx(), at.bottom(), 0.0, 0.0) });
                screen.refresh(&st, motion, &shown, views::topic::VIEW).unwrap();
                assert!(!screen.thumbs.any(&pictures));
                assert!(screen.menu.as_ref().unwrap().page.out.spots.iter().any(|s| matches!(s.act, Act::Workspace(Command::Move(h, 1)) if h == hwnd)));
                shown.menu = None;
                screen.refresh(&st, motion, &shown, views::topic::VIEW).unwrap();
                screen.tick(Instant::now(), &st, motion);
                assert!(screen.thumbs.any(&pictures));
                crate::uia::check_overview(&screen, &st, "Test");
                let away = AwayWindow { desktop: 1, pid: 1, title: "Test".into(), app: "test".into() };
                let label = away.label();
                st.overview.as_mut().unwrap().away.insert(-1, away);
                st.switch.push(-1);
                st.selected = 1;
                screen.refresh(&st, motion, &shown, views::topic::VIEW).unwrap();
                crate::uia::check_overview(&screen, &st, &label);
                screen.refresh(&st, motion, &Shown::default(), views::topic::VIEW).unwrap();
                assert!(!screen.thumbs.any(&pictures) && screen.thumbs_at.is_none());
            }
            win::destroy(hwnd);
            desk.0 as usize
        })
        .join()
        .unwrap();
        // Animations of Windows can hold it a little longer. It goes with this process.
        let _ = unsafe { CloseDesktop(HDESK(desk as _)) };
    }

    #[test]
    fn windows_open_and_go_on_a_private_desktop() {
        use smooth_platform::util::id;
        use smooth_platform::wins;
        use windows::Win32::Foundation::GENERIC_ALL;
        use windows::Win32::System::StationsAndDesktops::*;
        use windows::Win32::System::WinRT::*;
        use windows::Win32::UI::WindowsAndMessaging::*;

        let desk = std::thread::spawn(|| unsafe {
            let name = HSTRING::from(format!("ShelliteEffects-{}", std::process::id()));
            let desk = CreateDesktopW(&name, None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let _queue =
                CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })
                    .unwrap();
            classes();
            let gfx = Gfx::new().unwrap();
            let source = CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!("Test"), WS_OVERLAPPEDWINDOW, 200, 60, 700, 420, None, None, None, None).unwrap();
            let h = id(source);
            win::visible(h, true);
            let look = smooth_platform::util::SystemLook { dark: true, transparency: false, animations: true, h24: true, language: "en", accent: None };
            let st = State::new(Default::default(), look);
            let motion = Motion::default();
            let m = Monitor { id: 1, name: "Primary".into(), x: 0, y: 0, w: 1280, h: 720, scale: 1.0, primary: true };
            {
                let mut s = Overlay::new(&gfx, &st, &m).unwrap();
                // It failed once while the computer was busy, and nobody saw why. If it does again, this says so.
                let painted = (0..10).any(|n| {
                    std::thread::sleep(Duration::from_millis(100 * n));
                    s.refresh(&st, motion, &Shown::default(), views::topic::ALL).inspect_err(|e| println!("{e}")).is_ok()
                });
                assert!(painted);
                let icon = s.icon(&st, None);
                assert!(icon.cy() > 640.0 && icon.w == 44.0, "{icon:?}");
                let at = wins::seen(h).unwrap().1;
                assert!(at.w > 600.0 && at.h > 300.0);
                // Minimised, it still says where it will be.
                smooth_platform::still::hold(h);
                let _ = ShowWindow(source, SW_MINIMIZE);
                assert!(wins::minimized(h) && !wins::goes_to_the_bar(h));
                let back = wins::seen(h).unwrap().1;
                assert!((back.x - at.x).abs() <= 1.0 && (back.y - at.y).abs() <= 1.0 && (back.w - at.w).abs() <= 2.0 && (back.h - at.h).abs() <= 2.0, "{at:?} {back:?}");
                let picture = s.play(&st, motion, 90, false, |s, t| s.dissolve(t, h, at, false));
                assert!(picture, "minimised windows keep their picture");
                let _ = ShowWindow(source, SW_RESTORE);
                smooth_platform::still::release(h);
                assert!(wins::goes_to_the_bar(h));
                s.end_passages();

                type Make<'x> = Box<dyn Fn(&Stage, &mut Thumbs) -> Result<Option<Passage>> + 'x>;
                let list: Vec<(&str, Make)> = vec![
                    ("halo", Box::new(|s, _| s.halo(Some(icon.center_point()), at, false).map(Some))),
                    ("halo back", Box::new(|s, _| s.halo(None, at, true).map(Some))),
                    ("mist", Box::new(|s, _| s.mist(at).map(Some))),
                    ("dissolve", Box::new(|s, t| s.dissolve(t, h, at, true))),
                    ("drop away", Box::new(|s, t| Ok(s.fly(t, h, icon, at, true, true, None)?.map(|p| p.0)))),
                    ("drop back", Box::new(|s, t| Ok(s.fly(t, h, icon, at, false, true, None)?.map(|p| p.0)))),
                    ("flight", Box::new(|s, t| Ok(s.fly(t, h, icon, at, false, false, None)?.map(|p| p.0)))),
                    ("funnel away", Box::new(|s, t| Ok(s.funnel(t, h, icon, at, true)?.map(|p| p.0)))),
                    ("funnel back", Box::new(|s, t| Ok(s.funnel(t, h, icon, at, false)?.map(|p| p.0)))),
                ];
                for round in 0..5 {
                    for (name, make) in &list {
                        let t = Instant::now();
                        assert!(s.play(&st, motion, 1, false, make), "{name}");
                        let took = t.elapsed();
                        if round == 4 {
                            println!("{name}: {:.2} ms", took.as_secs_f32() * 1000.0);
                        }
                        assert_eq!(s.passages.len(), 1);
                        let end = s.passages[0].1.until();
                        assert!(end - t < Duration::from_millis(1200), "{name}");
                        // It asks to be woken once, at its end, and then not again.
                        assert!(s.tick(t, &st, motion).is_some_and(|t| t <= end));
                        s.tick(end, &st, motion);
                        assert!(s.passages.is_empty() && s.effects.Children().unwrap().Count().unwrap() == 0, "{name}");
                    }
                }
                assert!(s.tick(Instant::now() + Duration::from_secs(9), &st, motion).is_none(), "nothing left to do");

                // Simulate missing the hand-off during a long stall without sleeping on the test machine.
                assert!(s.play(&st, motion, 6, false, |s, t| Ok(s.fly(t, h, icon, at, false, true, None)?.map(|p| p.0))));
                let end = s.passages[0].1.until();
                assert!(s.keep_through(6, end - Duration::from_millis(100)));
                assert!(!s.keep_through(6, end));
                assert!(s.passages.is_empty() && s.effects.Children().unwrap().Count().unwrap() == 0);

                // Glass that is sent out waits, arrives and clears; or it goes back.
                let send = |s: &mut Overlay, n| s.play(&st, motion, n, false, |s, _| s.send(None, icon, at, Duration::from_secs(2)).map(Some));
                assert!(send(&mut s, 7) && send(&mut s, 8));
                assert!(s.steer(&st, motion, 7, |p, s| p.arrive(s, at)) && s.steer(&st, motion, 8, |p, s| p.turn_back(s, icon)));
                assert!(!s.steer(&st, motion, 9, |p, s| p.arrive(s, at)));
                assert!(s.passages.iter().all(|p| p.1.until() < Instant::now() + Duration::from_secs(1)));
                for n in 10..20 {
                    send(&mut s, n);
                }
                assert_eq!(s.passages.len(), PASSAGES);
                // The bar leaves meanwhile, and the screen stays for as long as something plays on it.
                s.step_aside(&st, motion, Side::Gone, None);
                assert!(s.hide_at.unwrap() >= s.passages[PASSAGES - 1].1.until());
                let end = s.hide_at.unwrap();
                s.tick(end, &st, motion);
                assert!(s.passages.is_empty() && s.hide_at.is_none());
                // Hidden, it comes out for the effect only.
                assert!(s.play(&st, motion, 30, false, |s, _| s.mist(at).map(Some)) && s.hide_at.is_some());
                assert!(s.icon(&st, None).cy() >= 719.0);
                // A window without a picture is no reason to stumble.
                assert!(!s.play(&st, motion, 31, false, |s, t| s.dissolve(t, 1, at, false)));
            }
            win::destroy(h);
            desk.0 as usize
        })
        .join()
        .unwrap();
        // Animations of Windows can hold it a little longer. It goes with this process.
        let _ = unsafe { CloseDesktop(HDESK(desk as _)) };
    }

    /// What a window looks like, as the window manager draws it, in rows of `w` pixels.
    fn shot(h: windows::Win32::Foundation::HWND, w: i32, t: i32) -> Vec<u32> {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::*;
        windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);
        unsafe {
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -t, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let b = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            SelectObject(dc, b.into());
            const ALL_OF_IT: u32 = 2;
            assert!(PrintWindow(h, dc, ALL_OF_IT).as_bool());
            let _ = GdiFlush();
            let v = std::slice::from_raw_parts(bits as *const u32, (w * t) as usize).to_vec();
            let _ = DeleteDC(dc);
            let _ = DeleteObject(b.into());
            v
        }
    }

    /// The last picture of an effect and the window that takes its place, pixel for pixel. The window has one colour inside, so
    /// where that begins and ends says how far the picture is off.
    /// On the way out the glass is never rounder than the shadow below it, which would show as black corners.
    #[test]
    fn effects_end_where_the_window_is_on_a_private_desktop() {
        use smooth_motion::Speed;
        use smooth_platform::util::{hwnd, id};
        use smooth_platform::{still, wins};
        use windows::Win32::Foundation::*;
        use windows::Win32::Graphics::Dwm::*;
        use windows::Win32::Graphics::Gdi::*;
        use windows::Win32::System::StationsAndDesktops::*;
        use windows::Win32::System::WinRT::*;
        use windows::Win32::UI::WindowsAndMessaging::*;

        const INSIDE: u32 = 0xff00ff;
        unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        /// Left, top, right and bottom of what has the colour.
        fn inside(v: &[u32], w: i32) -> (i32, i32, i32, i32) {
            // Clear as it may be, over nothing: as much red as blue, and hardly any green. The frame next to it is grey. A picture
            // that is a fortieth of a pixel off has a trace of that in its first row, which nobody sees. A whole pixel is all grey.
            let ours = |c: u32| (c >> 8 & 255) * 16 <= c & 255 && c >> 16 & 255 == c & 255 && c & 255 > 40;
            let hits = v.iter().enumerate().filter(|(_, c)| ours(**c)).map(|(i, _)| (i as i32 % w, i as i32 / w));
            hits.fold((i32::MAX, i32::MAX, 0, 0), |b, (x, y)| (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1)))
        }
        /// How far in from its upper left corner the glass begins, on the diagonal. It is grey, and the shadow lets the green below through.
        fn cut(v: &[u32], w: i32) -> Option<i32> {
            let glass = |c: u32| (c >> 8 & 255) < (c >> 16 & 255) + 12;
            let hits = v.iter().enumerate().filter(|(_, c)| glass(**c)).map(|(i, _)| (i as i32 % w, i as i32 / w));
            let (n, x, y) = hits.fold((0, i32::MAX, i32::MAX), |b, (x, y)| (b.0 + 1, b.1.min(x), b.2.min(y)));
            (n > 1000).then(|| (0..w - x).find(|i| v.get(((y + i) * w + x + i) as usize).is_some_and(|c| glass(*c))).unwrap_or(w))
        }
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum From {
            Bar,
            BarToFull,
        }

        let desk = std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteLanding-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let _queue =
                CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })
                    .unwrap();
            classes();
            let gfx = Gfx::new().unwrap();
            let class = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("Shellite.Test.Landing"), hbrBackground: CreateSolidBrush(COLORREF(INSIDE)), ..Default::default() };
            assert!(RegisterClassW(&class) != 0);
            let class = WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("Shellite.Test.Green"), hbrBackground: CreateSolidBrush(COLORREF(0x00ff00)), ..Default::default() };
            assert!(RegisterClassW(&class) != 0);
            let screen = smooth_platform::util::monitors().into_iter().find(|m| m.primary).unwrap();
            let mut off = vec![];
            for (k, dark) in [1.0, 1.25, 1.5, 2.0].into_iter().flat_map(|k| [(k, true), (k, false)]) {
                let look = smooth_platform::util::SystemLook { dark, transparency: true, animations: true, h24: true, language: "en", accent: None };
                let mut st = State::new(Default::default(), look);
                st.dress(dark, st.accent);
                let motion = Motion { speed: if k == 1.0 { Speed::Normal } else { Speed::Snappy }, ..Default::default() };
                let m = Monitor { scale: k, ..screen.clone() };
                let (sw, sh) = (m.w, m.h);
                // Odd numbers, which leave something to round.
                let (w, t) = (((703.0 * k) as i32).min(sw * 7 / 10) | 1, ((407.0 * k) as i32).min(sh * 7 / 10) | 1);
                let source = CreateWindowExW(WINDOW_EX_STYLE(0), w!("Shellite.Test.Landing"), w!("Test"), WS_OVERLAPPEDWINDOW, m.x + 201, m.y + 61, w, t, None, None, None, None).unwrap();
                let on = BOOL::from(dark);
                let _ = DwmSetWindowAttribute(source, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
                let h = id(source);
                still::hold(h);
                let mut s = Overlay::new(&gfx, &st, &m).unwrap();
                win::visible(s.show, true);
                let icon = rect(sw as f32 * 0.6, sh as f32 - 52.0 * k, 44.0 * k, 44.0 * k);
                for from in [From::Bar, From::BarToFull] {
                    let full = from == From::BarToFull;
                    if full && k != 1.0 {
                        // Nothing about it depends on our scale.
                        continue;
                    }
                    let _ = ShowWindow(source, if full { SW_MAXIMIZE } else { SW_SHOWNOACTIVATE });
                    let _ = UpdateWindow(source);
                    std::thread::sleep(Duration::from_millis(80));
                    // Minimised before Windows has shown it once, it has no picture. On a busy computer that took two seconds.
                    for _ in 0..3 {
                        let _ = DwmFlush();
                    }
                    // Where the real one has its colour, on the screen.
                    let (mut p, mut c) = (POINT::default(), RECT::default());
                    let _ = ClientToScreen(source, &mut p);
                    GetClientRect(source, &mut c).unwrap();
                    let (x, y) = (p.x - m.x, p.y - m.y);
                    let real = (x, y, x + c.right, y + c.bottom);
                    if !full {
                        let green = CreateWindowExW(WS_EX_NOACTIVATE, w!("Shellite.Test.Green"), w!(""), WS_POPUP | WS_VISIBLE, m.x, m.y, sw, sh, None, None, None, None).unwrap();
                        let mut ours = Thumbs::new(id(green));
                        ours.show(&[(s.show, rect(0.0, 0.0, sw as f32, sh as f32))], 0.0);
                        let at = wins::seen(h).unwrap().1.offset(-m.x as f32, -m.y as f32);
                        let rail = rect(at.x, sh as f32 - 60.0 * k, at.w, (3.0 * k).round());
                        for (name, to) in [("drop", icon), ("blind", rail)] {
                            let mut cuts = vec![];
                            // On a busy computer all of it may be missed.
                            for _ in 0..3 {
                                assert!(s.play(&st, motion, 1, false, |s, t| Ok(s.fly(t, h, to, at, true, true, None)?.map(|p| p.0))), "{name}");
                                // Then it fades.
                                let gone = s.passages[0].1.until() - Duration::from_millis(90);
                                while Instant::now() < gone {
                                    // The compositor is told what to draw between two messages.
                                    let mut msg = MSG::default();
                                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                                        DispatchMessageW(&msg);
                                    }
                                    cuts.extend(cut(&shot(green, sw, sh), sw));
                                }
                                s.end_passages();
                                if !cuts.is_empty() {
                                    break;
                                }
                            }
                            // A circle of 22 units leaves 29 percent of them free, and a pixel is for its soft edge.
                            let most = (22.0 * k * 0.293).ceil() as i32 + 1;
                            if cuts.is_empty() || cuts.iter().any(|c| *c > most) {
                                off.push(format!("{name} away, {k}, dark {dark}: corners of {cuts:?}, at most {most}"));
                            }
                        }
                        drop(ours);
                        let _ = DestroyWindow(green);
                    }
                    let _ = ShowWindow(source, SW_MINIMIZE);
                    assert!(wins::minimized(h));
                    let at = wins::seen(h).unwrap().1.offset(-m.x as f32, -m.y as f32);
                    let rail = rect(at.x, sh as f32 - 60.0 * k, at.w, (3.0 * k).round());
                    type Make<'x> = Box<dyn Fn(&Stage, &mut Thumbs) -> Result<Option<Passage>> + 'x>;
                    let list: Vec<(&str, Make)> = vec![
                        ("drop", Box::new(|s, t| Ok(s.fly(t, h, icon, at, false, true, None)?.map(|p| p.0)))),
                        ("blind", Box::new(|s, t| Ok(s.fly(t, h, rail, at, false, true, None)?.map(|p| p.0)))),
                        ("flight", Box::new(|s, t| Ok(s.fly(t, h, icon, at, false, false, None)?.map(|p| p.0)))),
                        ("funnel", Box::new(|s, t| Ok(s.funnel(t, h, icon, at, false)?.map(|p| p.0)))),
                    ];
                    for (name, make) in &list {
                        // It lies still while it clears. On a busy computer that moment may be missed.
                        let mut last = (0, 0, 0, 0);
                        for _ in 0..8 {
                            assert!(s.play(&st, motion, 1, false, make), "{name}");
                            let gone = s.passages[0].1.until();
                            std::thread::sleep((gone - Duration::from_millis(35)).saturating_duration_since(Instant::now()));
                            loop {
                                last = inside(&shot(hwnd(s.show), sw, sh), sw);
                                if last == real || Instant::now() >= gone {
                                    break;
                                }
                            }
                            s.end_passages();
                            if last == real {
                                break;
                            }
                        }
                        if last != real {
                            off.push(format!("{name}, {from:?}, {k}, dark {dark}: {last:?} instead of {real:?}"));
                        }
                    }
                }
                drop(s);
                win::destroy(h);
            }
            assert!(off.is_empty(), "{off:#?}");
            desk.0 as usize
        })
        .join()
        .unwrap();
        let _ = unsafe { CloseDesktop(HDESK(desk as _)) };
    }

    #[test]
    fn refreshes_do_not_starve_pending_window_previews() {
        let t0 = Instant::now();
        let delay = Duration::from_millis(180);
        let a = [(1, rect(10.0, 20.0, 160.0, 90.0))];
        let b = [(2, rect(10.0, 20.0, 160.0, 90.0))];

        assert_eq!(plan_thumbs(&a, false, None, &[], t0, delay), ThumbPlan::Wait(t0 + delay));
        // Another refresh arrives before the reveal deadline: keep the original deadline.
        assert_eq!(plan_thumbs(&a, false, Some(t0 + delay), &a, t0 + Duration::from_millis(80), delay), ThumbPlan::Keep);
        // Once shown on a healthy device, no extra timer is armed.
        assert_eq!(plan_thumbs(&a, true, None, &[], t0 + delay, delay), ThumbPlan::Shown);
        // Switching to another app reschedules for the new target.
        assert_eq!(plan_thumbs(&b, false, Some(t0 + delay), &a, t0 + Duration::from_millis(100), delay), ThumbPlan::Wait(t0 + Duration::from_millis(100) + delay));
        // If the preview device is lost (`shown == false`), a refresh schedules recovery immediately.
        assert_eq!(plan_thumbs(&a, false, None, &[], t0 + Duration::from_secs(5), delay), ThumbPlan::Wait(t0 + Duration::from_secs(5) + delay));
        assert_eq!(plan_thumbs(&[], false, Some(t0 + delay), &a, t0, delay), ThumbPlan::Clear);
    }
    #[test]
    fn floating_panels_leave_their_islands_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            for what in [What::Start, What::Home, What::Clips, What::Emoji, What::Code, What::Shot, What::Update] {
                assert_eq!(grows_from(&st, &what), (!floating).then_some(Island::Pill));
            }
            assert_eq!(grows_from(&st, &What::Quick(Quick::Main)), (!floating).then_some(Island::Status));
            assert_eq!(grows_from(&st, &What::Widget(Island::Github)), None);
        }
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { news: true, middle: true, ..away }), Side::Pill);
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
        assert!(Side::Pill.shows(Island::Pill) && !Side::Pill.shows(Island::Apps));
    }
}
