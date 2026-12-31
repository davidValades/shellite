//! The rectangle that chooses icons on the desktop, as a piece of glass in the accent colour. The middle stays clear, because
//! the icons are below it; what makes it glass is the light in its edge. One small picture is stretched to any size by the
//! compositor, so following the pointer costs two numbers. Nothing of it exists while nobody drags.
use crate::win;
use smooth_compose::{Gfx, Layer};
use smooth_core::color::{Color, Palette};
use smooth_platform::desk_select::Band;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// Sizes in units of the interface: the shadow outside, the round corners and the light inside the edge.
const REACH: f32 = 14.0;
const CORNER: f32 = 11.0;
const EDGE: f32 = 13.0;

pub struct Lasso {
    window: isize,
    origin: (i32, i32),
    _target: DesktopWindowTarget,
    glass: SpriteVisual,
    nine: CompositionNineGridBrush,
    _picture: Layer,
    reach: f32,
    /// From the edge of the glass to where the picture may be stretched.
    border: f32,
}

impl Lasso {
    pub fn new(gfx: &Rc<Gfx>, p: &Palette, tint: f32, scale: f32, desktop: isize) -> Result<Lasso> {
        let (window, origin) = win::above_desktop(desktop)?;
        Self::inside(gfx, p, tint, scale, window, origin).inspect_err(|_| win::destroy(window))
    }
    fn inside(gfx: &Rc<Gfx>, p: &Palette, tint: f32, scale: f32, window: isize, origin: (i32, i32)) -> Result<Lasso> {
        let c = &gfx.compositor;
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(window), false)? };
        let (reach, border) = ((REACH * scale).round(), (CORNER.max(EDGE) * scale).round() + 1.0);
        let n = ((reach + border) * 2.0) as u32 + 2;
        let picture = gfx.layer()?;
        let px = pixels(n, reach, scale, p, tint);
        picture.paint(n as f32, n as f32, 1.0, |b| b.raw(n, n, &px))?;
        picture.stretch()?;
        let nine = c.CreateNineGridBrush()?;
        nine.SetInsets(reach + border)?;
        nine.SetSource(picture.brush())?;
        let glass = c.CreateSpriteVisual()?;
        glass.SetBrush(&nine)?;
        target.SetRoot(&glass)?;
        win::visible(window, true);
        Ok(Lasso { window, origin, _target: target, glass, nine, _picture: picture, reach, border })
    }
    pub fn follow(&self, b: Band) -> Result<()> {
        let (l, t, r, d) = b.rect;
        let (w, h) = ((r - l) as f32, (d - t) as f32);
        let (k, reach) = fit(w, h, self.reach, self.border);
        self.nine.SetInsetScales(k)?;
        self.glass.SetOffset(Vector3 { X: (l - self.origin.0) as f32 - reach, Y: (t - self.origin.1) as f32 - reach, Z: 0.0 })?;
        self.glass.SetSize(Vector2 { X: w + reach * 2.0, Y: h + reach * 2.0 })?;
        // The one before may still have been on its way out.
        smooth_compose::glass::fade(&self.glass, None, 1.0, Duration::ZERO, Duration::ZERO)
    }
    pub fn fade(&self, time: Duration) -> Result<()> {
        smooth_compose::glass::fade(&self.glass, None, 0.0, time, Duration::ZERO)
    }
}
impl Drop for Lasso {
    fn drop(&mut self) {
        win::destroy(self.window);
    }
}

/// A rectangle smaller than its own corners gets smaller ones: how much of them, and of the shadow.
fn fit(w: f32, h: f32, reach: f32, border: f32) -> (f32, f32) {
    let k = (w.min(h) / (border * 2.0)).clamp(0.02, 1.0);
    (k, reach * k)
}

