//! The effects frame by frame, on a desktop nobody sees: what the window manager draws of the window and of ours, one above the
//! other, for as long as something moves.
use super::*;
use crate::app::Run;
use smooth_platform::util::{hwnd, id};
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);

/// What is behind everything, and what a window of ours has inside.
const BEHIND: u32 = 0x00_60_40;
const INSIDE: u32 = 0xe0_30_90;
const KINDS: [&str; 4] = ["plain", "clear", "slow", "full"];
const CLEAR: u8 = 180;

/// A place to draw windows into, used again and again.
struct Canvas {
    dc: HDC,
    map: HBITMAP,
    bits: *mut u32,
    w: i32,
    h: i32,
}
impl Canvas {
    fn new(w: i32, h: i32) -> Canvas {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let map = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            SelectObject(dc, map.into());
            Canvas { dc, map, bits: bits as _, w, h }
        }
    }
    fn take(&self, h: isize) -> &[u32] {
        unsafe {
            let n = (self.w * self.h) as usize;
            std::slice::from_raw_parts_mut(self.bits, n).fill(0);
            let _ = PrintWindow(hwnd(h), self.dc, 2);
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, n)
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = (DeleteDC(self.dc), DeleteObject(self.map.into()));
        }
    }
}

struct Frame {
    ms: f32,
    iconic: bool,
    shown: bool,
    flying: usize,
    /// The screen in a quarter of its size.
    px: Vec<u32>,
    /// In the middle of the window: what the program has there, and what ours has above it.
    middle: u32,
    own: u32,
    /// How opaque the program's window is, and how many of the small pixels ours has something in.
    alpha: u8,
    lit: usize,
}
const SMALLER: usize = 4;

fn over(top: u32, under: u32) -> u32 {
    let a = 255 - (top >> 24);
    let c = |s: u32| (((top >> s) & 255) + ((under >> s) & 255) * a / 255).min(255) << s;
    c(0) | c(8) | c(16)
}

