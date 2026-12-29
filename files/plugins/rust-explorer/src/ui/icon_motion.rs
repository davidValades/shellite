//! Only the glyph changes coordinates. Use the existing chrome frame while a gesture is in flight.
use super::*;
use crate::ownstyle::IconMotion;

// Standalone curves shared with the compositor, without linking the other workspace.
#[path = "../../../../../crates/motion/src/glyphs.rs"]
mod glyphs;
use glyphs::{Gesture, Pose, gesture};

#[path = "../../../../../crates/motion/src/icons.rs"]
#[allow(dead_code)]
mod icons;
use icons::{Icon, SIDE, STEPS};

thread_local! { pub(super) static RAIL: Panel = Panel::default(); }

impl Panel {
    pub(crate) fn restart(&self) { self.0.set(State::default()); }
}

pub(super) fn restart() { STATE.set(State::default()); }

pub(crate) fn sample(elapsed: u64, duration: u64) -> Option<usize> {
    (elapsed < duration).then(|| 1 + (elapsed * STEPS as u64 / duration) as usize)
}

pub(crate) unsafe fn symbol(dc: HDC, glyph: &str, r: RECT, ink: u32, size: i32, frame: usize) -> bool {
    glyph.chars().next().filter(|c| c.len_utf8() == glyph.len()).and_then(Icon::get)
        .is_some_and(|icon| unsafe { picture(dc, r, size, ink, icon, frame) })
}

// One memory DC per UI thread. Keep only the most recent resting symbols.
// A display DPI or theme change naturally gives the glyph a new key.
struct Tile {
    key: (Icon, u32, i32),
    bitmap: HBITMAP,
}

impl Drop for Tile {
    fn drop(&mut self) { unsafe { DeleteObject(self.bitmap); } }
}

struct Cache {
    dc: HDC,
    tiles: std::collections::VecDeque<Tile>,
}

impl Drop for Cache {
    fn drop(&mut self) { unsafe { DeleteDC(self.dc); } }
}

thread_local! {
    static CACHE: std::cell::RefCell<Cache> = std::cell::RefCell::new(Cache {
        dc: unsafe { CreateCompatibleDC(ptr::null_mut()) }, tiles: Default::default(),
    });
}

// Box-filter the alpha mask before tinting it. AlphaBlend itself uses nearest
// neighbour downsampling, which would lose thin strokes at 100% DPI.
fn raster(icon: Icon, frame: usize, ink: u32, n: usize, dst: &mut [u32]) {
    let mask = icon.mask(frame);
    let area = (SIDE * SIDE) as u32;
    for (i, pixel) in dst.iter_mut().enumerate() {
        let (x, y) = (i % n * SIDE, i / n * SIDE);
        let mut sum = 0;
        for yy in y / n..(y + SIDE).div_ceil(n) {
            let h = (y + SIDE).min((yy + 1) * n) - y.max(yy * n);
            for xx in x / n..(x + SIDE).div_ceil(n) {
                let w = (x + SIDE).min((xx + 1) * n) - x.max(xx * n);
                let j = yy * SIDE + xx;
                let alpha = if j & 1 == 0 { mask[j / 2] >> 4 } else { mask[j / 2] & 15 };
                sum += (w * h) as u32 * alpha as u32 * 17;
            }
        }
        let a = (sum + area / 2) / area;
        let channel = |shift: u32| (((ink >> shift) & 255) * a + 127) / 255;
        *pixel = (a << 24) | (channel(0) << 16) | (channel(8) << 8) | channel(16);
    }
}

unsafe fn picture(dc: HDC, r: RECT, size: i32, ink: u32, icon: Icon, frame: usize) -> bool {
    if !(1..=128).contains(&size) { return false; }
    CACHE.with_borrow_mut(|cache| {
        if cache.dc.is_null() { return false; }
        let key = (icon, ink, size);
        let mut fresh = None;
        let bitmap = if let Some(tile) = cache.tiles.iter().find(|t| frame == 0 && t.key == key) {
            tile.bitmap
        } else {
            let mut info = BITMAPINFO::default();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits = ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
            if bitmap.is_null() { return false; }
            fresh = Some(Tile { key, bitmap });
            if bits.is_null() { return false; }
            raster(icon, frame, ink, size as usize, std::slice::from_raw_parts_mut(bits.cast(), (size * size) as usize));
            bitmap
        };
        let old = SelectObject(cache.dc, bitmap);
        if old.is_null() { return false; }
        let x = (r.left + r.right - size) / 2;
        let y = (r.top + r.bottom - size) / 2;
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let ok = AlphaBlend(dc, x, y, size, size, cache.dc, 0, 0, size, size, blend) != 0;
        SelectObject(cache.dc, old);
        if let Some(tile) = fresh.filter(|_| frame == 0 && size <= 48) {
            if cache.tiles.len() >= 32 { cache.tiles.pop_front(); }
            cache.tiles.push_back(tile);
        }
        ok
    })
}

