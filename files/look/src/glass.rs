//! The glass of what is chosen, and of the rectangle that chooses it. The desktop, the bar and the folders all take it from
//! here. One small picture is stretched to any size: by the compositor in the bar, by GDI in the folders.
#![allow(clippy::missing_safety_doc)] // all of them want nothing but handles that are still there
use crate::paint;
use std::cell::RefCell;
use windows::Win32::{Foundation::*, Graphics::Gdi::*};

/// Red, green and blue from 0 to 1, and how much of it there is.
pub type Tint = [f32; 4];

/// What a piece of glass is made of. Sizes in units of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    /// The shadow outside, the round corners and the light inside the edge.
    pub reach: f32,
    pub corner: f32,
    pub edge: f32,
    pub shadow: f32,
    /// Black below everything, for white letters over any wallpaper.
    pub smoke: f32,
    pub body: Tint,
    /// Light gathered in the edge, and the line where the glass ends: at the top, and how much of it is left at the bottom,
    /// as the light comes from above.
    pub glow: (Tint, f32),
    pub line: (Tint, f32),
    /// How much thicker than usual the line is.
    pub thick: f32,
}

const WHITE: [f32; 3] = [1.0; 3];
const BLACK: [f32; 3] = [0.0; 3];
fn parts(c: u32) -> [f32; 3] {
    [0, 8, 16].map(|s| (c >> s & 0xFF) as f32 / 255.0)
}
fn blend(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}
fn alpha([r, g, b]: [f32; 3], a: f32) -> Tint {
    [r, g, b, a]
}
fn luminance(c: [f32; 3]) -> f32 {
    let [r, g, b] = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
/// White letters have to stay readable on it: of an accent that is nearly white there is less.
fn calm(accent: [f32; 3]) -> f32 {
    1.0 - 1.2 * (luminance(accent) - 0.5).max(0.0)
}

/// What is known about the colours around the glass. Colours are those of GDI: 0x00BBGGRR.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub light: bool,
    pub accent: u32,
    pub text: u32,
    /// From 0 to 1: the slider for the tint in the settings of the bar. See `strength`.
    pub strength: f32,
}
/// The slider goes from 0.3 to 0.95.
pub fn strength(tint: f32) -> f32 {
    ((tint - 0.3) / 0.65).clamp(0.0, 1.0)
}

/// The same from how opaque the bar lets the folders be, in percent: it writes that down for them. See `Look::parse`.
pub fn strength_of(opacity: Option<u8>) -> f32 {
    opacity.map_or(0.5, |p| (p.clamp(80, 100) - 80) as f32 / 20.0)
}

