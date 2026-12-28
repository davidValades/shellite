//! The preview and the desktop use the same GDI paint paths.
use super::*;
use crate::{desk_widget_art, image};
use shellite_look::Look;

pub(super) fn rgb(c: u32) -> u32 {
    c.swap_bytes() >> 8
}
pub(super) fn rect(a: Area) -> RECT {
    RECT { left: a.x, top: a.y, right: a.x + a.w, bottom: a.y + a.h }
}
pub(super) fn fill(dc: HDC, r: RECT, c: u32) {
    unsafe {
        SetDCBrushColor(dc, COLORREF(c));
        FillRect(dc, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
    }
}
fn rounded(dc: HDC, r: RECT, radius: i32, bg: u32, rim: u32) {
    unsafe {
        let old = SelectObject(dc, GetStockObject(DC_BRUSH));
        let pen = SelectObject(dc, GetStockObject(DC_PEN));
        SetDCBrushColor(dc, COLORREF(bg));
        SetDCPenColor(dc, COLORREF(rim));
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
        SelectObject(dc, pen);
        SelectObject(dc, old);
    }
}
pub(super) fn font(h: i32, bold: bool) -> HFONT {
    unsafe { CreateFontW(-h, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI Variable Text")) }
}
fn text(dc: HDC, r: RECT, t: &str, size: i32, c: u32, bold: bool, flags: DRAW_TEXT_FORMAT) {
    if t.is_empty() {
        return;
    }
    unsafe {
        let f = font(size, bold);
        let old = SelectObject(dc, f.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(c));
        let _ = DrawTextW(dc, &mut t.encode_utf16().collect::<Vec<_>>(), &mut { r }, flags | DT_NOPREFIX | DT_END_ELLIPSIS);
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
    }
}

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}
#[derive(Default)]
pub(super) struct Cache(BTreeMap<(&'static str, i32), Bitmap>);
impl Cache {
    fn draw(&mut self, dc: HDC, art: &'static str, x: i32, y: i32, size: i32, stock: Option<HICON>) {
        if !(1..=512).contains(&size) {
            return;
        }
        if self.0.len() >= 32 && !self.0.contains_key(&(art, size)) {
            self.0.clear();
        }
        unsafe {
            let bitmap = self.0.entry((art, size)).or_insert_with(|| {
                let bytes = if let Some(icon) = stock {
                    let Some(p) = image::from_hicon(icon) else { return Bitmap(HBITMAP::default()) };
                    p.shrink(size as u32, size as u32).bgra
                } else {
                    desk_widget_art::icon(art, size as u32)
                };
                if bytes.len() != (size * size * 4) as usize {
                    return Bitmap(HBITMAP::default());
                }
                let mut bits = std::ptr::null_mut();
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..Default::default() },
                    ..Default::default()
                };
                let Ok(b) = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) else { return Bitmap(HBITMAP::default()) };
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), bits.cast(), bytes.len());
                Bitmap(b)
            });
            if bitmap.0.is_invalid() {
                if let Some(icon) = stock {
                    let _ = DrawIconEx(dc, x, y, icon, size, size, 0, None, DI_NORMAL);
                }
                return;
            }
            let src = CreateCompatibleDC(Some(dc));
            let old = SelectObject(src, bitmap.0.into());
            let _ =
                AlphaBlend(dc, x, y, size, size, src, 0, 0, size, size, BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() });
            SelectObject(src, old);
            let _ = DeleteDC(src);
        }
    }
}

