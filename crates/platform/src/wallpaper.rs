//! The desktop picture: which it is, what it looks like, and changing it.
use crate::image::{self, Pixels};
use crate::util::take;
use windows::core::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::*;

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// The picture shown at a point of the desktop, or a plain colour if there is none.
pub enum Picture {
    File(String),
    Colour(u8, u8, u8),
}
pub fn current(x: i32, y: i32) -> Picture {
    let read = || -> Result<Picture> {
        unsafe {
            let d = desktop()?;
            let mut path = String::new();
            for i in 0..d.GetMonitorDevicePathCount()? {
                let m = d.GetMonitorDevicePathAt(i)?;
                let r: RECT = d.GetMonitorRECT(PCWSTR(m.0)).unwrap_or_default();
                let here = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
                let p = if here { d.GetWallpaper(PCWSTR(m.0)).map(take).unwrap_or_default() } else { String::new() };
                CoTaskMemFree(Some(m.0 as _));
                if here {
                    path = p;
                    break;
                }
            }
            if path.is_empty() {
                path = d.GetWallpaper(PCWSTR::null()).map(take).unwrap_or_default();
            }
            if !path.is_empty() && std::path::Path::new(&path).is_file() {
                return Ok(Picture::File(path));
            }
            // Live wallpapers leave a copy of a frame here, and so does Windows itself.
            if let Some(a) = std::env::var_os("APPDATA") {
                let p = std::path::Path::new(&a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
                if !path.is_empty() && p.is_file() {
                    return Ok(Picture::File(p.to_string_lossy().into_owned()));
                }
            }
            let c = d.GetBackgroundColor()?.0;
            Ok(Picture::Colour(c as u8, (c >> 8) as u8, (c >> 16) as u8))
        }
    };
    read().unwrap_or_else(|_| written())
}

/// The same without Explorer, which is the one who answers otherwise: what the settings say, the same for every screen.
fn written() -> Picture {
    let of = |key, name| crate::util::reg_text(HKEY_CURRENT_USER, key, name).unwrap_or_default();
    let path = of(r"Control Panel\Desktop", "WallPaper");
    // The picture may be gone, but Windows keeps a copy.
    let copy = std::env::var_os("APPDATA").map(|a| std::path::Path::new(&a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper").to_string_lossy().into_owned());
    if let Some(p) = [Some(path.clone()), copy].into_iter().flatten().find(|p| !path.is_empty() && std::path::Path::new(p).is_file()) {
        return Picture::File(p);
    }
    let c: Vec<u8> = of(r"Control Panel\Colors", "Background").split_whitespace().filter_map(|n| n.parse().ok()).collect();
    if let [r, g, b] = c[..] {
        Picture::Colour(r, g, b)
    } else {
        Picture::Colour(20, 22, 30)
    }
}

/// The desktop at `w`×`h`, cropped the way Windows fills the screen.
pub fn pixels(p: &Picture, w: u32, h: u32) -> Pixels {
    let plain = |r: u8, g: u8, b: u8| Pixels { w, h, bgra: [b, g, r, 255].repeat((w * h) as usize) };
    match p {
        Picture::Colour(r, g, b) => plain(*r, *g, *b),
        Picture::File(f) => match image::load(f, w.max(h) * 2) {
            Ok(i) => crop(&i, w, h),
            Err(_) => plain(20, 22, 30),
        },
    }
}
fn crop(i: &Pixels, w: u32, h: u32) -> Pixels {
    let k = (w as f32 / i.w as f32).max(h as f32 / i.h as f32);
    let (sw, sh) = ((w as f32 / k) as u32, (h as f32 / k) as u32);
    let (x, y) = ((i.w - sw.min(i.w)) / 2, (i.h - sh.min(i.h)) / 2);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for r in 0..h {
        let sy = (y + (r as f32 / k) as u32).min(i.h - 1);
        for c in 0..w {
            let sx = (x + (c as f32 / k) as u32).min(i.w - 1);
            let at = ((sy * i.w + sx) * 4) as usize;
            out.extend_from_slice(&i.bgra[at..at + 4]);
        }
    }
    Pixels { w, h, bgra: out }
}

/// How a picture of another shape fills the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Fill,
    Fit,
    Stretch,
    Tile,
    Center,
    Span,
}
impl Fit {
    pub const ALL: [Fit; 6] = [Fit::Fill, Fit::Fit, Fit::Stretch, Fit::Tile, Fit::Center, Fit::Span];
    fn windows(self) -> DESKTOP_WALLPAPER_POSITION {
        match self {
            Fit::Fill => DWPOS_FILL,
            Fit::Fit => DWPOS_FIT,
            Fit::Stretch => DWPOS_STRETCH,
            Fit::Tile => DWPOS_TILE,
            Fit::Center => DWPOS_CENTER,
            Fit::Span => DWPOS_SPAN,
        }
    }
}
/// What the desktop looks like now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// Nothing while it is a plain colour.
    pub path: String,
    /// The position and the colour around the picture, 0xRRGGBB. Only the desktop of Explorer has them: ours always fills
    /// the screen.
    pub around: Option<(Fit, u32)>,
}
fn swap(c: u32) -> u32 {
    (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff
}
/// Not on the thread of the interface.
pub fn look() -> Look {
    let around = || unsafe {
        let d = desktop().ok()?;
        let at = d.GetPosition().ok()?;
        Some((Fit::ALL.into_iter().find(|f| f.windows() == at)?, swap(d.GetBackgroundColor().ok()?.0)))
    };
    let path = match current(0, 0) {
        Picture::File(p) => p,
        Picture::Colour(..) => String::new(),
    };
    Look { path, around: if crate::desktop::alone() { None } else { around() } }
}
pub fn set_fit(f: Fit) -> bool {
    unsafe { desktop().and_then(|d| d.SetPosition(f.windows())).is_ok() }
}
pub fn set_colour(c: u32) -> bool {
    unsafe { desktop().and_then(|d| d.SetBackgroundColor(windows::Win32::Foundation::COLORREF(swap(c)))).is_ok() }
}
/// An empty path takes the picture away.
pub fn set(path: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let name = HSTRING::from(path);
    let how = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
    if path.is_empty() {
        return unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(w!("").as_ptr() as _), how).is_ok() };
    }
    // The second way does without Explorer.
    unsafe { desktop().and_then(|d| d.SetWallpaper(PCWSTR::null(), &name)).is_ok() || SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(name.as_ptr() as _), how).is_ok() }
}

