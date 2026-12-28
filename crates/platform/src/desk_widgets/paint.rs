//! Direct2D + DirectWrite renderer with premultiplied per-pixel alpha for desktop widgets,
//! panels, floating drag previews, target-cell guides, and offline PNG renders.
use super::*;
use crate::{desk_widget_art, image};
use shellite_look::Look;
use smooth_core::widgets::{TileSize, TileStyle};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

pub(super) const PANEL_PAD: i32 = 16;
pub(super) const GHOST_PAD: i32 = 20;

pub(super) fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
pub(super) fn fill(dc: HDC, r: RECT, c: u32) {
    unsafe {
        SetDCBrushColor(dc, COLORREF(c));
        FillRect(dc, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
    }
}

fn colorref_to_d2d(c: u32, alpha: f32) -> D2D1_COLOR_F {
    let r = (c & 0xff) as f32 / 255.0;
    let g = ((c >> 8) & 0xff) as f32 / 255.0;
    let b = ((c >> 16) & 0xff) as f32 / 255.0;
    D2D1_COLOR_F { r, g, b, a: alpha }
}
fn hex_to_d2d(hex: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: ((hex >> 16) & 0xff) as f32 / 255.0, g: ((hex >> 8) & 0xff) as f32 / 255.0, b: (hex & 0xff) as f32 / 255.0, a: alpha }
}
fn d2d_rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}
fn d2d_round(l: f32, t: f32, r: f32, b: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: d2d_rect(l, t, r, b), radiusX: radius, radiusY: radius }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DropState {
    Empty,
    Swap,
    Blocked,
}

pub(super) struct TileDraw<'a> {
    pub art: &'static str,
    pub stock: Option<HICON>,
    pub name: &'a str,
    pub size: TileSize,
    pub style: TileStyle,
    pub show_label: bool,
    pub linked: bool,
    pub selected: bool,
    pub hovered: bool,
    pub focused: bool,
    pub dragging_origin: bool,
    pub contrast: bool,
    pub look: Look,
    pub dpi: i32,
    pub w: i32,
    pub h: i32,
}

pub(super) struct PanelDraw<'a> {
    pub art: Option<&'static str>,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub status: &'a str,
    pub detail_body: Option<&'a str>,
    pub detail_scroll: f32,
    pub buttons: &'a [Button],
    pub hot: Option<Action>,
    pub pressed: Option<Action>,
    pub focused: Option<Action>,
    pub look: Look,
    pub contrast: bool,
    pub panel_area: Area,
    pub origin_x: i32,
    pub origin_y: i32,
    pub pad: i32,
}

