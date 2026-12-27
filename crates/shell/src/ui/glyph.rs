//! A glyph normally lives in the same painting as its label. Only while moving
//! do we leave that spot blank and put a small transparent layer over it.
use smooth_compose::{play, Gfx, Layer, Painter};
use smooth_core::color::Color;
use smooth_core::Rect;
use smooth_motion::glyphs::{gesture, Gesture, Pose};
use smooth_motion::{Motion, Style};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::ContainerVisual;
use windows_numerics::Vector3;

#[derive(Clone, Copy, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub r: Rect,
    pub size: f32,
    pub color: Color,
}

impl Glyph {
    fn same_slot(self, other: Self) -> bool {
        self.r == other.r && self.size == other.size && gesture(self.ch) == gesture(other.ch)
    }

    pub fn draw(self, p: &Painter, pose: Pose) {
        let r = self.r.offset(pose.x, pose.y);
        p.transformed((r.cx(), r.cy() + pose.pivot_y), pose.degrees, pose.scale, || p.icon(self.ch, r, self.size, self.color));
    }

    fn paint(self, layer: &Layer, k: f32) -> Result<Vector3> {
        // Integer pixel origin preserves the exact text rasterization at fractional DPI.
        let (x, y) = (((self.r.cx() - self.size) * k).floor(), ((self.r.cy() - self.size) * k).floor());
        let side = 2. * self.size + 2. / k;
        layer.paint(side, side, k, |p| p.icon(self.ch, self.r.offset(-x / k, -y / k), self.size, self.color))?;
        let pivot = gesture(self.ch).pose(0., self.size).pivot_y;
        layer.visual.SetCenterPoint(Vector3 { X: self.r.cx() * k - x, Y: (self.r.cy() + pivot) * k - y, Z: 0. })?;
        Ok(Vector3 { X: x, Y: y, Z: 0. })
    }
}

struct Moving {
    glyph: Glyph,
    layer: Layer,
    origin: Vector3,
    k: f32,
    start: Instant,
    time: Duration,
    calm: bool,
}

impl Moving {
    fn play(&mut self, now: Instant, motion: Motion, returning: bool) -> Result<()> {
        let g = gesture(self.glyph.ch);
        let phase = now.duration_since(self.start).as_secs_f32() / self.time.as_secs_f32();
        let home = [(1., g.home(g.sample(self.calm, phase, 0.)))];
        self.calm = motion.style == Style::Calm;
        self.start = now;
        self.time = motion.glyph(returning);
        let keys = if returning { &home[..] } else { g.keys(self.calm) };
        let animate = |name, base, factor| {
            let keys: Vec<_> = keys.iter().map(|(t, v)| (*t, base + factor * v)).collect();
            play::gesture(&self.layer.visual, name, &keys, self.time)
        };
        let unit = g.pose(1., self.glyph.size);
        match g {
            Gesture::Left | Gesture::Right | Gesture::Shake => animate(h!("Offset.X"), self.origin.X, unit.x * self.k),
            Gesture::Up | Gesture::Down => animate(h!("Offset.Y"), self.origin.Y, unit.y * self.k),
            Gesture::Pulse => {
                animate(h!("Scale.X"), 1., 1.)?;
                animate(h!("Scale.Y"), 1., 1.)
            }
            _ => animate(h!("RotationAngleInDegrees"), 0., 1.),
        }
    }
}

#[derive(Default)]
pub struct Animations {
    // Keep the identity, not a visual, when the pointer rests on a button.
    hot: Option<Glyph>,
    moving: Vec<Moving>,
    calm: bool,
}

impl Animations {
    pub fn draw(&self, p: &Painter, glyph: Glyph) {
        if self.moving.iter().any(|m| m.glyph.same_slot(glyph)) {
            return;
        }
        let g = gesture(glyph.ch);
        if self.hot.is_some_and(|h| h.same_slot(glyph)) && g == Gesture::Gear {
            glyph.draw(p, g.pose(g.held(self.calm), glyph.size));
        } else {
            p.icon(glyph.ch, glyph.r, glyph.size, glyph.color);
        }
    }

    /// The same list at another height is built anew. A pointer that rests on a
    /// symbol of it has not entered again, so nothing plays a second time.
    pub fn resting(old: &Self) -> Self {
        Animations { hot: old.hot, moving: vec![], calm: old.calm }
    }

    /// Return true only if a glyph must come out of the flat painting.
    pub fn enter(&mut self, gfx: &Rc<Gfx>, host: &ContainerVisual, k: f32, motion: Motion, next: Option<Glyph>) -> Result<bool> {
        if motion.reduced || self.hot == next {
            return Ok(false);
        }
        let now = Instant::now();
        let old = self.hot.take();
        self.calm = motion.style == Style::Calm;
        let mut repaint = false;
        for (glyph, returning) in [(old, true), (next, false)] {
            let Some(glyph) = glyph else { continue };
            if let Some(m) = self.moving.iter_mut().find(|m| m.glyph == glyph) {
                m.play(now, motion, returning)?;
                continue;
            }
            let held = gesture(glyph.ch).held(self.calm);
            if returning && held == 0. {
                continue;
            }
            let layer = gfx.layer()?;
            let origin = glyph.paint(&layer, k)?;
            layer.visual.SetOffset(origin)?;
            if returning {
                layer.visual.SetRotationAngleInDegrees(held)?;
            }
            let mut m = Moving { glyph, layer, origin, k, start: now, time: motion.glyph(false), calm: self.calm };
            m.play(now, motion, returning)?;
            host.Children()?.InsertAtTop(&m.layer.visual)?;
            self.moving.push(m);
            repaint = true;
        }
        self.hot = next;
        Ok(repaint)
    }

