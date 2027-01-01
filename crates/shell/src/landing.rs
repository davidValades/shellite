//! Glass on the desktop where the icons that are dragged are going to stand, or around the folder that takes them. It is drawn
//! once, and moving the pointer within one place costs nothing. Nothing of it exists while nobody drags.
use crate::{lasso, win};
use shellite_look::glass::Sheet;
use smooth_compose::{Gfx, Layer};
use smooth_core::color::Palette;
use smooth_platform::desk_landing;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// Between the glass and the edge of its place, in units of the interface.
const GAP: f32 = 2.0;

/// The glass of the rectangle, and stronger around something that takes the files.
fn sheet(p: &Palette, tint: f32, onto: bool) -> Sheet {
    let mut s = lasso::sheet(p, tint);
    if onto {
        for a in [&mut s.body[3], &mut s.glow.0[3], &mut s.line.0[3], &mut s.shadow] {
            *a = (*a * 1.6).min(1.0);
        }
    }
    s
}

struct Glass {
    nine: CompositionNineGridBrush,
    _picture: Layer,
    reach: f32,
}
pub struct Landing {
    window: isize,
    origin: (i32, i32),
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    sprites: Vec<SpriteVisual>,
    /// For a free place, and for something that takes the files.
    glass: [Glass; 2],
    gap: f32,
}
impl Landing {
    pub fn new(gfx: &Rc<Gfx>, p: &Palette, tint: f32, scale: f32, desktop: isize) -> Result<Landing> {
        let (window, origin) = win::above_desktop(desktop)?;
        Self::inside(gfx, p, tint, scale, window, origin).inspect_err(|_| win::destroy(window))
    }
    fn inside(gfx: &Rc<Gfx>, p: &Palette, tint: f32, scale: f32, window: isize, origin: (i32, i32)) -> Result<Landing> {
        let c = &gfx.compositor;
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(window), false)? };
        let make = |onto| -> Result<Glass> {
            let g = sheet(p, tint, onto).picture(scale);
            let picture = gfx.layer()?;
            picture.paint(g.n as f32, g.n as f32, 1.0, |b| b.raw(g.n, g.n, &g.bgra))?;
            picture.stretch()?;
            let nine = c.CreateNineGridBrush()?;
            nine.SetInsets(g.reach + g.border)?;
            nine.SetSource(picture.brush())?;
            Ok(Glass { nine, _picture: picture, reach: g.reach })
        };
        let glass = [make(false)?, make(true)?];
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        win::visible(window, true);
        Ok(Landing { window, origin, _target: target, root, sprites: vec![], glass, gap: (GAP * scale).round() })
    }
    pub fn show(&mut self, now: &desk_landing::Landing) -> Result<()> {
        let children = self.root.Children()?;
        while self.sprites.len() > now.places.len() {
            if let Some(s) = self.sprites.pop() {
                children.Remove(&s)?;
            }
        }
        while self.sprites.len() < now.places.len() {
            let s = self.root.Compositor()?.CreateSpriteVisual()?;
            children.InsertAtTop(&s)?;
            self.sprites.push(s);
        }
        let glass = &self.glass[now.onto as usize];
        let out = glass.reach - self.gap;
        for (s, (x, y)) in self.sprites.iter().zip(&now.places) {
            s.SetBrush(&glass.nine)?;
            s.SetOffset(Vector3 { X: (x - self.origin.0) as f32 - out, Y: (y - self.origin.1) as f32 - out, Z: 0.0 })?;
            s.SetSize(Vector2 { X: now.size.0 as f32 + out * 2.0, Y: now.size.1 as f32 + out * 2.0 })?;
        }
        Ok(())
    }
}
impl Drop for Landing {
    fn drop(&mut self) {
        win::destroy(self.window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::color::rgb;

    #[test]
    fn what_takes_files_has_stronger_glass_than_a_free_place() {
        for scale in [1.0, 1.5, 2.0] {
            let p = Palette::new(true, rgb(0x2dd4bf), 0.7);
            let [free, onto] = [false, true].map(|o| sheet(&p, 0.7, o).picture(scale));
            assert_eq!(free.bgra.len(), (free.n * free.n * 4) as usize);
            let middle = ((free.n / 2 * free.n + free.n / 2) * 4 + 3) as usize;
            assert!(free.bgra[middle] > 20 && onto.bgra[middle] as f32 > free.bgra[middle] as f32 * 1.4);
            assert!(onto.bgra.as_chunks::<4>().0.iter().all(|q| q[..3].iter().all(|c| *c <= q[3])), "more colour than opacity");
            // The smallest place, for small icons, has room for both borders.
            assert!(2.0 * free.border < 60.0 * scale);
        }
    }
    /// Puts together what `dragging::pictures_of_a_drag` has written.
    #[test]
    #[ignore = "reads and writes pictures in QA_OUT"]
    fn picture() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let dir = std::path::PathBuf::from(std::env::var("QA_OUT").unwrap());
        let p = Palette::new(true, rgb(0x2dd4bf), 0.7);
        for name in ["one", "taken", "several", "many", "folder"] {
            let load = |what| smooth_platform::image::load(&dir.join(format!("{name}-{what}.png")).to_string_lossy(), 4000).unwrap();
            let (mut desk, dragged) = (load("desk"), load("dragged"));
            let about = std::fs::read_to_string(dir.join(format!("{name}.txt"))).unwrap();
            let words: Vec<&str> = about.split(' ').collect();
            let g = sheet(&p, 0.7, words[0] == "true").picture(1.0);
            let (w, h): (i32, i32) = (words[1].parse().unwrap(), words[2].parse().unwrap());
            let out = (g.reach - GAP) as i32;
            let (wide, high, edge) = (w + out * 2, h + out * 2, (g.reach + g.border) as i32);
            // What the compositor does: corners as they are, and the rest from the middle.
            let from = |v: i32, all: i32| {
                if v < edge {
                    v
                } else if v >= all - edge {
                    g.n as i32 - (all - v)
                } else {
                    edge
                }
            };
            let mut put = |x: i32, y: i32, c: [u8; 4]| {
                if (0..desk.w as i32).contains(&x) && (0..desk.h as i32).contains(&y) {
                    let i = ((y * desk.w as i32 + x) * 4) as usize;
                    (0..3).for_each(|k| desk.bgra[i + k] = (c[k] as u32 + desk.bgra[i + k] as u32 * (255 - c[3] as u32) / 255).min(255) as u8);
                }
            };
            for place in &words[3..] {
                let (x, y) = place.split_once(',').unwrap();
                let (x, y): (i32, i32) = (x.parse().unwrap(), y.parse().unwrap());
                for v in 0..high {
                    for u in 0..wide {
                        let s = ((from(v, high) * g.n as i32 + from(u, wide)) * 4) as usize;
                        put(x - out + u, y - out + v, g.bgra[s..s + 4].try_into().unwrap());
                    }
                }
            }
            for (i, c) in dragged.bgra.as_chunks::<4>().0.iter().enumerate() {
                put(i as i32 % dragged.w as i32, i as i32 / dragged.w as i32, *c);
            }
            smooth_platform::image::save_png(&dir.join(format!("{name}.png")), &desk).unwrap();
        }
    }
}
