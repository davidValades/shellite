//! A question, or something that has to be said. It waits for the answer, like `MessageBoxW`.
//!
//! The buttons are real ones that only draw themselves, so Tab, the arrows, Space and screen readers work as everywhere else.
use crate::{Look, paint::*};
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Diagnostics::Debug::MessageBeep, LibraryLoader::GetModuleHandleW},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::{DefSubclassProc, SetWindowSubclass}, WindowsAndMessaging::*},
    },
    core::*,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Normal,
    /// What most people want.
    Main,
    /// What cannot be taken back.
    Danger,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask<'a> {
    /// In one line what it is about.
    pub head: &'a str,
    pub text: &'a str,
    /// A symbol of Segoe Fluent Icons.
    pub glyph: Option<char>,
    /// It is about something that cannot be taken back, or that went wrong.
    pub grave: bool,
    pub buttons: &'a [(&'a str, Kind)],
    /// Enter means this one.
    pub first: usize,
    /// One below the other, for answers that are longer than a word.
    pub list: bool,
    /// A box to tick.
    pub tick: Option<&'a str>,
    /// How far it is, from 0 to 1. While there is one, `live` asks every moment what is new.
    pub progress: Option<f32>,
    /// At least this wide, when the text has a long line that should stay in one piece.
    pub width: f32,
}
/// What happened in a question that `live` shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A moment has passed.
    Moment,
    Button(usize),
}
/// What a question does next.
pub enum Next<'a> {
    Stay,
    Progress(f32),
    /// Something else is asked or said in the same window.
    Turn(Ask<'a>),
    Close,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// None: Esc, or the question went away by itself.
    pub button: Option<usize>,
    pub ticked: bool,
}

const CLASS: PCWSTR = w!("ShelliteAsk");
const FIRST: usize = 100;
const TICK: usize = 99;
const RED: u32 = 0x4B4BE0;

struct Now {
    look: Look,
    scale: f32,
    head: String,
    text: String,
    glyph: Option<char>,
    grave: bool,
    buttons: Vec<(String, Kind)>,
    list: bool,
    tick: Option<String>,
    progress: Option<f32>,
    fonts: [HFONT; 4], // head, text, button, symbols
    at: Place,
    over: usize,
    ticked: bool,
    answer: Option<Option<usize>>,
}
/// Where everything goes, in pixels.
#[derive(Clone, Debug, Default, PartialEq)]
struct Place {
    size: (i32, i32),
    glyph: RECT,
    head: RECT,
    text: RECT,
    bar: RECT,
    tick: RECT,
    buttons: Vec<RECT>,
}
thread_local! { static NOW: RefCell<Option<Now>> = const { RefCell::new(None) }; }

/// `head` and `text` give their height for a width, `button` its width; all in pixels.
#[allow(clippy::too_many_arguments)]
fn place(k: f32, glyph: bool, list: bool, least: f32, bar: bool, head: impl Fn(i32) -> i32, text: impl Fn(i32) -> i32, tick: Option<i32>, buttons: &[i32]) -> Place {
    let s = |v: f32| (v * k).round() as i32;
    let (pad, gap) = (s(24.0), s(8.0));
    let widths: Vec<i32> = buttons.iter().map(|w| (w + s(40.0)).max(s(96.0))).collect();
    // Side by side while they fit, whatever the language.
    let row = widths.iter().sum::<i32>() + gap * (widths.len() as i32 - 1).max(0) + 2 * pad;
    let list = list || row > s(620.0);
    let w = if list { s(460.0).max(buttons.iter().max().copied().unwrap_or(0).min(s(560.0)) + 2 * pad + s(32.0)) } else { row.max(s(420.0)) }.max(s(least));
    let rect = |x, y, w, h| RECT { left: x, top: y, right: x + w, bottom: y + h };
    let left = pad + if glyph { s(40.0) } else { 0 };
    let (hh, th) = (head(w - left - pad), text(w - left - pad));
    let mut p = Place { glyph: if glyph { rect(pad, pad + s(1.0), s(26.0), s(24.0)) } else { RECT::default() }, head: rect(left, pad, w - left - pad, hh), ..Default::default() };
    let mut y = pad + hh;
    if th > 0 {
        p.text = rect(left, y + gap, w - left - pad, th);
        y = p.text.bottom;
    }
    if bar {
        p.bar = rect(left, y + s(16.0), w - left - pad, s(6.0));
        y = p.bar.bottom;
    }
    if let Some(tw) = tick {
        p.tick = rect(left, y + s(14.0), (tw + s(34.0)).min(w - left - pad), s(28.0));
        y = p.tick.bottom;
    }
    y += s(22.0);
    if list {
        for _ in buttons {
            p.buttons.push(rect(pad, y, w - 2 * pad, s(42.0)));
            y += s(42.0) + gap;
        }
        y -= gap;
    } else {
        let mut x = w - pad - (row - 2 * pad);
        for bw in &widths {
            p.buttons.push(rect(x, y, *bw, s(36.0)));
            x += bw + gap;
        }
        y += s(36.0);
    }
    p.size = (w, y + s(20.0));
    p
}