/// What the main loop does between two things to do.
fn pump() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
    }
}
/// What our file manager says to the shell. Everything else that happens is left out.
fn hear(a: &mut App) {
    while let Some(e) = crate::win::next() {
        if let crate::win::Ev::Arrives(h, alpha) = e {
            let t = Instant::now();
            println!("arrives {h} {alpha} waiting={} seen={:?} full={:?} game={}", arrive::waits(h), wins::seen(h), wins::fullscreen(h), a.game);
            a.arrives(h, alpha);
            println!("after {:?} pending={} playing={} waits={}", t.elapsed(), a.fx.waiting.len(), a.screens[0].playing(), arrive::waits(h));
        }
    }
}
fn film(a: &mut App, h: isize, stage: &Stage, secs: f32, out: &mut Vec<Frame>, start: Instant) {
    while start.elapsed().as_secs_f32() < secs {
        a.cancel(Tick::Effects);
        a.effects_due();
        {
            let (st, motion) = (&a.st, a.motion);
            a.screens[0].tick(Instant::now(), st, motion);
        }
        pump();
        hear(a);
        out.push(shoot(a, h, stage, start));
    }
}
/// A window that shows ours and that of the program in a quarter of their size, each over black and over white. So one
/// picture of it has both as they were at the same moment, and says how much shines through.
struct Stage {
    win: isize,
    canvas: Canvas,
    _pictures: smooth_compose::Thumbs,
    /// What the program's window takes up on the screen.
    at: Rect,
}
impl Stage {
    fn new(ours: isize, program: isize, m: &smooth_platform::util::Monitor) -> Stage {
        unsafe extern "system" fn halves(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe {
                if m == WM_ERASEBKGND {
                    let mut r = RECT::default();
                    let _ = GetClientRect(h, &mut r);
                    FillRect(HDC(w.0 as _), &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                    r.left = r.right / 2;
                    FillRect(HDC(w.0 as _), &r, HBRUSH(GetStockObject(WHITE_BRUSH).0));
                    return LRESULT(1);
                }
                DefWindowProcW(h, m, w, l)
            }
        }
        let (w, t) = (m.w / SMALLER as i32, m.h / SMALLER as i32);
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(halves), lpszClassName: w!("Shellite.Test.Stage"), ..Default::default() };
            RegisterClassW(&class);
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shellite.Test.Stage"), w!(""), WS_POPUP, m.x, m.y, w * 2, t * 2, None, None, None, None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(h);
            let mut stage = Stage { win: id(h), canvas: Canvas::new(w * 2, t * 2), _pictures: smooth_compose::Thumbs::new(id(h)), at: Rect::default() };
            stage.aim(ours, program, m);
            stage
        }
    }
    fn aim(&mut self, ours: isize, program: isize, m: &smooth_platform::util::Monitor) {
        let k = 1.0 / SMALLER as f32;
        let (fw, fh) = (m.w as f32 * k, m.h as f32 * k);
        let screen = rect(0.0, 0.0, fw, fh);
        let mut list = vec![(ours, screen), (ours, screen.offset(fw, 0.0))];
        if program != 0 {
            self.at = wins::seen(program).unwrap().1.offset(-m.x as f32, -m.y as f32);
            let small = rect(0.0, fh, self.at.w * k, self.at.h * k);
            list.extend([(program, small), (program, small.offset(fw, 0.0))]);
        }
        self._pictures.show(&list, 0.0);
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(hwnd(self.win)) };
    }
}
/// A colour multiplied by its opacity, and that opacity, from the same over black and over white.
fn clear(black: u32, white: u32) -> u32 {
    let through = [0, 8, 16].map(|s| ((white >> s) & 255).saturating_sub((black >> s) & 255)).into_iter().max().unwrap();
    black & 0xffffff | (255 - through) << 24
}
fn shoot(a: &App, h: isize, stage: &Stage, start: Instant) -> Frame {
    let (w, t) = (stage.canvas.w as usize / 2, stage.canvas.h as usize / 2);
    let mut px = vec![BEHIND; w * t];
    let ms = start.elapsed().as_secs_f32() * 1000.0;
    let (mut cloak, mut alpha) = (0u32, 255u8);
    unsafe {
        let _ = DwmGetWindowAttribute(hwnd(h), DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4);
        if GetWindowLongW(hwnd(h), GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 != 0 {
            let _ = GetLayeredWindowAttributes(hwnd(h), None, Some(&mut alpha), None);
        }
    }
    let iconic = wins::minimized(h);
    let shown = wins::stands(h) && cloak == 0;
    let mut v = stage.canvas.take(stage.win);
    // Now and then the picture of ours is all black in both halves, also when nothing plays and nothing is there.
    for _ in 0..3 {
        if v[10 + w] & 0xffffff != 0 && v[(t - 1) * 2 * w + w + 10] & 0xffffff != 0 {
            break;
        }
        v = stage.canvas.take(stage.win);
    }
    let at = |x: usize, y: usize| clear(v[y * w * 2 + x], v[y * w * 2 + x + w]);
    let k = SMALLER as f32;
    let (l, top) = ((stage.at.x / k).round() as i32, (stage.at.y / k).round() as i32);
    let (ww, wh) = ((stage.at.w / k) as i32, (stage.at.h / k) as i32);
    if shown {
        for y in 0..wh.min(t as i32) {
            for x in 0..ww.min(w as i32) {
                let (sx, sy) = (l + x, top + y);
                if sx >= 0 && sy >= 0 && sx < w as i32 && sy < t as i32 {
                    let mut c = at(x as usize, t + y as usize);
                    if c >> 24 == 255 {
                        let part = |s: u32| (((c >> s) & 255) * alpha as u32 / 255) << s;
                        c = part(0) | part(8) | part(16) | part(24);
                    }
                    let p = &mut px[sy as usize * w + sx as usize];
                    *p = over(c, *p);
                }
            }
        }
    }
    let middle = at((stage.at.w / k / 2.0) as usize, t + (stage.at.h / k / 2.0) as usize);
    let (mut own, mut lit) = (0, 0);
    for (i, p) in px.iter_mut().enumerate() {
        let c = at(i % w, i / w);
        if i == (stage.at.cy() / k) as usize * w + (stage.at.cx() / k) as usize {
            own = c;
        }
        lit += (c >> 24 > 12) as usize;
        *p = over(c, *p);
    }
    Frame { ms, iconic, shown, flying: a.screens[0].playing(), px, middle, own, alpha: if shown { alpha } else { 0 }, lit }
}

/// How far two pictures are apart inside a rectangle of the small ones, 0 to 255.
fn apart(a: &[u32], b: &[u32], w: usize, r: Rect) -> f32 {
    let (mut sum, mut n) = (0u32, 0u32);
    for y in r.y as usize..r.bottom() as usize {
        for x in r.x as usize..r.right() as usize {
            let (p, q) = (a[y * w + x], b[y * w + x]);
            sum += [0, 8, 16].iter().map(|s| ((p >> s) & 255).abs_diff((q >> s) & 255)).sum::<u32>();
            n += 3;
        }
    }
    sum as f32 / n.max(1) as f32
}
/// Many frames on one sheet.
fn sheet(path: &std::path::Path, frames: &[&Frame], w: usize, h: usize) {
    const COLUMNS: usize = 5;
    let rows = frames.len().div_ceil(COLUMNS).max(1);
    let (sw, sh) = ((w / 2 + 4) * COLUMNS, (h / 2 + 4) * rows);
    let mut bgra = vec![255u8; sw * sh * 4];
    for (i, f) in frames.iter().enumerate() {
        let (ox, oy) = (i % COLUMNS * (w / 2 + 4), i / COLUMNS * (h / 2 + 4));
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                let at = ((oy + y) * sw + ox + x) * 4;
                bgra[at..at + 3].copy_from_slice(&f.px[y * 2 * w + x * 2].to_le_bytes()[..3]);
            }
        }
    }
    smooth_platform::image::save_png(path, &smooth_platform::image::Pixels { w: sw as u32, h: sh as u32, bgra }).unwrap();
}