const HOVER_COOLDOWN_MS: u64 = 1500;

impl Frame {
    fn sample_icon(&mut self, id: Id, icon: Icon) -> usize {
        if self.hot != id.0 || self.state.motion.is_none() { return 0; }
        self.hovered = Some(id);
        let duration = self.state.motion.unwrap().enter.max(1);
        self.state.cooldown.retain(|&(_, at)| self.time.saturating_sub(at) < HOVER_COOLDOWN_MS);
        let moving = &mut self.state.moving;
        if self.state.hovered != Some(id) && !self.state.cooldown.iter().any(|&(c, _)| c == id) {
            moving.push(Flight { id, start: self.time, from: 0., leaving: false, seen: true });
            self.state.cooldown.push((id, self.time));
        }
        if let Some(f) = moving.iter_mut().find(|f| f.id == id) {
            let elapsed = self.time.saturating_sub(f.start);
            if let Some(index) = sample(elapsed, duration) {
                f.seen = true;
                return index;
            }
        }
        icon.resting(true)
    }
}
type Id = (i32, char);

struct Flight {
    id: Id,
    start: u64,
    from: f32,
    leaving: bool,
    seen: bool,
}

impl Flight {
    fn value(&self, g: Gesture, motion: IconMotion, time: u64) -> (f32, bool) {
        let duration = if self.leaving { motion.leave } else { motion.enter };
        let t = time.saturating_sub(self.start) as f32 / duration as f32;
        let v = if self.leaving { glyphs::ease(self.from, g.home(self.from), t) }
            else { g.sample(motion.calm, t, self.from) };
        (v, t < 1.)
    }
}

#[derive(Default)]
struct State {
    hovered: Option<Id>,
    moving: Vec<Flight>,
    cooldown: Vec<(Id, u64)>,
    motion: Option<IconMotion>,
}

thread_local! { static STATE: Cell<State> = Cell::default(); }

pub(crate) struct Frame {
    state: State,
    hot: i32,
    hovered: Option<Id>,
    time: u64,
}

impl Frame {
    // Independent child windows must not consume the tab strip's flights or wake its timer.
    pub(crate) fn for_panel(panel: &Panel, hot: i32) -> Self {
        Self::new(panel.0.take(), hot, ownstyle::icon_motion().filter(|_| winrust_common::motion::enabled()), now())
    }

    pub(crate) fn finish_panel(self, panel: &Panel) -> bool {
        let state = self.end();
        let moving = !state.moving.is_empty();
        panel.0.set(state);
        moving
    }

    pub(super) fn begin(hot: i32) -> Self {
        let motion = ownstyle::icon_motion().filter(|_| winrust_common::motion::enabled());
        Self::new(STATE.take(), hot, motion, now())
    }

    fn new(mut state: State, hot: i32, motion: Option<IconMotion>, time: u64) -> Self {
        if state.motion != motion {
            state.moving.clear();
            state.cooldown.clear();
        }
        state.motion = motion;
        for flight in &mut state.moving { flight.seen = false; }
        Self { state, hot, hovered: None, time }
    }

    fn pose(&mut self, id: Id, size: f32) -> Option<Pose> {
        let over = self.hot == id.0;
        if over { self.hovered = Some(id); }
        let m = self.state.motion?;
        let was = self.state.hovered == Some(id);
        let moving = &mut self.state.moving;
        if !over && !was && moving.is_empty() { return None; }
        let g = gesture(id.1);
        let held = if was { g.held(m.calm) } else { 0. };
        let mut v = held;
        if let Some(f) = moving.iter_mut().find(|f| f.id == id) {
            let (value, running) = f.value(g, m, self.time);
            v = if running { value } else { held };
            f.seen = running && over == was;
        }
        // Sample before reversing, including a re-entry during a return.
        if over != was && (over || v != g.home(v)) {
            moving.push(Flight { id, start: self.time, from: v, leaving: !over, seen: true });
        }
        (v != 0.).then(|| g.pose(v, size))
    }

