//! Only the glyph changes coordinates. Use the existing chrome frame while a gesture is in flight.
use super::*;
use crate::ownstyle::IconMotion;

// Standalone curves shared with the compositor, without linking the other workspace.
#[path = "../../../../../crates/motion/src/glyphs.rs"]
mod glyphs;
use glyphs::{Gesture, Pose, gesture};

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
    motion: Option<IconMotion>,
}

thread_local! { static STATE: Cell<State> = Cell::default(); }

pub(super) struct Frame {
    state: State,
    hot: i32,
    hovered: Option<Id>,
    time: u64,
}

impl Frame {
    pub(super) fn begin(hot: i32) -> Self {
        let motion = ownstyle::icon_motion().filter(|_| winrust_common::motion::enabled());
        Self::new(STATE.take(), hot, motion, now())
    }

    fn new(mut state: State, hot: i32, motion: Option<IconMotion>, time: u64) -> Self {
        if state.motion != motion { state.moving.clear(); }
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

    pub(super) unsafe fn draw(&mut self, dc: HDC, key: Option<i32>, glyph: &str, r: RECT, color: u32, size: i32) {
        let pose = key.zip(glyph.chars().next()).and_then(|id| self.pose(id, sc(size) as f32));
        unsafe {
            if let Some(p) = pose {
                let saved = SaveDC(dc);
                if saved != 0 {
                    let (sin, cos) = p.degrees.to_radians().sin_cos();
                    let (a, b) = (p.scale * cos, p.scale * sin);
                    let x = (r.left + r.right) as f32 * 0.5;
                    let y = (r.top + r.bottom) as f32 * 0.5 + p.pivot_y;
                    let transform = XFORM {
                        eM11: a, eM12: b, eM21: -b, eM22: a,
                        eDx: x + p.x - a * x + b * y, eDy: y + p.y - b * x - a * y,
                    };
                    if SetGraphicsMode(dc, GM_ADVANCED) != 0 && SetWorldTransform(dc, &transform) != 0 {
                        text(dc, glyph, r, color, DT_CENTER | DT_NOCLIP);
                        RestoreDC(dc, saved);
                        return;
                    }
                    RestoreDC(dc, saved);
                }
            }
            text(dc, glyph, r, color, DT_CENTER);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NORMAL: Option<IconMotion> = Some(IconMotion { calm: false, enter: 420, leave: 280 });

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
    fn gdi_rotates_only_the_symbol_and_restores_the_dc() {
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            let bmp = CreateBitmap(48, 48, 1, 1, ptr::null());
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
            let (s, middle) = draw(s, 210);
            fs::write(&file, "off").unwrap();
            ownstyle::reload_icons(Some(&dir));
            let (s, disabled) = draw(s, 230);
            assert_eq!(disabled, start);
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
            assert_eq!(start, end);
            assert!(s.moving.is_empty());
        }
    }
}