thread_local! {
    static SLOW: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static LOADING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
unsafe extern "system" fn program(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        // It has to begin again when it comes back, and is another colour until it is done.
        if SLOW.get() > 0 && (m == WM_TIMER || m == WM_SIZE && w.0 as u32 != SIZE_MINIMIZED) {
            LOADING.set(m == WM_SIZE);
            let _ = if m == WM_SIZE { SetTimer(Some(h), 1, 250, None) != 0 } else { KillTimer(Some(h), 1).is_ok() };
            let _ = InvalidateRect(Some(h), None, false);
        }
        if m == WM_PAINT {
            std::thread::sleep(Duration::from_millis(SLOW.get()));
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            let c = if LOADING.get() { INSIDE ^ 0xffffff } else { INSIDE };
            let b = CreateSolidBrush(COLORREF((c & 255) << 16 | c & 0xff00 | c >> 16));
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            FillRect(dc, &r, b);
            let _ = DeleteObject(b.into());
            let _ = EndPaint(h, &p);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}

/// Completion times of DwmFlush on the same desktop. These are not scan-out times for a particular monitor.
fn listen(desk: HDESK, time: Duration) -> std::thread::JoinHandle<Vec<Instant>> {
    let desk = desk.0 as usize;
    let (ready, wait) = std::sync::mpsc::sync_channel(0);
    let thread = std::thread::spawn(move || {
        unsafe {
            SetThreadDesktop(HDESK(desk as _)).unwrap();
            DwmFlush().unwrap();
        }
        let start = Instant::now();
        let mut v = vec![start];
        ready.send(()).unwrap();
        while start.elapsed() < time {
            unsafe { DwmFlush().unwrap() };
            v.push(Instant::now());
        }
        v
    });
    wait.recv().unwrap();
    thread
}
/// The main loop without a camera. Returns the longest it was busy at a stretch.
fn idle(a: &mut App, start: Instant, time: Duration) -> Duration {
    let mut most = Duration::ZERO;
    while start.elapsed() < time {
        let t = Instant::now();
        a.cancel(Tick::Effects);
        a.effects_due();
        let (st, motion) = (&a.st, a.motion);
        a.screens[0].tick(Instant::now(), st, motion);
        pump();
        most = most.max(t.elapsed());
        std::thread::sleep(MS);
    }
    most
}
fn pace(what: &str, beats: &[Instant], made: Duration, busy: Duration) -> f32 {
    let mut v: Vec<f32> = beats.windows(2).map(|w| (w[1] - w[0]).as_secs_f32() * 1000.0).collect();
    v.sort_by(f32::total_cmp);
    let at = |k: f32| v[((v.len() - 1) as f32 * k) as usize];
    let missed = |hz: f32| v.iter().map(|d| ((d * hz / 1000.0).round() as i32 - 1).max(0)).sum::<i32>();
    let ms = |d: Duration| d.as_secs_f32() * 1000.0;
    println!(
        "{what}: {} intervals, median {:.1} p95 {:.1} longest {:.1} ms, missed slots at 60/144 Hz {}/{}; ours: made in {:.1}, later at most {:.1} ms",
        v.len(),
        at(0.5),
        at(0.95),
        at(1.0),
        missed(60.0),
        missed(144.0),
        ms(made),
        ms(busy)
    );
    at(1.0)
}

/// A program with a window of its own, as plain ones have it or `clear` (it lets something through), `slow` (to paint) or `full`.
/// Anything else is a program to start: its path, and its window class in FILM_CLASS.
unsafe fn start(kind: &str, desk: HDESK, name: &str, m: &smooth_platform::util::Monitor) -> (isize, Option<HANDLE>) {
    unsafe {
        if !KINDS.contains(&kind) {
            let var = |n: &str| std::env::var(n).unwrap_or_default();
            let mut line: Vec<u16> = format!("\"{kind}\" {}\0", var("FILM_ARGS")).encode_utf16().collect();
            let mut to: Vec<u16> = format!("WinSta0\\{name}\0").encode_utf16().collect();
            let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(to.as_mut_ptr()), ..Default::default() };
            let mut pi = PROCESS_INFORMATION::default();
            CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, Default::default(), None, None, &si, &mut pi).unwrap();
            let (t, class) = (Instant::now(), HSTRING::from(var("FILM_CLASS")));
            loop {
                if let Some(h) = FindWindowW(&class, None).ok().filter(|h| IsWindowVisible(*h).as_bool()) {
                    std::thread::sleep(1500 * MS);
                    return (id(h), Some(pi.hProcess));
                }
                assert!(t.elapsed() < Duration::from_secs(20), "it shows no window");
                std::thread::sleep(20 * MS);
            }
        }
        let (say, hear) = std::sync::mpsc::channel();
        let (to, clear, full) = (desk.0 as usize, kind == "clear", kind == "full");
        let slow = if kind == "slow" { 40 } else { 0 };
        let (x, y, w, h) = (m.x + m.w / 5, m.y + m.h / 16, m.w * 43 / 100, m.h / 2);
        // It answers for itself, as real ones do.
        std::thread::spawn(move || {
            SetThreadDesktop(HDESK(to as _)).unwrap();
            SLOW.set(slow);
            let class = WNDCLASSW { lpfnWndProc: Some(program), lpszClassName: w!("Shellite.Test.Film"), ..Default::default() };
            RegisterClassW(&class);
            let ex = if clear { WS_EX_LAYERED } else { Default::default() };
            let h = CreateWindowExW(ex, w!("Shellite.Test.Film"), w!("Program"), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, None, None).unwrap();
            if clear {
                SetLayeredWindowAttributes(h, COLORREF(0), CLEAR, LWA_ALPHA).unwrap();
            }
            let _ = ShowWindow(h, if full { SW_MAXIMIZE } else { SW_SHOWNOACTIVATE });
            say.send(id(h)).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() && m.message != WM_APP {
                DispatchMessageW(&m);
            }
            let _ = DestroyWindow(h);
        });
        let h = hear.recv().unwrap();
        std::thread::sleep(500 * MS);
        (h, None)
    }
}