    fn end(mut self) -> State {
        self.state.hovered = self.hovered;
        self.state.moving.retain(|f| f.seen);
        if self.state.moving.is_empty() { self.state.moving = Vec::new(); }
        self.state
    }

    pub(super) fn finish(self) {
        let state = self.end();
        if !state.moving.is_empty() { BUSY.set(true); }
        STATE.set(state);
    }

    pub(crate) unsafe fn draw(&mut self, dc: HDC, key: Option<i32>, glyph: &str, r: RECT, color: u32, size: i32) {
        if let Some(ch) = glyph.chars().next().filter(|c| c.len_utf8() == glyph.len()) {
            if let Some(icon) = Icon::get(ch) {
                let frame = key.map_or(0, |k| self.sample_icon((k, ch), icon));
                if unsafe { picture(dc, r, sc(size), color, icon, frame) } { return; }
            }
        }
        let pose = key.zip(glyph.chars().next()).and_then(|id| self.pose(id, sc(size) as f32));
        unsafe {
            if !pose.is_some_and(|p| moved(dc, glyph, r, color, p)) { text(dc, glyph, r, color, DT_CENTER); }
        }
    }
}

#[derive(Default)]
pub(crate) struct Panel(Cell<State>);

unsafe fn moved(dc: HDC, glyph: &str, r: RECT, color: u32, p: Pose) -> bool {
    let in_place = p.degrees != 0. && glyph.chars().next().is_some_and(|c| gesture(c).in_place());
    unsafe { in_place && turned(dc, glyph, r, color, p) || posed(dc, glyph, r, color, p) }
}

/// The outline of the glyph turned around the middle of what is seen of it. GDI starts a glyph on a whole
/// pixel, also a turned one, and that alone makes it tremble.
unsafe fn turned(dc: HDC, glyph: &str, r: RECT, color: u32, p: Pose) -> bool {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
        let wide: Vec<u16> = glyph.encode_utf16().collect();
        // where DrawText puts it at rest
        let (mut tm, mut size) = (std::mem::zeroed::<TEXTMETRICW>(), SIZE { cx: 0, cy: 0 });
        if GetTextMetricsW(dc, &mut tm) == 0 || GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut size) == 0 { return false; }
        let x = (r.left + (r.right - r.left - size.cx) / 2) as f32;
        let base = (r.top + (r.bottom - r.top - tm.tmHeight) / 2 + tm.tmAscent) as f32;
        let (mut g, mut font, mut family, mut format, mut path, mut matrix, mut brush) =
            (ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        let (mut em, mut ascent, mut units, mut b) = (0., 0, 0, RectF { X: 0., Y: 0., Width: 0., Height: 0. });
        let argb = 0xFF00_0000 | (color & 255) << 16 | (color & 0xFF00) | (color >> 16 & 255);
        let ready = GdipCreateFromHDC(dc, &mut g) == 0
            && GdipCreateFontFromDC(dc, &mut font) == 0
            && GdipGetFamily(font, &mut family) == 0
            && GdipGetFontSize(font, &mut em) == 0
            && GdipGetCellAscent(family, FontStyleRegular, &mut ascent) == 0
            && GdipGetEmHeight(family, FontStyleRegular, &mut units) == 0 && units > 0
            && GdipStringFormatGetGenericTypographic(&mut format) == 0
            && GdipCreatePath(FillModeWinding, &mut path) == 0
            && {
                let at = RectF { X: x, Y: base - em * ascent as f32 / units as f32, Width: 0., Height: 0. };
                GdipAddPathString(path, wide.as_ptr(), wide.len() as i32, family, FontStyleRegular, em, &at, format) == 0
            }
            && GdipGetPathWorldBounds(path, &mut b, ptr::null_mut(), ptr::null_mut()) == 0 && b.Width > 0.
            && {
                let (sin, cos) = p.degrees.to_radians().sin_cos();
                let (m, n) = (p.scale * cos, p.scale * sin);
                let (cx, cy) = (b.X + b.Width / 2., b.Y + b.Height / 2.);
                GdipCreateMatrix2(m, n, -n, m, cx - m * cx + n * cy, cy - n * cx - m * cy, &mut matrix) == 0
            }
            && GdipTransformPath(path, matrix) == 0
            && GdipCreateSolidFill(argb, &mut brush) == 0;
        let done = ready && {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            GdipFillPath(g, brush as *mut GpBrush, path) == 0
        };
        if !brush.is_null() { GdipDeleteBrush(brush as *mut GpBrush); }
        if !matrix.is_null() { GdipDeleteMatrix(matrix); }
        if !path.is_null() { GdipDeletePath(path); }
        if !format.is_null() { GdipDeleteStringFormat(format); }
        if !family.is_null() { GdipDeleteFontFamily(family); }
        if !font.is_null() { GdipDeleteFont(font); }
        if !g.is_null() { GdipDeleteGraphics(g); }
        done
    }
}

