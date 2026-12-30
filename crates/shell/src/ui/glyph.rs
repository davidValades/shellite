//! A glyph normally lives in the same painting as its label. Only while moving
//! do we leave that spot blank and put a small transparent layer over it.
use smooth_compose::{play, Gfx, Layer, Painter};
use smooth_core::color::Color;
use smooth_core::Rect;
use smooth_motion::glyphs::{gesture, Gesture, Pose};
use smooth_motion::icons::{Icon, SIDE, STEPS};
use smooth_motion::{Motion, Style};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::ContainerVisual;
use windows_numerics::{Vector2, Vector3};

#[derive(Clone, Copy, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub r: Rect,
    pub size: f32,
    pub color: Color,
}

impl Glyph {
    // Smooth whole turns already have a compositor rotation with a measured
    // Fluent ink pivot. Keep it for refresh and restart at fractional DPI.
    fn artwork(self) -> Option<Icon> {
        Icon::get(self.ch).filter(|_| gesture(self.ch) != Gesture::Spin)
    }

    fn bitmap(self, icon: Icon, frame: usize) -> Rc<smooth_compose::Bitmap> {
        let c = self.color;
        let bgra = [c.b, c.g, c.r, c.a].map(|v| (v * 255.).round() as u8);
        let mut data = vec![0; SIDE * SIDE * 4];
        icon.pixels(frame, bgra, &mut data);
        smooth_compose::Bitmap::new(SIDE as u32, SIDE as u32, data)
    }

    pub fn preview(self, p: &Painter, t: f32, calm: bool) {
        if let Some(icon) = self.artwork() {
            let frame = (t.clamp(0., 1.) * STEPS as f32).round() as usize;
            p.image_fit(&self.bitmap(icon, frame), self.r.center(self.size, self.size), 1.);
        } else {
            let g = gesture(self.ch);
            self.draw(p, g.pose(g.sample(calm, t, 0.), self.size));
        }
    }

    pub fn still(self, p: &Painter) {
        if let Some(icon) = self.artwork() {
            let c = self.color;
            let bgra = [c.b, c.g, c.r, c.a].map(|v| (v * 255.).round() as u8);
            let bmp = p.shared().cached_still((self.ch as u64, bgra), || self.bitmap(icon, 0));
            p.image_fit(&bmp, self.r.center(self.size, self.size), 1.);
        } else {
            p.icon(self.ch, self.r, self.size, self.color)
        }
    }

    // One vertically stacked strip per active glyph. The compositor steps the
    // brush by whole pixels, without waking the UI thread for each frame.
    fn strip(self, icon: Icon, layer: &Layer, k: f32) -> Result<Vector3> {
        let side = (self.size * k).ceil() + 4.;
        layer.paint(side, side * STEPS as f32, 1., |p| {
            for i in 0..STEPS {
                let d = self.size * k;
                let pad = (side - d) / 2.;
                p.image_fit(&self.bitmap(icon, i + 1), Rect { x: pad, y: pad + i as f32 * side, w: d, h: d }, 1.);
            }
        })?;
        layer.visual.SetSize(Vector2 { X: side, Y: side })?;
        layer.visual.SetCenterPoint(Vector3 { X: side / 2., Y: side / 2., Z: 0. })?;
        Ok(Vector3 { X: self.r.cx() * k - side / 2., Y: self.r.cy() * k - side / 2., Z: 0. })
    }
}
fn run_strip(layer: &Layer, time: Duration) -> Result<()> {
    let c = layer.visual.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    let step = c.CreateStepEasingFunctionWithStepCount((STEPS - 1) as i32)?;
    a.InsertKeyFrame(0., 0.)?;
    a.InsertKeyFrameWithEasingFunction(1., -layer.visual.Size()?.Y * (STEPS - 1) as f32, &step)?;
    a.SetDuration(windows::Foundation::TimeSpan { Duration: (time.as_nanos() / 100) as i64 })?;
    layer.brush().StartAnimation(h!("Offset.Y"), &a)
}

impl Glyph {
    fn same_slot(self, other: Self) -> bool {
        (self.r.cx() - other.r.cx()).abs() <= 14.
            && (self.r.cy() - other.r.cy()).abs() <= 6.
            && self.size == other.size
            && self.artwork().is_some() == other.artwork().is_some()
            && gesture(self.ch) == gesture(other.ch)
    }