/// What is wrong with these frames, if anything. `with` is how it looks when the window is there and nothing moves.
fn fault(kind: &str, effect: WindowEffect, action: &str, frames: &[Frame], with: &Frame, w: usize, inside: Rect) -> Option<String> {
    if frames.len() < 2 {
        return Some(format!("only {} frames captured", frames.len()));
    }
    let last = frames.last()?;
    if action == "minimise" && !last.iconic || action == "open" && !last.shown {
        return Some(format!("window did not {action}"));
    }
    if action == "close" && effect == WindowEffect::Halo && !frames.iter().any(|f| f.flying > 0) {
        return Some("no light after closing".into());
    }
    let covered = |c: u32| c >> 24 >= 200;
    let pictures = !matches!(effect, WindowEffect::None | WindowEffect::Halo);
    match action {
        "minimise" if pictures => {
            // Mist dissolves from the first moment on, and the camera is not that fast.
            let first = frames.iter().find(|f| f.iconic)?;
            if first.ms < 45.0 && first.own >> 24 < 150 {
                return Some(format!("nothing in the place of the window after {} ms: {:08x}", first.ms, first.own));
            }
            let f = frames.iter().find(|f| f.ms > 110.0 && f.own != 0)?;
            (kind == "clear" && effect == WindowEffect::Funnel && f.ms < 160.0 && (f.own >> 24).abs_diff(CLEAR as u32) > 8).then(|| format!("as solid as {:08x} after {} ms", f.own, f.ms))
        }
        "restore" => {
            let early = frames.iter().find(|f| f.shown).filter(|f| pictures && !covered(f.own));
            // Once the picture or the glass is there, something has to be there at all times.
            let hole = frames.iter().skip_while(|f| !covered(f.own)).find(|f| pictures && !covered(f.own) && !(f.shown && covered(f.middle)));
            let away = apart(&last.px, &with.px, w, inside);
            // A picture shows the window as it was, and not how it is made again below.
            let other = |c: u32| [0, 8, 16].iter().any(|s| ((c >> s) & 255).abs_diff((INSIDE >> s) & 255) > 24);
            let live = frames.iter().find(|f| pictures && f.shown && f.own >> 24 > 250 && other(f.own));
            live.map(|f| format!("the picture changes to {:08x} after {} ms", f.own, f.ms)).or(early
                .map(|f| format!("seen after {} ms, and only {:08x} above it", f.ms, f.own))
                .or(hole.map(|f| format!("empty after {} ms: {:08x} below {:08x}", f.ms, f.middle, f.own)))
                .or((!last.shown || away > 2.0).then(|| format!("not as it was: {away}"))))
        }
        "close" => frames.iter().find(|f| f.shown || f.flying > 0 && effect != WindowEffect::Halo).map(|f| format!("still there after {} ms", f.ms)),
        // Nothing waited for the window, so what comes may not hide it.
        "open" => opening_fault(effect, frames, with, w, inside),
        _ => None,
    }
}

