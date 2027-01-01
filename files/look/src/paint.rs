//! A little drawing on top of GDI, which has no smooth corners.
#![allow(clippy::missing_safety_doc)] // all of them want nothing but handles that are still there
use windows::Win32::{Foundation::*, Graphics::Gdi::*, UI::Controls::{DRAWITEMSTRUCT, ODS_FLAGS}};

pub fn has(d: &DRAWITEMSTRUCT, state: ODS_FLAGS) -> bool {
    d.itemState.0 & state.0 != 0
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn mix(a: u32, b: u32, k: f32) -> u32 {
    let one = |s: u32| ((a >> s & 0xFF) as f32 * (1.0 - k) + (b >> s & 0xFF) as f32 * k).round() as u32;
    one(0) | one(8) << 8 | one(16) << 16
}
/// Black or white, whichever can be read on it.
pub fn ink(on: u32) -> u32 {
    let lin = |s: u32| ((on >> s & 0xFF) as f32 / 255.0).powf(2.2);
    if 0.2126 * lin(0) + 0.7152 * lin(8) + 0.0722 * lin(16) > 0.30 { 0x00140F0E } else { 0x00FFFFFF }
}
pub unsafe fn font(px: i32, weight: i32, face: &str) -> HFONT {
    unsafe {
        let face = wide(face);
        CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, windows::core::PCWSTR(face.as_ptr()))
    }
}
pub unsafe fn fill(dc: HDC, r: &RECT, c: u32) {
    unsafe {
        SetDCBrushColor(dc, COLORREF(c));
        FillRect(dc, r, HBRUSH(GetStockObject(DC_BRUSH).0));
    }
}
/// How far a point, from the middle of a shape with round corners, lies outside its edge; negative inside. `hw`, `hh`: half its size.
#[inline]
pub fn outside(x: f32, y: f32, hw: f32, hh: f32, radius: f32) -> f32 {
    let (dx, dy) = (x.abs() - hw + radius, y.abs() - hh + radius);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius
}
/// A filled shape with round corners, smooth against `back`. `ring`: a line of this colour and width along the inside.
pub unsafe fn round(dc: HDC, r: RECT, radius: f32, c: u32, back: u32, ring: Option<(u32, f32)>) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 { return; }
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
        let radius = radius.min(hw).min(hh);
        let mut px = vec![0u32; (w * h) as usize];
        for (i, p) in px.iter_mut().enumerate() {
            let d = outside((i as i32 % w) as f32 + 0.5 - hw, (i as i32 / w) as f32 + 0.5 - hh, hw, hh, radius);
            let mut c = c;
            if let Some((line, width)) = ring { c = mix(line, c, (-d - width + 0.5).clamp(0.0, 1.0)); }
            let c = mix(back, c, (0.5 - d).clamp(0.0, 1.0));
            *p = (c & 0xFF) << 16 | c & 0xFF00 | c >> 16; // a DIB has them the other way round
        }
        SetDIBitsToDevice(dc, r.left, r.top, w as u32, h as u32, 0, 0, 0, h as u32, px.as_ptr().cast(), &info, DIB_RGB_COLORS);
    }
}
pub unsafe fn text(dc: HDC, s: &str, r: RECT, f: HFONT, c: u32, how: DRAW_TEXT_FORMAT) {
    // Windows reads the first letter even when it is told that there is none.
    if s.is_empty() { return; }
    unsafe {
        let old = SelectObject(dc, f.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(c));
        let (mut t, mut r) = (s.encode_utf16().collect::<Vec<u16>>(), r);
        DrawTextW(dc, &mut t, &mut r, how);
        SelectObject(dc, old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_stands_on_a_colour_can_be_read() {
        assert_eq!((ink(0xF7A27A), ink(0x4848E5), ink(0xFFFFFF), ink(0)), (0x00140F0E, 0xFFFFFF, 0x00140F0E, 0xFFFFFF));
        assert_eq!((mix(0, 0xFFFFFF, 0.0), mix(0, 0xFFFFFF, 1.0), mix(0, 0x0000FF, 0.5)), (0, 0xFFFFFF, 0x80));
    }
}
