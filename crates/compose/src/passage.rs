//! A window opens, is put away or comes back. The window belongs to another program, so it is left alone: glass, light
//! and the picture the window manager has of it move above it, on their own, and are gone after a moment.
//! Everything is in physical pixels of the overlay.
use crate::glass::{dim, fade, span, ui_color, veil, Glass, GlassStyle, PathSource, Shape};
use crate::thumbs::{solid, Edge, Flying, Pose, Thumbs};
use crate::{Bitmap, Gfx};
use smooth_motion::curve::smooth;
use smooth_motion::{Motion, Spring};
use smooth_shapes::color::Palette;
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Graphics::IGeometrySource2D;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

/// The corners Windows gives a window, in units of the interface.
const CORNER: f32 = 8.0;
/// The last moment of a picture above the real window, which may still be painting itself.
const REST: Duration = Duration::from_millis(70);
/// How long a picture lies above the real window at least before that `REST`. Until a program has painted itself its window is empty.
const PAINTS: f32 = 0.15;
/// Glass that comes up in its place instead of arriving there.
const VEIL: Duration = Duration::from_millis(80);
/// The seconds in which a picture turns from as clear as its window to solid, or back.
const BLEND: f32 = 0.09;
/// The part of its way a picture has done when the real window comes. The rest is spread over the way before, see `way_in`.
const COVERS: f32 = 0.97;
/// Strips of a window that is folded. Few, as each is a picture of its own, see `Thumbs::fly`; but their sides are slanted.
const ROWS: usize = 8;
/// How much is seen of what plays above a window that leaves no room beside it. The window is seen all the time.
const ABOVE: f32 = 0.5;
/// How far fog reaches around a window, in units of the interface.
const FOG: f32 = 30.0;
/// Less than this between a window and the icon shows nothing of what comes out of it.
const ROOM: f32 = 48.0;

/// What comes out of the bar for a window that is there already.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Beside {
    Fog,
    Glass,
    Picture,
    Funnel,
}

/// What all of them are made with.
pub struct Stage<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub style: &'a GlassStyle,
    pub pal: &'a Palette,
    pub motion: Motion,
    pub size: (f32, f32),
    pub scale: f32,
    /// How opaque a window will be that is as good as clear until its picture is there. Without it, as it is now.
    pub solid: Option<f32>,
    /// The bar is at the top edge.
    pub top: bool,
}

pub struct Passage {
    pub root: ContainerVisual,
    glass: Option<Glass>,
    flying: Vec<Flying>,
    until: Instant,
    /// From when on the glass can be seen in full.
    covers: Instant,
}