impl Sheet {
    /// The rectangle that chooses. The middle stays clear, because the icons are below it.
    pub fn lasso(l: Light) -> Sheet {
        let a = parts(l.accent);
        let k = if l.light { 1.0 } else { calm(a) };
        // White light on a white window is no light at all: there the edge is of the accent.
        let (glow, line) = if l.light { (a, blend(a, BLACK, 0.05)) } else { (blend(a, WHITE, 0.35), blend(a, WHITE, 0.72)) };
        Sheet {
            reach: 14.0,
            corner: 11.0,
            edge: 13.0,
            shadow: if l.light { 0.18 } else { 0.30 },
            smoke: 0.0,
            body: alpha(a, (0.13 + 0.13 * l.strength) * k),
            glow: (alpha(glow, 0.42), 0.55),
            line: (alpha(line, 0.92), 0.50 / 0.92),
            thick: 0.0,
        }
    }
    /// Something chosen, in a window that has the keyboard.
    pub fn chosen(l: Light) -> Sheet {
        let a = parts(l.accent);
        let body = 0.18 + 0.06 * l.strength;
        let flat = Sheet { reach: 0.0, corner: 12.0, edge: 11.0, shadow: 0.0, smoke: 0.0, body: [0.0; 4], glow: ([0.0; 4], 0.5), line: ([0.0; 4], 0.6), thick: 0.0 };
        if l.light {
            return Sheet { body: alpha(a, body * 0.7), glow: (alpha(a, 0.10), 0.5), line: (alpha(blend(a, BLACK, 0.05), 0.74), 0.6), ..flat };
        }
        let k = calm(a);
        Sheet { body: alpha(a, body * k), glow: (alpha(blend(a, WHITE, 0.25), 0.16 * k), 0.5), line: (alpha(blend(a, WHITE, 0.72), 0.74), 0.6), ..flat }
    }
    /// Something the pointer is on.
    pub fn pointed(l: Light) -> Sheet {
        let chosen = Sheet::chosen(l);
        let a = parts(l.accent);
        let [r, g, b, _] = chosen.line.0;
        Sheet { corner: 10.0, edge: 9.0, body: alpha(a, 0.07), glow: (alpha(a, 0.10), 0.4), line: ([r, g, b, 0.38], 0.42), ..chosen }
    }
    /// Something chosen in a window that does not have the keyboard, and the place where one is.
    pub fn quiet(l: Light) -> Sheet {
        let t = parts(l.text);
        Sheet { body: alpha(t, 0.09), glow: (alpha(t, 0.05), 0.4), line: (alpha(t, 0.24), 0.5), ..Sheet::chosen(l) }
    }
    /// Around what the keys act on.
    pub fn ring(l: Light) -> Sheet {
        let clear = [0.0; 4];
        Sheet { body: clear, glow: (clear, 1.0), line: (alpha(parts(l.text), 1.0), 1.0), thick: 0.7, ..Sheet::chosen(l) }
    }
    /// The same with the pointer on it.
    pub fn lit(self) -> Sheet {
        let [r, g, b, a] = self.body;
        Sheet { body: [r, g, b, a + 0.04], ..self }
    }
    /// The same right on the wallpaper, where there is no window below. See `draw_on_wallpaper`.
    pub fn over_wallpaper(self) -> Sheet {
        Sheet { smoke: if self.body[3] < 0.08 { 0.18 } else { 0.34 }, body: [self.body[0], self.body[1], self.body[2], self.body[3] * 0.7], ..self }
    }