/// A quiet landscape for fixtures. Real desktops use the existing wallpaper cache.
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
        if light { [0xf9fafc, 0xdedfe6, 0xeaeef5, 0xe8e5fc, 0x5743b1, 0x191c2a, 0x535e74] } else { [0x191c25, 0x353948, 0x272b38, 0x34314e, 0xb7acff, 0xf5f6fc, 0xabb3c6] }.map(rgb);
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
    pub(super) fn tile(&mut self, dc: HDC, id: u32, a: Area, focus: bool) {
        let s = |v| a.scale(v);
        let mut box_ = rect(a);
        unsafe {
            let _ = InflateRect(&mut box_, -s(4), -s(3));
        }
        if self.selected.contains(&id) || focus {
            rounded(dc, box_, s(9), if self.contrast { self.look.bg } else { rgb(0x484569) }, self.look.accent);
        }
        if focus {
            unsafe {
                let _ = DrawFocusRect(dc, &box_);
            }
        }
        if let Some(acc) = self.data.accounts.get(&id) {
            self.cache.draw(dc, acc.service.art(), a.x + s(23), a.y + s(9), s(50), None);
        } else if let Some(icon) = self.stock.get(id as usize - 1) {
            self.cache.draw(dc, ["pc", "folder", "bin"][id as usize - 1], a.x + s(23), a.y + s(9), s(50), Some(*icon));
        }
        let name = self.name(id);
        let mut label = RECT { left: a.x + s(2), top: a.y + s(62), right: a.x + a.w - s(2), bottom: a.y + a.h };
        let flags = DT_CENTER | DT_SINGLELINE;
        for (x, y) in [(-1, 0), (1, 0), (0, 1), (0, -1), (0, 2)] {
            unsafe {
                let _ = OffsetRect(&mut label, x, y);
            }
            text(dc, label, &name, s(13), rgb(0x182033), false, flags);
            unsafe {
                let _ = OffsetRect(&mut label, -x, -y);
            }
        }
        text(dc, label, &name, s(13), 0xffffff, false, flags);
    }
    pub(super) fn panel(&mut self, dc: HDC, a: Area) {
        let p = &self.panel;
        let s = |v| a.scale(v);
        let l = self.look;
        rounded(dc, rect(a), s(16), l.bg, l.line);
        let mut x = a.x + s(20);
        let (title, sub) = if let Some(acc) = self.data.accounts.get(&p.id) {
            self.cache.draw(dc, acc.service.art(), x, a.y + s(16), s(34), None);
            x += s(46);
            let alias = if self.demo { "demo@example.com".to_string() } else { format!("{}  ·  #{}", acc.service.provider(), p.id - 3) };
            (acc.service.label(), alias)
        } else {
            (tr("Desktop"), tr("Demo").to_string())
        };
        let r = |top, bottom| RECT { left: x, top: a.y + s(top), right: a.x + a.w - s(60), bottom: a.y + s(bottom) };
        text(dc, r(11, 35), title, s(17), l.text, true, DT_SINGLELINE);
        text(dc, r(35, 55), &sub, s(12), l.dim, false, DT_SINGLELINE);
        for y in [62, 328] {
            fill(dc, RECT { left: a.x + s(16), top: a.y + s(y), right: a.x + a.w - s(16), bottom: a.y + s(y) + 1 }, l.line);
        }
        if !p.status.is_empty() {
            text(dc, RECT { left: a.x + s(22), top: a.y + s(152), right: a.x + a.w - s(22), bottom: a.y + s(315) }, &p.status, s(15), l.text, false, DT_CENTER | DT_WORDBREAK);
        }
    }
    pub(super) fn action(&self, dc: HDC, b: &Button, focus: bool) {
        let a = b.area;
        let l = self.look;
        let s = |v| a.scale(v);
        let mut r = rect(a);
        let hot = focus || self.hot == Some(b.action);
        if b.active || hot {
            rounded(dc, r, s(7), if hot { l.hover } else { l.active }, if focus { l.accent } else { l.bg });
        }
        if let Some(row) = &b.row {
            r.left += s(10);
            r.right -= s(10);
            r.top += s(6);
            text(dc, r, &row.time, s(12), l.dim, false, DT_SINGLELINE | DT_RIGHT);
            let mut title = r;
            if !row.time.is_empty() {
                title.right -= s(88);
            }
            text(dc, title, &row.title, s(14), l.text, true, DT_SINGLELINE);
            r.top += s(21);
            text(dc, r, &row.subtitle, s(13), l.dim, false, DT_SINGLELINE);
        } else {
            text(dc, r, &b.name, s(if b.action == Action::Close { 21 } else { 13 }), if b.active { l.accent } else { l.text }, b.active, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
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
            app.tile(dc, id, a, false);
        }
        if let Some(a) = app.panel_area() {
            app.panel(dc, a);
            for b in app.buttons() {
                app.action(dc, &b, false);
            }
            if let Some(row) = app.detail() {
                let r = app.reading_area(a);
                text(dc, rect(r), &row.body, a.scale(14), app.look.text, false, DT_WORDBREAK);
            }
        }
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        let pixels = image::from_hbitmap(bitmap);
        let _ = DeleteObject(bitmap.into());
        let mut pixels = pixels.ok_or(E_FAIL)?;
        for p in pixels.bgra.chunks_exact_mut(4) {
            p[3] = 255;
        }
        image::save_png(path, &pixels)
    }
}