pub(super) struct D2d {
    rt: ID2D1DCRenderTarget,
    dwrite: IDWriteFactory,
    bitmaps: BTreeMap<(&'static str, u32), ID2D1Bitmap>,
    formats: BTreeMap<(i32, u16, u8, bool, bool), IDWriteTextFormat>,
}

impl D2d {
    pub(super) fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = factory.CreateDCRenderTarget(&props)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self { rt, dwrite, bitmaps: BTreeMap::new(), formats: BTreeMap::new() })
        }
    }

    fn brush(&self, color: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.rt.CreateSolidColorBrush(&color, None).ok() }
    }

    fn fill_round(&self, r: D2D1_ROUNDED_RECT, color: D2D1_COLOR_F) {
        if let Some(b) = self.brush(color) {
            unsafe { self.rt.FillRoundedRectangle(&r, &b) };
        }
    }

    fn stroke_round(&self, r: D2D1_ROUNDED_RECT, width: f32, color: D2D1_COLOR_F) {
        if let Some(b) = self.brush(color) {
            unsafe { self.rt.DrawRoundedRectangle(&r, &b, width, None) };
        }
    }

    fn fill_rect(&self, r: D2D_RECT_F, color: D2D1_COLOR_F) {
        if let Some(b) = self.brush(color) {
            unsafe { self.rt.FillRectangle(&r, &b) };
        }
    }

    fn fill_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, color: D2D1_COLOR_F) {
        if let Some(b) = self.brush(color) {
            unsafe {
                self.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: rx, radiusY: ry }, &b);
            }
        }
    }

    /// Multi-ring diffused drop shadow with zero external filter overhead.
    fn shadow(&self, r: D2D_RECT_F, radius: f32, layers: usize, dy: f32, peak_alpha: f32) {
        for i in (1..=layers).rev() {
            let frac = i as f32 / layers as f32;
            let spread = frac * layers as f32 * 1.45;
            let y_shift = dy * frac;
            let alpha = peak_alpha * (1.0 - frac * 0.82).powi(2);
            self.fill_round(
                d2d_round(r.left - spread, r.top - spread * 0.5 + y_shift, r.right + spread, r.bottom + spread + y_shift, radius + spread * 0.7),
                D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: alpha },
            );
        }
    }

    fn format(&mut self, px: i32, weight: u16, align: u8, wrap: bool, icon_font: bool) -> Option<IDWriteTextFormat> {
        let px = px.max(8);
        let key = (px, weight, align, wrap, icon_font);
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        if self.formats.len() >= 48 {
            self.formats.clear();
        }
        let family = if icon_font { w!("Segoe Fluent Icons") } else { w!("Segoe UI Variable Text") };
        let f = unsafe {
            let fmt = self.dwrite.CreateTextFormat(family, None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, px as f32, w!("")).ok()?;
            let _ = fmt.SetTextAlignment(match align {
                1 => DWRITE_TEXT_ALIGNMENT_CENTER,
                2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            });
            let _ = fmt.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER });
            let _ = fmt.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if !wrap {
                let mut trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                if let Ok(ellipsis) = self.dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let _ = fmt.SetTrimming(&trim, &ellipsis);
                } else {
                    trim.granularity = DWRITE_TRIMMING_GRANULARITY_NONE;
                    let _ = fmt.SetTrimming(&trim, None);
                }
            }
            fmt
        };
        self.formats.insert(key, f.clone());
        Some(f)
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, s: &str, r: D2D_RECT_F, px: i32, weight: u16, align: u8, wrap: bool, color: D2D1_COLOR_F) {
        if s.is_empty() || r.right <= r.left || r.bottom <= r.top {
            return;
        }
        let Some(fmt) = self.format(px, weight, align, wrap, false) else { return };
        let Some(b) = self.brush(color) else { return };
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            self.rt.DrawText(&wide, &fmt, &r, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    fn glyph(&mut self, ch: char, r: D2D_RECT_F, px: i32, color: D2D1_COLOR_F) {
        let Some(fmt) = self.format(px, 400, 1, false, true) else { return };
        let Some(b) = self.brush(color) else { return };
        let mut buf = [0u16; 2];
        let wide = ch.encode_utf16(&mut buf);
        unsafe {
            self.rt.DrawText(wide, &fmt, &r, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    pub(super) fn measure_wrapped_height(&mut self, s: &str, width: f32, px: i32) -> f32 {
        if s.is_empty() || width <= 4.0 {
            return 0.0;
        }
        let Some(fmt) = self.format(px, 400, 0, true, false) else { return 0.0 };
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &fmt, width, 4096.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                m.height
            } else {
                0.0
            }
        }
    }

    fn icon_bitmap(&mut self, art: &'static str, size: u32, stock: Option<HICON>) -> Option<ID2D1Bitmap> {
        if !(1..=512).contains(&size) {
            return None;
        }
        if let Some(bmp) = self.bitmaps.get(&(art, size)) {
            return Some(bmp.clone());
        }
        if self.bitmaps.len() >= 32 {
            self.bitmaps.clear();
        }
        let bytes = if let Some(icon) = stock {
            let p = image::from_hicon(icon)?;
            p.shrink(size, size).bgra
        } else {
            desk_widget_art::icon(art, size)
        };
        if bytes.len() != (size * size * 4) as usize {
            return None;
        }
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        let bmp = unsafe { self.rt.CreateBitmap(D2D_SIZE_U { width: size, height: size }, Some(bytes.as_ptr().cast()), size * 4, &props).ok()? };
        self.bitmaps.insert((art, size), bmp.clone());
        Some(bmp)
    }

    fn draw_icon(&mut self, art: &'static str, stock: Option<HICON>, x: f32, y: f32, size: i32, shadow: bool) {
        let sz = size.max(1) as u32;
        if shadow {
            let pad = (size as f32 * 0.10).max(2.0);
            self.shadow(d2d_rect(x + pad, y + pad * 1.4, x + size as f32 - pad, y + size as f32 - pad * 0.3), size as f32 * 0.22, 4, (size as f32 * 0.06).max(2.0), 0.16);
        }
        if let Some(bmp) = self.icon_bitmap(art, sz, stock) {
            let dst = d2d_rect(x, y, x + size as f32, y + size as f32);
            unsafe {
                self.rt.DrawBitmap(&bmp, Some(&dst), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
        }
    }

    fn render_to_dib(&mut self, w: i32, h: i32, draw: impl FnOnce(&mut Self)) -> Option<(HDC, HBITMAP, HGDIOBJ)> {
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            ReleaseDC(None, screen);
            let mut bits = std::ptr::null_mut();
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
                ..Default::default()
            };
            let Ok(bmp) = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(mem);
                return None;
            };
            let old = SelectObject(mem, bmp.into());
            let bounds = RECT { left: 0, top: 0, right: w, bottom: h };
            if self.rt.BindDC(mem, &bounds).is_ok() {
                self.rt.BeginDraw();
                self.rt.SetTransform(&Matrix3x2::identity());
                self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                self.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                self.rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                draw(self);
                let _ = self.rt.EndDraw(None, None);
            }
            Some((mem, bmp, old))
        }
    }

    pub(super) fn present_layered(&mut self, hwnd: HWND, (sx, sy): Point, (w, h): (i32, i32), alpha: u8, draw: impl FnOnce(&mut Self)) {
        let Some((mem, bmp, old)) = self.render_to_dib(w, h, draw) else { return };
        unsafe {
            let pt_dst = POINT { x: sx, y: sy };
            let size = SIZE { cx: w, cy: h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(hwnd, None, Some(&pt_dst), Some(&size), Some(mem), Some(&pt_src), COLORREF(0), Some(&blend), ULW_ALPHA);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
        }
    }

    pub(super) fn composite_dc(&mut self, dst: HDC, (dx, dy): Point, (w, h): (i32, i32), alpha: u8, draw: impl FnOnce(&mut Self)) {
        let Some((mem, bmp, old)) = self.render_to_dib(w, h, draw) else { return };
        unsafe {
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = AlphaBlend(dst, dx, dy, w, h, mem, 0, 0, w, h, blend);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
        }
    }

    pub(super) fn draw_tile(&mut self, t: &TileDraw) {
        let sc = |v: i32| ((v * t.dpi + 48) / 96).max(1) as f32;
        let (w, h) = (t.w as f32, t.h as f32);
        let inset_x = sc(3);
        let inset_y = sc(3);
        let radius = sc(13);
        let card = d2d_round(inset_x, inset_y, w - inset_x, h - inset_y, radius);
        let light = t.look.light;

        // Background surface according to style + hover/selection state.
        match t.style {
            TileStyle::Card => {
                if !t.contrast {
                    self.shadow(d2d_rect(inset_x + 1.0, inset_y + 1.0, w - inset_x - 1.0, h - inset_y - 1.0), radius, 4, sc(2), if light { 0.10 } else { 0.22 });
                }
                let bg = if t.contrast {
                    colorref_to_d2d(t.look.bg, 0.98)
                } else if light {
                    hex_to_d2d(0xf9fafc, if t.hovered { 0.94 } else { 0.84 })
                } else {
                    hex_to_d2d(0x181c27, if t.hovered { 0.90 } else { 0.78 })
                };
                self.fill_round(card, bg);
                let rim = if light { hex_to_d2d(0x000000, if t.hovered { 0.14 } else { 0.08 }) } else { hex_to_d2d(0xffffff, if t.hovered { 0.20 } else { 0.11 }) };
                self.stroke_round(card, 1.0, rim);
            }
            TileStyle::Glass => {
                if !t.contrast {
                    self.shadow(d2d_rect(inset_x + 1.0, inset_y + 1.0, w - inset_x - 1.0, h - inset_y - 1.0), radius, 3, sc(2), 0.14);
                }
                let bg = if light { hex_to_d2d(0xffffff, if t.hovered { 0.64 } else { 0.44 }) } else { hex_to_d2d(0x1c2233, if t.hovered { 0.58 } else { 0.42 }) };
                self.fill_round(card, bg);
                let rim = if light { hex_to_d2d(0xffffff, if t.hovered { 0.85 } else { 0.60 }) } else { hex_to_d2d(0xffffff, if t.hovered { 0.24 } else { 0.14 }) };
                self.stroke_round(card, 1.0, rim);
            }
            TileStyle::Clean => {
                if t.hovered && !t.selected {
                    let bg = if light { hex_to_d2d(0xffffff, 0.40) } else { hex_to_d2d(0xffffff, 0.12) };
                    let rim = if light { hex_to_d2d(0xffffff, 0.65) } else { hex_to_d2d(0xffffff, 0.20) };
                    self.fill_round(card, bg);
                    self.stroke_round(card, 1.0, rim);
                }
            }
        }

        if t.selected {
            let tint = if t.contrast { colorref_to_d2d(t.look.active, 0.95) } else { colorref_to_d2d(t.look.accent, if light { 0.22 } else { 0.24 }) };
            self.fill_round(card, tint);
            self.stroke_round(d2d_round(inset_x + 0.75, inset_y + 0.75, w - inset_x - 0.75, h - inset_y - 0.75, radius), 1.5, colorref_to_d2d(t.look.accent, 0.92));
        } else if t.focused {
            self.stroke_round(d2d_round(inset_x + 0.75, inset_y + 0.75, w - inset_x - 0.75, h - inset_y - 0.75, radius), 1.5, colorref_to_d2d(t.look.accent, 0.85));
        }

        let (_, _, icon_base, font_base) = t.size.metrics(t.show_label);
        let icon_px = ((icon_base * t.dpi + 48) / 96).max(20);
        let ix = ((w - icon_px as f32) * 0.5).round();
        let iy = if t.show_label { sc(9).round() } else { ((h - icon_px as f32) * 0.5).round() };
        self.draw_icon(t.art, t.stock, ix, iy, icon_px, !t.contrast);

        // Subtle emerald indicator dot on linked account widgets.
        if t.linked {
            let dot_r = (sc(4) * 0.95).clamp(3.0, 6.0);
            let cx = ix + icon_px as f32 - dot_r * 0.6;
            let cy = iy + icon_px as f32 - dot_r * 0.6;
            self.fill_ellipse(cx, cy, dot_r + 1.5, dot_r + 1.5, if light { hex_to_d2d(0xffffff, 0.92) } else { hex_to_d2d(0x141824, 0.92) });
            self.fill_ellipse(cx, cy, dot_r, dot_r, hex_to_d2d(0x4ade80, 1.0));
        }

        if t.show_label {
            let font_px = ((font_base * t.dpi + 48) / 96).max(10);
            let top = iy + icon_px as f32 + sc(3);
            let label_r = d2d_rect(sc(4), top, w - sc(4), h - sc(4));
            let dark_text = light && matches!(t.style, TileStyle::Card | TileStyle::Glass) && !t.contrast;
            if !dark_text && !t.contrast {
                // Soft diffused drop shadow behind white desktop labels (no muddy opaque outline).
                for (dx, dy, a) in [(0.0, 1.2, 0.45), (0.0, 2.2, 0.24), (0.8, 1.2, 0.20), (-0.8, 1.2, 0.20)] {
                    let sr = d2d_rect(label_r.left + dx, label_r.top + dy, label_r.right + dx, label_r.bottom + dy);
                    self.text(t.name, sr, font_px, 500, 1, false, D2D1_COLOR_F { r: 0.04, g: 0.06, b: 0.12, a });
                }
            }
            let ink = if t.contrast {
                colorref_to_d2d(t.look.text, 1.0)
            } else if dark_text {
                colorref_to_d2d(t.look.text, 0.96)
            } else {
                D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.98 }
            };
            self.text(t.name, label_r, font_px, 500, 1, false, ink);
        }
    }

    pub(super) fn draw_drag_ghost(&mut self, t: &TileDraw, pad: i32) {
        let p = pad as f32;
        let (w, h) = (t.w as f32, t.h as f32);
        let sc = |v: i32| ((v * t.dpi + 48) / 96).max(1) as f32;
        let radius = sc(15);
        // Lifted elevation shadow + subtle frosted glass halo.
        self.shadow(d2d_rect(p + 2.0, p + 2.0, p + w - 2.0, p + h - 2.0), radius, 7, sc(6), 0.24);
        let halo = d2d_round(p + 1.0, p + 1.0, p + w - 1.0, p + h - 1.0, radius);
        let bg = if t.look.light { hex_to_d2d(0xffffff, 0.72) } else { hex_to_d2d(0x202638, 0.78) };
        let rim = colorref_to_d2d(t.look.accent, 0.70);
        self.fill_round(halo, bg);
        self.stroke_round(halo, 1.5, rim);

        // Scale the lifted tile slightly (1.05x) around its center.
        let cx = p + w * 0.5;
        let cy = p + h * 0.5;
        let k = 1.05f32;
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: cx - k * (w * 0.5), M32: cy - k * (h * 0.5) };
        unsafe { self.rt.SetTransform(&m) };
        let lifted = TileDraw { style: TileStyle::Clean, selected: false, hovered: false, focused: false, dragging_origin: false, ..*t };
        self.draw_tile(&lifted);
        unsafe { self.rt.SetTransform(&Matrix3x2::identity()) };
    }

    pub(super) fn draw_drop_guide(&mut self, w: i32, h: i32, dpi: i32, state: DropState, accent: u32, light: bool) {
        let sc = |v: i32| ((v * dpi + 48) / 96).max(1) as f32;
        let pad = sc(4);
        let radius = sc(14);
        let r = d2d_round(pad, pad, w as f32 - pad, h as f32 - pad, radius);
        let (fill_c, rim_c, stroke_w) = match state {
            DropState::Empty => (colorref_to_d2d(accent, if light { 0.16 } else { 0.18 }), colorref_to_d2d(accent, 0.85), 1.5),
            DropState::Swap => (colorref_to_d2d(accent, if light { 0.25 } else { 0.28 }), colorref_to_d2d(accent, 0.98), 2.0),
            DropState::Blocked => (hex_to_d2d(0xdc4437, 0.18), hex_to_d2d(0xdc4437, 0.90), 1.5),
        };
        self.fill_round(r, fill_c);
        self.stroke_round(r, stroke_w, rim_c);
    }

    pub(super) fn draw_panel(&mut self, p: &PanelDraw) {
        let a = p.panel_area;
        let s = |v: i32| a.scale(v) as f32;
        let ox = p.pad as f32;
        let oy = p.pad as f32;
        let (w, h) = (a.w as f32, a.h as f32);
        let radius = s(18);
        let light = p.look.light;

        if p.pad > 0 && !p.contrast {
            self.shadow(d2d_rect(ox + 1.0, oy + 1.0, ox + w - 1.0, oy + h - 1.0), radius, 8, s(5), if light { 0.14 } else { 0.28 });
        }

        let bg = if p.contrast {
            colorref_to_d2d(p.look.bg, 1.0)
        } else if light {
            hex_to_d2d(0xf9fafc, 0.96)
        } else {
            hex_to_d2d(0x161923, 0.95)
        };
        let rim = if p.contrast {
            colorref_to_d2d(p.look.line, 1.0)
        } else if light {
            hex_to_d2d(0x000000, 0.10)
        } else {
            hex_to_d2d(0xffffff, 0.13)
        };
        self.fill_round(d2d_round(ox, oy, ox + w, oy + h, radius), bg);
        self.stroke_round(d2d_round(ox + 0.5, oy + 0.5, ox + w - 0.5, oy + h - 0.5, radius), 1.0, rim);

        // Header: icon + title + subtitle.
        let mut x = ox + s(20);
        if let Some(art) = p.art {
            let icon_sz = a.scale(34);
            self.draw_icon(art, None, x, oy + s(16), icon_sz, !p.contrast);
            x += s(46);
        }
        let text_c = colorref_to_d2d(p.look.text, 1.0);
        let dim_c = colorref_to_d2d(p.look.dim, 0.92);
        self.text(p.title, d2d_rect(x, oy + s(12), ox + w - s(56), oy + s(36)), a.scale(17), 600, 0, false, text_c);
        self.text(p.subtitle, d2d_rect(x, oy + s(35), ox + w - s(56), oy + s(54)), a.scale(12), 400, 0, false, dim_c);

        let line_c = if p.contrast {
            colorref_to_d2d(p.look.line, 1.0)
        } else if light {
            hex_to_d2d(0x000000, 0.08)
        } else {
            hex_to_d2d(0xffffff, 0.09)
        };
        for y in [64, 338] {
            self.fill_rect(d2d_rect(ox + s(16), oy + s(y), ox + w - s(16), oy + s(y) + 1.0), line_c);
        }

        if !p.status.is_empty() {
            self.text(p.status, d2d_rect(ox + s(24), oy + s(156), ox + w - s(24), oy + s(316)), a.scale(14), 400, 1, true, dim_c);
        }

        // Detail reading area (clean DirectWrite rounded card + soft scrollbar thumb).
        if let Some(body) = p.detail_body {
            let card_r = d2d_rect(ox + s(16), oy + s(134), ox + w - s(16), oy + s(326));
            let card_bg = if light { hex_to_d2d(0x000000, 0.035) } else { hex_to_d2d(0xffffff, 0.045) };
            self.fill_round(d2d_round(card_r.left, card_r.top, card_r.right, card_r.bottom, s(12)), card_bg);
            let inner = d2d_rect(card_r.left + s(12), card_r.top + s(10), card_r.right - s(14), card_r.bottom - s(10));
            let view_h = inner.bottom - inner.top;
            let text_w = inner.right - inner.left;
            let font_px = a.scale(13);
            let total_h = self.measure_wrapped_height(body, text_w, font_px);
            let max_scroll = (total_h - view_h).max(0.0);
            let scroll = p.detail_scroll.clamp(0.0, max_scroll);
            unsafe { self.rt.PushAxisAlignedClip(&inner, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
            self.text(body, d2d_rect(inner.left, inner.top - scroll, inner.right, inner.top - scroll + total_h.max(view_h) + 8.0), font_px, 400, 0, true, text_c);
            unsafe { self.rt.PopAxisAlignedClip() };
            if max_scroll > 1.0 {
                let thumb_h = (view_h * (view_h / total_h)).max(s(22));
                let thumb_y = inner.top + (view_h - thumb_h) * (scroll / max_scroll);
                let track_x = card_r.right - s(6);
                self.fill_round(d2d_round(track_x, thumb_y, track_x + s(3), thumb_y + thumb_h, s(2)), if light { hex_to_d2d(0x000000, 0.22) } else { hex_to_d2d(0xffffff, 0.25) });
            }
        }

        // Buttons & rows.
        for b in p.buttons {
            let bx = (b.area.x - p.origin_x + p.pad) as f32;
            let by = (b.area.y - p.origin_y + p.pad) as f32;
            let bw = b.area.w as f32;
            let bh = b.area.h as f32;
            let hot = p.hot == Some(b.action);
            let down = p.pressed == Some(b.action);
            let focused = p.focused == Some(b.action);

            if b.action == Action::Close {
                let rad = bw.min(bh) * 0.5;
                let r = d2d_round(bx, by, bx + bw, by + bh, rad);
                if hot || down {
                    self.fill_round(r, hex_to_d2d(if down { 0xa52619 } else { 0xc42b1c }, 1.0));
                }
                if focused {
                    self.stroke_round(r, 1.5, colorref_to_d2d(p.look.accent, 0.95));
                }
                let ink = if hot || down { D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } } else { dim_c };
                self.glyph('\u{E711}', d2d_rect(bx, by, bx + bw, by + bh), a.scale(13), ink);
                continue;
            }

            let rad = s(if b.row.is_some() { 10 } else { 9 });
            let r = d2d_round(bx, by, bx + bw, by + bh, rad);
            if b.row.is_some() {
                if hot {
                    self.fill_round(r, if light { hex_to_d2d(0x000000, 0.055) } else { hex_to_d2d(0xffffff, 0.075) });
                }
            } else if b.active && matches!(b.action, Action::Link | Action::Visit) {
                let fill_c = colorref_to_d2d(
                    p.look.accent,
                    if down {
                        0.80
                    } else if hot {
                        1.0
                    } else {
                        0.92
                    },
                );
                self.fill_round(r, fill_c);
            } else if b.active {
                self.fill_round(r, if light { hex_to_d2d(0x000000, if hot { 0.09 } else { 0.06 }) } else { hex_to_d2d(0xffffff, if hot { 0.15 } else { 0.10 }) });
            } else if hot {
                self.fill_round(r, if light { hex_to_d2d(0x000000, 0.06) } else { hex_to_d2d(0xffffff, 0.08) });
            } else if matches!(b.action, Action::Refresh | Action::Unlink | Action::Back) {
                self.fill_round(r, if light { hex_to_d2d(0x000000, 0.035) } else { hex_to_d2d(0xffffff, 0.05) });
            }

            if focused {
                self.stroke_round(d2d_round(bx + 0.75, by + 0.75, bx + bw - 0.75, by + bh - 0.75, rad), 1.5, colorref_to_d2d(p.look.accent, 0.92));
            }

            if let Some(row) = &b.row {
                let pad_x = s(11);
                let top_r = d2d_rect(bx + pad_x, by + s(6), bx + bw - pad_x, by + s(28));
                if !row.time.is_empty() {
                    self.text(&row.time, top_r, a.scale(12), 400, 2, false, dim_c);
                }
                let title_right = if row.time.is_empty() { top_r.right } else { top_r.right - s(84) };
                self.text(&row.title, d2d_rect(top_r.left, top_r.top, title_right, top_r.bottom), a.scale(14), 600, 0, false, text_c);
                self.text(&row.subtitle, d2d_rect(bx + pad_x, by + s(28), bx + bw - pad_x, by + bh - s(6)), a.scale(12), 400, 0, false, dim_c);
            } else {
                let on_accent = b.active && matches!(b.action, Action::Link | Action::Visit);
                let ink = if on_accent {
                    if light {
                        D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }
                    } else {
                        hex_to_d2d(0x141724, 1.0)
                    }
                } else if b.active {
                    colorref_to_d2d(p.look.accent, 1.0)
                } else {
                    text_c
                };
                self.text(&b.name, d2d_rect(bx + s(6), by, bx + bw - s(6), by + bh), a.scale(13), if b.active { 600 } else { 500 }, 1, false, ink);
            }
        }
    }
}