    pub fn draw(self, p: &Painter, pose: Pose) {
        if self.artwork().is_some() {
            return p.transformed((self.r.cx(), self.r.cy()), pose.degrees, pose.scale, || self.still(p));
        }
        if gesture(self.ch).in_place() && pose.degrees != 0. {
            if let Some((x, y, down)) = p.ink(self.ch, self.r, self.size) {
                return p.transformed((x, y), pose.degrees, pose.scale, || p.icon(self.ch, self.r.offset(0., down), self.size, self.color));
            }
        }
        let r = self.r.offset(pose.x, pose.y);
        p.transformed((r.cx(), r.cy() + pose.pivot_y), pose.degrees, pose.scale, || p.icon(self.ch, r, self.size, self.color));
    }

    fn paint(self, layer: &Layer, k: f32) -> Result<Vector3> {
        if let Some(icon) = self.artwork() {
            return self.strip(icon, layer, k);
        }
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
        if self.glyph.artwork().is_some() {
            if returning {
                return Ok(());
            }
            self.start = now;
            self.time = motion.glyph(false);
            return run_strip(&self.layer, self.time);
        }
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

const HOVER_COOLDOWN: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub struct Animations {
    // Keep the identity, not a visual, when the pointer rests on a button.
    hot: Option<Glyph>,
    moving: Vec<Moving>,
    cooldown: Vec<(Glyph, Instant)>,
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
            glyph.still(p);
        }
    }

    pub fn restart_hot(&mut self) {
        if let Some(h) = self.hot.take() {
            self.cooldown.retain(|(g, _)| !g.same_slot(h));
        }
    }

    pub fn restart(&mut self, glyph: Option<Glyph>) {
        if let Some(g) = glyph {
            self.cooldown.retain(|(c, _)| !c.same_slot(g));
        }
        if self.hot == glyph {
            self.hot = None;
        }
    }

    /// The same list at another height is built anew. A pointer that rests on a
    /// symbol of it has not entered again, so nothing plays a second time.
    pub fn resting(old: &Self) -> Self {
        Animations { hot: old.hot, moving: vec![], cooldown: old.cooldown.clone(), calm: old.calm }
    }

