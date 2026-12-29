//! Same geometry and gestures for the narrow graph and the full history.
use super::*;
use remote::Action;
use ui::{fill, text, mix, kept_font, ui_face, icon_motion};

pub(super) const TIMER: usize = 0x4754;
pub(super) fn height() -> i32 { sc(44) }

fn buttons(width: i32, top: i32) -> [(Action, RECT); 3] {
    let gap = sc(6);
    let step = ((width - sc(28) + gap) / 3).clamp(1, sc(106));
    let mut left = sc(14);
    [Action::Fetch, Action::Pull, Action::Push].map(|a| {
        let r = rc(left, top + sc(4), left + step - gap, top + sc(37));
        left += step;
        (a, r)
    })
}

pub(super) fn hit(width: i32, top: i32, x: i32, y: i32) -> Option<Action> {
    buttons(width, top).into_iter().find(|(_, r)| ui::inside(r, x, y)).map(|(action, _)| action)
}

#[derive(Default)]
pub(super) struct Bar {
    pub(super) motion: icon_motion::Panel,
    pub hot: Option<Action>,
    pub pressed: Option<Action>,
}

impl Bar {
    pub unsafe fn draw(&self, h: HWND, dc: HDC, width: i32, top: i32) {
        let busy = remote::busy();
        let hot = self.hot.filter(|_| busy.is_none());
        let mut frame = icon_motion::Frame::for_panel(&self.motion, hot.map_or(-1, |a| a as i32));
        let old = SaveDC(dc);
        for (action, b) in buttons(width, top) {
            let over = hot == Some(action);
            let active = busy == Some(action);
            let bg = ui::listbg();
            let ink = if active || over { project::link() } else if busy.is_some() { pal().dim } else { pal().text };
            let strength = if over && self.pressed == hot { 0.26 } else if over || active { 0.16 } else { 0.06 };
            fill(dc, b, mix(bg, if over || active { pal().accent } else { pal().text }, strength), sc(9));
            let label = if active { format!("{}…", action.name()) } else { action.name().to_owned() };
            SelectObject(dc, kept_font(13, 600, ui_face()) as _);
            let size = project::measure(dc, &label);
            let room = b.right - b.left;
            let with_text = room >= size + sc(26);
            let x = b.left + (room - if with_text { size + sc(22) } else { sc(18) }) / 2;
            if with_text { text(dc, &label, rc(x + sc(22), b.top, b.right, b.bottom), ink, DT_LEFT); }
            SelectObject(dc, kept_font(15, 400, winrust_common::style::icon_face()) as _);
            frame.draw(dc, Some(action as i32), action.glyph(), rc(x, b.top, x + sc(18), b.bottom), ink, 15);
        }
        RestoreDC(dc, old);
        if frame.finish_panel(&self.motion) { SetTimer(h, TIMER, 16, None); }
    }
}

pub(super) unsafe fn tick(h: HWND) {
    KillTimer(h, TIMER);
    if IsWindowVisible(h) != 0 { InvalidateRect(h, ptr::null(), 0); }
}

pub(super) fn shortcut(h: HWND, msg: &MSG, root: impl FnOnce() -> Option<PathBuf>) -> bool {
    use winrust_common::shortcuts::{MOD_CONTROL, MOD_SHIFT};
    if winrust_common::shortcuts::current_mods() != (MOD_CONTROL | MOD_SHIFT) { return false; }
    let a = match msg.wParam {
        0x46 => Action::Fetch, 0x4c => Action::Pull, 0x50 => Action::Push,
        _ => return false,
    };
    let Some(path) = root() else { return false };
    if msg.lParam & (1 << 30) == 0 { remote::start(h, path, a); }
    true
}

#[test]
fn hit_testing_uses_the_painted_buttons() {
    for width in [sc(300), sc(400), sc(1200)] {
        let top = sc(114);
        for (action, r) in buttons(width, top) {
            assert!(r.right <= width && r.bottom <= top + height());
            let y = (r.top + r.bottom) / 2;
            assert_eq!(hit(width, top, (r.left + r.right) / 2, y), Some(action));
            assert_eq!(hit(width, top, r.right + 1, y), None);
        }
    }
}
