//! A small vocabulary for drawing interface: rounded boxes, text, icons, rings, charts.
//! All coordinates are device-independent pixels.
use crate::gfx::Gfx;
use smooth_shapes::color::{Color, Palette};
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

const ICONS: &str = "Segoe Fluent Icons";
const EMOJIS: &str = "Segoe UI Emoji";
const ICONS_FALLBACK: &str = "Segoe MDL2 Assets";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    pub color: Color,
    /// Break into lines instead of ending with an ellipsis.
    pub wrap: bool,
}

/// Whose signs are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Face {
    Text,
    Icon,
    Emoji,
}

type Key = (u32, u16, Align, bool, Face);

type StillCache = Vec<((u64, [u8; 4]), Rc<Bitmap>)>;

/// Fonts; the same for every device.
pub struct Shared {
    dwrite: IDWriteFactory,
    formats: RefCell<HashMap<Key, IDWriteTextFormat>>,
    family: RefCell<(HSTRING, HSTRING)>,
    /// The language of the texts. It decides which typeface stands in for signs that the chosen one does not have.
    locale: RefCell<HSTRING>,
    round: ID2D1StrokeStyle,
    /// Figures of equal width, so clocks and percentages do not wobble.
    tabular: IDWriteTypography,
    widths: RefCell<Widths>,
    stills: RefCell<StillCache>,
    /// Texts that did not fit where they were drawn, once somebody asked for them.
    cut: RefCell<Option<std::collections::BTreeSet<String>>>,
}

/// The size of a line of text, by its text, size and weight.
type Widths = HashMap<(String, u32, u16), (f32, f32)>;

