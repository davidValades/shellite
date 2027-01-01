//! What is dragged from the desktop, below the pointer. Left alone, Windows shows a card of its own there: of another size, held
//! at another point and without a name. Each icon has a small window that is drawn once and then only moved, by a thread that
//! looks at the pointer once per picture on the screen. So neither the desktop nor the program below it has anything to do.
use crate::image::Pixels;
use crate::{desk_landing, util};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Ole::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// More than this are shown as a pile with their number.
pub(crate) const MANY: usize = 12;
/// How much of them there is: what lies below can still be seen.
pub(crate) const OPACITY: u8 = 205;

/// One picture, and where it is from the pointer.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub at: (i32, i32),
    pub picture: Pixels,
}

/// One over the other. Both have their opacity multiplied in.
pub(crate) fn lay(below: &mut Pixels, above: &Pixels, x: i32, y: i32) {
    for v in 0..above.h as i32 {
        for u in 0..above.w as i32 {
            let (px, py) = (x + u, y + v);
            if px < 0 || py < 0 || px >= below.w as i32 || py >= below.h as i32 {
                continue;
            }
            let (a, b) = (((v * above.w as i32 + u) * 4) as usize, ((py * below.w as i32 + px) * 4) as usize);
            let rest = 255 - above.bgra[a + 3] as u32;
            for k in 0..4 {
                below.bgra[b + k] = (above.bgra[a + k] as u32 + (below.bgra[b + k] as u32 * rest + 127) / 255).min(255) as u8;
            }
        }
    }
}
pub(crate) fn empty(w: i32, h: i32) -> Pixels {
    let (w, h) = (w.max(1) as u32, h.max(1) as u32);
    Pixels { w, h, bgra: vec![0; (w * h * 4) as usize] }
}
/// Everything in one colour (0x00BBGGRR), as much of it as `cover` says for each point.
fn tinted(w: u32, h: u32, color: u32, cover: impl Iterator<Item = u8>) -> Pixels {
    let c = [color >> 16 & 255, color >> 8 & 255, color & 255, 255];
    Pixels { w, h, bgra: cover.flat_map(|a| c.map(|c| ((c * a as u32 + 127) / 255) as u8)).collect() }
}
/// How much of each point the letters cover. ClearType would need to know what is below them.
unsafe fn letters(text: &str, font: HFONT, w: i32, h: i32, how: DRAW_TEXT_FORMAT) -> Option<Vec<u8>> {
    unsafe {
        let mut about = LOGFONTW::default();
        if GetObjectW(font.into(), size_of::<LOGFONTW>() as i32, Some(&raw mut about as _)) == 0 {
            return None;
        }
        about.lfQuality = ANTIALIASED_QUALITY;
        let font = Owned::new(CreateFontIndirectW(&about));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let out = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok().map(|bitmap| {
            let bitmap = Owned::new(bitmap);
            let (old, before) = (SelectObject(dc, (*bitmap).into()), SelectObject(dc, (*font).into()));
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xffffff));
            let mut text: Vec<u16> = text.encode_utf16().collect();
            DrawTextW(dc, &mut text, &mut RECT { left: 0, top: 0, right: w, bottom: h }, how | DT_NOPREFIX);
            let _ = GdiFlush();
            let cover = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize).as_chunks::<4>().0.iter().map(|q| q[1]).collect();
            SelectObject(dc, before);
            SelectObject(dc, old);
            cover
        });
        let _ = DeleteDC(dc);
        out
    }
}
/// A name as it stands below an icon, with a shade that keeps it readable. It is larger than `w` by `h` by `room` on each side.
pub(crate) unsafe fn name(text: &str, font: HFONT, color: u32, (w, h): (i32, i32), room: i32) -> Option<Pixels> {
    unsafe {
        let cover = letters(text, font, w, h, DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS)?;
        let (wide, high) = (w + room * 2, h + room * 2);
        let dark = (color & 255) + (color >> 8 & 255) + (color >> 16 & 255) < 384;
        let all = (0..wide * high).map(|i| {
            let (x, y) = (i % wide - room, i / wide - room);
            if (0..w).contains(&x) && (0..h).contains(&y) {
                cover[(y * w + x) as usize]
            } else {
                0
            }
        });
        let all: Vec<u8> = all.collect();
        let mut shade = tinted(wide as u32, high as u32, 0, all.iter().copied());
        shade.blur((room / 3).max(1) as usize);
        // Blurred it is thin, and letters need something to stand on.
        let tone = if dark { 0xffffff } else { 0 };
        let mut out = tinted(wide as u32, high as u32, tone, shade.bgra.as_chunks::<4>().0.iter().map(|q| (q[3] as u32 * 5 / 2).min(215) as u8));
        lay(&mut out, &tinted(wide as u32, high as u32, color, all.into_iter()), 0, 0);
        Some(out)
    }
}
/// The number on a pile, in the accent colour.
pub(crate) unsafe fn badge(count: usize, font: HFONT, accent: u32, scale: f32) -> Option<Pixels> {
    unsafe {
        let text = count.to_string();
        let h = (22.0 * scale).round();
        let w = h.max((10.0 + 8.0 * text.len() as f32) * scale).round();
        let round = (0..(w * h) as i32).map(|i| {
            let (x, y) = ((i % w as i32) as f32 + 0.5 - w / 2.0, (i / w as i32) as f32 + 0.5 - h / 2.0);
            let d = (x.abs() - (w - h) / 2.0).max(0.0).hypot(y) - h / 2.0;
            ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u8
        });
        let mut out = tinted(w as u32, h as u32, accent, round);
        let light = (accent & 255) * 299 + (accent >> 8 & 255) * 587 + (accent >> 16 & 255) * 114 > 150_000;
        let cover = letters(&text, font, w as i32, h as i32, DT_CENTER | DT_VCENTER | DT_SINGLELINE)?;
        lay(&mut out, &tinted(w as u32, h as u32, if light { 0 } else { 0xffffff }, cover.into_iter()), 0, 0);
        Some(out)
    }
}