/// Windows of every kind go away, come back and open, and no frame may show a hole, a flash or a jump. To look at it, give it a
/// folder for the pictures in FILM_OUT and take `--nocapture`. FILM_WINDOW, FILM_EFFECT and FILM_SCREEN (1, 2, 4...) choose.
/// FILM_PACE counts rounds of all four actions without the camera instead, on a plain window.
#[test]
#[ignore = "needs SMOOTH_HOME to be an empty folder, and to run alone"]
fn nothing_flickers_on_a_private_desktop() {
    let home = std::path::PathBuf::from(std::env::var_os("SMOOTH_HOME").expect("SMOOTH_HOME"));
    assert!(!home.join("config.toml").exists(), "somebody lives there");
    let var = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    let out = var("FILM_OUT").map(std::path::PathBuf::from);
    let kinds: Vec<String> = var("FILM_WINDOW").map_or_else(|| KINDS.map(Into::into).into(), |k| vec![k]);
    let (only, screens) = (var("FILM_EFFECT"), var("FILM_SCREEN").map_or(1, |s| s.parse().unwrap()));
    let rounds = var("FILM_PACE").map(|s| s.parse::<std::num::NonZeroUsize>().expect("positive number of rounds").get());
    assert!(rounds.is_none() || kinds.iter().any(|k| k == "plain"), "FILM_PACE needs a plain window");
    const ACTIONS: [&str; 4] = ["minimise", "restore", "close", "open"];
    let mut cfg = smooth_core::config::Config::default();
    (cfg.general.welcomed, cfg.general.updates, cfg.home.notifications, cfg.feeds.clipboard) = (true, false, false, false);
    cfg.save(&home.join("config.toml")).unwrap();
    std::thread::spawn(move || unsafe {
        let name = format!("ShelliteFilm-{}", std::process::id());
        let desk = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        SetThreadDesktop(desk).unwrap();
        RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
        let _queue =
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap();
        let mut a = App::new(Run { trial: true, hands_off: true, screens }).unwrap();
        let m = a.screens[0].m.clone();
        println!("screen {}x{} at {},{}", m.w, m.h, m.x, m.y);
        let (w, t) = (m.w as usize / SMALLER, m.h as usize / SMALLER);
        let mut faults = vec![];
        for kind in &kinds {
            if rounds.is_some() && kind != "plain" {
                continue;
            }
            let (h, process) = start(kind, desk, &name, &m);
            let at = wins::seen(h).unwrap().1.offset(-m.x as f32, -m.y as f32).scale(1.0 / SMALLER as f32);
            let (x, y) = (at.x.ceil().max(0.0) + 2.0, at.y.ceil().max(0.0) + 2.0);
            let inside = rect(x, y, (at.w - 5.0).min(w as f32 - x), (at.h - 5.0).min(t as f32 - y));
            for &effect in WindowEffect::ALL.iter().filter(|e| rounds.is_none() && only.as_ref().is_none_or(|o| *o == format!("{e:?}"))) {
                a.set(|c| (c.look.window_effect, c.look.effect_minimise) = (effect, true));
                a.motion.reduced = false;
                // The camera misses a frame now and then, and the window manager has other things to do.
                let mut wrong = vec![];
                for _ in 0..3 {
                    wrong.clear();
                    a.windows();
                    std::thread::sleep(100 * MS);
                    let stage = Stage::new(a.screens[0].show, h, &m);
                    std::thread::sleep(100 * MS);
                    let with = shoot(&a, h, &stage, Instant::now());
                    for action in ACTIONS {
                        let start = Instant::now();
                        act(&mut a, h, action, kind == "full");
                        let made = start.elapsed();
                        let mut frames = vec![];
                        film(&mut a, h, &stage, 0.85, &mut frames, start);
                        println!("{kind} {effect:?} {action}: made in {:.1} ms, {} frames", made.as_secs_f32() * 1000.0, frames.len());
                        println!("  longest gap {:.1} ms", frames.windows(2).map(|f| f[1].ms - f[0].ms).fold(0.0, f32::max));
                        if let Some(out) = &out {
                            std::fs::create_dir_all(out).unwrap();
                            let mut last = String::new();
                            for f in &frames {
                                let line = format!("iconic {} shown {} playing {} middle {:08x} ours {:08x}", f.iconic as u8, f.shown as u8, f.flying, f.middle, f.own);
                                if line != last {
                                    println!("  {:6.1} {line}", f.ms);
                                }
                                last = line;
                            }
                            let what = if process.is_some() { "program" } else { kind };
                            sheet(&out.join(format!("{what}-{effect:?}-{action}.png")), &frames.iter().collect::<Vec<_>>(), w, t);
                        }
                        // What other programs show meanwhile is their own business.
                        if process.is_none() {
                            wrong.extend(fault(kind, effect, action, &frames, &with, w, inside).map(|f| format!("{kind} {effect:?} {action}: {f}")));
                        }
                    }
                    if wrong.is_empty() {
                        break;
                    }
                    println!("  {wrong:?}");
                }
                faults.append(&mut wrong);
            }
            // The whole screen waits for the window manager, so it must never be busy for long.
            if kind == "plain" {
                let mut longest = HashMap::new();
                let effects = if rounds.is_some() { WindowEffect::ALL } else { &[WindowEffect::None, WindowEffect::Flight, WindowEffect::Funnel] };
                let actions = if rounds.is_some() { &ACTIONS[..] } else { &ACTIONS[..2] };
                for &effect in effects {
                    a.set(|c| c.look.window_effect = effect);
                    a.motion.reduced = false;
                    a.windows();
                    for _ in 0..rounds.unwrap_or(5) {
                        for &action in actions {
                            let time = if rounds.is_some() { 850 * MS } else { 600 * MS };
                            let beats = listen(desk, time);
                            let start = Instant::now();
                            act(&mut a, h, action, false);
                            let made = start.elapsed();
                            let busy = idle(&mut a, start, time);
                            let most = pace(&format!("{effect:?} {action}"), &beats.join().unwrap(), made, busy);
                            let old = longest.entry((format!("{effect:?}"), action)).or_insert(most);
                            *old = old.min(most);
                        }
                    }
                }
                let calm = longest.iter().filter(|(k, _)| k.0 == "None").map(|(_, ms)| *ms).fold(0.0, f32::max);
                faults.extend(longest.iter().filter(|(_, ms)| **ms > calm + 25.0).map(|(k, ms)| format!("{k:?}: everything stands still for {ms} ms, without effects for {calm} ms")));
            }
            match process {
                Some(p) => drop(TerminateProcess(p, 0)),
                None => PostMessageW(Some(hwnd(h)), WM_APP, Default::default(), Default::default()).unwrap(),
            }
        }
        a.end_effects();
        assert!(faults.is_empty(), "{faults:#?}");
    })
    .join()
    .unwrap();
}
fn act(a: &mut App, h: isize, action: &str, full: bool) {
    match action {
        "minimise" => a.put_away(h),
        "restore" => a.bring(h),
        "close" => {
            // Close to the tray, so the very same window can open again (as the preloaded file manager does).
            a.closes(h);
            let _ = unsafe { ShowWindow(hwnd(h), SW_HIDE) };
            a.windows();
            a.fx.recent.clear();
        }
        _ => {
            let _ = unsafe { ShowWindowAsync(hwnd(h), if full { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE }) };
            let t = Instant::now();
            while !wins::stands(h) && t.elapsed() < Duration::from_secs(1) {
                std::thread::yield_now();
            }
            a.opened(h, false);
        }
    }
}