impl<'a> Stage<'a> {
    /// The same for a window that is as good as clear, and will be that opaque.
    pub fn turning(&self, solid: f32) -> Stage<'a> {
        Stage { solid: Some(solid), ..*self }
    }
}
impl Stage<'_> {
    fn begin(&self, time: Duration) -> Result<Passage> {
        Ok(Passage { root: self.gfx.compositor.CreateContainerVisual()?, glass: None, flying: vec![], until: Instant::now() + time, covers: Instant::now() })
    }
    fn glass(&self, at: Rect, radius: f32) -> Result<Glass> {
        let g = Glass::new(self.gfx, self.size)?;
        g.set_anchor(0.5, 0.5)?;
        g.style(self.style, self.pal)?;
        g.move_to(Shape { rect: at, radius }, None)?;
        g.show()?;
        Ok(g)
    }
    fn solid(&self, source: isize) -> f32 {
        self.solid.unwrap_or_else(|| solid(source))
    }
    fn whole(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }

    /// Preview of the glass that comes up before a new window opens.
    pub fn mist(&self, window: Rect) -> Result<Passage> {
        let (hold, time) = (REST, self.motion.clear());
        let mut p = self.begin(VEIL + hold + time)?;
        let g = self.glass(window, CORNER * self.scale)?;
        veil(&g.root, VEIL, hold, time)?;
        p.root.Children()?.InsertAtTop(&g.root)?;
        p.glass = Some(g);
        Ok(p)
    }
    /// The same for a window that has yet to be made. It stays until `arrive` or `turn_back`, for `patience` at most.
    pub fn wait(&self, window: Rect, patience: Duration) -> Result<Passage> {
        let mut p = self.begin(patience)?;
        let g = self.glass(window, CORNER * self.scale)?;
        fade(&g.root, Some(0.0), 1.0, VEIL, Duration::ZERO)?;
        p.root.Children()?.InsertAtTop(&g.root)?;
        p.glass = Some(g);
        p.covers = Instant::now() + VEIL;
        Ok(p)
    }

    /// Glass sets out for the place of a window. It stays there until `arrive` or `turn_back`, for `patience` at most.
    pub fn send(&self, picture: Option<&Bitmap>, from: Rect, to: Rect, patience: Duration) -> Result<Passage> {
        self.set_out(picture, from, from.h.min(from.w) * 0.28, to, patience)
    }
    /// The same from a place with corners of its own. Rounder than the shadow (`GlassStyle`), they would show it as black corners.
    fn set_out(&self, picture: Option<&Bitmap>, from: Rect, radius: f32, to: Rect, patience: Duration) -> Result<Passage> {
        let mut p = self.begin(patience)?;
        let g = self.glass(from, radius)?;
        if let Some(b) = picture {
            let c = &self.gfx.compositor;
            let side = (from.w.min(from.h)).clamp(24.0 * self.scale, 72.0 * self.scale).round();
            let layer = self.gfx.layer()?;
            layer.paint(side / self.scale, side / self.scale, self.scale, |p| p.image(b, p.area(), 0.0, 1.0))?;
            let v = c.CreateContainerVisual()?;
            v.Children()?.InsertAtTop(&layer.visual)?;
            // Tied to the middle, whatever becomes of the edges.
            g.pin(&v, side, side)?;
            g.content.Children()?.InsertAtTop(&v)?;
        }
        g.move_to(Shape { rect: to, radius: CORNER * self.scale }, self.motion.window())?;
        p.root.Children()?.InsertAtTop(&g.root)?;
        p.glass = Some(g);
        Ok(p)
    }

    /// Light leaves the icon, runs around the window on both sides and goes out at the far end, or comes back that way.
    pub fn halo(&self, icon: Option<(f32, f32)>, window: Rect, back: bool) -> Result<Passage> {
        let time = self.motion.trace();
        let p = self.begin(time)?;
        let c = &self.gfx.compositor;
        let v = c.CreateShapeVisual()?;
        v.SetSize(Vector2 { X: self.size.0, Y: self.size.1 })?;
        let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.35, Y: 0.0 }, Vector2 { X: 0.25, Y: 1.0 })?;
        for right in [false, true] {
            let path: ID2D1Geometry = way_around(&self.gfx.factory, icon, window, CORNER * self.scale, self.top, right)?.cast()?;
            let source: IGeometrySource2D = PathSource(path).into();
            let g = c.CreatePathGeometryWithPath(&CompositionPath::Create(&source)?)?;
            // The front runs ahead of the end, so what is between them grows and then runs out.
            let (front, end) = ([(0.0, 0.0), (0.78, 1.0), (1.0, 1.0)], [(0.0, 0.0), (0.3, 0.0), (1.0, 1.0)]);
            let run = |name: &HSTRING, keys: [(f32, f32); 3]| -> Result<()> {
                let a = c.CreateScalarKeyFrameAnimation()?;
                for (t, x) in keys {
                    a.InsertKeyFrameWithEasingFunction(t, if back { 1.0 - x } else { x }, &ease)?;
                }
                a.SetDuration(span(time))?;
                g.StartAnimation(name, &a)
            };
            run(h!("TrimEnd"), if back { end } else { front })?;
            run(h!("TrimStart"), if back { front } else { end })?;
            for (width, alpha) in [(14.0, 0.10), (6.0, 0.25), (2.0, 0.95)] {
                let s = c.CreateSpriteShapeWithGeometry(&g)?;
                s.SetStrokeThickness(width * self.scale)?;
                s.SetStrokeBrush(&c.CreateColorBrushWithColor(ui_color(self.pal.accent.alpha(alpha)))?)?;
                s.SetStrokeStartCap(CompositionStrokeCap::Round)?;
                s.SetStrokeEndCap(CompositionStrokeCap::Round)?;
                v.Shapes()?.Append(&s)?;
            }
        }
        p.root.Children()?.InsertAtTop(&v)?;
        Ok(p)
    }

    /// On the way back dissolve the last picture in place. The window can take input immediately, even while
    /// the program paints. Putting glass over it would either flash or make it wait for the glass to arrive.
    pub fn dissolve(&self, thumbs: &mut Thumbs, source: isize, window: Rect, away: bool) -> Result<Option<Passage>> {
        let time = if away { self.motion.clear() } else { Duration::from_secs_f32(PAINTS) + REST };
        let mut p = self.begin(time)?;
        let secs = time.as_secs_f32();
        let picture = if away {
            let solid = self.solid(source);
            let k = |t: f32| smooth(t / secs);
            thumbs.fly(source, CORNER * self.scale, self.whole(), 1, false, secs, |t| leaves(solid, t) * (1.0 - k(t)), |_, _, t| pose(shrunk(window, 1.0 - 0.05 * k(t))))
        } else {
            thumbs.fly(source, CORNER * self.scale, self.whole(), 1, false, secs, |t| comes(1.0, t, 0.0, PAINTS), |_, _, _| pose(window))
        };
        p.flying.extend(picture);
        Ok((!p.flying.is_empty()).then_some(p))
    }

    /// A window that waits for it condenses in its place: glass first, and the picture out of it. Also says when the window
    /// is to be there.
    pub fn condense(&self, thumbs: &mut Thumbs, source: isize, window: Rect) -> Result<Option<(Passage, Duration)>> {
        let there = self.motion.clear().mul_f32(0.8);
        let (k, end) = (there.as_secs_f32(), there.as_secs_f32() + PAINTS);
        let all = Duration::from_secs_f32(end) + REST;
        let mut p = self.begin(all)?;
        let g = self.glass(window, CORNER * self.scale)?;
        veil(&g.root, VEIL, there.saturating_sub(VEIL), REST)?;
        p.root.Children()?.InsertAtTop(&g.root)?;
        p.glass = Some(g);
        let solid = self.solid(source);
        let opacity = |t: f32| comes(solid, t, k, end) * smooth(t / k);
        p.flying.extend(thumbs.fly(source, CORNER * self.scale, self.whole(), 1, self.solid.is_some(), all.as_secs_f32(), opacity, |_, _, t| pose(shrunk(window, 0.94 + 0.06 * smooth(t / k)))));
        p.until = Instant::now() + all;
        Ok((!p.flying.is_empty()).then_some((p, there)))
    }

    /// The part of the screen between a window and the bar, if what comes out of the icon can be seen there.
    fn room(&self, icon: Rect, window: Rect) -> Option<Rect> {
        let (w, h) = self.size;
        let (r, way) = if self.top { (rect(0.0, 0.0, w, window.y), window.y - icon.cy()) } else { (rect(0.0, window.bottom(), w, h - window.bottom()), icon.cy() - window.bottom()) };
        // A thin gap shows only the neck of a fold, particularly on a tall screen.
        (way >= (ROOM * self.scale).max(window.h * 0.2) && r.h > 0.0).then_some(r)
    }
    /// Everything but the window.
    fn around(&self, window: Rect) -> Result<CompositionGeometricClip> {
        let source: IGeometrySource2D = PathSource(all_but(&self.gfx.factory, self.whole(), window)?.cast()?).into();
        let c = &self.gfx.compositor;
        c.CreateGeometricClipWithGeometry(&c.CreatePathGeometryWithPath(&CompositionPath::Create(&source)?)?)
    }
    /// For a window that can be seen already. Covering it now and showing it again would be a flash, so what comes out of `from`
    /// goes in behind it and is only seen beside it. Without room for that it passes above, faint enough to see the window.
    pub fn beside(&self, thumbs: &mut Thumbs, what: Beside, source: isize, from: Rect, window: Rect, badge: Option<&Bitmap>) -> Result<Option<Passage>> {
        let room = self.room(from, window);
        let faint = |t: f32, end: f32| if room.is_some() { smooth(t / 0.05) } else { ABOVE * smooth(t / (end * 0.4)) * (1.0 - smooth((t / end - 0.6) / 0.4)) };
        match what {
            Beside::Fog | Beside::Glass => {
                let fog = what == Beside::Fog;
                let inside = self.whole().w * self.whole().h * 0.9 > window.w * window.h;
                let time = if fog { VEIL + REST + self.motion.clear() } else { self.motion.window().map_or(REST, |s| Duration::from_secs_f32(s.reach(COVERS))) + REST };
                let mut p = if fog { self.begin(time)? } else { self.send(badge, from, window, time)? };
                if fog {
                    let g = self.glass(window, CORNER * self.scale)?;
                    g.move_to(self.fog(window), self.motion.window())?;
                    p.root.Children()?.InsertAtTop(&g.root)?;
                    p.glass = Some(g);
                }
                let Some(g) = &p.glass else { return Ok(None) };
                if if fog { inside } else { room.is_some() } {
                    p.root.SetClip(&self.around(window)?)?;
                    if fog {
                        veil(&g.root, VEIL, REST, self.motion.clear())?;
                    }
                } else {
                    dim(&g.root, ABOVE, time)?;
                }
                Ok(Some(p))
            }
            Beside::Funnel => {
                let Some(f) = Fold::new(from, window, self.top) else { return self.beside(thumbs, Beside::Picture, source, from, window, None) };
                let time = self.motion.fold().mul_f32(0.88);
                let (secs, r) = (time.as_secs_f32(), room.unwrap_or(self.whole()));
                // Nothing below the edge of the bar either, where it comes out.
                let clip = if self.top { rect(0.0, f.end, r.w, (r.h - f.end).max(0.0)) } else { rect(0.0, r.y, r.w, (f.end - r.y).max(0.0)) };
                let mut p = self.begin(time)?;
                p.flying.extend(thumbs.fly(source, 0.0, clip, ROWS, true, secs, |t| faint(t, secs), |_, row, t| f.strip(row, 1.0 - smooth(t / secs))));
                Ok((!p.flying.is_empty()).then_some(p))
            }
            Beside::Picture => {
                let Some(s) = self.motion.window() else { return Ok(None) };
                let secs = s.reach(COVERS);
                let mut p = self.begin(Duration::from_secs_f32(secs))?;
                let clip = room.unwrap_or(self.whole());
                p.flying.extend(thumbs.fly(source, CORNER * self.scale, clip, 1, true, secs, |t| faint(t, secs), |_, _, t| pose(between(from, window, way_in(s, t, secs, secs)))));
                Ok((!p.flying.is_empty()).then_some(p))
            }
        }
    }
    fn fog(&self, window: Rect) -> Shape {
        Shape { rect: window.inset(-FOG * self.scale, -FOG * self.scale), radius: (CORNER + FOG) * self.scale }
    }

    /// The picture of a window shrinks into the icon (`away`) or grows out of it, with or without glass. Growing, it
    /// says when the real window is to be there.
    #[allow(clippy::too_many_arguments)]
    pub fn fly(&self, thumbs: &mut Thumbs, source: isize, icon: Rect, window: Rect, away: bool, glass: bool, badge: Option<&Bitmap>) -> Result<Option<(Passage, Duration)>> {
        let Some(s) = (if away { self.motion.retreat() } else { self.motion.window().map(brisk) }) else { return Ok(None) };
        let time = Duration::from_secs_f32(s.settle(if away { 0.02 } else { 0.003 }));
        let there = s.reach(COVERS);
        let time = if away { time } else { time.max(Duration::from_secs_f32(there + PAINTS)) };
        let (from, to) = if away { (window, icon) } else { (icon, window) };
        let hide = (REST + REST).as_secs_f32();
        let all = if away { time } else { time + REST };
        let mut p = if glass {
            let (small, large) = (icon.w.min(icon.h) * 0.28, CORNER * self.scale);
            let (first, last) = if away { (large, small) } else { (small, large) };
            let p = self.set_out(badge, from, first, to, all)?;
            if let Some(g) = &p.glass {
                g.move_to(Shape { rect: to, radius: last }, Some(s))?;
                // On its way in it is out of sight behind the picture by then.
                fade(&g.root, None, 0.0, REST, time.saturating_sub(REST))?;
            }
            p
        } else {
            self.begin(all)?
        };
        let (end, solid) = (time.as_secs_f32(), self.solid(source));
        let opacity = |t: f32| match (glass, away) {
            (true, true) => leaves(solid, t) * (1.0 - smooth(t / hide)),
            (false, true) => leaves(solid, t) * (1.0 - smooth((t / end - 0.45) / 0.4)),
            (true, false) => comes(solid, t, there, end) * smooth((t - 0.05) / hide),
            (false, false) => comes(solid, t, there, end) * smooth(t / 0.05),
        };
        let way = |t: f32| if away { way(s, t, end) } else { way_in(s, t, there, end) };
        p.flying.extend(thumbs.fly(source, CORNER * self.scale, self.whole(), 1, self.solid.is_some(), all.as_secs_f32(), opacity, |_, _, t| pose(between(from, to, way(t)))));
        if self.solid.is_some() {
            p.until = Instant::now() + all;
        }
        Ok((!p.flying.is_empty()).then_some((p, Duration::from_secs_f32(there))))
    }

    /// The window is folded into the icon strip by strip, or unfolds. `None` when it is too close to the bar for that.
    pub fn funnel(&self, thumbs: &mut Thumbs, source: isize, icon: Rect, window: Rect, away: bool) -> Result<Option<(Passage, Duration)>> {
        let Some(f) = Fold::new(icon, window, self.top) else { return Ok(None) };
        let time = self.motion.fold();
        if time.is_zero() {
            return Ok(None);
        }
        let clip = if self.top { rect(0.0, f.end, self.size.0, self.size.1 - f.end) } else { rect(0.0, 0.0, self.size.0, f.end) };
        let (secs, solid) = (time.as_secs_f32(), self.solid(source));
        // Unfolded, it rests until the real one has painted itself below.
        let there = secs * 0.88;
        let end = if away { secs } else { there + PAINTS };
        let all = if away { time } else { Duration::from_secs_f32(end) + REST };
        let mut p = self.begin(all)?;
        let opacity = |t: f32| if away { leaves(solid, t) } else { comes(solid, t, there, end) };
        let folded = |t: f32| if away { smooth(t / secs) } else { 1.0 - smooth(t / there) };
        // The strips are of no use once the real window comes, as they are empty then. A whole picture has taken their place just before.
        // Files stays open throughout. Its strips remain live and need no second picture.
        let swap = !away && self.solid.is_none();
        let strips = |t: f32| opacity(t) * if swap { 1.0 - smooth((t - there) / 0.05) } else { 1.0 };
        p.flying.extend(thumbs.fly(source, 0.0, clip, ROWS, true, all.as_secs_f32(), strips, |_, row, t| f.strip(row, folded(t))));
        if swap && !p.flying.is_empty() {
            let whole = |t: f32| opacity(t) * smooth((t - there + 0.03) / 0.03);
            p.flying.extend(thumbs.fly(source, CORNER * self.scale, self.whole(), 1, self.solid.is_some(), all.as_secs_f32(), whole, |_, _, _| pose(window)));
        }
        let complete = p.flying.len() == if swap { 2 } else { 1 };
        if !complete {
            p.end(thumbs);
            return Ok(None);
        }
        if self.solid.is_some() {
            p.until = Instant::now() + all;
        }
        Ok(Some((p, Duration::from_secs_f32(there))))
    }
}