    /// The glass at one point. `d`: how far outside its edge, negative inside. `y`: from 0 at the top to 1 at the bottom. The
    /// colour is not multiplied by its opacity.
    pub fn shade(&self, d: f32, y: f32, scale: f32) -> Tint {
        let inside = (0.5 - d).clamp(0.0, 1.0);
        let fall = |(c, below): (Tint, f32), k: f32| [c[0], c[1], c[2], c[3] * k * (1.0 - (1.0 - below) * y)];
        let glow = (1.0 + d / (self.edge * scale)).clamp(0.0, 1.0).powi(2);
        let line = ((0.9 + self.thick) - (d / scale + 0.8 + self.thick).abs()) / 0.9;
        let mut c = over(self.body, alpha(BLACK, self.smoke));
        c = over(fall(self.glow, glow), c);
        c = over(fall(self.line, line.clamp(0.0, 1.0)), c);
        let shadow = if self.reach > 0.0 { (1.0 - d.max(0.0) / (self.reach * scale)).clamp(0.0, 1.0).powi(2) * self.shadow } else { 0.0 };
        c[3] *= inside;
        over(c, alpha(BLACK, shadow * (1.0 - inside)))
    }
    /// The picture to stretch.
    pub fn picture(&self, scale: f32) -> Picture {
        let (reach, border) = ((self.reach * scale).round(), (self.corner.max(self.edge) * scale).round() + 1.0);
        let n = ((reach + border) * 2.0) as u32 + 2;
        let (half, corner) = (n as f32 / 2.0, self.corner * scale);
        let side = half - reach;
        let mut bgra = Vec::with_capacity((n * n * 4) as usize);
        for i in 0..n * n {
            let (x, y) = ((i % n) as f32 + 0.5, (i / n) as f32 + 0.5);
            let [r, g, b, a] = self.shade(paint::outside(x - half, y - half, side, side, corner), y / n as f32, scale);
            bgra.extend([b * a, g * a, r * a, a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
        Picture { n, reach, border, bgra }
    }
}
fn over(a: Tint, b: Tint) -> Tint {
    let all = a[3] + b[3] * (1.0 - a[3]);
    if all <= 0.0 { return a; }
    let m = |i: usize| (a[i] * a[3] + b[i] * b[3] * (1.0 - a[3])) / all;
    [m(0), m(1), m(2), all]
}

/// Square, with the corners and edges at its borders and nothing that changes from side to side in between.
pub struct Picture {
    pub n: u32,
    /// From the border of the picture to the edge of the glass, and from there to where it may be stretched.
    pub reach: f32,
    pub border: f32,
    /// Blue, green, red and opacity, multiplied.
    pub bgra: Vec<u8>,
}
impl Picture {
    /// A rectangle smaller than its own corners gets smaller ones: how much of them, and of the shadow.
    pub fn fit(&self, w: f32, h: f32) -> (f32, f32) {
        let k = (w.min(h) / (self.border * 2.0)).clamp(0.02, 1.0);
        (k, self.reach * k)
    }
}

/// On which sides a piece goes on in the next one. Two pieces that touch are one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

/// Pixels to draw on and from, empty at first.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u8,
}
impl Canvas {
    unsafe fn new(w: i32, h: i32) -> Option<Canvas> {
        unsafe {
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() || bits.is_null() {
                let _ = DeleteObject(bitmap.into());
                return None;
            }
            Some(Canvas { dc, bitmap, before: SelectObject(dc, bitmap.into()), bits: bits.cast() })
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}
struct Kept {
    sheet: Sheet,
    scale: f32,
    canvas: Canvas,
    n: i32,
    reach: f32,
    border: f32,
}
impl Kept {
    unsafe fn new(sheet: Sheet, scale: f32) -> Option<Kept> {
        let p = sheet.picture(scale);
        unsafe {
            let n = p.n as i32;
            let canvas = Canvas::new(n, n)?;
            std::ptr::copy_nonoverlapping(p.bgra.as_ptr(), canvas.bits, p.bgra.len());
            Some(Kept { sheet, scale, canvas, n, reach: p.reach, border: p.border })
        }
    }
}
/// More than a window shows at a time. Each is some 3 to 40 KB; the one not used for longest goes first.
const KEPT: usize = 10;
thread_local!(static PICTURES: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) });

/// Draw `sheet` over what is there. `r`: the edge of the glass, on a joined side where the next piece begins. `opacity`: for
/// something that comes and goes.
pub unsafe fn draw(dc: HDC, sheet: Sheet, r: RECT, joined: Joined, scale: f32, opacity: f32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let fade = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    if w <= 0 || h <= 0 || fade == 0 { return; }
    let mut sheet = sheet;
    if sheet.reach == 0.0 {
        // A low row: round off what there is, rather than squeezing a picture. Joined pieces of the same row height agree.
        let most = ((w.min(h) as f32 / 2.0).floor() - 1.0).max(1.0) / scale;
        (sheet.corner, sheet.edge) = (sheet.corner.min(most), sheet.edge.min(most));
    }
    PICTURES.with_borrow_mut(|all| unsafe {
        let at = all.iter().position(|k| k.sheet == sheet && k.scale == scale);
        let Some(kept) = at.map(|i| all.remove(i)).or_else(|| Kept::new(sheet, scale)) else { return };
        if all.len() >= KEPT { all.remove(0); }
        let k = (w.min(h) as f32 / (kept.border * 2.0)).clamp(0.02, 1.0);
        let whole = (kept.reach + kept.border) as i32; // of the picture
        let part = (whole as f32 * k).round() as i32; // on the screen
        let reach = (kept.reach * k).round() as i32;
        // Through a joined side the glass goes on, past where its own edge would have been; the clip cuts it there.
        let side = |on: bool| if on { part.max(1) } else { reach };
        let out = RECT { left: r.left - side(joined.left), top: r.top - side(joined.top), right: r.right + side(joined.right), bottom: r.bottom + side(joined.bottom) };
        let clip = RECT {
            left: if joined.left { r.left } else { out.left },
            top: if joined.top { r.top } else { out.top },
            right: if joined.right { r.right } else { out.right },
            bottom: if joined.bottom { r.bottom } else { out.bottom },
        };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: fade, AlphaFormat: AC_SRC_ALPHA as u8 };
        // One line of the picture for all of the middle, so that it is the same in every piece.
        let cuts = |from: i32, to: i32| {
            let (a, b) = ((from + part).min((from + to) / 2), (to - part).max((from + to) / 2));
            [(from, a, 0, whole), (a, b, whole, 1), (b, to, kept.n - whole, whole)]
        };
        for (top, bottom, from_y, high) in cuts(out.top, out.bottom) {
            if bottom <= top || bottom <= clip.top || top >= clip.bottom { continue; }
            for (left, right, from_x, wide) in cuts(out.left, out.right) {
                if right <= left || right <= clip.left || left >= clip.right { continue; }
                // Cut by hand where nothing is stretched; a clip region costs as much as the picture.
                let (mut x, mut y) = ((left, right, from_x, wide), (top, bottom, from_y, high));
                let trimmed = trim(&mut x, clip.left, clip.right) && trim(&mut y, clip.top, clip.bottom);
                let saved = if trimmed { 0 } else { SaveDC(dc) };
                if !trimmed { IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom); }
                let _ = AlphaBlend(dc, x.0, y.0, x.1 - x.0, y.1 - y.0, kept.canvas.dc, x.2, y.2, x.3, y.3, blend);
                if !trimmed { let _ = RestoreDC(dc, saved); }
            }
        }
        all.push(kept);
    })
}
type Card = (Sheet, i32, i32, Joined, f32, Option<u32>);
/// Cards as they are on the screen: in a line of a grid there are a first one, a last one and those between.
const CARDS: usize = 4;
thread_local!(static WHOLE: RefCell<Vec<(Card, Canvas)>> = const { RefCell::new(Vec::new()) });
/// `draw` for the cards of a grid, which are all of one size: stretching the picture for each takes ten times as long as
/// copying it. Only for sheets without a shadow.
pub unsafe fn draw_card(dc: HDC, sheet: Sheet, r: RECT, joined: Joined, scale: f32) { unsafe { kept_card(dc, sheet, r, joined, scale, None) } }
/// The same where nothing but the plain colour `ground` is below the card: it is then copied instead of blended.
pub unsafe fn draw_card_on(dc: HDC, sheet: Sheet, r: RECT, joined: Joined, scale: f32, ground: u32) { unsafe { kept_card(dc, sheet, r, joined, scale, Some(ground)) } }
unsafe fn kept_card(dc: HDC, sheet: Sheet, r: RECT, joined: Joined, scale: f32, ground: Option<u32>) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    // The largest icons have cards of half a megabyte: those are few.
    if w <= 0 || h <= 0 || w * h > 48_000 || sheet.reach != 0.0 { return unsafe { draw(dc, sheet, r, joined, scale, 1.0) }; }
    let card = (sheet, w, h, joined, scale, ground);
    WHOLE.with_borrow_mut(|all| unsafe {
        let one = match all.iter().position(|(c, _)| *c == card) {
            Some(i) => all.remove(i),
            None => {
                let Some(canvas) = Canvas::new(w, h) else { return draw(dc, sheet, r, joined, scale, 1.0) };
                let all_of_it = RECT { left: 0, top: 0, right: w, bottom: h };
                if let Some(c) = ground { paint::fill(canvas.dc, &all_of_it, c); }
                draw(canvas.dc, sheet, all_of_it, joined, scale, 1.0);
                if all.len() >= CARDS { all.remove(0); }
                (card, canvas)
            }
        };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        if ground.is_some() { let _ = BitBlt(dc, r.left, r.top, w, h, Some(one.1.dc), 0, 0, SRCCOPY); }
        else { let _ = AlphaBlend(dc, r.left, r.top, w, h, one.1.dc, 0, 0, w, h, blend); }
        all.push(one);
    })
}
// Darken gradually behind the picture, with no change of slope where the white letters begin.
fn shade_at(t: f32) -> f32 { 0.57 * t * t * (3.0 - 2.0 * t) }
thread_local!(static FADE: Option<Canvas> = unsafe {
    Canvas::new(1, 64).inspect(|c| {
        for y in 0..64 { *c.bits.add(y * 4 + 3) = (255.0 * shade_at(y as f32 / 63.0)).round() as u8; }
    })
});
/// An icon right on the wallpaper, with white letters from `name` down: below them the glass is darker.
pub unsafe fn draw_on_wallpaper(dc: HDC, sheet: Sheet, r: RECT, name: i32, scale: f32) {
    unsafe {
        draw(dc, sheet.over_wallpaper(), r, Joined::default(), scale, 1.0);
        let saved = SaveDC(dc);
        // A region counts from the corner of the picture, and not from where the list has put its own.
        let mut p = [POINT { x: r.left + 1, y: r.top + 1 }, POINT { x: r.right, y: r.bottom }];
        let _ = LPtoDP(dc, &mut p);
        let round = ((sheet.corner - 1.0) * 2.0 * scale) as i32;
        let inside = CreateRoundRectRgn(p[0].x, p[0].y, p[1].x, p[1].y, round, round);
        ExtSelectClipRgn(dc, Some(inside), RGN_AND);
        let _ = DeleteObject(inside.into());
        FADE.with(|fade| {
            let Some(fade) = fade else { return };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let start = (name - (44.0 * scale).round() as i32).max(r.top);
            let w = r.right - r.left;
            if name > start { let _ = AlphaBlend(dc, r.left, start, w, name - start, fade.dc, 0, 0, 1, 64, blend); }
            if r.bottom > name { let _ = AlphaBlend(dc, r.left, name, w, r.bottom - name, fade.dc, 0, 63, 1, 1, blend); }
        });
        let _ = RestoreDC(dc, saved);
    }
}
/// A piece from `.0` to `.1` on the screen, from `.2` on in the picture and `.3` long there. Whether it could be cut to what
/// may be seen: one that is as long in the picture, or the same all along.
fn trim(p: &mut (i32, i32, i32, i32), from: i32, to: i32) -> bool {
    let (a, b) = (p.0.max(from), p.1.min(to));
    if (a, b) == (p.0, p.1) { return true; }
    if p.1 - p.0 == p.3 { *p = (a, b, p.2 + a - p.0, b - a); } else if p.3 == 1 { (p.0, p.1) = (a, b); } else { return false; }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCENTS: [u32; 12] = [0xBFD42D, 0xF7A27A, 0xFA8BA7, 0xB672F4, 0x8571FB, 0x3C92FB, 0x15CCFA, 0x80DE4A, 0xFFFFFF, 0xFF0000, 0x808080, 0x00FF00];
    fn light(light: bool, accent: u32, strength: f32) -> Light {
        Light { light, accent, text: if light { 0x2A1F1A } else { 0xF6F2F1 }, strength }
    }
    fn on(c: Tint, back: [f32; 3]) -> [f32; 3] {
        blend(back, [c[0], c[1], c[2]], c[3])
    }
    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn the_rectangle_takes_the_accent_and_leaves_the_icons_to_be_seen() {
        for (is_light, accent) in [(false, 0xBFD42D), (false, 0x7171F8), (true, 0xF7A27A)] {
            let s = Sheet::lasso(light(is_light, accent, strength(0.7)));
            let middle = s.shade(-200.0, 0.5, 1.0);
            assert!((0.12..0.28).contains(&middle[3]), "{middle:?}");
            assert!(middle[..3].iter().zip(parts(accent)).all(|(a, b)| (a - b).abs() < 0.01));
            let (top, bottom) = (s.shade(-0.8, 0.0, 1.0), s.shade(-0.8, 1.0, 1.0));
            assert!(top[3] > bottom[3] && bottom[3] > middle[3] * 1.5, "the light comes from above");
            let shadow = s.shade(3.0, 0.5, 1.0);
            assert!(shadow[3] > 0.0 && shadow[0] == 0.0 && s.shade(s.reach + 1.0, 0.5, 1.0)[3] == 0.0);
        }
        let middle = |k| Sheet::lasso(light(false, 0xBFD42D, k)).shade(-200.0, 0.5, 1.0)[3];
        assert!(middle(1.0) > middle(0.0), "the slider for the tint counts here too");
        // On a white window the line has to stand out from it, and so cannot be of white light.
        let edge = on(Sheet::lasso(light(true, 0xF7A27A, 0.5)).shade(-0.8, 0.0, 1.0), WHITE);
        assert!(contrast(edge, WHITE) > 2.0, "{edge:?}");
    }
    /// A card that is kept and copied looks like one that is drawn in place, the second time too.
    #[test]
    fn a_kept_card_is_the_same_as_a_drawn_one() {
        let back = |c: &Canvas| for p in 0..200 * 160 { unsafe { c.bits.cast::<u32>().add(p).write(0xFF14_1A20) } };
        let pixels = |c: &Canvas| unsafe { let _ = GdiFlush(); std::slice::from_raw_parts(c.bits, 200 * 160 * 4).to_vec() };
        let sheet = Sheet::chosen(light(false, 0xBFD42D, 0.5));
        unsafe {
            let (one, other) = (Canvas::new(200, 160).unwrap(), Canvas::new(200, 160).unwrap());
            for scale in [1.0, 1.25, 1.5] {
                for joined in [Joined::default(), Joined { right: true, ..Default::default() }, Joined { left: true, right: true, ..Default::default() }] {
                    for x in [10, 37] {
                        let r = RECT { left: x, top: 8, right: x + 120, bottom: 148 };
                        back(&one);
                        back(&other);
                        draw(one.dc, sheet, r, joined, scale, 1.0);
                        draw_card(other.dc, sheet, r, joined, scale);
                        let apart = |a: &Canvas, b: &Canvas| pixels(a).iter().zip(pixels(b)).enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, (a, b))| a.abs_diff(b)).max().unwrap();
                        let most = apart(&one, &other);
                        assert!(most <= 1, "{scale} {joined:?}: {most}");
                        back(&other);
                        draw_card_on(other.dc, sheet, r, joined, scale, 0x201A14);
                        assert_eq!(apart(&one, &other), 0, "{scale} {joined:?}, copied");
                    }
                }
            }
        }
    }
    #[test]
    fn a_small_rectangle_keeps_its_corners_inside() {
        let p = Picture { n: 0, reach: 14.0, border: 14.0, bgra: vec![] };
        assert_eq!(p.fit(400.0, 300.0), (1.0, 14.0));
        for (w, h) in [(1.0, 1.0), (3.0, 500.0), (20.0, 9.0)] {
            let (k, reach) = p.fit(w, h);
            assert!((14.0 + 14.0) * k * 2.0 <= w.min(h).max(0.56) + reach * 2.0 + 0.001, "{w} {h}: {k}");
        }
    }
    #[test]
    fn details_of_unselected_rows_under_the_box_use_the_ink_of_names() {
        let mut least = f32::MAX;
        for accent in ACCENTS.into_iter().chain([0, 0x0000FF]) {
            for opacity in 80..=100 {
                let l = light(true, accent, strength_of(Some(opacity)));
                let band = Sheet::lasso(l).shade(-200.0, 0.5, 1.0);
                for wall in [BLACK, WHITE] {
                    let seen = |c| blend(wall, on(band, c), opacity as f32 / 100.0);
                    for row in [parts(0xFAF7F6), blend(parts(0xFAF7F6), BLACK, 0.035)] {
                        least = least.min(contrast(seen(parts(l.text)), seen(row)));
                    }
                }
            }
        }
        eprintln!("Light details under the box: {least:.2}");
        assert!(least >= 4.5);
    }

    /// The letters, the glass below them and the rectangle above both, on a window that shows what is behind it.
    #[test]
    fn names_can_be_read_on_every_glass_and_through_the_rectangle() {
        for (is_light, back, text) in [(false, 0x1A1413, 0xF6F2F1), (true, 0xFAF7F6, 0x2A1F1A)] {
            for accent in ACCENTS {
                for k in [0.0, 0.5, 1.0] {
                    let l = Light { light: is_light, accent, text, strength: k };
                    // The accent of the bar is never harder to see than this on its window.
                    if contrast(parts(accent), parts(back)) < 3.0 { continue; }
                    let opacity = 0.8 + 0.2 * k;
                    for sheet in [Sheet::chosen(l), Sheet::pointed(l), Sheet::quiet(l), Sheet::chosen(l).lit()] {
                        // Nothing is pointed at while the rectangle is drawn.
                        let still = sheet != Sheet::chosen(l).lit();
                        for through in [false, true] {
                            // Five pixels from the edge, where the letters of a low row begin.
                            let (mut below, mut ink) = (on(sheet.shade(-5.0, 0.2, 1.0), parts(back)), parts(text));
                            if through && still {
                                let band = Sheet::lasso(l).shade(-200.0, 0.5, 1.0);
                                (below, ink) = (on(band, below), on(band, ink));
                            }
                            for behind in [WHITE, BLACK] {
                                let c = contrast(blend(behind, ink, opacity), blend(behind, below, opacity));
                                assert!(c >= 4.5, "light {is_light}, accent {accent:06x}, tint {k}, through {through}: {c}");
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn white_names_can_be_read_on_any_wallpaper() {
        for accent in ACCENTS {
            for k in [0.0, 1.0] {
                let l = light(false, accent, k);
                for sheet in [Sheet::chosen(l), Sheet::pointed(l)] {
                    for wall in [WHITE, BLACK, [0.5; 3], [0.75, 0.85, 0.95]] {
                        let below = on(alpha(BLACK, shade_at(1.0)), on(sheet.over_wallpaper().shade(-20.0, 0.5, 1.0), wall));
                        let band = Sheet::lasso(l).shade(-200.0, 0.5, 1.0);
                        assert!(contrast(WHITE, below) >= 4.5, "{accent:06x} {wall:?}: {}", contrast(WHITE, below));
                        // Nothing is pointed at while the rectangle is drawn.
                        if sheet == Sheet::chosen(l) { assert!(contrast(on(band, WHITE), on(band, below)) >= 4.5, "{accent:06x} {wall:?}: {}", contrast(on(band, WHITE), on(band, below))); }
                    }
                }
            }
        }
    }

    /// What `f` draws on a grey picture.
    unsafe fn drawn(w: i32, h: i32, f: impl FnOnce(HDC)) -> Vec<u32> {
        unsafe {
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, bitmap.into());
            paint::fill(dc, &RECT { left: 0, top: 0, right: w, bottom: h }, 0x202020);
            f(dc);
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(bits.cast::<u32>(), (w * h) as usize).iter().map(|p| p & 0xFFFFFF).collect();
            SelectObject(dc, before);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap.into());
            px
        }
    }
    #[test]
    fn pieces_that_touch_are_one() {
        let s = Sheet::chosen(light(false, 0xBFD42D, 0.5));
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let row = (32.0 * scale) as i32;
            let r = |top, bottom| RECT { left: 4, top, right: 196, bottom };
            unsafe {
                let one = drawn(200, row * 3 + 8, |dc| draw(dc, s, r(4, 4 + row * 3), Joined::default(), scale, 1.0));
                let three = drawn(200, row * 3 + 8, |dc| {
                    draw(dc, s, r(4, 4 + row), Joined { bottom: true, ..Default::default() }, scale, 1.0);
                    draw(dc, s, r(4 + row, 4 + row * 2), Joined { top: true, bottom: true, ..Default::default() }, scale, 1.0);
                    draw(dc, s, r(4 + row * 2, 4 + row * 3), Joined { top: true, ..Default::default() }, scale, 1.0);
                });
                assert!(one == three, "at {scale}");
                assert!(one[0] == 0x202020 && one[(200 * (row + 4) + 100) as usize] != 0x202020);
            }
        }
    }
    #[test]
    fn glass_stays_within_its_edge_and_a_shadow_within_its_reach() {
        unsafe {
            for (w, h) in [(1, 1), (3, 40), (30, 12), (90, 60)] {
                let r = RECT { left: 20, top: 20, right: 20 + w, bottom: 20 + h };
                for s in [Sheet::chosen(light(true, 0xF7A27A, 1.0)), Sheet::lasso(light(false, 0xF7A27A, 1.0))] {
                    let px = drawn(w + 40, h + 40, |dc| draw(dc, s, r, Joined::default(), 1.0, 1.0));
                    let reach = s.reach as i32;
                    for (i, p) in px.iter().enumerate() {
                        let (x, y) = (i as i32 % (w + 40), i as i32 / (w + 40));
                        let near = (20 - reach..20 + w + reach).contains(&x) && (20 - reach..20 + h + reach).contains(&y);
                        assert!(near || *p == 0x202020, "{w}x{h} at {x},{y}");
                    }
                }
            }
        }
    }
}