/// What is wrong with an opening, if anything. `with` is how it looks when the window is there and nothing moves.
fn opening_fault(effect: WindowEffect, frames: &[Frame], with: &Frame, w: usize, inside: Rect) -> Option<String> {
    let Some(last) = frames.last() else { return Some("no frames".into()) };
    if !last.shown || apart(&last.px, &with.px, w, inside) > 2.0 {
        return Some("it does not look as it should in the end".into());
    }
    let first = frames.iter().position(|f| f.shown)?;
    if effect == WindowEffect::None {
        return (frames.iter().any(|f| f.flying > 0)).then(|| "something plays".into());
    }
    let seen = frames.iter().filter(|f| f.lit > with.lit + 200).count();
    if seen < 3 {
        return Some(format!("no effect to see: {seen} frames"));
    }
    // How much of what is behind the window is hidden in its middle, by the window or by ours.
    let there = |f: &Frame| 1.0 - (1.0 - (f.own >> 24) as f32 / 255.0) * (1.0 - f.alpha as f32 / 255.0);
    let (end, mut most) = (there(with), 0f32);
    for f in frames {
        most = most.max(there(f));
        if most.min(end) - there(f) > 0.15 {
            return Some(format!("a hole after {:.0} ms: {:.2} there, and it was {most:.2}", f.ms, there(f)));
        }
    }
    // Ours may only lie over a window that could be seen already as long as it lets the window through.
    let (mut clear, mut before) = (false, 255);
    for f in frames[first..].iter().filter(|f| f.alpha > 1) {
        let own = f.own >> 24;
        clear |= own < 140;
        if clear && own > 140 || own > before + 26 && own > 140 {
            return Some(format!("covered again after {:.0} ms: {:08x}", f.ms, f.own));
        }
        before = own;
    }
    frames[first..].windows(2).filter(|f| f[0].alpha == f[1].alpha && f[1].ms - f[0].ms < 40.0).find_map(|f| {
        let d = apart(&f[0].px, &f[1].px, w, inside);
        (d > 60.0).then(|| format!("it jumps by {d:.0} after {:.0} ms", f[1].ms))
    })
}

const OPENINGS: [(&str, &str, u64); 8] = [
    ("instant", "plain", 0),
    ("fast", "plain", 100),
    ("slow", "plain", 900),
    ("maximised", "full", 0),
    ("maximised later", "full", 900),
    ("clear", "clear", 0),
    ("clear later", "clear", 900),
    ("unasked", "plain", 0),
];