/// Use the operation offered by the destination.
pub(crate) fn label(effect: DROPEFFECT) -> Option<&'static str> {
    use smooth_core::i18n::tr;
    match effect {
        DROPEFFECT_COPY => Some(tr("Copy here")),
        DROPEFFECT_MOVE => Some(tr("Move here")),
        DROPEFFECT_LINK => Some(tr("Create shortcuts here")),
        _ => None,
    }
}

/// A small sheet below the pointer. Measure the translation in the list's own font.
unsafe fn sign(text: &str, font: HFONT, scale: f32, accent: u32) -> Option<Piece> {
    use shellite_look::glass::{Light, Sheet};
    unsafe {
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, font.into());
        let mut r = RECT::default();
        let mut words: Vec<_> = text.encode_utf16().collect();
        let height = DrawTextW(dc, &mut words, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        if height <= 0 {
            return None;
        }
        let pad = (10.0 * scale).round() as i32;
        let (w, h) = (r.right + pad * 2, height + pad);
        let mut out = empty(w, h);
        let mut glass = Sheet::chosen(Light { light: false, accent, text: 0xffffff, strength: 0.8 });
        glass.smoke = 0.96;
        let radius = (glass.corner * scale).min(h as f32 * 0.5);
        for (i, q) in out.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let edge = |p: i32, n: i32| (radius - p.min(n - p - 1) as f32 - 0.5).max(0.0);
            let d = edge(x, w).hypot(edge(y, h)) - radius;
            let [r, g, b, a] = glass.shade(d, (y as f32 + 0.5) / h as f32, scale);
            q.copy_from_slice(&[b, g, r, 1.0].map(|c| (c * a * 255.0).round() as u8));
        }
        let cover = letters(text, font, w, h, DT_CENTER | DT_VCENTER | DT_SINGLELINE)?;
        lay(&mut out, &tinted(w as _, h as _, 0xffffff, cover.into_iter()), 0, 0);
        Some(Piece { at: (pad * 2, pad * 3), picture: out })
    }
}