impl Passage {
    /// When it can go.
    pub fn until(&self) -> Instant {
        self.until
    }
    /// Whether the glass is already between the eye and a window here. Above one that is seen it would come as a flash.
    pub fn covers(&self, window: Rect, now: Instant) -> bool {
        let Some(g) = self.glass.as_ref().filter(|_| self.covers <= now) else { return false };
        let r = g.shape(now).rect;
        let shared = |a: f32, b: f32, c: f32, d: f32| (b.min(d) - a.max(c)).max(0.0);
        let both = shared(r.x, r.right(), window.x, window.right()) * shared(r.y, r.bottom(), window.y, window.bottom());
        both >= window.w * window.h * 0.9
    }
    /// The window is there, and this is where. The glass goes on to it and clears.
    pub fn arrive(&mut self, st: &Stage, window: Rect) -> Result<()> {
        let Some(g) = &self.glass else { return Ok(()) };
        g.move_to(Shape { rect: window, radius: CORNER * st.scale }, st.motion.window())?;
        // It begins to clear before the last pixels are done.
        let hold = REST.max(g.left(Instant::now()).mul_f32(0.6));
        let time = st.motion.clear();
        fade(&g.root, None, 0.0, time, hold)?;
        self.until = Instant::now() + hold + time;
        Ok(())
    }
    /// The window is there before its glass has covered the place. What covers the window goes, and the rest goes in behind it.
    pub fn slip_behind(&mut self, st: &Stage, window: Rect, fog: bool) -> Result<()> {
        // A picture cannot be steered, and its window has just gone somewhere else.
        let Some(g) = &self.glass else {
            self.until = Instant::now();
            return Ok(());
        };
        let to = if fog { st.fog(window) } else { Shape { rect: window, radius: CORNER * st.scale } };
        g.move_to(to, st.motion.window())?;
        if window.w * window.h > st.size.0 * st.size.1 * 0.9 {
            // There is nothing beside it.
            fade(&g.root, None, 0.0, st.motion.clear().mul_f32(0.5), Duration::ZERO)?;
            self.until = Instant::now() + st.motion.clear();
            return Ok(());
        }
        self.root.SetClip(&st.around(window)?)?;
        let hold = REST.max(g.left(Instant::now()).mul_f32(0.6));
        fade(&g.root, None, 0.0, st.motion.clear(), hold)?;
        self.until = Instant::now() + hold + st.motion.clear();
        Ok(())
    }
    /// No window came, or not where it was expected.
    pub fn turn_back(&mut self, st: &Stage, icon: Rect) -> Result<()> {
        let Some(g) = &self.glass else { return Ok(()) };
        g.move_to(Shape { rect: icon, radius: icon.w.min(icon.h) * 0.28 }, st.motion.retreat())?;
        let time = st.motion.clear();
        fade(&g.root, None, 0.0, time, Duration::ZERO)?;
        self.until = Instant::now() + time;
        Ok(())
    }
    pub fn end(self, thumbs: &mut Thumbs) {
        if let Ok(p) = self.root.Parent() {
            let _ = p.Children().and_then(|c| c.Remove(&self.root));
        }
        for f in self.flying {
            thumbs.land(f);
        }
    }
}