/// Shows it and waits. `owner`: the window it belongs to, 0 for none. `face`: the typeface.
pub fn ask(owner: isize, look: Look, face: &str, a: &Ask) -> Answer {
    live(owner, look, face, a, true, |e| if e == Event::Moment { Next::Stay } else { Next::Close })
}

/// Like `ask`, for something that goes on: `then` says what comes after each event. `front`: without an owner it stays above
/// the other windows.
pub fn live<'a>(owner: isize, look: Look, face: &str, a: &Ask, front: bool, mut then: impl FnMut(Event) -> Next<'a>) -> Answer {
    let look = look.raised();
    unsafe {
        let owner = HWND(owner as _);
        let Ok(inst) = GetModuleHandleW(None) else { return Answer::default() };
        let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&class);
        let shown = !owner.is_invalid() && IsWindowVisible(owner).as_bool() && !IsIconic(owner).as_bool();
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let screen = if shown { MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST) } else { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) };
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let k = dx as f32 / 96.0;
        let px = |v: f32| (v * k).round() as i32;
        let fonts = [font(px(18.0), 600, face), font(px(14.0), 400, face), font(px(14.0), 600, face), font(px(22.0), 400, symbols())];
        let before = NOW.replace(Some(Now {
            look, scale: k, head: String::new(), text: String::new(), glyph: None, grave: false, buttons: vec![], list: false, tick: None,
            progress: None, fonts, at: Place::default(), over: 0, ticked: false, answer: None,
        }));
        let ex = WS_EX_DLGMODALFRAME | if shown || !front { WINDOW_EX_STYLE(0) } else { WS_EX_TOPMOST };
        let made = CreateWindowExW(ex, CLASS, None, WS_POPUP | WS_CLIPCHILDREN, 0, 0, 0, 0, shown.then_some(owner), None, Some(inst.into()), None);
        let answer = made.map(|win| {
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(win, DWMWA_WINDOW_CORNER_PREFERENCE, (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(), 4);
            let _ = DwmSetWindowAttribute(win, DWMWA_BORDER_COLOR, (&look.line as *const u32).cast(), 4);
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(screen, &mut m);
            let mut around = m.rcWork;
            if shown { let _ = GetWindowRect(owner, &mut around); }
            let focus = turn(win, a, &around, &m.rcWork);
            let _ = ShowWindow(win, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(win);
            let _ = SetFocus(Some(focus));
            // The owner is put to sleep only now: it must not be the only window there is, or another program would come forward.
            let slept = shown && IsWindowEnabled(owner).as_bool();
            if slept { let _ = EnableWindow(owner, false); }
            if a.grave { let _ = MessageBeep(MB_ICONWARNING); }
            let button = loop {
                let Some(e) = wait(win) else { break None };
                match then(e) {
                    Next::Stay => {}
                    Next::Progress(v) => {
                        let bar = NOW.with_borrow_mut(|n| n.as_mut().map(|n| {
                            n.progress = Some(v);
                            n.at.bar
                        }));
                        if let Some(r) = bar { let _ = InvalidateRect(Some(win), Some(&r), false); }
                    }
                    Next::Turn(a) => {
                        let mut now = RECT::default();
                        let _ = GetWindowRect(win, &mut now); // it may have been taken aside
                        let focus = turn(win, &a, &now, &m.rcWork);
                        let _ = InvalidateRect(Some(win), None, false);
                        if GetForegroundWindow() == win { let _ = SetFocus(Some(focus)); }
                    }
                    Next::Close => break match e { Event::Button(i) => Some(i), Event::Moment => None },
                }
            };
            let ticked = NOW.with_borrow(|n| n.as_ref().is_some_and(|n| n.ticked));
            if slept {
                let _ = EnableWindow(owner, true);
                let _ = SetForegroundWindow(owner);
            }
            let _ = DestroyWindow(win);
            Answer { button, ticked }
        });
        for f in fonts { let _ = DeleteObject(f.into()); }
        NOW.set(before);
        answer.unwrap_or_default()
    }
}