impl Shared {
    pub(crate) fn new(factory: &ID2D1Factory1) -> Result<Self> {
        unsafe {
            let cap = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() };
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let tabular = dwrite.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            Ok(Self {
                dwrite,
                tabular,
                widths: Default::default(),
                stills: Default::default(),
                cut: Default::default(),
                formats: Default::default(),
                family: RefCell::new(("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into())),
                locale: Default::default(),
                round: factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(&cap, None)?,
            })
        }
    }
    /// Empty name: the system's own typeface.
    pub fn set_family(&self, name: &str) {
        let sys = name.is_empty() || !self.has_family(name);
        *self.family.borrow_mut() = if sys { ("Segoe UI Variable Text".into(), "Segoe UI Variable Display".into()) } else { (name.into(), name.into()) };
        self.formats.borrow_mut().clear();
        self.widths.borrow_mut().clear();
    }
    /// The resolved body face, including the fallback when the requested font is missing.
    pub fn text_family(&self) -> String {
        self.family.borrow().0.to_string_lossy()
    }
    /// Texts that were drawn since the last call and had to be cut. Nothing is collected before the first one.
    pub fn cut(&self) -> Vec<String> {
        self.cut.replace(Some(Default::default())).into_iter().flatten().collect()
    }
    /// A tag such as `ja-JP`.
    pub fn set_locale(&self, tag: &str) {
        if *self.locale.borrow() != tag {
            *self.locale.borrow_mut() = tag.into();
            self.formats.borrow_mut().clear();
            self.widths.borrow_mut().clear();
        }
    }
    pub fn has_family(&self, name: &str) -> bool {
        unsafe {
            let mut c = None;
            let (mut i, mut ok) = (0, BOOL(0));
            self.dwrite.GetSystemFontCollection(&mut c, false).is_ok() && c.is_some_and(|c: IDWriteFontCollection| c.FindFamilyName(&HSTRING::from(name), &mut i, &mut ok).is_ok()) && ok.as_bool()
        }
    }
    fn format(&self, size: f32, weight: u16, align: Align, wrap: bool, face: Face) -> Result<IDWriteTextFormat> {
        let key = ((size * 100.0) as u32, weight, align, wrap, face);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let fam = self.family.borrow();
            let name = match face {
                Face::Icon => HSTRING::from(if self.has_family(ICONS) { ICONS } else { ICONS_FALLBACK }),
                Face::Emoji => HSTRING::from(EMOJIS),
                Face::Text if size >= 18.0 => fam.1.clone(),
                Face::Text => fam.0.clone(),
            };
            let f = self.dwrite.CreateTextFormat(&name, None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, &*self.locale.borrow())?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            if face != Face::Icon {
                let dots = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            }
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }
    fn layout(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.format(size, weight, Align::Left, wrap.is_some(), Face::Text)?;
            let l = self.dwrite.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, wrap.unwrap_or(1e5), 1e5)?;
            l.SetTypography(&self.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX })?;
            Ok(l)
        }
    }
    /// Width and height of one line, or of a wrapped paragraph.
    pub fn measure(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> (f32, f32) {
        let key = (text.to_string(), (size * 100.0) as u32, weight);
        if let Some(m) = self.widths.borrow().get(&key).filter(|_| wrap.is_none()) {
            return *m;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        let Ok(()) = self.layout(text, size, weight, wrap).and_then(|l| unsafe { l.GetMetrics(&mut m) }) else { return (0.0, 0.0) };
        let out = (m.widthIncludingTrailingWhitespace, m.height);
        if wrap.is_none() {
            let mut w = self.widths.borrow_mut();
            if w.len() > 2000 {
                w.clear();
            }
            w.insert(key, out);
        }
        out
    }
    /// Whether the emojis of Windows have a picture for this one, and not several next to each other.
    pub fn has_emoji(&self, s: &str) -> bool {
        // Flags are two letters in Windows, on purpose.
        if s.chars().all(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)) {
            return true;
        }
        unsafe {
            let wide = |s: &str| -> Result<f32> {
                let f = self.format(20.0, 400, Align::Left, false, Face::Emoji)?;
                let l = self.dwrite.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &f, 1e4, 1e4)?;
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m)?;
                Ok(m.widthIncludingTrailingWhitespace)
            };
            let has = || -> Result<bool> {
                let mut c = None;
                self.dwrite.GetSystemFontCollection(&mut c, false)?;
                let c: IDWriteFontCollection = c.ok_or_else(Error::empty)?;
                let (mut i, mut ok) = (0, BOOL(0));
                c.FindFamilyName(&HSTRING::from(EMOJIS), &mut i, &mut ok)?;
                let font = c.GetFontFamily(i)?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?;
                // What joins several into one has no picture of its own.
                let all = s.chars().filter(|c| !matches!(c, '\u{200D}' | '\u{FE0F}')).all(|c| font.HasCharacter(c as u32).is_ok_and(|b| b.as_bool()));
                Ok(ok.as_bool() && all && wide(s)? < 1.3 * wide("😀")?)
            };
            has().unwrap_or(false)
        }
    }
    /// Which character is at `x`.
    pub fn char_at(&self, text: &str, size: f32, weight: u16, x: f32) -> usize {
        unsafe {
            let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
            let Ok(l) = self.layout(text, size, weight, None) else { return 0 };
            if l.HitTestPoint(x, 1.0, &mut trail, &mut inside, &mut m).is_err() {
                return 0;
            }
            let u16s = m.textPosition as usize + if trail.as_bool() { m.length as usize } else { 0 };
            let mut n = 0;
            text.chars()
                .take_while(|c| {
                    n += c.len_utf16();
                    n <= u16s
                })
                .count()
        }
    }
    /// Cache small resting glyph bitmaps on the device owner so COM textures
    /// drop with `Gfx` instead of during process-exit TLS teardown.
    pub fn cached_still(&self, key: (u64, [u8; 4]), make: impl FnOnce() -> Rc<Bitmap>) -> Rc<Bitmap> {
        let mut cache = self.stills.borrow_mut();
        if let Some((_, bmp)) = cache.iter().find(|(k, _)| *k == key) {
            return bmp.clone();
        }
        let bmp = make();
        if cache.len() >= 96 {
            cache.drain(..32);
        }
        cache.push((key, bmp.clone()));
        bmp
    }
}

type GpuMip = (u64, u8, u32, u32, ID2D1Bitmap1);

/// An image in main memory; uploaded once per device.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA.
    pub bgra: Vec<u8>,
    gpu: RefCell<([Option<GpuMip>; 2], usize)>,
}