/// The glass at one point. `d`: how far outside its edge, negative inside. `y`: from 0 at the top to 1 at the bottom, as the
/// light comes from above. The colour is not multiplied by its opacity.
fn shade(d: f32, y: f32, scale: f32, p: &Palette, tint: f32) -> Color {
    let inside = (0.5 - d).clamp(0.0, 1.0);
    let shadow = (1.0 - d.max(0.0) / (REACH * scale)).clamp(0.0, 1.0).powi(2) * if p.dark { 0.30 } else { 0.18 };
    let strength = ((tint - 0.3) / 0.65).clamp(0.0, 1.0);
    let glow = (1.0 + d / (EDGE * scale)).clamp(0.0, 1.0).powi(2);
    let light = 1.0 - 0.45 * y;
    // Body, light gathered in the edge, and the line where the glass ends.
    let mut c = p.accent.alpha(0.13 + 0.13 * strength);
    c = over(p.accent.mix(Color::WHITE, 0.35).alpha(glow * light * 0.42), c);
    let line = (1.0 - (d + 0.8 * scale).abs() / (0.9 * scale)).clamp(0.0, 1.0);
    c = over(p.accent.mix(Color::WHITE, 0.72).alpha(line * (0.92 - 0.42 * y)), c);
    over(c.alpha(c.a * inside), Color::BLACK.alpha(shadow * (1.0 - inside)))
}
fn over(a: Color, b: Color) -> Color {
    let alpha = a.a + b.a * (1.0 - a.a);
    if alpha <= 0.0 {
        return a;
    }
    let m = |x: f32, y: f32| (x * a.a + y * b.a * (1.0 - a.a)) / alpha;
    Color { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: alpha }
}
/// Blue, green, red and opacity, multiplied.
fn pixels(n: u32, reach: f32, scale: f32, p: &Palette, tint: f32) -> Vec<u8> {
    let (half, corner) = (n as f32 / 2.0, CORNER * scale);
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            let c = shade(d, (y as f32 + 0.5) / n as f32, scale, p, tint);
            out.extend([c.b * c.a, c.g * c.a, c.r * c.a, c.a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::color::rgb;

    #[test]
    fn the_glass_takes_the_accent_and_leaves_the_icons_to_be_seen() {
        for (dark, accent) in [(true, 0x2dd4bf), (true, 0xf87171), (false, 0x7aa2f7)] {
            let p = Palette::new(dark, rgb(accent), 0.7);
            let middle = shade(-200.0, 0.5, 1.0, &p, 0.7);
            assert!((0.12..0.28).contains(&middle.a), "{middle:?}");
            assert!((middle.hsl().0 - p.accent.hsl().0).abs() < 1.0);
            let (top, bottom) = (shade(-0.8, 0.0, 1.0, &p, 0.7), shade(-0.8, 1.0, 1.0, &p, 0.7));
            assert!(top.a > bottom.a && bottom.a > middle.a * 1.5, "the light comes from above");
            let shadow = shade(3.0, 0.5, 1.0, &p, 0.7);
            assert!(shadow.a > 0.0 && shadow.r == 0.0 && shade(REACH + 1.0, 0.5, 1.0, &p, 0.7).a == 0.0);
        }
        let p = Palette::new(true, rgb(0x2dd4bf), 0.95);
        assert!(shade(-200.0, 0.5, 1.0, &p, 0.95).a > shade(-200.0, 0.5, 1.0, &p, 0.3).a, "the slider for the tint counts here too");
    }
    #[test]
    fn a_small_rectangle_keeps_its_corners_inside() {
        assert_eq!(fit(400.0, 300.0, 14.0, 14.0), (1.0, 14.0));
        for (w, h) in [(1.0, 1.0), (3.0, 500.0), (20.0, 9.0)] {
            let (k, reach) = fit(w, h, 14.0, 14.0);
            assert!((14.0 + 14.0) * k * 2.0 <= w.min(h).max(0.56) + reach * 2.0 + 0.001, "{w} {h}: {k}");
        }
    }
    #[test]
    #[ignore = "writes a picture: SHELLITE_LASSO=background.png;out.png;left,top,right,bottom;accent"]
    fn picture() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let how = std::env::var("SHELLITE_LASSO").unwrap();
        let how: Vec<&str> = how.split(';').collect();
        let mut b = smooth_platform::image::load(how[0], 1100).unwrap();
        let r: Vec<f32> = how[2].split(',').map(|v| v.parse().unwrap()).collect();
        let p = Palette::new(true, Color::parse(how[3]).unwrap(), 0.7);
        for y in 0..b.h {
            for x in 0..b.w {
                let (hw, hh) = ((r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0);
                let (qx, qy) = ((x as f32 + 0.5 - r[0] - hw).abs() - hw + CORNER, (y as f32 + 0.5 - r[1] - hh).abs() - hh + CORNER);
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - CORNER;
                let c = shade(d, ((y as f32 - r[1]) / (hh * 2.0)).clamp(0.0, 1.0), 1.0, &p, 0.7);
                let i = ((y * b.w + x) * 4) as usize;
                for (k, v) in [c.b, c.g, c.r].into_iter().enumerate() {
                    b.bgra[i + k] = (b.bgra[i + k] as f32 * (1.0 - c.a) + v * c.a * 255.0).round() as u8;
                }
            }
        }
        smooth_platform::image::save_png(std::path::Path::new(how[1]), &b).unwrap();
    }
}