/// A quiet landscape for fixtures. Real desktops use per-pixel alpha or the existing wallpaper cache.
pub(super) fn backdrop(dc: HDC, w: i32, h: i32, light: bool) {
    let (a, b) = if light { ([108, 158, 190], [245, 218, 191]) } else { ([25, 39, 68], [165, 145, 163]) };
    for y in 0..h {
        let channel = |i: usize| (a[i] + (b[i] - a[i]) * y / h) as u32;
        fill(dc, RECT { left: 0, top: y, right: w, bottom: y + 1 }, channel(0) | channel(1) << 8 | channel(2) << 16);
    }
    let colors = if light { [0x91a9b5, 0x577992, 0x304f68] } else { [0x575778, 0x343e60, 0x1d2c49] };
    for (i, c) in colors.into_iter().enumerate() {
        let mut points = vec![POINT { x: 0, y: h }];
        for x in 0..=w {
            let t = x as f64 / w as f64;
            let f = i as f64;
            let y = 0.64 + f * 0.10 + 0.07 * (t * 6.2 - f * 1.7).sin() + 0.032 * (t * 11.0 + f).sin() + 0.025 * (t * 19.0 - f * 0.8).cos();
            points.push(POINT { x, y: (y * h as f64) as i32 });
        }
        points.push(POINT { x: w, y: h });
        unsafe {
            let old = SelectObject(dc, GetStockObject(DC_BRUSH));
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            SetDCBrushColor(dc, COLORREF(rgb(c)));
            let _ = Polygon(dc, &points);
            SelectObject(dc, pen);
            SelectObject(dc, old);
        }
    }
}