impl Bitmap {
    pub fn new(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Bitmap> {
        assert_eq!(bgra.len(), (w * h * 4) as usize);
        Rc::new(Bitmap { w, h, bgra, gpu: RefCell::new(([None, None], 0)) })
    }
}

fn half_box(w: u32, h: u32, src: &[u8]) -> (u32, u32, Vec<u8>) {
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let (w, h) = (w as usize, h as usize);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh as usize {
        let dst = &mut out[y * nw as usize * 4..(y + 1) * nw as usize * 4];
        for (x, px) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            for c in 0..4 {
                let mut sum = 0u16;
                let mut count = 0u16;
                for sy in y * 2..(y * 2 + 2).min(h) {
                    for sx in x * 2..(x * 2 + 2).min(w) {
                        sum += src[(sy * w + sx) * 4 + c] as u16;
                        count += 1;
                    }
                }
                px[c] = ((sum + count / 2) / count) as u8;
            }
        }
    }
    (nw, nh, out)
}

pub struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    gfx: &'a Gfx,
    base: Matrix3x2,
    pub scale: f32,
    pub size: (f32, f32),
    /// What can be seen of the area; anything outside is not worth drawing.
    seen: Rect,
    clips: Vec<Rect>,
    /// With a contrast theme: what has the colour of the window gets an edge in that of the text, and what is only tinted
    /// one in that of the selection.
    pub edges: std::cell::Cell<Option<Palette>>,
}

