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
        if gesture(self.ch).in_place() && pose.degrees != 0. {
            if let Some((x, y, down)) = p.ink(self.ch, self.r, self.size) {
                return p.transformed((x, y), pose.degrees, pose.scale, || p.icon(self.ch, self.r.offset(0., down), self.size, self.color));
            }
        }
        let r = self.r.offset(pose.x, pose.y);
        p.transformed((r.cx(), r.cy() + pose.pivot_y), pose.degrees, pose.scale, || p.icon(self.ch, r, self.size, self.color));
    }

    fn paint(self, layer: &Layer, k: f32) -> Result<Vector3> {
        // Integer pixel origin preserves the exact text rasterization at fractional DPI.
        let (x, y) = (((self.r.cx() - self.size) * k).floor(), ((self.r.cy() - self.size) * k).floor());
        let side = 2. * self.size + 2. / k;
        let (g, r) = (gesture(self.ch), self.r.offset(-x / k, -y / k));
        let mut pivot = (r.cx(), r.cy() + g.pose(0., self.size).pivot_y);
        layer.paint(side, side, k, |p| {
            p.icon(self.ch, r, self.size, self.color);
            if let Some((x, y, _)) = p.ink(self.ch, r, self.size).filter(|_| g.in_place()) {
                pivot = (x, y);
            }
        })?;
        layer.visual.SetCenterPoint(Vector3 { X: pivot.0 * k, Y: pivot.1 * k, Z: 0. })?;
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

    #[test]
    fn what_turns_stays_in_its_place() -> Result<()> {
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = Gfx::new()?;
        let mut worst = vec![];
        for (ch, size) in [(g::CLOSE, 15.), (g::CLOSE, 12.), (g::ADD, 15.), (g::SETTINGS, 15.), (g::REFRESH, 15.), (g::RESTART, 14.)] {
            for k in [1f32, 1.25, 1.5, 2.] {
                let glyph = Glyph { ch, r: smooth_core::rect(4., 4., 32., 32.), size, color: Color::BLACK };
                let side = (40. * k) as u32;
                // The middle of the ink. Of a round arrow, that of its circle: the head weighs on one side.
                let middle = |degrees: f32| -> Result<(f32, f32)> {
                    let px = gfx.offscreen(side, side, k, |p| glyph.draw(p, Pose { degrees, ..gesture(ch).pose(0., size) }))?;
                    let ink: Vec<_> = px.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] > 0).map(|(i, p)| ((i as u32 % side) as f32, (i as u32 / side) as f32, p[3] as f32)).collect();
                    let mean = |v: &[(f32, f32, f32)]| {
                        let all: f32 = v.iter().map(|p| p.2).sum();
                        (v.iter().map(|p| p.0 * p.2).sum::<f32>() / all, v.iter().map(|p| p.1 * p.2).sum::<f32>() / all)
                    };
                    let mut c = mean(&ink);
                    if gesture(ch) == Gesture::Spin {
                        // Pull towards the ring until what lies on it is equally far on all sides.
                        for _ in 0..200 {
                            let far = |p: &(f32, f32, f32)| (p.0 - c.0).hypot(p.1 - c.1);
                            let mut all: Vec<_> = ink.iter().map(far).collect();
                            all.sort_by(f32::total_cmp);
                            let ring = all[all.len() / 2];
                            let on: Vec<_> = ink
                                .iter()
                                .filter(|p| (far(p) - ring).abs() < 1.2 * k)
                                .map(|p| {
                                    let d = far(p);
                                    ((p.0 - c.0) * (1. - ring / d), (p.1 - c.1) * (1. - ring / d), p.2)
                                })
                                .collect();
                            let m = mean(&on);
                            c = (c.0 + m.0, c.1 + m.1);
                        }
                    }
                    Ok(c)
                };
                let still = middle(0.)?;
                let mut far = 0f32;
                for i in 1..=24 {
                    let at = middle(15. * i as f32)?;
                    far = far.max((at.0 - still.0).hypot(at.1 - still.1));
                }
                // The layer the compositor turns has the same middle.
                let layer = gfx.layer()?;
                let origin = glyph.paint(&layer, k)?;
                let c = layer.visual.CenterPoint()?;
                let live = (origin.X + c.X - 0.5 - still.0).hypot(origin.Y + c.Y - 0.5 - still.1);
                println!("{:04X} {size} at {k}: {far:.2} px, layer {live:.2} px", ch as u32);
                worst.push(far.max(live));
            }
        }
        assert!(worst.iter().all(|far| *far <= 0.5), "{worst:.2?}");
        Ok(())
    }
}