pub(super) fn palette(light: bool, contrast: bool) -> Look {
    if contrast {
        let color = |index| unsafe { GetSysColor(index) };
        return Look {
            light,
            bg: color(COLOR_WINDOW),
            text: color(COLOR_WINDOWTEXT),
            dim: color(COLOR_WINDOWTEXT),
            line: color(COLOR_WINDOWTEXT),
            accent: color(COLOR_HIGHLIGHT),
            active: color(COLOR_BTNFACE),
            hover: color(COLOR_BTNFACE),
        };
    }
    let [bg, line, hover, active, accent, text, dim] =
        if light { [0xf9fafc, 0xdedfe6, 0xeaeef5, 0xe8e5fc, 0x5743b1, 0x191c2a, 0x535e74] } else { [0x161923, 0x353948, 0x272b38, 0x34314e, 0xb7acff, 0xf5f6fc, 0xabb3c6] }.map(rgb);
    Look { light, bg, line, hover, active, accent, text, dim }
}

impl App {
    pub(super) fn background(&self, dc: HDC) {
        if self.demo {
            backdrop(dc, self.width, self.height, self.look.light)
        } else if self.companion {
            crate::desktop::draw_paper(dc, self.paper.as_ref())
        } else {
            crate::desktop::draw(dc)
        }
    }