/// Every opening shows its effect, and none covers a window that could be seen. FILM_EFFECT, FILM_SCREEN and FILM_OUT as above,
/// FILM_ROUNDS counts each of them (3), FILM_CASE takes one. With FILM_FILES, the path of the file manager, its own windows open instead.
#[test]
#[ignore = "needs SMOOTH_HOME to be an empty folder, and to run alone"]
fn every_opening_is_seen_on_a_private_desktop() {
    let home = std::path::PathBuf::from(std::env::var_os("SMOOTH_HOME").expect("SMOOTH_HOME"));
    assert!(!home.join("config.toml").exists(), "somebody lives there");
    let var = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    let (out, only, case, files) = (var("FILM_OUT").map(std::path::PathBuf::from), var("FILM_EFFECT"), var("FILM_CASE"), var("FILM_FILES"));
    let (screens, rounds) = (var("FILM_SCREEN").map_or(1, |s| s.parse().unwrap()), var("FILM_ROUNDS").map_or(3, |s| s.parse::<usize>().unwrap()));
    let mut cfg = smooth_core::config::Config::default();
    (cfg.general.welcomed, cfg.general.updates, cfg.home.notifications, cfg.feeds.clipboard) = (true, false, false, false);
    cfg.save(&home.join("config.toml")).unwrap();
    std::thread::spawn(move || unsafe {
        let name = format!("ShelliteOpen-{}", std::process::id());
        let desk = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        SetThreadDesktop(desk).unwrap();
        RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
        let _queue =
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap();
        let mut a = App::new(Run { trial: true, hands_off: true, screens }).unwrap();
        let m = a.screens[0].m.clone();
        println!("screen {}x{} at {},{}", m.w, m.h, m.x, m.y);
        let (w, t) = (m.w as usize / SMALLER, m.h as usize / SMALLER);
        let small = |h: isize| {
            let at = wins::seen(h).unwrap().1.offset(-m.x as f32, -m.y as f32).scale(1.0 / SMALLER as f32);
            let (x, y) = (at.x.ceil().max(0.0) + 2.0, at.y.ceil().max(0.0) + 2.0);
            rect(x, y, (at.w - 5.0).min(w as f32 - x), (at.h - 5.0).min(t as f32 - y))
        };
        let effects: Vec<WindowEffect> = WindowEffect::ALL.iter().copied().filter(|e| only.as_ref().is_none_or(|o| *o == format!("{e:?}"))).collect();
        assert!(!effects.is_empty() && rounds > 0);
        assert!(case.as_ref().is_none_or(|c| OPENINGS.iter().any(|o| o.0 == c)));
        let mut faults = vec![];
        let mut note = |what: &str, frames: &[Frame], wrong: Option<String>| {
            if let Some(out) = &out {
                std::fs::create_dir_all(out).unwrap();
                sheet(&out.join(format!("{}.png", what.replace(' ', "-"))), &frames.iter().collect::<Vec<_>>(), w, t);
                for f in frames {
                    println!("  {:6.1} shown {} alpha {} playing {} middle {:08x} ours {:08x} lit {}", f.ms, f.shown as u8, f.alpha, f.flying, f.middle, f.own, f.lit);
                }
            }
            if let Some(e) = wrong {
                println!("  {what}: {e}");
                faults.push(format!("{what}: {e}"));
            }
        };
        if let Some(files) = &files {
            let folder = home.join("folder");
            std::fs::create_dir_all(&folder).unwrap();
            (0..20).for_each(|i| std::fs::write(folder.join(format!("file {i}.txt")), "x").unwrap());
            for ahead in [false, true] {
                for &effect in &effects {
                    a.set(|c| c.look.window_effect = effect);
                    a.motion.reduced = false;
                    a.listen_for_windows();
                    let (mut open, mut whole) = (vec![], vec![]);
                    for round in 0..rounds {
                        let what = format!("{effect:?} files{} {round}", if ahead { " ahead" } else { "" });
                        let mut all = vec![];
                        let mut stage = Stage::new(a.screens[0].show, 0, &m);
                        if ahead {
                            all.push(run(files, "--ahead", &name));
                            let t = Instant::now();
                            while FindWindowW(w!("ShelliteFilesAhead"), None).is_err() {
                                assert!(t.elapsed() < Duration::from_secs(10), "nothing waits");
                                std::thread::sleep(5 * MS);
                            }
                            std::thread::sleep(600 * MS);
                        }
                        a.windows();
                        let t = Instant::now();
                        all.push(run(files, &format!("\"{}\"", folder.display()), &name));
                        // It can be used from the moment it is no longer cloaked.
                        let h = loop {
                            assert!(t.elapsed() < Duration::from_secs(10), "no window");
                            pump();
                            hear(&mut a);
                            let mut cloak = 0u32;
                            if let Some(h) = FindWindowW(w!("RustExplorer"), None).ok().filter(|h| wins::stands(id(*h))) {
                                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4);
                                if cloak == 0 {
                                    break id(h);
                                }
                            }
                            std::thread::sleep(Duration::from_micros(200));
                        };
                        open.push(t.elapsed().as_secs_f32() * 1000.0);
                        a.opened(h, true);
                        pump();
                        hear(&mut a);
                        let asked = smooth_platform::arrive::waits(h);
                        println!("uncloaked {h} after {:?} asks={asked} rect={:?} playing={}", t.elapsed(), wins::seen(h), a.screens[0].playing());
                        if effect != WindowEffect::None && effect != WindowEffect::Halo {
                            let c = wins::seen(h).unwrap().1;
                            assert!(!asked || wins::at(c.cx() as i32, c.cy() as i32) == h, "clicks go to the window below");
                            assert!(asked, "{what}: seen before its picture");
                        }
                        stage.aim(a.screens[0].show, h, &m);
                        let mut frames = vec![];
                        film(&mut a, h, &stage, 1.1, &mut frames, Instant::now());
                        assert!(!smooth_platform::arrive::waits(h), "{what}: nobody can see it");
                        std::thread::sleep(100 * MS);
                        whole.push(frames.iter().find(|f| f.alpha > 1).map_or(0.0, |f| f.ms));
                        let with = shoot(&a, h, &stage, Instant::now());
                        let wrong = opening_fault(effect, &frames, &with, w, small(h));
                        note(&what, &frames, wrong);
                        drop(stage);
                        drop(all);
                        a.windows();
                    }
                    let middle = |v: &mut Vec<f32>| {
                        v.sort_by(f32::total_cmp);
                        v[v.len() / 2]
                    };
                    println!("files ahead={ahead} {effect:?}: open after {:.1} ms, and opaque {:.0} ms later", middle(&mut open), middle(&mut whole));
                }
            }
        }
        if let Some(files) = &files {
            // A shell that does not answer. The window is seen all the same.
            a.set(|c| c.look.window_effect = WindowEffect::Flight);
            a.motion.reduced = false;
            a.listen_for_windows();
            let p = run(files, &format!("\"{}\"", home.join("folder").display()), &name);
            let (t, mut asked) = (Instant::now(), None);
            loop {
                assert!(t.elapsed() < Duration::from_secs(10), "it stays clear");
                pump();
                while crate::win::next().is_some() {}
                let h = FindWindowW(w!("RustExplorer"), None).map_or(0, id);
                match (smooth_platform::arrive::waits(h) && wins::stands(h), asked) {
                    (true, None) => asked = Some(Instant::now()),
                    (false, Some(at)) => {
                        println!("without an answer it is opaque after {:.0} ms", at.elapsed().as_secs_f32() * 1000.0);
                        assert!(at.elapsed() < Duration::from_secs(1));
                        break;
                    }
                    _ => std::thread::sleep(MS),
                }
            }
            drop(p);
        }
        for (case, kind, late) in OPENINGS.into_iter().filter(|o| files.is_none() && case.as_ref().is_none_or(|c| *c == o.0)) {
            let (h, _) = start(kind, desk, &name, &m);
            for &effect in &effects {
                a.set(|c| c.look.window_effect = effect);
                a.motion.reduced = false;
                let (mut seen, mut took) = (0, 0f32);
                for round in 0..rounds {
                    a.windows();
                    std::thread::sleep(60 * MS);
                    let stage = Stage::new(a.screens[0].show, h, &m);
                    std::thread::sleep(60 * MS);
                    let (with, inside) = (shoot(&a, h, &stage, Instant::now()), small(h));
                    let _ = ShowWindow(hwnd(h), SW_HIDE);
                    a.windows();
                    a.fx.recent.clear();
                    std::thread::sleep(60 * MS);
                    let (start, mut frames) = (Instant::now(), vec![]);
                    if case != "unasked" {
                        a.launching("app", true, None);
                    }
                    film(&mut a, h, &stage, late as f32 / 1000.0, &mut frames, start);
                    let t = Instant::now();
                    act(&mut a, h, "open", kind == "full");
                    took = took.max(t.elapsed().as_secs_f32() * 1000.0);
                    film(&mut a, h, &stage, late as f32 / 1000.0 + 1.0, &mut frames, start);
                    let wrong = opening_fault(effect, &frames, &with, w, inside);
                    seen += wrong.is_none() as usize;
                    note(&format!("{effect:?} {case} {round}"), &frames, wrong);
                }
                println!("{case} {effect:?}: {seen} of {rounds} as they should be, the shell busy for {took:.1} ms at most");
            }
            PostMessageW(Some(hwnd(h)), WM_APP, Default::default(), Default::default()).unwrap();
        }
        // Two in a row: each has an effect of its own.
        if files.is_none() && case.is_none() {
            let two = [start("plain", desk, &name, &m).0, start("clear", desk, &name, &m).0];
            for &effect in effects.iter().filter(|e| **e != WindowEffect::None) {
                a.set(|c| c.look.window_effect = effect);
                a.motion.reduced = false;
                for round in 0..rounds {
                    a.windows();
                    let stage = Stage::new(a.screens[0].show, two[1], &m);
                    std::thread::sleep(60 * MS);
                    let (with, inside) = (shoot(&a, two[1], &stage, Instant::now()), small(two[1]));
                    for h in two {
                        let _ = ShowWindow(hwnd(h), SW_HIDE);
                    }
                    a.windows();
                    a.fx.recent.clear();
                    std::thread::sleep(60 * MS);
                    let (start, mut frames) = (Instant::now(), vec![]);
                    act(&mut a, two[0], "open", false);
                    let one = a.screens[0].playing();
                    film(&mut a, two[1], &stage, 0.12, &mut vec![], start);
                    act(&mut a, two[1], "open", false);
                    let both = a.screens[0].playing();
                    film(&mut a, two[1], &stage, 1.3, &mut frames, start);
                    let wrong = (one != 1 || both != 2).then(|| format!("{one} and {both} play")).or_else(|| opening_fault(effect, &frames, &with, w, inside));
                    note(&format!("{effect:?} two {round}"), &frames, wrong);
                }
                println!("two in a row {effect:?}: {rounds} rounds");
            }
            for h in two {
                PostMessageW(Some(hwnd(h)), WM_APP, Default::default(), Default::default()).unwrap();
            }
        }
        a.end_effects();
        assert!(faults.is_empty(), "{faults:#?}");
    })
    .join()
    .unwrap();
}
windows::core::link!("kernel32.dll" "system" fn CreateJobObjectW(sa: *const u8, name: PCWSTR) -> HANDLE);
windows::core::link!("kernel32.dll" "system" fn SetInformationJobObject(job: HANDLE, class: i32, info: *const core::ffi::c_void, n: u32) -> BOOL);
windows::core::link!("kernel32.dll" "system" fn AssignProcessToJobObject(job: HANDLE, p: HANDLE) -> BOOL);

