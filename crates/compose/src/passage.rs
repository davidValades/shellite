//! A window opens, is put away or comes back. The window belongs to another program, so it is left alone: glass, light
//! and the picture the window manager has of it move above it, on their own, and are gone after a moment.
//! Everything is in physical pixels of the overlay.
use crate::glass::{fade, span, ui_color, Glass, GlassStyle, PathSource, Shape};
use crate::thumbs::{Flying, Pose, Thumbs};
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
/// Strips of a window that is folded.
const ROWS: usize = 48;

/// What all of them are made with.
pub struct Stage<'a> {
    pub gfx: &'a Rc<Gfx>,
    pub style: &'a GlassStyle,
    pub pal: &'a Palette,
    pub motion: Motion,
    pub size: (f32, f32),
    pub scale: f32,
    /// The bar is at the top edge.
    pub top: bool,
}

pub struct Passage {
    pub root: ContainerVisual,
    glass: Option<Glass>,
    flying: Option<Flying>,
    until: Instant,
}

impl Stage<'_> {
    fn begin(&self, time: Duration) -> Result<Passage> {
        Ok(Passage { root: self.gfx.compositor.CreateContainerVisual()?, glass: None, flying: None, until: Instant::now() + time })
    }
    fn glass(&self, at: Rect, radius: f32) -> Result<Glass> {
        let g = Glass::new(self.gfx, self.size)?;
        g.set_anchor(0.5, 0.5)?;
        g.style(self.style, self.pal)?;
        g.move_to(Shape { rect: at, radius }, None)?;
        g.show()?;
        Ok(g)
    }
    fn whole(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }

    /// Glass lies over a window that has just come, and clears.
    pub fn mist(&self, window: Rect) -> Result<Passage> {
        let (hold, time) = (REST, self.motion.clear());
        let mut p = self.begin(hold + time)?;
        let g = self.glass(window, CORNER * self.scale)?;
        fade(&g.root, None, 0.0, time, hold)?;
        p.root.Children()?.InsertAtTop(&g.root)?;
        p.glass = Some(g);
        Ok(p)
    }

    /// Glass sets out for the place of a window. It stays there until `arrive` or `turn_back`, for `patience` at most.
    pub fn send(&self, picture: Option<&Bitmap>, from: Rect, to: Rect, patience: Duration) -> Result<Passage> {
        let mut p = self.begin(patience)?;
        let g = self.glass(from, from.h.min(from.w) * 0.28)?;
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

    /// The picture of a window dissolves where the window was.
    pub fn dissolve(&self, thumbs: &mut Thumbs, source: isize, window: Rect) -> Result<Option<Passage>> {
        let time = self.motion.clear();
        let mut p = self.begin(time)?;
        let secs = time.as_secs_f32();
        p.flying = thumbs.fly(source, CORNER * self.scale, self.whole(), 1, secs, |size, _, t| {
            let k = smooth(t / secs);
            pose(shrunk(window, 1.0 - 0.05 * k), size, 1.0 - k)
        });
        Ok(p.flying.is_some().then_some(p))
    }

    /// A window that has just been shown flies out of its icon. The real one is there already, behind glass.
    pub fn land(&self, thumbs: &mut Thumbs, source: isize, icon: Rect, window: Rect) -> Result<Option<Passage>> {
        let Some(s) = self.motion.window() else { return Ok(None) };
        let time = Duration::from_secs_f32(s.settle(0.003));
        let mut p = self.begin(time + REST)?;
        p.flying = self.fly_between(thumbs, source, s, icon, window, time, |t| smooth(t / 0.06));
        if p.flying.is_none() {
            return Ok(None);
        }
        let g = self.glass(window, CORNER * self.scale)?;
        // Out of sight behind the picture by then.
        fade(&g.root, None, 0.0, REST, time.saturating_sub(REST))?;
        p.root.Children()?.InsertAtTop(&g.root)?;
        p.glass = Some(g);
        Ok(Some(p))
    }

    /// The picture of a window shrinks into the icon (`away`) or grows out of it, with or without glass. Growing, it
    /// says when the real window is to be there.
    #[allow(clippy::too_many_arguments)]
    pub fn fly(&self, thumbs: &mut Thumbs, source: isize, icon: Rect, window: Rect, away: bool, glass: bool, badge: Option<&Bitmap>) -> Result<Option<(Passage, Duration)>> {
        let Some(s) = (if away { self.motion.retreat() } else { self.motion.window() }) else { return Ok(None) };
        let time = Duration::from_secs_f32(s.settle(if away { 0.02 } else { 0.003 }));
        let there = Duration::from_secs_f32(s.reach(0.92));
        let (from, to) = if away { (window, icon) } else { (icon, window) };
        let hide = REST + REST;
        let mut p = if glass {
            let p = self.send(badge, from, to, time + REST)?;
            if let Some(g) = &p.glass {
                g.move_to(Shape { rect: to, radius: if away { icon.w.min(icon.h) * 0.28 } else { CORNER * self.scale } }, Some(s))?;
                fade(&g.root, None, 0.0, REST, if away { time.saturating_sub(REST) } else { time })?;
            }
            p
        } else {
            self.begin(time + if away { Duration::ZERO } else { REST })?
        };
        let end = time.as_secs_f32();
        p.flying = self.fly_between(thumbs, source, s, from, to, time, |t| match (glass, away) {
            (true, true) => 1.0 - smooth(t / hide.as_secs_f32()),
            (true, false) => smooth((t - 0.05) / hide.as_secs_f32()),
            (false, true) => 1.0 - smooth((t / end - 0.45) / 0.4),
            (false, false) => smooth(t / 0.05),
        });
        Ok(p.flying.is_some().then_some((p, there)))
    }
    #[allow(clippy::too_many_arguments)]
    fn fly_between(&self, thumbs: &mut Thumbs, source: isize, s: Spring, from: Rect, to: Rect, time: Duration, opacity: impl Fn(f32) -> f32) -> Option<Flying> {
        let end = time.as_secs_f32();
        thumbs.fly(source, CORNER * self.scale, self.whole(), 1, end, |size, _, t| pose(between(from, to, way(s, t, end)), size, opacity(t)))
    }

    /// The window is folded into the icon strip by strip, or unfolds. `None` when it is too close to the bar for that.
    pub fn funnel(&self, thumbs: &mut Thumbs, source: isize, icon: Rect, window: Rect, away: bool) -> Result<Option<(Passage, Duration)>> {
        let Some(f) = Fold::new(icon, window, self.top) else { return Ok(None) };
        let time = self.motion.fold();
        if time.is_zero() {
            return Ok(None);
        }
        let mut p = self.begin(time + if away { Duration::ZERO } else { REST })?;
        let clip = if self.top { rect(0.0, f.end, self.size.0, self.size.1 - f.end) } else { rect(0.0, 0.0, self.size.0, f.end) };
        let secs = time.as_secs_f32();
        p.flying = thumbs.fly(source, 0.0, clip, ROWS, secs, |size, row, t| {
            let k = smooth(t / secs);
            f.strip(size, (row as f32 + 0.5) / ROWS as f32, if away { k } else { 1.0 - k })
        });
        Ok(p.flying.is_some().then_some((p, time.mul_f32(0.88))))
    }
}