/// Pictures to choose from: next to the current one, in Pictures\Wallpapers, and the ones that come with Windows.
pub fn choices(max: usize) -> Vec<String> {
    let mut dirs = vec![];
    if let Picture::File(f) = current(0, 0) {
        dirs.extend(std::path::Path::new(&f).parent().filter(|p| !p.ends_with("Themes")).map(|p| p.to_path_buf()));
    }
    if let Some(h) = std::env::var_os("USERPROFILE") {
        dirs.push(std::path::Path::new(&h).join(r"Pictures\Wallpapers"));
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        let web = std::path::Path::new(&w).join(r"Web\Wallpaper");
        dirs.extend(std::fs::read_dir(web).into_iter().flatten().flatten().map(|d| d.path()));
    }
    let mut out: Vec<String> = vec![];
    for d in dirs {
        let mut v: Vec<_> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| ["jpg", "jpeg", "png", "bmp", "webp", "jxl"].contains(&e.to_string_lossy().to_lowercase().as_str())))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        v.sort();
        for p in v {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out.truncate(max);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn positions_and_colours_survive_the_way_through_windows() {
        for f in Fit::ALL {
            assert_eq!(Fit::ALL.into_iter().filter(|o| o.windows() == f.windows()).collect::<Vec<_>>(), [f]);
        }
        assert_eq!((swap(0x123456), swap(swap(0x123456))), (0x563412, 0x123456));
    }
}
