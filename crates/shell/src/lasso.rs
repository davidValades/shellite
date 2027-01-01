//! The rectangle that chooses icons on the desktop, as a piece of glass in the accent colour. The middle stays clear, because
//! the icons are below it; what makes it glass is the light in its edge. One small picture is stretched to any size by the
//! compositor, so following the pointer costs two numbers. Nothing of it exists while nobody drags.
use crate::win;
use shellite_look::glass::{self, Light, Picture, Sheet};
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

pub struct Lasso {
    window: isize,
    origin: (i32, i32),
    _target: DesktopWindowTarget,
    glass: SpriteVisual,
    nine: CompositionNineGridBrush,
    _layer: Layer,
    picture: Picture,
}

impl Lasso {
    pub fn new(gfx: &Rc<Gfx>, p: &Palette, tint: f32, scale: f32, desktop: isize) -> Result<Lasso> {
        let (window, origin) = win::above_desktop(desktop)?;
        Self::inside(gfx, p, tint, scale, window, origin).inspect_err(|_| win::destroy(window))
    }
    fn inside(gfx: &Rc<Gfx>, p: &Palette, tint: f32, scale: f32, window: isize, origin: (i32, i32)) -> Result<Lasso> {
        let c = &gfx.compositor;
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(window), false)? };
        let picture = sheet(p, tint).picture(scale);
        let layer = gfx.layer()?;
        layer.paint(picture.n as f32, picture.n as f32, 1.0, |b| b.raw(picture.n, picture.n, &picture.bgra))?;
        layer.stretch()?;
        let nine = c.CreateNineGridBrush()?;
        nine.SetInsets(picture.reach + picture.border)?;
        nine.SetSource(layer.brush())?;
        let glass = c.CreateSpriteVisual()?;
        glass.SetBrush(&nine)?;
        target.SetRoot(&glass)?;
        win::visible(window, true);
        Ok(Lasso { window, origin, _target: target, glass, nine, _layer: layer, picture })
    }
    pub fn follow(&self, b: Band) -> Result<()> {
        let (l, t, r, d) = b.rect;
        let (w, h) = ((r - l) as f32, (d - t) as f32);
        let (k, reach) = self.picture.fit(w, h);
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

/// The glass is the same one as in the folders.
pub(crate) fn sheet(p: &Palette, tint: f32) -> Sheet {
    let gdi = |c: Color| [c.r, c.g, c.b].iter().rev().fold(0, |all, v| all << 8 | (v.clamp(0.0, 1.0) * 255.0).round() as u32);
    Sheet::lasso(Light { light: !p.dark, accent: gdi(p.accent), text: gdi(p.text), strength: glass::strength(tint) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::color::rgb;

    #[test]
    fn the_glass_of_the_folders_gets_the_colours_of_the_bar() {
        let p = Palette::new(true, rgb(0x2dd4bf), 0.7);
        let [r, g, b, a] = sheet(&p, 0.7).shade(-200.0, 0.5, 1.0);
        for (is, was) in [(r, p.accent.r), (g, p.accent.g), (b, p.accent.b)] {
            assert!((is - was).abs() < 0.01);
        }
        assert!(a > sheet(&p, 0.3).shade(-200.0, 0.5, 1.0)[3] && sheet(&p, 0.3).shadow > 0.0);
    }
    #[test]
    #[ignore = "writes a picture: SHELLITE_LASSO=background.png;out.png;left,top,right,bottom;accent"]
    fn picture() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let how = std::env::var("SHELLITE_LASSO").unwrap();
        let how: Vec<&str> = how.split(';').collect();
        let mut b = smooth_platform::image::load(how[0], 1100).unwrap();
        let r: Vec<f32> = how[2].split(',').map(|v| v.parse().unwrap()).collect();
        let glass = sheet(&Palette::new(true, Color::parse(how[3]).unwrap(), 0.7), 0.7);
        for y in 0..b.h {
            for x in 0..b.w {
                let (hw, hh) = ((r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0);
                let d = shellite_look::paint::outside(x as f32 + 0.5 - r[0] - hw, y as f32 + 0.5 - r[1] - hh, hw, hh, glass.corner);
                let [red, green, blue, a] = glass.shade(d, ((y as f32 - r[1]) / (hh * 2.0)).clamp(0.0, 1.0), 1.0);
                let i = ((y * b.w + x) * 4) as usize;
                for (k, v) in [blue, green, red].into_iter().enumerate() {
                    b.bgra[i + k] = (b.bgra[i + k] as f32 * (1.0 - a) + v * a * 255.0).round() as u8;
                }
            }
        }
        smooth_platform::image::save_png(std::path::Path::new(how[1]), &b).unwrap();
    }
}