    pub(super) fn tile_draw<'a>(&self, id: u32, a: Area, name: &'a str, focus: bool) -> TileDraw<'a> {
        let (art, stock, linked) = if let Some(acc) = self.data.accounts.get(&id) {
            (acc.service.art(), None, acc.linked)
        } else if let Some(icon) = self.stock.get(id.saturating_sub(1) as usize) {
            (["pc", "folder", "bin"][id as usize - 1], Some(*icon), false)
        } else {
            ("mail", None, false)
        };
        let dragging_origin = self.gesture.as_ref().is_some_and(|g| g.id == id && g.guide.is_some());
        TileDraw {
            art,
            stock,
            name,
            size: self.data.tile_size(id),
            style: self.data.tile_style(id),
            show_label: self.data.tile_label(id),
            linked,
            selected: self.selected.contains(&id),
            hovered: self.hover_tile == Some(id),
            focused: focus,
            dragging_origin,
            contrast: self.contrast,
            look: self.look,
            dpi: a.dpi,
            w: a.w,
            h: a.h,
        }
    }

    pub(super) fn paint_tile_dc(&mut self, dc: HDC, id: u32, a: Area, focus: bool) {
        let name = self.name(id);
        let spec = self.tile_draw(id, a, &name, focus);
        let alpha = if spec.dragging_origin { 76 } else { 255 };
        if let Some(d2d) = self.d2d.as_mut() {
            d2d.composite_dc(dc, (a.x, a.y), (a.w, a.h), alpha, |d| d.draw_tile(&spec));
        }
    }

    pub(super) fn paint_panel_dc(&mut self, dc: HDC, a: Area, buttons: &[Button], focused: Option<Action>) {
        let (art, title, subtitle) = self.panel_header();
        let status = self.panel.status.clone();
        let detail_body = self.detail().map(|r| r.body.clone());
        let spec = PanelDraw {
            art,
            title: &title,
            subtitle: &subtitle,
            status: &status,
            detail_body: detail_body.as_deref(),
            detail_scroll: self.panel.scroll,
            buttons,
            hot: self.hot,
            pressed: self.pressed_action,
            focused,
            look: self.look,
            contrast: self.contrast,
            panel_area: a,
            origin_x: a.x,
            origin_y: a.y,
            pad: PANEL_PAD,
        };
        if let Some(d2d) = self.d2d.as_mut() {
            d2d.composite_dc(dc, (a.x - PANEL_PAD, a.y - PANEL_PAD), (a.w + PANEL_PAD * 2, a.h + PANEL_PAD * 2), 255, |d| d.draw_panel(&spec));
        }
    }
}

pub(super) fn render(app: &mut App, path: &std::path::Path) -> Result<()> {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, app.width, app.height);
        ReleaseDC(None, screen);
        let old = SelectObject(dc, bitmap.into());
        app.background(dc);
        for (id, a) in app.cells.clone() {
            app.paint_tile_dc(dc, id, a, false);
        }
        if let Some(a) = app.panel_area() {
            let buttons = app.buttons();
            app.paint_panel_dc(dc, a, &buttons, None);
        }
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        let pixels = image::from_hbitmap(bitmap);
        let _ = DeleteObject(bitmap.into());
        let mut pixels = pixels.ok_or(E_FAIL)?;
        for p in pixels.bgra.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        image::save_png(path, &pixels)
    }
}