/// Keep the action on the pointer's screen, even on the last row or column of icons.
fn sign_offset(p: &Piece, at: POINT) -> (i32, i32) {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
    if !unsafe { GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut m) }.as_bool() {
        return p.at;
    }
    let r = m.rcMonitor;
    let offset = |pos: i32, by: i32, size: i32, end: i32| if pos + by + size > end { -by - size } else { by };
    (offset(at.x, p.at.0, p.picture.w as i32, r.right), offset(at.y, p.at.1, p.picture.h as i32, r.bottom))
}

unsafe fn window(p: &Piece, at: POINT) -> Result<HWND> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let class = w!("ShelliteDragged");
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: class, ..Default::default() });
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let (w, h) = (p.picture.w as i32, p.picture.h as i32);
        let at = POINT { x: at.x + p.at.0, y: at.y + p.at.1 };
        let window = CreateWindowExW(style, class, w!(""), WS_POPUP, at.x, at.y, w, h, None, None, Some(hi.into()), None)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let done = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|bitmap| {
            let bitmap = Owned::new(bitmap);
            std::ptr::copy_nonoverlapping(p.picture.bgra.as_ptr(), bits.cast(), p.picture.bgra.len());
            let old = SelectObject(dc, (*bitmap).into());
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: OPACITY, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            let done = UpdateLayeredWindow(window, None, Some(&at), Some(&SIZE { cx: w, cy: h }), Some(dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
            SelectObject(dc, old);
            done
        });
        let _ = DeleteDC(dc);
        if let Err(e) = done {
            let _ = DestroyWindow(window);
            return Err(e);
        }
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        Ok(window)
    }
}
/// All of them in one go, or they would drift apart for a moment.
unsafe fn follow(all: &[(HWND, (i32, i32))], at: POINT) {
    unsafe {
        let Ok(mut moves) = BeginDeferWindowPos(all.len() as i32) else { return };
        for (h, by) in all {
            let Ok(next) = DeferWindowPos(moves, *h, None, at.x + by.0, at.y + by.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOREDRAW) else { return };
            moves = next;
        }
        let _ = EndDeferWindowPos(moves);
    }
}