impl Passage {
    /// When it can go.
    pub fn until(&self) -> Instant {
        self.until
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
        if let Some(f) = self.flying {
            thumbs.land(f);
        }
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
fn between(a: Rect, b: Rect, k: f32) -> Rect {
    let m = |a: f32, b: f32| a + (b - a) * k;
    rect(m(a.x, b.x), m(a.y, b.y), m(a.w, b.w).max(1.0), m(a.h, b.h).max(1.0))
}
fn shrunk(r: Rect, k: f32) -> Rect {
    r.inset(r.w * (1.0 - k) / 2.0, r.h * (1.0 - k) / 2.0)
}
/// A picture of this size, so that it fills `r`.
fn pose(r: Rect, size: (f32, f32), opacity: f32) -> Pose {
    Pose { x: r.x, y: r.y, scale: (r.w / size.0, r.h / size.1), opacity }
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
    /// The strip in the middle of which `at` of the picture lies, when `k` of the way is done.
    fn strip(&self, size: (f32, f32), at: f32, k: f32) -> Pose {
        let r = self.window;
        let fall = smooth((k - 0.22) / 0.78) * self.way;
        let y = r.y + r.h * at + fall;
        // First the far end closes, then everything falls through.
        let e = smooth((y - self.start) / self.way) * smooth(k / 0.45);
        let m = |a: f32, b: f32| a + (b - a) * e;
        let (x0, x1) = (m(r.x, self.x - self.neck), m(r.right(), self.x + self.neck));
        Pose { x: x0, y: r.y + fall, scale: ((x1 - x0) / size.0, r.h / size.1), opacity: 1.0 }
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
    const SIZE: (f32, f32) = (800.0, 500.0);

    fn ends(p: Pose) -> (f32, f32) {
        (p.x, p.x + p.scale.0 * SIZE.0)
    }
    #[test]
    fn a_window_folds_into_its_icon_and_starts_whole() {
        for (icon, window, top) in [(rect(900.0, 1020.0, 44.0, 44.0), rect(300.0, 100.0, 800.0, 500.0), false), (rect(900.0, 10.0, 44.0, 44.0), rect(300.0, 400.0, 800.0, 500.0), true)] {
            let f = Fold::new(icon, window, top).unwrap();
            for at in [0.01, 0.5, 0.99] {
                assert_eq!(f.strip(SIZE, at, 0.0), Pose { x: 300.0, y: window.y, scale: (1.0, 1.0), opacity: 1.0 });
                // At the end all of it is behind the edge, and as wide as the opening there.
                let p = f.strip(SIZE, at, 1.0);
                let y = p.y + at * 500.0;
                assert!(if top { y <= f.end } else { y >= f.end }, "{y} {}", f.end);
                let (l, r) = ends(p);
                assert!(l > icon.x && r < icon.right());
            }
        }
    }
    #[test]
    fn a_picture_ends_exactly_in_its_place() {
        use smooth_motion::{Speed, Style};
        for style in [Style::Springy, Style::Calm] {
            for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
                let m = Motion { style, speed, ..Default::default() };
                for (s, eps) in [(m.window().unwrap(), 0.003), (m.retreat().unwrap(), 0.02)] {
                    let end = s.settle(eps);
                    assert_eq!((way(s, 0.0, end), way(s, end, end)), (0.0, 1.0));
                    // No jump just before, and nearly the spring on the way.
                    assert!((way(s, end - 1.0 / 240.0, end) - 1.0).abs() < eps, "{style:?} {speed:?}");
                    for i in 0..100 {
                        let t = end * i as f32 / 100.0;
                        assert!((way(s, t, end) - s.sample(0.0, 0.0, 1.0, t).0).abs() < eps * 8.0);
                    }
                }
            }
        }
    }
    #[test]
    fn strips_next_to_each_other_keep_together() {
        let f = Fold::new(rect(900.0, 1020.0, 44.0, 44.0), rect(300.0, 100.0, 800.0, 500.0), false).unwrap();
        for k in 0..=20 {
            let all: Vec<_> = (0..ROWS).map(|i| ends(f.strip(SIZE, (i as f32 + 0.5) / ROWS as f32, k as f32 / 20.0))).collect();
            assert!(all.windows(2).all(|w| (w[0].0 - w[1].0).abs() < 26.0 && (w[0].1 - w[1].1).abs() < 26.0), "{k}");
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
        assert_eq!(pose(r, SIZE, 1.0), Pose { x: 100.0, y: 50.0, scale: (0.5, 0.5), opacity: 1.0 });
        assert_eq!(between(r, rect(0.0, 0.0, 40.0, 40.0), 1.0), rect(0.0, 0.0, 40.0, 40.0));
        assert_eq!(shrunk(r, 1.0), r);
    }
}