/// The glyph moved by GDI, which starts it on a whole pixel.
unsafe fn posed(dc: HDC, glyph: &str, r: RECT, color: u32, p: Pose) -> bool {
    unsafe {
        let saved = SaveDC(dc);
        if saved == 0 { return false; }
        let (sin, cos) = p.degrees.to_radians().sin_cos();
        let (a, b) = (p.scale * cos, p.scale * sin);
        let x = (r.left + r.right) as f32 * 0.5;
        let y = (r.top + r.bottom) as f32 * 0.5 + p.pivot_y;
        let transform = XFORM {
            eM11: a, eM12: b, eM21: -b, eM22: a,
            eDx: x + p.x - a * x + b * y, eDy: y + p.y - b * x - a * y,
        };
        let set = SetGraphicsMode(dc, GM_ADVANCED) != 0 && SetWorldTransform(dc, &transform) != 0;
        if set { text(dc, glyph, r, color, DT_CENTER | DT_NOCLIP); }
        RestoreDC(dc, saved);
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NORMAL: Option<IconMotion> = Some(IconMotion { calm: false, enter: 420, leave: 280 });

    #[test]
    fn git_gestures_finish_and_can_be_switched_off_mid_flight() {
        for (glyph, direction) in [('\u{E72C}', 0.), ('\u{E74B}', 1.), ('\u{E74A}', -1.)] {
            let sample = |state, time, motion| {
                let mut frame = Frame::new(state, 1, motion, time);
                let pose = frame.pose((1, glyph), 15.);
                (frame.end(), pose)
            };
            let (s, _) = sample(State::default(), 0, NORMAL);
            let (s, pose) = sample(s, 150, NORMAL);
            let p = pose.unwrap();
            if direction == 0. { assert!(p.degrees > 0.); } else { assert_eq!(p.y.signum(), direction); }
            let (off, pose) = sample(s, 160, None);
            assert!(pose.is_none() && off.moving.is_empty());
            let (s, _) = sample(State::default(), 0, NORMAL);
            let (rest, pose) = sample(s, 500, NORMAL);
            assert!(pose.is_none() && rest.moving.is_empty());
        }
    }

    #[test]
    fn both_branches_grow_from_the_same_node_at_every_scale() {
        let icon = Icon::get('\u{E943}').unwrap();
        for n in [15, 18, 27, 36, 48] {
            let count = |frame| {
                let mut pixels = vec![0; n * n];
                raster(icon, frame, 0x112233, n, &mut pixels);
                let mut halves = [0; 2];
                for (i, &pixel) in pixels.iter().enumerate() {
                    if i / n < n / 2 && pixel >> 24 > 8 { halves[usize::from(i % n >= n / 2)] += 1; }
                }
                halves
            };
            assert_eq!(count(1), [0, 0]);
            let (mid, end) = (count(10), count(STEPS));
            for half in 0..2 { assert!(mid[half] > 0 && end[half] > mid[half], "{n}: {mid:?} {end:?}"); }
            assert_eq!(end, count(0));
        }
    }

    #[test]
    fn rail_replays_on_click_and_drops_invisible_flights() {
        let mut state = State::default();
        for ch in ['\u{E943}', '\u{E81C}', '\u{F001}'] {
            let icon = Icon::get(ch).unwrap();
            let id = (42, ch);
            let motion = IconMotion { enter: 300, ..NORMAL.unwrap() };
            for (time, hot, expected) in [(0, 42, 1), (100, 42, 7), (300, 42, icon.resting(true)), (400, 42, icon.resting(true)), (405, NONE, 0), (410, 42, icon.resting(true)), (1505, NONE, 0), (1510, 42, 1)] {
                let mut f = Frame::new(state, hot, Some(motion), time);
                assert_eq!(f.sample_icon(id, icon), expected);
                state = f.end();
                if (300..1510).contains(&time) { assert!(state.moving.is_empty()); }
            }
            let panel = Panel(Cell::new(state));
            panel.restart();
            let mut f = Frame::new(panel.0.take(), 42, Some(motion), 1530);
            assert_eq!(f.sample_icon(id, icon), 1);
            let mut f = Frame::new(f.end(), 42, None, 1550);
            assert_eq!(f.sample_icon(id, icon), 0);
            state = f.end();
            assert!(state.moving.is_empty());
        }
    }

    #[test]
    fn branch_stays_in_its_slot_at_different_scales() {
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            let bmp = CreateBitmap(48, 48, 1, 32, ptr::null());
            let old = SelectObject(dc, bmp);
            for size in [17, 18, 27, 36] {
                for frame in [0, 5, 12, STEPS] {
                    PatBlt(dc, 0, 0, 48, 48, BLACKNESS);
                    assert!(symbol(dc, "\u{E943}", rc(0, 0, 48, 48), 0xffffff, size, frame));
                    let mut ink = 0;
                    for y in 0..48 {
                        for x in 0..48 {
                            if GetPixel(dc, x, y) == 0 { continue; }
                            ink += 1;
                            assert!((x * 2 - 47_i32).abs().max((y * 2 - 47_i32).abs()) <= size + 1);
                        }
                    }
                    assert!(ink > 0);
                }
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }

    #[test]
    fn one_shot_interruption_and_no_idle_frames() {
        let id = (RELOAD, '\u{E72C}');
        let sample = |state, hot, time, motion| {
            let mut frame = Frame::new(state, hot, motion, time);
            let degrees = frame.pose(id, 16.).map_or(0., |p| p.degrees);
            (frame.end(), degrees)
        };
        let (s, _) = sample(State::default(), RELOAD, 0, NORMAL);
        let (s, angle) = sample(s, RELOAD, 140, NORMAL);
        assert!(angle > 0. && angle < 180.);
        let (s, exit) = sample(s, PLUS, 140, NORMAL);
        assert_eq!(exit, angle);
        let (s, back) = sample(s, PLUS, 210, NORMAL);
        assert!(back > 0. && back < angle);
        let (s, again) = sample(s, RELOAD, 210, NORMAL);
        assert_eq!(again, back);
        let (s, rest) = sample(s, RELOAD, 630, NORMAL);
        assert_eq!(rest, 0.);
        assert!(s.moving.is_empty());
        let (s, _) = sample(s, RELOAD, 800, NORMAL);
        assert!(s.moving.is_empty());
        let (s, _) = sample(s, PLUS, 900, NORMAL);
        let (s, _) = sample(s, RELOAD, 950, NORMAL);
        let (s, off) = sample(s, RELOAD, 1020, None);
        assert!(s.moving.is_empty());
        assert_eq!(off, 0.);
    }

    #[test]
    fn gdi_draws_the_two_strokes_and_restores_the_dc() {
        gdiplus_start();
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            let bmp = CreateBitmap(48, 48, 1, 32, ptr::null());
            let old = SelectObject(dc, bmp);
            let font = SelectObject(dc, kept_font(12, 400, winrust_common::style::icon_face()) as HFONT);
            SetBkMode(dc, TRANSPARENT as i32);
            let bounds = rc(12, 12, 36, 36);
            let dir = env::temp_dir().join(format!("shellite-gdi-{}", std::process::id()));
            fs::create_dir(&dir).unwrap();
            let file = dir.join("folder-icons.txt");
            ownstyle::reload_icons(Some(&dir));
            let draw = |state, time| {
                PatBlt(dc, 0, 0, 48, 48, BLACKNESS);
                let mut frame = Frame::new(state, PLUS, ownstyle::icon_motion(), time);
                frame.draw(dc, Some(PLUS), "\u{E710}", bounds, 0xffffff, 12);
                assert_eq!(GetGraphicsMode(dc), GM_COMPATIBLE);
                let pixels: Vec<_> = (0..48).flat_map(|x| (0..48).map(move |y| (x, y)))
                    .filter(|&(x, y)| GetPixel(dc, x, y) != 0).collect();
                assert!(!pixels.is_empty());
                assert!(pixels.iter().all(|&(x, y)| (12..36).contains(&x) && (12..36).contains(&y)));
                (frame.end(), pixels)
            };
            let (s, start) = draw(State::default(), 0);
            let (s, middle) = draw(s, ownstyle::icon_motion().unwrap().enter / 2);
            fs::write(&file, "off").unwrap();
            ownstyle::reload_icons(Some(&dir));
            let (s, disabled) = draw(s, 230);
            assert_ne!(disabled, middle);
            assert!(s.moving.is_empty());
            fs::write(&file, "calm 240 200").unwrap();
            ownstyle::reload_icons(Some(&dir));
            let s = Frame::new(s, NONE, ownstyle::icon_motion(), 400).end();
            let (s, _) = draw(s, 410);
            let (s, calm) = draw(s, 530);
            let (s, end) = draw(s, 650);
            fs::remove_file(file).unwrap();
            fs::remove_dir(dir).unwrap();
            assert_eq!(middle, calm);
            SelectObject(dc, font);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            assert_ne!(start, middle);
            assert_eq!(disabled, end);
            assert!(s.moving.is_empty());
        }
    }

    /// The middle of the ink. Of a round arrow, that of its circle: the head weighs on one side.
    fn middle(ink: &[(f32, f32, f32)], ring: Option<f32>) -> (f32, f32) {
        let mean = |v: &[(f32, f32, f32)]| {
            let all: f32 = v.iter().map(|p| p.2).sum();
            (v.iter().map(|p| p.0 * p.2).sum::<f32>() / all, v.iter().map(|p| p.1 * p.2).sum::<f32>() / all)
        };
        let mut c = mean(ink);
        let Some(width) = ring else { return c };
        for _ in 0..200 {
            let far = |p: &(f32, f32, f32)| (p.0 - c.0).hypot(p.1 - c.1);
            let mut all: Vec<_> = ink.iter().map(far).collect();
            all.sort_by(f32::total_cmp);
            let r = all[all.len() / 2];
            let on: Vec<_> = ink.iter().filter(|p| (far(p) - r).abs() < width)
                .map(|p| (1. - r / far(p), p)).map(|(k, p)| ((p.0 - c.0) * k, (p.1 - c.1) * k, p.2)).collect();
            let m = mean(&on);
            c = (c.0 + m.0, c.1 + m.1);
        }
        c
    }

    #[test]
    fn what_turns_stays_in_its_place() {
        gdiplus_start();
        let before = SCALE.get();
        let mut worst = vec![];
        for (glyph, px) in [("\u{E711}", 12), ("\u{E710}", 12), ("\u{E72C}", 16), ("\u{E777}", 16), ("\u{E713}", 16)] {
            let kind = gesture(glyph.chars().next().unwrap());
            for scale in [1f32, 1.25, 1.5, 2.] {
                SCALE.set(scale);
                let side = sc(48);
                unsafe {
                    let dc = CreateCompatibleDC(ptr::null_mut());
                    let mut info: BITMAPINFO = std::mem::zeroed();
                    info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: side, biHeight: -side, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
                    let mut bits = ptr::null_mut();
                    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
                    let old = SelectObject(dc, bmp);
                    let font = SelectObject(dc, kept_font(px, 400, winrust_common::style::icon_face()) as HFONT);
                    SetBkMode(dc, TRANSPARENT as i32);
                    let r = rc(sc(12), sc(12), sc(36), sc(36));
                    let at = |degrees: Option<f32>| {
                        PatBlt(dc, 0, 0, side, side, BLACKNESS);
                        match degrees {
                            Some(d) => assert!(moved(dc, glyph, r, 0xffffff, kind.pose(d, sc(px) as f32))),
                            None => text(dc, glyph, r, 0xffffff, DT_CENTER),
                        }
                        GdiFlush();
                        let ink: Vec<_> = std::slice::from_raw_parts(bits as *const u32, (side * side) as usize).iter().enumerate()
                            .map(|(i, c)| (i as i32 % side, i as i32 / side, (c & 255) + (c >> 8 & 255) + (c >> 16 & 255)))
                            .filter(|p| p.2 > 0).map(|(x, y, c)| (x as f32, y as f32, c as f32)).collect();
                        middle(&ink, (kind == Gesture::Spin).then_some(1.2 * scale))
                    };
                    let still = at(None);
                    let far = (1..=24).map(|i| at(Some(15. * i as f32))).map(|p| (p.0 - still.0).hypot(p.1 - still.1)).fold(0., f32::max);
                    println!("{:04X} {px} at {scale}: {far:.2} px", glyph.chars().next().unwrap() as u32);
                    worst.push(far);
                    SelectObject(dc, font);
                    SelectObject(dc, old);
                    DeleteObject(bmp);
                    DeleteDC(dc);
                }
            }
        }
        SCALE.set(before);
        assert!(worst.iter().all(|far| *far <= 0.5), "{worst:.2?}");
    }
}