type Clock = unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32;
/// Since Windows 11 a thread can wait for the next picture on the screen. `DwmFlush` is for one that has drawn something: after a
/// window has moved it takes two pictures, and what is dragged would go at half the rate of the screen.
unsafe fn clock() -> Option<Clock> {
    unsafe {
        let dll = LoadLibraryExW(w!("dcomp.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        GetProcAddress(dll, s!("DCompositionWaitForCompositorClock")).map(|f| std::mem::transmute(f))
    }
}
unsafe fn next_picture(clock: Option<Clock>) {
    unsafe {
        let waited = match clock {
            // Without an event to wait for it says that the time is up, or that there was a picture. Both are fine.
            Some(wait) => wait(0, std::ptr::null(), 100) != WAIT_FAILED.0,
            None => DwmFlush().is_ok(),
        };
        if !waited {
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
}

pub(crate) struct Ghost {
    stop: Arc<AtomicBool>,
    effect: Arc<AtomicU32>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Ghost {
    #[cfg(test)]
    pub(crate) fn new(pieces: Vec<Piece>, pointer: impl Fn() -> Option<POINT> + Send + 'static) -> Ghost {
        Self::start(pieces, pointer, vec![])
    }
    fn start(pieces: Vec<Piece>, pointer: impl Fn() -> Option<POINT> + Send + 'static, signs: Vec<(DROPEFFECT, Piece)>) -> Ghost {
        let effect = Arc::new(AtomicU32::new(0));
        let offered = effect.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let end = stop.clone();
        let desk = unsafe { GetThreadDesktop(GetCurrentThreadId()) }.map_or(0, |d| d.0 as isize);
        let run = move || unsafe {
            let _ = SetThreadDesktop(HDESK(desk as _));
            let mut at = pointer().unwrap_or_default();
            let mut all: Vec<_> = pieces.iter().filter_map(|p| Some((window(p, at).ok()?, p.at))).collect();
            drop(pieces);
            let icons = all.len();
            let mut shown = 0;
            let mut current = None;
            let clock = clock();
            while !end.load(Ordering::Acquire) {
                next_picture(clock);
                let next = offered.load(Ordering::Relaxed);
                if shown != next {
                    shown = next;
                    for (h, _) in all.drain(icons..) {
                        let _ = DestroyWindow(h);
                    }
                    current = signs.iter().find(|(e, _)| e.0 == next).map(|(_, p)| p);
                    if let Some(p) = current {
                        let by = sign_offset(p, at);
                        if let Ok(h) = window(p, POINT { x: at.x + by.0 - p.at.0, y: at.y + by.1 - p.at.1 }) {
                            all.push((h, by));
                        }
                    }
                }
                if let Some(now) = pointer().filter(|p| *p != at) {
                    at = now;
                    if let (Some(p), Some((_, by))) = (current, all.get_mut(icons)) {
                        *by = sign_offset(p, at);
                    }
                    follow(&all, at);
                }
                // Others may send something to every window there is, and wait for an answer.
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            all.into_iter().for_each(|(h, _)| drop(DestroyWindow(h)));
        };
        Ghost { stop, effect, thread: std::thread::Builder::new().name("dragged".into()).stack_size(256 * 1024).spawn(run).ok() }
    }
}
impl Drop for Ghost {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[implement(IDropSource)]
struct Source {
    effect: Arc<AtomicU32>,
    button: MODIFIERKEYS_FLAGS,
}
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        let other = if self.button == MK_LBUTTON { MK_RBUTTON } else { MK_LBUTTON };
        if escape.as_bool() || keys.contains(other) {
            DRAGDROP_S_CANCEL
        } else if !keys.contains(self.button) {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }
    fn GiveFeedback(&self, effect: DROPEFFECT) -> HRESULT {
        let effect = effect & (DROPEFFECT_MOVE | DROPEFFECT_COPY | DROPEFFECT_LINK);
        let plain = effect == DROPEFFECT_MOVE && desk_landing::moving();
        // A move within the desktop already shows its place. A programme can use LINK just to open a file.
        self.effect.store(if plain || crate::desk_drop::special_target() { 0 } else { effect.0 }, Ordering::Relaxed);
        if plain {
            unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).ok()) };
            return S_OK;
        }
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
pub(crate) unsafe fn begin(pieces: Vec<Piece>, right: bool, font: HFONT, scale: f32, pointer: impl Fn() -> Option<POINT> + Send + 'static) -> (Ghost, IDropSource) {
    let accent = crate::desk_menu::tinted().0;
    let signs = [DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_LINK].into_iter().filter_map(|e| Some((e, unsafe { sign(label(e)?, font, scale, accent)? }))).collect();
    let ghost = Ghost::start(pieces, pointer, signs);
    let source: IDropSource = Source { effect: ghost.effect.clone(), button: if right { MK_RBUTTON } else { MK_LBUTTON } }.into();
    (ghost, source)
}

/// Comes back when they have been dropped, or not.
pub(crate) unsafe fn drag(data: &IDataObject, pieces: Vec<Piece>, right: bool, font: HFONT, scale: f32) {
    let (_ghost, source) = unsafe { begin(pieces, right, font, scale, || Some(util::cursor()).map(|(x, y)| POINT { x, y })) };
    let mut effect = DROPEFFECT_NONE;
    let _ = unsafe { DoDragDrop(data, &source, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut effect) };
}