    /// Return true only if a glyph must come out of the flat painting.
    pub fn enter(&mut self, gfx: &Rc<Gfx>, host: &ContainerVisual, k: f32, motion: Motion, next: Option<Glyph>) -> Result<bool> {
        if motion.reduced || self.hot == next {
            return Ok(false);
        }
        let now = Instant::now();
        self.cooldown.retain(|(_, at)| now.saturating_duration_since(*at) < HOVER_COOLDOWN);
        let old = self.hot.take();
        self.calm = motion.style == Style::Calm;
        let mut repaint = false;
        for (glyph, returning) in [(old, true), (next, false)] {
            let Some(glyph) = glyph else { continue };
            if let Some(m) = self.moving.iter_mut().find(|m| m.glyph.same_slot(glyph)) {
                if !returning && glyph.artwork().is_some() {
                    continue;
                }
                m.play(now, motion, returning)?;
                continue;
            }
            if returning && glyph.artwork().is_some() {
                continue;
            }
            if !returning && self.cooldown.iter().any(|(g, _)| g.same_slot(glyph)) {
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
            if !returning {
                self.cooldown.retain(|(g, _)| !g.same_slot(glyph));
                self.cooldown.push((glyph, now));
            }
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
        self.cooldown.retain(|(g, _)| find(*g).is_some());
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

struct CloseVisual {
    group: ContainerVisual,
    disc: Layer,
    cross: Layer,
    down: bool,
}

/// Red circle and contracting white cross for a close button, driven by the compositor.
pub struct CloseHighlight<K> {
    live: Option<CloseVisual>,
    active: Option<(K, Rect)>,
    turn: Option<Duration>,
}

impl<K> Default for CloseHighlight<K> {
    fn default() -> Self {
        Self { live: None, active: None, turn: None }
    }
}

pub fn paint_close_disc(p: &Painter, r: Rect, down: bool) {
    let side = r.w.min(r.h);
    let box_r = r.center(side, side);
    p.fill(box_r, side / 2., smooth_core::color::rgb(if down { 0xa52619 } else { 0xc42b1c }));
}

impl<K: Copy + PartialEq> CloseHighlight<K> {
    pub fn show(&mut self, gfx: &Rc<Gfx>, host: &ContainerVisual, k: f32, motion: Motion, animated_icons: bool, next: Option<(K, Rect)>) -> Result<()> {
        if self.active == next {
            return Ok(());
        }
        let fade_time = motion.content_in().mul_f32(0.6);
        let Some((key, r)) = next else {
            if self.active.take().is_some() {
                if let Some(v) = &self.live {
                    smooth_compose::glass::fade(&v.group, None, 0., fade_time, Duration::ZERO)?;
                    self.turn = None;
                }
            }
            return Ok(());
        };
        if self.live.is_none() {
            let group = gfx.compositor.CreateContainerVisual()?;
            let disc = gfx.layer()?;
            let cross = gfx.layer()?;
            let kids = group.Children()?;
            kids.InsertAtTop(&disc.visual)?;
            kids.InsertAtTop(&cross.visual)?;
            group.SetOpacity(0.)?;
            host.Children()?.InsertAtTop(&group)?;
            self.live = Some(CloseVisual { group, disc, cross, down: false });
        }
        let v = self.live.as_mut().unwrap();
        let kids = host.Children()?;
        let _ = kids.Remove(&v.group);
        kids.InsertAtTop(&v.group)?;

        let side = r.w.min(r.h);
        let box_r = r.center(side, side);
        let (ox, oy) = ((box_r.x * k).floor(), (box_r.y * k).floor());
        let local_box = box_r.offset(-ox / k, -oy / k);
        let local_r = r.offset(-ox / k, -oy / k);
        let pad = 2. / k;
        v.disc.paint(local_box.x + side + pad, local_box.y + side + pad, k, |p| paint_close_disc(p, local_box, false))?;
        let origin = Glyph { ch: crate::ui::g::CLOSE, r: local_r, size: 15., color: Color::WHITE }.paint(&v.cross, k)?;
        v.cross.visual.SetOffset(origin)?;
        v.down = false;
        v.group.SetOffset(Vector3 { X: ox, Y: oy, Z: 0. })?;
        smooth_compose::glass::fade(&v.group, Some(0.), 1., fade_time, Duration::ZERO)?;
        if !motion.reduced && animated_icons {
            let dur = motion.glyph(false);
            run_strip(&v.cross, dur)?;
            self.turn = Some(dur);
        } else {
            v.cross.brush().StopAnimation(h!("Offset.Y"))?;
            v.cross.brush().SetOffset(Vector2 { X: 0., Y: -v.cross.visual.Size()?.Y * (STEPS - 1) as f32 })?;
            self.turn = None;
        }
        self.active = Some((key, r));
        Ok(())
    }

    pub fn press(&mut self, k: f32, key: K, down: bool) -> Result<()> {
        let Some((_, r)) = self.active.filter(|(active, _)| *active == key) else { return Ok(()) };
        let Some(v) = &mut self.live else { return Ok(()) };
        if v.down == down {
            return Ok(());
        }
        if let Some(dur) = self.turn.filter(|_| down) {
            run_strip(&v.cross, dur)?;
        }
        v.down = down;
        let side = r.w.min(r.h);
        let box_r = r.center(side, side);
        let (ox, oy) = ((box_r.x * k).floor(), (box_r.y * k).floor());
        let local_box = box_r.offset(-ox / k, -oy / k);
        let pad = 2. / k;
        v.disc.paint(local_box.x + side + pad, local_box.y + side + pad, k, |p| paint_close_disc(p, local_box, down))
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

    #[test]
    fn close_highlight_paints_red_disc_and_contracts_white_cross() -> Result<()> {
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let _queue =
            unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
        let gfx = Gfx::new()?;
        for k in [1., 1.25, 1.5, 2.] {
            let (w, h) = ((34. * k) as u32, (24. * k) as u32);
            for (down, bg) in [(false, [28, 43, 196, 255]), (true, [25, 38, 165, 255])] {
                let pixels = gfx.offscreen(w, h, k, |p| paint_close_disc(p, p.area(), down))?;
                let px = pixels.as_chunks::<4>().0;
                assert_eq!(px[0][3], 0);
                assert!(px.contains(&bg));
            }
        }
        let host = gfx.compositor.CreateContainerVisual()?;
        let mut close = CloseHighlight::<u8>::default();
        let m = Motion::default();
        let r = smooth_core::rect(10., 8., 28., 28.);
        close.show(&gfx, &host, 1.25, m, true, Some((1, r)))?;
        assert_eq!(host.Children()?.Count()?, 1);
        assert!(close.turn.is_some());
        close.press(1.25, 1, true)?;
        assert!(close.live.as_ref().unwrap().down);
        close.press(1.25, 1, false)?;
        assert!(!close.live.as_ref().unwrap().down);
        close.show(&gfx, &host, 1.25, m, true, None)?;
        assert!(close.active.is_none() && close.turn.is_none());
        Ok(())
    }
}