/// Include any new spare the file manager starts, even if a check fails halfway through.
struct Trial(HANDLE, HANDLE);
impl Drop for Trial {
    fn drop(&mut self) {
        unsafe {
            let _ = (CloseHandle(self.0), WaitForSingleObject(self.1, 3000), CloseHandle(self.1));
        }
    }
}
unsafe fn run(exe: &str, args: &str, desk: &str) -> Trial {
    unsafe {
        let mut line: Vec<u16> = format!("\"{exe}\" {args}\0").encode_utf16().collect();
        let mut to: Vec<u16> = format!("WinSta0\\{desk}\0").encode_utf16().collect();
        let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(to.as_mut_ptr()), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        let job = CreateJobObjectW(std::ptr::null(), PCWSTR::null());
        // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, as in measure_desktop.
        let mut limit = [0u32; 36];
        limit[4] = 0x2000;
        SetInformationJobObject(job, 9, limit.as_ptr() as _, size_of_val(&limit) as u32).unwrap();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_SUSPENDED, None, None, &si, &mut pi).unwrap();
        let trial = Trial(job, pi.hProcess);
        if !AssignProcessToJobObject(job, pi.hProcess).as_bool() {
            let _ = (TerminateProcess(pi.hProcess, 1), CloseHandle(pi.hThread));
            panic!("could not contain the file manager");
        }
        ResumeThread(pi.hThread);
        let _ = CloseHandle(pi.hThread);
        trial
    }
}