fn c(v: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: v.r, g: v.g, b: v.b, a: v.a }
}
fn r(v: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: v.x, top: v.y, right: v.right(), bottom: v.bottom() }
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl<'a> Painter<'a> {
    pub(crate) fn new(dc: &'a ID2D1DeviceContext, gfx: &'a Gfx, base: Matrix3x2, scale: f32, size: (f32, f32)) -> Self {
        unsafe {
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Self { dc, gfx, base, scale, size, seen: rect(0.0, 0.0, size.0, size.1), clips: vec![], edges: Default::default() }
    }
    pub fn shared(&self) -> &'a Shared {
        &self.gfx.shared
    }
    pub fn area(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }
    /// Whether any of `a` shows.
    pub fn sees(&self, a: Rect) -> bool {
        a.x < self.seen.right() && a.right() > self.seen.x && a.y < self.seen.bottom() && a.bottom() > self.seen.y
    }
    fn brush(&self, col: Color) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&c(col), None).ok() }
    }
    fn gradient(&self, stops: &[(f32, Color)], a: (f32, f32), b: (f32, f32)) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
            let col = self.dc.cast::<ID2D1RenderTarget>().ok()?.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(a.0, a.1), endPoint: v2(b.0, b.1) }, None, &col).ok()
        }
    }
    pub fn fill(&self, a: Rect, radius: f32, col: Color) {
        if col.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
        let edge = self.edges.get().and_then(|p| {
            let tinted = col.a < 1.0 && col.alpha(1.0) == p.accent;
            (col == p.solid).then_some(p.text).or(tinted.then_some(p.accent))
        });
        if let Some(edge) = edge.filter(|_| a.w > 3.0 && a.h > 3.0) {
            self.stroke(a, q, 1.0, edge);
        }
    }
    pub fn fill_gradient(&self, a: Rect, radius: f32, stops: &[(f32, Color)], horizontal: bool) {
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        let end = if horizontal { (a.right(), a.y) } else { (a.x, a.bottom()) };
        if let Some(b) = self.gradient(stops, (a.x, a.y), end) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn stroke(&self, a: Rect, radius: f32, width: f32, col: Color) {
        let a = a.inset(width / 2.0, width / 2.0);
        let q = (radius - width / 2.0).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    /// Fill the top-attached droplet notch silhouette with a vertical gradient.
    pub fn notch_fill(&self, a: Rect, radius: f32, ear: f32, stops: &[(f32, Color)]) {
        if let (Ok(g), Some(b)) = (crate::glass::notch_geometry(&self.gfx.factory, a, radius, ear, 0.0, true), self.gradient(stops, (a.x, a.y), (a.x, a.bottom()))) {
            unsafe { self.dc.FillGeometry(&g, &b, None) }
        }
    }
    /// Stroke the open sides, concave shoulders and bottom of the top-attached droplet notch.
    pub fn notch_rim(&self, a: Rect, radius: f32, ear: f32, width: f32, col: Color) {
        if let (Ok(g), Some(b)) = (crate::glass::notch_geometry(&self.gfx.factory, a, radius, ear, width / 2.0, false), self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, None) }
        }
    }
    /// One outline avoids seams from stacking translucent pills and a bridge.
    /// The two Bézier curves flatten as the drops move into each other.
    pub fn joined_pills(&self, left: Rect, right: Rect, waist: f32, col: Color) {
        self.joined_drops(&[left, right], waist, col, None);
    }

    /// The editor opens the very same outline into a chain of movable drops.
    pub fn joined_drops(&self, drops: &[Rect], waist: f32, col: Color, rim: Option<Color>) {
        let (Some(first), Some(last)) = (drops.first(), drops.last()) else { return };
        let r = first.h * 0.5;
        let k = 0.5522848 * r;
        let (x0, x3) = (first.x + r, last.right() - r);
        let (a, b) = (first.cy(), last.cy());
        let w = waist.clamp(0., 1.) * r;
        let shape = self.path(|s| unsafe {
            let curve = |x, y, u, v, p, q| s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2(x, y), point2: v2(u, v), point3: v2(p, q) });
            let bridge = |left: Rect, right: Rect, sign: f32| {
                let (x1, x2) = (left.cx() - sign * (left.w / 2. - r), right.cx() + sign * (right.w / 2. - r));
                let (y1, y2) = (left.cy() + sign * r, right.cy() + sign * r);
                let (mid, y) = ((x1 + x2) * 0.5, (left.cy() + right.cy()) * 0.5 + sign * w);
                let d = (x2 - x1) * 0.23;
                s.AddLine(v2(x1, y1));
                curve(x1 + d, y1, mid - d * 0.6, y, mid, y);
                curve(mid + d * 0.6, y, x2 - d, y2, x2, y2);
            };
            s.BeginFigure(v2(x0, a - r), D2D1_FIGURE_BEGIN_FILLED);
            for pair in drops.windows(2) {
                bridge(pair[0], pair[1], -1.);
            }
            s.AddLine(v2(x3, b - r));
            curve(x3 + k, b - r, x3 + r, b - k, x3 + r, b);
            curve(x3 + r, b + k, x3 + k, b + r, x3, b + r);
            for pair in drops.windows(2).rev() {
                bridge(pair[1], pair[0], 1.);
            }
            s.AddLine(v2(x0, a + r));
            curve(x0 - k, a + r, x0 - r, a + k, x0 - r, a);
            curve(x0 - r, a - k, x0 - k, a - r, x0, a - r);
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        if let (Some(shape), Some(brush)) = (shape, self.brush(col)) {
            unsafe { self.dc.FillGeometry(&shape, &brush, None) }
            if let Some(border) = rim.and_then(|c| self.brush(c)) {
                unsafe { self.dc.DrawGeometry(&shape, &border, 1., None) }
            }
        }
    }
    /// Draw the shared liquid boundary once, without internal strokes.
    pub fn liquid(&self, drops: &[(Rect, f32)], col: Color, rim: Color) {
        let shape = self.path(|s| {
            crate::drops::contours(drops, |points| unsafe {
                s.BeginFigure(points[0], D2D1_FIGURE_BEGIN_FILLED);
                s.AddLines(&points[1..]);
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
        });
        if let (Some(shape), Some(fill), Some(border)) = (shape, self.brush(col), self.brush(rim)) {
            unsafe {
                self.dc.FillGeometry(&shape, &fill, None);
                self.dc.DrawGeometry(&shape, &border, 1., None);
            }
        }
    }

    pub fn circle(&self, x: f32, y: f32, radius: f32, col: Color) {
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b) }
        }
    }
    fn path(&self, build: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry1> {
        unsafe {
            let g = self.gfx.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            build(&s);
            s.Close().ok()?;
            Some(g)
        }
    }
    /// An arc from twelve o'clock, clockwise; `from` and `to` in 0..=1.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&self, x: f32, y: f32, radius: f32, width: f32, from: f32, to: f32, col: Color) {
        let len = (to - from).clamp(0.0, 1.0);
        if len <= 0.002 {
            return;
        }
        if len >= 0.999 {
            if let Some(b) = self.brush(col) {
                unsafe { self.dc.DrawEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b, width, None) }
            }
            return;
        }
        let at = |t: f32| {
            let (s, c) = (t * std::f32::consts::TAU).sin_cos();
            v2(x + radius * s, y - radius * c)
        };
        let g = self.path(|s| unsafe {
            s.BeginFigure(at(from), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: at(from + len),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if len > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&self, x: f32, y: f32, radius: f32, width: f32, value: f32, col: Color, track: Color) {
        self.arc(x, y, radius, width, 0.0, 1.0, track);
        self.arc(x, y, radius, width, 0.0, value.clamp(0.0, 1.0), col);
    }
    /// A smooth line through `values` (0..=1, left to right), optionally with a soft fill below.
    pub fn chart(&self, a: Rect, values: &[f32], width: f32, col: Color, fill: bool) {
        if values.len() < 2 {
            return;
        }
        let step = a.w / (values.len() - 1) as f32;
        let p = |i: usize| (a.x + i as f32 * step, a.bottom() - values[i].clamp(0.0, 1.0) * a.h);
        let curve = |s: &ID2D1GeometrySink| unsafe {
            for i in 1..values.len() {
                let (p0, p1) = (p(i - 1), p(i));
                let mx = (p0.0 + p1.0) / 2.0;
                s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v2(mx, p0.1), point2: v2(mx, p1.1), point3: v2(p1.0, p1.1) });
            }
        };
        if fill {
            let g = self.path(|s| unsafe {
                s.BeginFigure(v2(a.x, a.bottom()), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(v2(p(0).0, p(0).1));
                curve(s);
                s.AddLine(v2(a.right(), a.bottom()));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
            if let (Some(g), Some(b)) = (g, self.gradient(&[(0.0, col.alpha(col.a * 0.35)), (1.0, col.alpha(0.0))], (a.x, a.y), (a.x, a.bottom()))) {
                unsafe { self.dc.FillGeometry(&g, &b, None) }
            }
        }
        let g = self.path(|s| unsafe {
            s.BeginFigure(v2(p(0).0, p(0).1), D2D1_FIGURE_BEGIN_HOLLOW);
            curve(s);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (g, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    /// One line, vertically centred in `a`, ending with an ellipsis when it does not fit.
    pub fn text(&self, s: &str, a: Rect, t: TextStyle) {
        if let Some(cut) = self.gfx.shared.cut.borrow_mut().as_mut() {
            let (w, h) = self.gfx.shared.measure(s, t.size, t.weight, t.wrap.then_some(a.w));
            if a.w > 0.0 && if t.wrap { h > a.h + 0.5 } else { w > a.w + 0.5 } {
                cut.insert(s.to_string());
            }
        }
        if s.is_empty() || a.w <= 0.0 || !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(t.color) else { return };
        unsafe {
            let sh = &self.gfx.shared;
            let Ok(f) = sh.format(t.size, t.weight, t.align, t.wrap, Face::Text) else { return };
            let utf: Vec<u16> = s.encode_utf16().collect();
            let Ok(l) = sh.dwrite.CreateTextLayout(&utf, &f, a.w, a.h) else { return };
            let _ = l.SetTypography(&sh.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: utf.len() as u32 });
            self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.gfx.shared.measure(s, size, weight, None).0
    }
    /// How high the text gets when it is broken into lines of this width.
    pub fn height(&self, s: &str, size: f32, weight: u16, w: f32) -> f32 {
        self.gfx.shared.measure(s, size, weight, Some(w)).1
    }
    /// Draw one transformed item without moving its surrounding text or clip.
    pub fn transformed(&self, pivot: (f32, f32), degrees: f32, scale: f32, draw: impl FnOnce()) {
        let (x, y) = pivot;
        let (s, c) = degrees.to_radians().sin_cos();
        let (s, c) = (s * scale, c * scale);
        let local = Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: x - c * x + s * y, M32: y - s * x - c * y };
        unsafe { self.dc.SetTransform(&(local * self.base)) };
        draw();
        unsafe { self.dc.SetTransform(&self.base) };
    }

    /// The middle of what is seen of a glyph that `icon` draws in `a`, and how far down its
    /// baseline went there to stand on a whole pixel. Turned glyphs do not get that by themselves.
    pub fn ink(&self, glyph: char, a: Rect, size: f32) -> Option<(f32, f32, f32)> {
        let sh = &self.gfx.shared;
        let f = sh.format(size, 400, Align::Center, false, Face::Icon).ok()?;
        let grow = a.inset(-size, -size);
        let mut buf = [0u16; 2];
        unsafe {
            let l = sh.dwrite.CreateTextLayout(glyph.encode_utf16(&mut buf), &f, grow.w, grow.h).ok()?;
            let o = l.GetOverhangMetrics().ok()?;
            let mut line = [DWRITE_LINE_METRICS::default()];
            let mut n = 0;
            l.GetLineMetrics(Some(&mut line), &mut n).ok()?;
            let base = grow.y + (grow.h - line[0].height) / 2.0 + line[0].baseline;
            let (k, dy) = (self.base.M22, self.base.M32);
            let down = ((base * k + dy).round() - dy) / k - base;
            Some((a.cx() + (o.right - o.left) / 2.0, a.cy() + (o.bottom - o.top) / 2.0 + down, down))
        }
    }
    /// A glyph from the system icon font, centred in `a`.
    pub fn icon(&self, glyph: char, a: Rect, size: f32, col: Color) {
        if !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(col) else { return };
        unsafe {
            let Ok(f) = self.gfx.shared.format(size, 400, Align::Center, false, Face::Icon) else { return };
            let mut buf = [0u16; 2];
            let grow = a.inset(-size, -size);
            self.dc.DrawText(glyph.encode_utf16(&mut buf), &f, &r(grow), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    /// An emoji, centred in `a`. The typeface of the texts has some of them too, without their colours.
    pub fn emoji(&self, s: &str, a: Rect, size: f32, col: Color) {
        if !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(col) else { return };
        unsafe {
            let sh = &self.gfx.shared;
            let Ok(f) = sh.format(size, 400, Align::Center, false, Face::Emoji) else { return };
            let Ok(l) = sh.dwrite.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &f, a.w, a.h) else { return };
            let flat: IDWriteTextRenderer = Flat { dc: self.dc.clone(), ink: b, dwrite: sh.dwrite.cast().ok() }.into();
            let _ = l.Draw(None, &flat, a.x, a.y);
        }
    }
    fn upload_mip(&self, b: &Bitmap, px_w: f32, px_h: f32) -> Option<(ID2D1Bitmap1, u32, u32)> {
        let gen = self.gfx.generation();
        let (mut level, mut mw, mut mh) = (0u8, b.w, b.h);
        while level < 4 && mw >= 4 && mh >= 4 && mw.div_ceil(2) as f32 >= px_w && mh.div_ceil(2) as f32 >= px_h {
            level += 1;
            mw = mw.div_ceil(2);
            mh = mh.div_ceil(2);
        }
        if let Some((_, _, w, h, x)) = b.gpu.borrow().0.iter().flatten().find(|(g, l, _, _, _)| *g == gen && *l == level) {
            return Some((x.clone(), *w, *h));
        }
        let mut owned = Vec::new();
        let (mut cw, mut ch) = (b.w, b.h);
        for step in 0..level {
            let src = if step == 0 { b.bgra.as_slice() } else { owned.as_slice() };
            (cw, ch, owned) = half_box(cw, ch, src);
        }
        let pixels = if level == 0 { b.bgra.as_slice() } else { owned.as_slice() };
        let made = unsafe {
            self.dc.CreateBitmap(
                D2D_SIZE_U { width: cw, height: ch },
                Some(pixels.as_ptr() as _),
                cw * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
        .ok()?;
        let mut slots = b.gpu.borrow_mut();
        let idx = slots.1;
        slots.0[idx] = Some((gen, level, cw, ch, made.clone()));
        slots.1 = idx ^ 1;
        Some((made, cw, ch))
    }
    /// The image covering `a` (cropped, never stretched), with rounded corners.
    pub fn image(&self, b: &Bitmap, a: Rect, radius: f32, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let k0 = (a.w / b.w as f32).max(a.h / b.h as f32);
        let (w, h) = (b.w as f32 * k0, b.h as f32 * k0);
        let Some((img, mw, mh)) = self.upload_mip(b, w * self.scale, h * self.scale) else { return };
        // The brush samples the uploaded level. Odd dimensions round up independently.
        let m = Matrix3x2 { M11: w / mw as f32, M12: 0.0, M21: 0.0, M22: h / mh as f32, M31: a.cx() - w / 2.0, M32: a.cy() - h / 2.0 };
        unsafe {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR };
            let bp = D2D1_BRUSH_PROPERTIES { opacity, transform: m };
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&bp)) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &br);
            }
        }
    }
    /// The whole image inside `a`, keeping its shape.
    pub fn image_fit(&self, b: &Bitmap, a: Rect, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let k = (a.w / b.w as f32).min(a.h / b.h as f32);
        let (dw, dh) = (b.w as f32 * k, b.h as f32 * k);
        let Some((img, _, _)) = self.upload_mip(b, dw * self.scale, dh * self.scale) else { return };
        let to = r(a.center(dw, dh));
        unsafe { self.dc.DrawBitmap(&img, Some(&to), opacity, D2D1_INTERPOLATION_MODE_LINEAR, None, None) }
    }
    /// Draw inside `r` as if it were a painter of its own.
    pub fn inner(&mut self, r: Rect, draw: impl FnOnce(&mut Painter)) {
        let base = Matrix3x2 { M31: self.base.M31 + r.x * self.scale, M32: self.base.M32 + r.y * self.scale, ..self.base };
        let mut p = Painter::new(self.dc, self.gfx, base, self.scale, (r.w, r.h));
        // Things may stick out of `r`, so only the outer limits count.
        p.seen = self.seen.offset(-r.x, -r.y);
        draw(&mut p);
        drop(p);
        unsafe { self.dc.SetTransform(&self.base) }
    }
    pub fn clip(&mut self, a: Rect) {
        unsafe { self.dc.PushAxisAlignedClip(&r(a), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        self.clips.push(self.seen);
        let s = self.seen;
        let (x, y) = (s.x.max(a.x), s.y.max(a.y));
        self.seen = rect(x, y, (s.right().min(a.right()) - x).max(0.0), (s.bottom().min(a.bottom()) - y).max(0.0));
    }
    pub fn unclip(&mut self) {
        if let Some(s) = self.clips.pop() {
            self.seen = s;
            unsafe { self.dc.PopAxisAlignedClip() }
        }
    }
    /// Black pixels of a rounded, blurred box: the shadow texture.
    pub fn raw(&self, w: u32, h: u32, bgra: &[u8]) {
        let b = Bitmap { w, h, bgra: bgra.to_vec(), gpu: RefCell::new(([None, None], 0)) };
        if let Some((img, _, _)) = self.upload_mip(&b, w as f32, h as f32) {
            unsafe { self.dc.DrawBitmap(&img, Some(&r(rect(0.0, 0.0, w as f32 / self.scale, h as f32 / self.scale))), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
        }
    }
}

/// Draws emojis from their flat layers. With the gradients they have since Windows 11 one takes milliseconds, every time
/// anew, as nothing keeps them; the layers are ordinary glyphs, which Direct2D keeps.
#[implement(IDWriteTextRenderer)]
struct Flat {
    dc: ID2D1DeviceContext,
    /// For what has no colours of its own.
    ink: ID2D1SolidColorBrush,
    dwrite: Option<IDWriteFactory2>,
}
impl IDWritePixelSnapping_Impl for Flat_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> Result<BOOL> {
        Ok(false.into())
    }
    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, m: *mut DWRITE_MATRIX) -> Result<()> {
        let mut t = Matrix3x2::default();
        unsafe {
            self.dc.GetTransform(&mut t);
            *m = DWRITE_MATRIX { m11: t.M11, m12: t.M12, m21: t.M21, m22: t.M22, dx: t.M31, dy: t.M32 };
        }
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> Result<f32> {
        Ok(1.0)
    }
}
impl IDWriteTextRenderer_Impl for Flat_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const core::ffi::c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        about: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        unsafe {
            let layers = self.dwrite.as_ref().and_then(|d| d.TranslateColorGlyphRun(x, y, run, Some(about), mode, None, 0).ok());
            let Some(layers) = layers else {
                self.dc.DrawGlyphRun(v2(x, y), &*run, None, &self.ink, mode);
                return Ok(());
            };
            while layers.MoveNext()?.as_bool() {
                let l = &*layers.GetCurrentRun()?;
                // This one stands for the colour of the text.
                if l.paletteIndex == 0xffff {
                    self.dc.DrawGlyphRun(v2(l.baselineOriginX, l.baselineOriginY), &l.glyphRun, None, &self.ink, mode);
                } else {
                    let c = l.runColor;
                    let b = self.dc.CreateSolidColorBrush(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }, None)?;
                    self.dc.DrawGlyphRun(v2(l.baselineOriginX, l.baselineOriginY), &l.glyphRun, None, &b, mode);
                }
            }
            Ok(())
        }
    }
    fn DrawUnderline(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_STRIKETHROUGH, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
    fn DrawInlineObject(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: Ref<IDWriteInlineObject>, _: BOOL, _: BOOL, _: Ref<IUnknown>) -> Result<()> {
        Ok(())
    }
}

impl Drop for Painter<'_> {
    fn drop(&mut self) {
        while !self.clips.is_empty() {
            self.unclip();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{half_box, Bitmap};

    #[test]
    fn reduced_bitmap_brush_keeps_all_four_quadrants() {
        use windows::Win32::System::WinRT::*;
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let gfx = crate::Gfx::new().unwrap();
        let pixels = (0..32 * 32).flat_map(|i| [if i % 32 < 16 { 0 } else { 255 }, if i / 32 < 16 { 0 } else { 255 }, 0, 255]).collect();
        let bitmap = Bitmap::new(32, 32, pixels);
        let out = gfx.offscreen(8, 8, 1.0, |p| p.image(&bitmap, p.area(), 1.0, 1.0)).unwrap();
        for (x, y, blue, green) in [(2, 2, 0, 0), (6, 2, 255, 0), (2, 6, 0, 255), (6, 6, 255, 255)] {
            let i = (8 * y + x) * 4;
            assert_eq!(out[i..i + 4], [blue, green, 0, 255]);
        }
    }

    #[test]
    fn half_box_keeps_odd_edges() {
        let src = [
            0, 0, 0, 0, 4, 4, 4, 4, 8, 8, 8, 8, //
            12, 12, 12, 12, 16, 16, 16, 16, 20, 20, 20, 20, //
            24, 24, 24, 24, 28, 28, 28, 28, 32, 32, 32, 32,
        ];
        let (w, h, out) = half_box(3, 3, &src);
        assert_eq!((w, h), (2, 2));
        assert_eq!(out, [8, 8, 8, 8, 14, 14, 14, 14, 26, 26, 26, 26, 32, 32, 32, 32]);
    }

    #[test]
    fn emojis_have_their_colours() {
        use smooth_shapes::color::Color;
        use windows::Win32::System::WinRT::*;
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let gfx = crate::Gfx::new().unwrap();
        if !gfx.shared.has_family(super::EMOJIS) {
            return;
        }
        // The typeface of the texts has the last two as well, in one colour.
        for s in ["😀", "👋🏽", "☺️", "♥️"] {
            assert!(gfx.shared.has_emoji(s), "{s}");
            let out = gfx.offscreen(44, 44, 1.0, |p| p.emoji(s, p.area(), 23.0, Color::WHITE)).unwrap();
            assert!(out.as_chunks::<4>().0.iter().filter(|c| c[2] > c[0].saturating_add(40)).count() > 30, "{s}");
        }
        assert!(!gfx.shared.has_emoji("\u{1F600}\u{200D}\u{1F697}"), "two that do not belong together");
    }
}