    fn remove(&mut self, host: &ContainerVisual, done: impl Fn(&Moving) -> bool) -> bool {
        let n = self.moving.len();
        self.moving.retain(|m| {
            if !done(m) {
                return true;
            }
            let _ = host.Children().and_then(|kids| kids.Remove(&m.layer.visual));
            false
        });
        self.moving.len() != n
    }

    /// A new volume level or colour replaces the pixels on the moving
    /// layer, not the motion. Discard layers whose slots have disappeared.
    pub fn reconcile(&mut self, host: &ContainerVisual, drawn: &[Glyph]) -> Result<()> {
        let find = |old: Glyph| drawn.iter().copied().find(|g| g.same_slot(old));
        self.hot = self.hot.and_then(find);
        self.remove(host, |m| find(m.glyph).is_none());
        for m in &mut self.moving {
            if let Some(new) = find(m.glyph).filter(|g| *g != m.glyph) {
                new.paint(&m.layer, m.k)?;
                m.glyph = new;
            }
        }
        Ok(())
    }

    pub fn finish(&mut self, host: &ContainerVisual, now: Instant) -> bool {
        self.remove(host, |m| now >= m.start + m.time)
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.moving.iter().map(|m| m.start + m.time).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::g;
    use windows::Win32::System::WinRT::*;

    #[test]
    fn only_a_moving_glyph_owns_a_layer_even_across_repaints() -> Result<()> {
        // Real compositor and painter, no target window, focus or mouse input.
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = Gfx::new()?;
        let host = gfx.compositor.CreateContainerVisual()?;
        let gear = Glyph { ch: g::SETTINGS, r: smooth_core::rect(0., 0., 32., 32.), size: 15., color: Color::BLACK };
        let paint = |a: &Animations| gfx.offscreen(40, 40, 1.25, |p| a.draw(p, gear));
        let mut a = Animations::default();
        let m = Motion::default();
        let original = paint(&a)?;
        assert!(original.iter().any(|b| *b != 0));
        assert!(!a.enter(&gfx, &host, 1.25, Motion { reduced: true, ..m }, Some(gear))?);
        assert!(a.enter(&gfx, &host, 1.25, m, Some(gear))?);
        let end = a.deadline().unwrap();
        a.reconcile(&host, &[gear])?;
        assert!(paint(&a)?.iter().all(|b| *b == 0));
        assert!(!a.enter(&gfx, &host, 1.25, m, Some(gear))?);
        assert_eq!(a.deadline(), Some(end));
        assert!(a.finish(&host, end));
        assert_eq!(host.Children()?.Count()?, 0);
        assert_ne!(original, paint(&a)?);
        assert!(!a.enter(&gfx, &host, 1.25, m, Some(gear))?);
        assert!(a.deadline().is_none());
        assert!(a.enter(&gfx, &host, 1.25, m, None)?);
        a.finish(&host, a.deadline().unwrap());
        assert_eq!(original, paint(&a)?);
        // A list that grew under a resting pointer: no second gesture, and none for a row that is gone.
        let bell = Glyph { ch: g::BELL, ..gear };
        a.enter(&gfx, &host, 1.25, m, Some(bell))?;
        let other = gfx.compositor.CreateContainerVisual()?;
        let mut b = Animations::resting(&a);
        b.reconcile(&other, &[bell])?;
        assert!(!b.enter(&gfx, &other, 1.25, m, Some(bell))?);
        assert!(b.deadline().is_none() && other.Children()?.Count()? == 0);
        b.reconcile(&other, &[])?;
        assert!(b.enter(&gfx, &other, 1.25, m, Some(bell))?);
        a.reconcile(&host, &[])?;
        for ch in [g::BELL, g::ADD, g::REFRESH, g::LEFT, g::DOWNLOAD, g::DELETE, g::PIN, g::WIFI[0]] {
            let item = Glyph { ch, ..gear };
            assert!(a.enter(&gfx, &host, 1.25, m, Some(item))?);
            a.enter(&gfx, &host, 1.25, m, None)?;
            a.enter(&gfx, &host, 1.25, m, Some(item))?;
            assert_eq!(host.Children()?.Count()?, 1);
            if ch == g::WIFI[0] {
                let changed = Glyph { ch: g::WIFI[1], ..item };
                let end = a.deadline();
                a.reconcile(&host, &[changed])?;
                assert!(!a.enter(&gfx, &host, 1.25, m, Some(changed))?);
                assert_eq!(a.deadline(), end);
            }
            a.reconcile(&host, &[])?;
            assert_eq!(host.Children()?.Count()?, 0);
            assert!(a.deadline().is_none());
        }
        Ok(())
    }
}