/// The window says this from now on, in the middle of `around`. The answer is the button that has the focus.
unsafe fn turn(win: HWND, a: &Ask, around: &RECT, work: &RECT) -> HWND {
    unsafe {
        let Some((k, fonts)) = NOW.with_borrow(|n| n.as_ref().map(|n| (n.scale, n.fonts))) else { return HWND::default() };
        while let Ok(old) = GetWindow(win, GW_CHILD) {
            if DestroyWindow(old).is_err() { break; }
        }
        let dc = GetDC(None);
        let measure = |f: HFONT, t: &str, w: i32, how: DRAW_TEXT_FORMAT| {
            if t.is_empty() { return (0, 0); }
            let old = SelectObject(dc, f.into());
            let mut r = RECT { right: w, ..Default::default() };
            let mut t: Vec<u16> = t.encode_utf16().collect();
            DrawTextW(dc, &mut t, &mut r, DT_CALCRECT | DT_NOPREFIX | how);
            SelectObject(dc, old);
            (r.right, r.bottom)
        };
        let wrapped = DT_WORDBREAK | DT_EDITCONTROL;
        let widths: Vec<i32> = a.buttons.iter().map(|(t, _)| measure(fonts[2], t, 0, DT_SINGLELINE).0).collect();
        let tick = a.tick.map(|t| measure(fonts[1], t, 0, DT_SINGLELINE).0);
        let at = place(k, a.glyph.is_some(), a.list, a.width, a.progress.is_some(), |w| measure(fonts[0], a.head, w, wrapped).1, |w| measure(fonts[1], a.text, w, wrapped).1, tick, &widths);
        ReleaseDC(None, dc);
        let places = at.clone();
        NOW.with_borrow_mut(|n| if let Some(n) = n {
            n.list = a.list || at.buttons.first().zip(at.buttons.last()).is_some_and(|(a, b)| a.top != b.top);
            (n.head, n.text, n.glyph, n.grave) = (a.head.into(), a.text.into(), a.glyph, a.grave);
            n.buttons = a.buttons.iter().map(|(t, k)| (t.to_string(), *k)).collect();
            (n.tick, n.progress, n.at, n.over, n.ticked, n.answer) = (a.tick.map(str::to_string), a.progress, at, 0, false, None);
        });
        // Its name is all that a screen reader hears at first.
        let name = wide(&if a.text.is_empty() { a.head.to_string() } else { format!("{}\n{}", a.head, a.text) });
        let _ = SetWindowTextW(win, PCWSTR(name.as_ptr()));
        let (w, h) = places.size;
        let x = ((around.left + around.right - w) / 2).clamp(work.left, (work.right - w).max(work.left));
        let y = ((around.top + around.bottom - h) / 2).clamp(work.top, (work.bottom - h).max(work.top));
        let _ = SetWindowPos(win, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let child = |id: usize, text: &str, r: &RECT, first: bool| {
            let t = wide(text);
            let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | if first { WS_GROUP } else { WINDOW_STYLE(0) } | WINDOW_STYLE(BS_OWNERDRAW as u32);
            let b = CreateWindowExW(WINDOW_EX_STYLE(0), w!("BUTTON"), PCWSTR(t.as_ptr()), style, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(win), Some(HMENU(id as _)), None, None).unwrap_or_default();
            let _ = SetWindowSubclass(b, Some(over), 1, id);
            b
        };
        if let Some(t) = a.tick { child(TICK, t, &places.tick, true); }
        let mut focus = HWND::default();
        for (i, (t, _)) in a.buttons.iter().enumerate() {
            let b = child(FIRST + i, t, &places.buttons[i], i == 0);
            if i == a.first { focus = b; }
        }
        if a.progress.is_some() { SetTimer(Some(win), 1, 100, None); } else { let _ = KillTimer(Some(win), 1); }
        focus
    }
}

/// The next thing that happens; none when it was closed.
unsafe fn wait(win: HWND) -> Option<Event> {
    unsafe {
        let mut m = MSG::default();
        loop {
            if let Some(a) = NOW.with_borrow_mut(|n| n.as_mut()?.answer.take()) { return a.map(Event::Button); }
            if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                PostQuitMessage(m.wParam.0 as i32); // not for us
                return None;
            }
            if m.message == WM_TIMER && m.hwnd == win { return Some(Event::Moment); }
            // Enter is the button that has the focus. The dialog keys of Windows would ask for a default one.
            if m.message == WM_KEYDOWN && m.wParam.0 == VK_RETURN.0 as usize && IsChild(win, m.hwnd).as_bool() {
                if m.lParam.0 & 1 << 30 == 0 { SendMessageW(m.hwnd, BM_CLICK, None, None); }
                continue;
            }
            // And the arrows walk like Tab does.
            let step = [(VK_LEFT, true), (VK_UP, true), (VK_RIGHT, false), (VK_DOWN, false)].iter().find(|(k, _)| m.message == WM_KEYDOWN && m.wParam.0 == k.0 as usize);
            if let Some((_, back)) = step.filter(|_| IsChild(win, m.hwnd).as_bool()) {
                if let Ok(next) = GetNextDlgTabItem(win, Some(m.hwnd), *back) { let _ = SetFocus(Some(next)); }
                continue;
            }
            if !IsDialogMessageW(win, &m).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

/// Knows which button is under the pointer.
unsafe extern "system" fn over(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, id: usize) -> LRESULT {
    unsafe {
        let set = |to: usize| {
            if NOW.with_borrow_mut(|n| n.as_mut().is_some_and(|n| std::mem::replace(&mut n.over, to) != to)) { let _ = InvalidateRect(Some(h), None, false); }
        };
        match m {
            WM_MOUSEMOVE => {
                set(id);
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
            }
            WM_MOUSELEAVE => set(0),
            WM_ERASEBKGND => return LRESULT(1),
            _ => {}
        }
        DefSubclassProc(h, m, w, l)
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let end = |to: Option<usize>| NOW.with_borrow_mut(|n| if let Some(n) = n { n.answer = Some(to) });
        match m {
            WM_COMMAND => {
                match w.0 & 0xFFFF {
                    TICK => {
                        NOW.with_borrow_mut(|n| if let Some(n) = n { n.ticked = !n.ticked });
                        let _ = InvalidateRect(Some(HWND(l.0 as _)), None, false);
                    }
                    2 => end(None), // Esc
                    id if id >= FIRST => end(Some(id - FIRST)),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                end(None);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                NOW.with_borrow(|n| if let Some(n) = n { draw(dc, n) });
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            WM_DRAWITEM => {
                let d = &*(l.0 as *const DRAWITEMSTRUCT);
                NOW.with_borrow(|n| if let Some(n) = n { button(d, n) });
                LRESULT(1)
            }
            // It can be taken aside by any part that is not a button.
            WM_NCHITTEST => LRESULT(match DefWindowProcW(h, m, w, l).0 { x if x == HTCLIENT as isize => HTCAPTION as isize, x => x }),
            // The whole of it is ours, also where Windows would put a frame.
            WM_NCCALCSIZE => LRESULT(0),
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

fn colour(n: &Now) -> u32 { if n.grave { RED } else { n.look.accent } }

unsafe fn draw(dc: HDC, n: &Now) {
    unsafe {
        let all = RECT { right: n.at.size.0, bottom: n.at.size.1, ..Default::default() };
        fill(dc, &all, n.look.bg);
        if let Some(g) = n.glyph { text(dc, &g.to_string(), n.at.glyph, n.fonts[3], colour(n), DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP); }
        let wrapped = DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX;
        text(dc, &n.head, n.at.head, n.fonts[0], n.look.text, wrapped);
        text(dc, &n.text, n.at.text, n.fonts[1], n.look.dim, wrapped);
        if let Some(v) = n.progress {
            let (r, half) = (n.at.bar, 3.0 * n.scale);
            round(dc, r, half, n.look.active, n.look.bg, None);
            let done = RECT { right: r.left + (((r.right - r.left) as f32 * v.clamp(0.0, 1.0)) as i32).max(r.bottom - r.top), ..r };
            round(dc, done, half, n.look.accent, n.look.bg, None);
        }
    }
}

unsafe fn button(d: &DRAWITEMSTRUCT, n: &Now) {
    unsafe {
        let (r, id, look) = (d.rcItem, d.CtlID as usize, &n.look);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        // All at once, or it would flicker under the pointer.
        let (dc, bmp) = (CreateCompatibleDC(Some(d.hDC)), CreateCompatibleBitmap(d.hDC, w, h));
        let old = SelectObject(dc, bmp.into());
        fill(dc, &r, look.bg);
        let s = |v: f32| (v * n.scale).round() as i32;
        let (down, over, focus) = (has(d, ODS_SELECTED), n.over == id, has(d, ODS_FOCUS) && !has(d, ODS_NOFOCUSRECT));
        if id == TICK {
            let side = s(18.0);
            let b = RECT { left: 0, top: (h - side) / 2, right: side, bottom: (h + side) / 2 };
            let edge = if focus { look.text } else { look.dim };
            round(dc, b, 5.0 * n.scale, if n.ticked { look.accent } else { look.bg }, look.bg, (!n.ticked || focus).then_some((edge, 1.5 * n.scale)));
            if n.ticked {
                let f = font(s(12.0), 400, symbols());
                text(dc, "\u{E73E}", b, f, ink(look.accent), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                let _ = DeleteObject(f.into());
            }
            let t = RECT { left: side + s(10.0), ..r };
            text(dc, n.tick.as_deref().unwrap_or(""), t, n.fonts[1], look.text, DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        } else if let Some((label, kind)) = n.buttons.get(id.wrapping_sub(FIRST)) {
            let mut c = match kind { Kind::Normal => look.hover, Kind::Main => look.accent, Kind::Danger => RED };
            let front = if *kind == Kind::Normal { look.text } else { ink(c) };
            if down { c = mix(c, look.bg, 0.25); } else if over { c = mix(c, look.text, 0.12); }
            let ring = focus.then_some((if *kind == Kind::Normal { look.accent } else { look.text }, 2.0 * n.scale));
            round(dc, r, 10.0 * n.scale, c, look.bg, ring);
            let (side, how) = if n.list { (s(16.0), DT_LEFT) } else { (s(8.0), DT_CENTER) };
            text(dc, label, RECT { left: r.left + side, right: r.right - side, ..r }, n.fonts[2], front, how | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        }
        let _ = BitBlt(d.hDC, r.left, r.top, w, h, Some(dc), 0, 0, SRCCOPY);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
    }
}

/// The typeface with the symbols: Windows 10 has only the older one.
pub(crate) fn symbols() -> &'static str {
    static NEW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *NEW.get_or_init(|| std::path::Path::new(&std::env::var_os("SystemRoot").unwrap_or_default()).join(r"Fonts\SegoeIcons.ttf").exists()) { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(p: &Place) {
        let all = p.buttons.iter().chain([&p.head, &p.text, &p.tick, &p.glyph, &p.bar]);
        for r in all { assert!(r.left >= 0 && r.top >= 0 && r.right <= p.size.0 && r.bottom <= p.size.1, "{r:?} in {p:?}"); }
        for v in p.buttons.windows(2) { assert!(v[0].right <= v[1].left || v[0].bottom <= v[1].top, "{v:?}"); }
        assert!(p.buttons.iter().all(|b| b.top >= p.text.bottom.max(p.head.bottom).max(p.tick.bottom).max(p.bar.bottom)));
    }

    #[test]
    fn everything_has_its_place() {
        for k in [1.0, 1.25, 2.0] {
            let p = place(k, true, false, 0.0, false, |_| 24, |_| 40, None, &[60, 80]);
            inside(&p);
            assert_eq!(p.buttons[0].top, p.buttons[1].top);
            assert_eq!(p.buttons[1].right, p.size.0 - (24.0 * k).round() as i32);
            inside(&place(k, false, true, 0.0, true, |_| 24, |_| 0, Some(200), &[60, 80, 90]));
        }
    }
    #[test]
    fn it_can_be_told_to_be_wide() {
        let p = place(1.0, true, false, 620.0, false, |_| 24, |_| 20, None, &[60]);
        inside(&p);
        assert_eq!(p.size.0, 620);
    }
    #[test]
    fn long_answers_go_below_each_other() {
        let p = place(1.0, true, false, 0.0, false, |_| 24, |_| 20, None, &[300, 320]);
        inside(&p);
        assert!(p.buttons[0].bottom < p.buttons[1].top && p.buttons[0].left == p.buttons[1].left);
    }
}