/// A rectangle with a hole in it.
fn all_but(factory: &ID2D1Factory1, whole: Rect, hole: Rect) -> Result<ID2D1PathGeometry1> {
    unsafe {
        let g = factory.CreatePathGeometry()?;
        let s = g.Open()?;
        s.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
        for r in [whole, hole] {
            let pt = |x, y| Vector2 { X: x, Y: y };
            s.BeginFigure(pt(r.x, r.y), D2D1_FIGURE_BEGIN_FILLED);
            for p in [pt(r.right(), r.y), pt(r.right(), r.bottom()), pt(r.x, r.bottom())] {
                s.AddLine(p);
            }
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        s.Close()?;
        Ok(g)
    }
}

/// How much of the way a spring has done after `t` of `end` seconds, and all of it at the end. On its own it is still half a
/// percent off then, or two if it does not bounce. That is 5 to 20 pixels on the way from the bar, and the picture would jump when
/// the real window takes its place. The difference is spread over the whole way, where nobody sees it.
fn way(s: Spring, t: f32, end: f32) -> f32 {
    let at = |t| s.sample(0.0, 0.0, 1.0, t).0;
    if t >= end {
        return 1.0;
    }
    at(t) + (1.0 - at(end)) * smooth(t / end)
}
/// The same spring, as much faster as it takes to have covered the window when it used to be nearly there. What is missing
/// then is seen: the real window comes out around its picture.
fn brisk(s: Spring) -> Spring {
    Spring { omega: s.omega * s.reach(COVERS) / s.reach(0.92), ..s }
}
/// How much of the way in is done: all of it when the real window comes (`there`), and never less after that, or the window would
/// show around its picture. A spring that bounces goes on to bounce above the window.
fn way_in(s: Spring, t: f32, there: f32, end: f32) -> f32 {
    let at = |t| s.sample(0.0, 0.0, 1.0, t).0;
    if t >= end {
        return 1.0;
    }
    let (missing, last) = (1.0 - at(there), 1.0 - at(end));
    if t < there {
        return at(t) + missing * smooth(t / there);
    }
    let more = at(t) + missing + (last - missing) * smooth((t - there) / (end - there));
    if s.zeta < 1.0 {
        more.max(1.0)
    } else {
        1.0
    }
}
/// How opaque a picture is that takes the place of a window. It has the colours of the window but not its opacity (`solid`).
/// It begins as it is, above a window that may stay for a frame or two, and is then as clear as that was.
fn leaves(solid: f32, t: f32) -> f32 {
    1.0 - (1.0 - solid) * smooth(t / BLEND)
}
/// The other way around: nothing shines through when the real window comes below it (`there`), and at the `end` it clears, so
/// what is different between the two is not seen all at once.
fn comes(solid: f32, t: f32, there: f32, end: f32) -> f32 {
    if t < end {
        solid + (1.0 - solid) * smooth((t - there + BLEND) / BLEND)
    } else {
        1.0 - smooth((t - end) / REST.as_secs_f32())
    }
}
fn between(a: Rect, b: Rect, k: f32) -> Rect {
    let m = |a: f32, b: f32| a + (b - a) * k;
    rect(m(a.x, b.x), m(a.y, b.y), m(a.w, b.w).max(1.0), m(a.h, b.h).max(1.0))
}
fn shrunk(r: Rect, k: f32) -> Rect {
    r.inset(r.w * (1.0 - k) / 2.0, r.h * (1.0 - k) / 2.0)
}
/// A picture that fills `r`.
fn pose(r: Rect) -> Pose {
    Pose { top: Edge { y: r.y, left: r.x, right: r.right() }, bottom: Edge { y: r.bottom(), left: r.x, right: r.right() } }
}

/// How a window goes into its icon: towards the bar, and narrower the closer it gets.
struct Fold {
    window: Rect,
    /// The middle of the icon, and half of the opening.
    x: f32,
    neck: f32,
    /// Where it disappears.
    end: f32,
    /// The edge of the window next to the bar's opposite, and the way from there to the end.
    start: f32,
    way: f32,
}
impl Fold {
    fn new(icon: Rect, window: Rect, top: bool) -> Option<Fold> {
        let (end, start) = if top { (icon.bottom() - icon.h * 0.2, window.bottom()) } else { (icon.y + icon.h * 0.2, window.y) };
        let way = end - start;
        let right_way = if top { way < 0.0 } else { way > 0.0 };
        (right_way && way.abs() > window.h * 0.5).then_some(Fold { window, x: icon.cx(), neck: icon.w * 0.3, end, start, way })
    }
    /// Where the edge above strip `row` is, or below the last one, when `k` of the way is done.
    fn edge(&self, row: f32, k: f32) -> Edge {
        let r = self.window;
        let fall = smooth((k - 0.22) / 0.78) * self.way;
        let y = r.y + r.h * row / ROWS as f32 + fall;
        // First the far end closes, then everything falls through.
        let e = smooth((y - self.start) / self.way) * smooth(k / 0.45);
        let m = |a: f32, b: f32| a + (b - a) * e;
        Edge { y, left: m(r.x, self.x - self.neck), right: m(r.right(), self.x + self.neck) }
    }
    fn strip(&self, row: usize, k: f32) -> Pose {
        Pose { top: self.edge(row as f32, k), bottom: self.edge(row as f32 + 1.0, k) }
    }
}

/// From the icon to the near edge of the window, and along one side of it to the middle of the far edge.
fn way_around(factory: &ID2D1Factory1, icon: Option<(f32, f32)>, r: Rect, q: f32, top: bool, right: bool) -> Result<ID2D1PathGeometry1> {
    let pt = |x, y| Vector2 { X: x, Y: y };
    let (near, far) = if top { (r.y, r.bottom()) } else { (r.bottom(), r.y) };
    let q = q.min(r.w / 2.0).min(r.h / 2.0);
    // Towards the side, and from the near edge to the far one.
    let (out, on) = (if right { 1.0 } else { -1.0 }, if top { 1.0 } else { -1.0 });
    let side = if right { r.right() } else { r.x };
    let arc = |x, y| D2D1_ARC_SEGMENT {
        point: pt(x, y),
        size: D2D_SIZE_F { width: q, height: q },
        rotationAngle: 0.0,
        sweepDirection: if right == top { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
        arcSize: D2D1_ARC_SIZE_SMALL,
    };
    unsafe {
        let g = factory.CreatePathGeometry()?;
        let s = g.Open()?;
        // Only if the icon is on the near side.
        match icon.filter(|i| (i.1 - near) * on < 0.0) {
            Some((x, y)) => {
                s.BeginFigure(pt(x, y), D2D1_FIGURE_BEGIN_HOLLOW);
                let half = (y + near) / 2.0;
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(x, half), point2: pt(r.cx(), half), point3: pt(r.cx(), near) });
            }
            None => s.BeginFigure(pt(r.cx(), near), D2D1_FIGURE_BEGIN_HOLLOW),
        }
        s.AddLine(pt(side - q * out, near));
        s.AddArc(&arc(side, near + q * on));
        s.AddLine(pt(side, far - q * on));
        s.AddArc(&arc(side - q * out, far));
        s.AddLine(pt(r.cx(), far));
        s.EndFigure(D2D1_FIGURE_END_OPEN);
        s.Close()?;
        Ok(g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_motion::{Speed, Style};

    fn all_motions() -> impl Iterator<Item = Motion> {
        [Style::Springy, Style::Calm].into_iter().flat_map(|style| [Speed::Relaxed, Speed::Normal, Speed::Snappy].map(|speed| Motion { style, speed, ..Default::default() }))
    }
    #[test]
    fn a_window_folds_into_its_icon_and_starts_whole() {
        for (icon, window, top) in [(rect(900.0, 1020.0, 44.0, 44.0), rect(300.0, 100.0, 800.0, 500.0), false), (rect(900.0, 10.0, 44.0, 44.0), rect(300.0, 400.0, 800.0, 500.0), true)] {
            let f = Fold::new(icon, window, top).unwrap();
            let h = window.h / ROWS as f32;
            for row in 0..ROWS {
                assert_eq!(f.strip(row, 0.0), pose(rect(300.0, window.y + h * row as f32, 800.0, h)));
                // At the end all of it is behind the edge, and as wide as the opening there.
                let p = f.strip(row, 1.0);
                for e in [p.top, p.bottom] {
                    assert!(if top { e.y <= f.end + 0.1 } else { e.y >= f.end - 0.1 }, "{e:?} {}", f.end);
                    assert!(e.left > icon.x && e.right < icon.right());
                }
            }
        }
    }
    #[test]
    fn a_picture_ends_exactly_in_its_place() {
        for m in all_motions() {
            let (s, eps) = (m.retreat().unwrap(), 0.02);
            let end = s.settle(eps);
            assert_eq!((way(s, 0.0, end), way(s, end, end)), (0.0, 1.0));
            // No jump just before, and nearly the spring on the way.
            assert!((way(s, end - 1.0 / 240.0, end) - 1.0).abs() < eps, "{m:?}");
            for i in 0..100 {
                let t = end * i as f32 / 100.0;
                assert!((way(s, t, end) - s.sample(0.0, 0.0, 1.0, t).0).abs() < eps * 8.0);
            }
        }
    }
    /// The real window came when its picture had done 92 percent of the way, and a ring of it jumped out around the picture.
    #[test]
    fn the_real_window_comes_when_its_picture_covers_it() {
        for m in all_motions() {
            let old = m.window().unwrap();
            let s = brisk(old);
            let (there, end) = (s.reach(COVERS), s.settle(0.003));
            assert!((there - old.reach(0.92)).abs() < 0.009, "nobody waits longer for it: {m:?}");
            let steps = (0..=1000).map(|i| (end + 0.1) * i as f32 / 1000.0);
            let all: Vec<f32> = steps.clone().map(|t| way_in(s, t, there, end)).collect();
            assert_eq!((all[0], all[1000]), (0.0, 1.0));
            assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.02), "{m:?} jumps");
            assert!(steps.zip(&all).filter(|(t, _)| *t >= there).all(|(_, k)| (1.0..1.05).contains(k)), "{m:?} leaves the window uncovered");
        }
    }
    /// A window that lets 10 percent through became 10 percent brighter or darker at once when its picture came or went.
    #[test]
    fn a_picture_of_a_clear_window_changes_its_opacity_slowly() {
        let solid = 0.9;
        let (there, end) = (0.2, 0.4);
        // What is seen of both, one above the other.
        let both = |t: f32| 1.0 - (1.0 - comes(solid, t, there, end)) * (1.0 - if t >= there { solid } else { 0.0 });
        let all: Vec<f32> = (0..=600).map(|i| both(i as f32 / 1000.0)).collect();
        assert!(all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.005), "{all:?}");
        assert_eq!((all[0], all[200], all[600]), (solid, 1.0, solid));
        assert_eq!((leaves(solid, 0.0), leaves(solid, 1.0)), (1.0, solid));
        assert!((0..=100).all(|i| leaves(1.0, i as f32 / 100.0) == 1.0));
    }
    #[test]
    fn few_strips_look_like_a_curve() {
        // The window manager makes the picture of every one again when a window comes or goes.
        const { assert!(ROWS <= 12) };
        let f = Fold::new(rect(900.0, 1020.0, 44.0, 44.0), rect(300.0, 100.0, 800.0, 500.0), false).unwrap();
        for (k, row) in (0..=50).flat_map(|k| (0..ROWS).map(move |r| (k as f32 / 50.0, r))) {
            let (p, curve) = (f.strip(row, k), f.edge(row as f32 + 0.5, k));
            assert!(((p.top.left + p.bottom.left) / 2.0 - curve.left).abs() < 3.0, "{k} {row}");
        }
    }
    #[test]
    fn strips_next_to_each_other_keep_together() {
        let f = Fold::new(rect(900.0, 1020.0, 44.0, 44.0), rect(300.0, 100.0, 800.0, 500.0), false).unwrap();
        for k in 0..=20 {
            let k = k as f32 / 20.0;
            assert!((1..ROWS).all(|i| f.strip(i - 1, k).bottom == f.strip(i, k).top), "{k}");
        }
    }
    #[test]
    fn a_window_on_the_bar_is_not_folded() {
        assert!(Fold::new(rect(900.0, 1020.0, 44.0, 44.0), rect(300.0, 900.0, 800.0, 500.0), false).is_none());
        assert!(Fold::new(rect(900.0, 10.0, 44.0, 44.0), rect(300.0, -400.0, 800.0, 420.0), true).is_none());
    }
    #[test]
    fn a_picture_fills_its_place() {
        let r = rect(100.0, 50.0, 400.0, 250.0);
        assert_eq!(between(r, rect(0.0, 0.0, 40.0, 40.0), 1.0), rect(0.0, 0.0, 40.0, 40.0));
        assert_eq!(shrunk(r, 1.0), r);
    }
}
