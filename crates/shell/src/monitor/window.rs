use super::*;
use crate::ui::glyph::{Animations, CloseHighlight};
use crate::{uia, win};
use smooth_compose::{Backdrop, Gfx, Glass, GlassStyle, Shape};
use smooth_core::config::{self, Config, MotionSpeed, MotionStyle, Theme};
use smooth_core::edit::Move;
use smooth_core::rect;
use smooth_motion::{Motion, Speed, Style};
use smooth_platform::clipboard;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::{Composition::ICompositorDesktopInterop, *};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TASK_ICON: PCWSTR = PCWSTR(2 as _);

pub fn handle() -> Option<isize> {
    unsafe { FindWindowW(CLASS, None).ok().map(util::id) }
}

pub fn logo() -> Option<smooth_platform::image::Pixels> {
    unsafe {
        let hi = GetModuleHandleW(None).ok()?;
        let icon = LoadImageW(Some(hi.into()), TASK_ICON, IMAGE_ICON, 64, 64, LR_SHARED).ok()?;
        smooth_platform::image::from_hicon(HICON(icon.0))
    }
}

const CLASS: PCWSTR = w!("ShelliteTaskManager");
const RESIZE: u32 = WM_APP + 137;
const READY: u32 = WM_APP + 138;
const LEAVE: u32 = 0x2a3;
const TIMER: usize = 1;
const GLYPH_TIMER: usize = 2;
fn scale(h: HWND) -> f32 {
    unsafe { GetDpiForWindow(h).max(96) as f32 / 96. }
}
fn point(l: LPARAM) -> (i32, i32) {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_GETOBJECT => {
                if let Some(v) = uia::answer(h, w, l) {
                    return v;
                }
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_NCCALCSIZE => return LRESULT(0),
            WM_GETMINMAXINFO => {
                let info = &mut *(l.0 as *mut MINMAXINFO);
                let k = scale(h);
                info.ptMinTrackSize = POINT { x: (smooth_core::monitor::MIN_WIDTH * k).ceil() as i32, y: (smooth_core::monitor::MIN_HEIGHT * k).ceil() as i32 };
                let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool() {
                    let r = m.rcWork;
                    info.ptMaxPosition = POINT { x: r.left - m.rcMonitor.left, y: r.top - m.rcMonitor.top };
                    info.ptMaxSize = POINT { x: r.right - r.left, y: r.bottom - r.top };
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let mut r = RECT::default();
                let _ = GetWindowRect(h, &mut r);
                let (x, y) = point(l);
                let k = scale(h);
                let b = if IsZoomed(h).as_bool() { 0 } else { (7. * k) as i32 };
                if b > 0 && (r.right - x).max(r.bottom - y) <= (21. * k) as i32 {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
                let hit = match (x - r.left < b, r.right - x <= b, y - r.top < b, r.bottom - y <= b) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, _, _, _) => HTLEFT,
                    (_, true, _, _) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ if y - r.top < (smooth_core::monitor::Layout::title_height((r.bottom - r.top) as f32 / k) * k) as i32 && r.right - x > (180. * k) as i32 => HTCAPTION,
                    _ => HTCLIENT,
                };
                return LRESULT(hit as isize);
            }
            WM_ENTERSIZEMOVE => SIZING.set(true),
            WM_EXITSIZEMOVE => {
                SIZING.set(false);
                // The nested loop can also have consumed a worker notification.
                let _ = PostMessageW(Some(h), READY, WPARAM(0), LPARAM(0));
                let _ = PostMessageW(Some(h), RESIZE, WPARAM(0), LPARAM(0));
            }
            WM_SIZE if SIZING.get() => {
                if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() {
                    FRAME.with(|cell| {
                        // A synchronous message from composition must not re-enter paint.
                        if let Ok(mut slot) = cell.try_borrow_mut() {
                            if let Some(frame) = slot.as_mut() {
                                // The final RESIZE retries a transient device failure.
                                let _ = frame.paint(h);
                            }
                        }
                    });
                }
            }
            WM_MOVE if SIZING.get() => uia::move_task_window(util::id(h), point(l)),
            WM_SIZE | WM_SHOWWINDOW | WM_MOVE => {
                let _ = PostMessageW(Some(h), RESIZE, WPARAM(0), LPARAM(0));
            }
            WM_ERASEBKGND => return LRESULT(1),
            _ => {}
        }
        DefWindowProcW(h, msg, w, l)
    }
}

struct Request {
    list: bool,
    icons: Vec<String>,
}
struct Reply {
    sample: Sample,
    icons: Vec<(String, Option<smooth_platform::image::Pixels>)>,
    time: Instant,
}
struct Worker {
    tx: SyncSender<Request>,
    rx: Receiver<Reply>,
    busy: bool,
}

impl Worker {
    fn new(handle: isize) -> Self {
        let (tx, requests) = sync_channel::<Request>(1);
        let (results, rx) = sync_channel(1);
        util::thread("process samples", move || {
            let mut monitor = monitor::Monitor::default();
            while let Ok(req) = requests.recv() {
                let time = Instant::now();
                let sample = monitor.sample(req.list);
                let icons = req
                    .icons
                    .into_iter()
                    .map(|path| {
                        let icon = smooth_platform::apps::icon(&path, 40);
                        (path, icon)
                    })
                    .collect();
                if results.send(Reply { sample, icons, time }).is_err() {
                    break;
                }
                unsafe {
                    let _ = PostMessageW(Some(util::hwnd(handle)), READY, WPARAM(0), LPARAM(0));
                }
            }
        });
        Self { tx, rx, busy: false }
    }
    fn request(&mut self, m: &Manager) {
        if self.busy || m.paused || m.selection.is_some() {
            return;
        }
        let mut icons = vec![];
        for r in m.rows.iter().skip(m.offset).take(m.page) {
            if !r.exe.is_empty() && !m.icons.contains_key(&r.exe) && !icons.contains(&r.exe) {
                icons.push(r.exe.clone());
                if icons.len() == 12 {
                    break;
                }
            }
        }
        self.busy = self.tx.try_send(Request { list: m.tab != Tab::Performance, icons }).is_ok();
    }
    fn receive(&mut self, m: &mut Manager, visible: bool) -> bool {
        let Ok(r) = self.rx.try_recv() else { return false };
        self.busy = false;
        if !visible || m.paused || m.selection.is_some() {
            return false;
        }
        if m.icons.len() + r.icons.len() > 128 {
            let visible: std::collections::HashSet<_> = m.rows.iter().skip(m.offset).take(m.page).map(|r| &r.exe).collect();
            m.icons.retain(|key, _| visible.contains(key));
        }
        for (path, icon) in r.icons {
            m.icons.insert(path, icon.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
        }
        m.accept(r.sample, r.time);
        true
    }
}

impl Manager {
    fn key(&mut self, h: HWND, key: VIRTUAL_KEY) -> Option<Action> {
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        match key {
            VK_ESCAPE if self.selection.is_some() => return Some(Action::Back),
            VK_ESCAPE if self.focus == Some(Action::Search) => {
                self.focus = None;
                return None;
            }
            VK_TAB => {
                self.cycle(shift);
                return None;
            }
            VK_RETURN | VK_SPACE if self.focus != Some(Action::Search) => return self.focus,
            _ if self.selection.is_some() => return None,
            VK_F if ctrl && self.tab != Tab::Performance => {
                self.search.select_all();
                return Some(Action::Search);
            }
            VK_F5 => return Some(Action::Pause),
            _ => {}
        }
        if self.focus == Some(Action::Search) {
            let mut edit = |m| self.search.go(m, shift);
            match key {
                VK_LEFT => edit(if ctrl { Move::WordLeft } else { Move::Left }),
                VK_RIGHT => edit(if ctrl { Move::WordRight } else { Move::Right }),
                VK_HOME => edit(Move::Start),
                VK_END => edit(Move::End),
                VK_BACK => self.search.delete(if ctrl { Move::WordLeft } else { Move::Left }),
                VK_DELETE => self.search.delete(if ctrl { Move::WordRight } else { Move::Right }),
                VK_A if ctrl => self.search.select_all(),
                VK_V if ctrl => {
                    let room = 128usize.saturating_sub(self.search.len() - self.search.selected().chars().count());
                    if let Some(s) = clipboard::paste_text(util::id(h), room) {
                        self.search.insert(&s)
                    }
                }
                VK_RETURN | VK_DOWN => self.focus = self.rows.first().map(|row| Action::Details(row.id)),
                _ => return None,
            }
            self.offset = 0;
            self.rebuild();
        } else if matches!(key, VK_DOWN | VK_UP | VK_HOME | VK_END | VK_NEXT | VK_PRIOR) && !self.rows.is_empty() {
            let index = self.rows.iter().position(|row| self.focus == Some(Action::Details(row.id)));
            let current = index.unwrap_or(self.offset);
            let last = self.rows.len() - 1;
            let target = match key {
                VK_HOME => 0,
                VK_END => last,
                VK_NEXT => current + self.page,
                VK_PRIOR => current.saturating_sub(self.page),
                VK_DOWN if index.is_some() => current + 1,
                VK_UP => current.saturating_sub(1),
                _ => current,
            }
            .min(last);
            self.offset = self.offset.clamp((target + 1).saturating_sub(self.page), target);
            self.focus = Some(Action::Details(self.rows[target].id));
        }
        None
    }

    fn perform_window(&mut self, h: HWND, a: Action) {
        unsafe {
            match a {
                Action::Minimise => {
                    let _ = ShowWindow(h, SW_MINIMIZE);
                }
                Action::Maximise => {
                    let _ = ShowWindow(h, if self.maximised { SW_RESTORE } else { SW_MAXIMIZE });
                }
                Action::Close => {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ => self.perform(a),
            }
        }
    }

    fn publish(&self, h: HWND, r: RECT, k: f32) {
        uia::task_window(
            util::id(h),
            (r.left, r.top),
            self.spots.iter().map(|s| (s.id, s.rect.scale(k), s.label.clone(), (s.action == Action::Search).then(|| self.search.text.clone()), self.focus == Some(s.action))),
        );
    }
}

// Windows runs its own message loop between WM_ENTERSIZEMOVE and
// WM_EXITSIZEMOVE. It must be able to paint the *current* client area even
// while our DispatchMessageW has not returned. One manager per UI thread.
thread_local! {
    static FRAME: std::cell::RefCell<Option<Frame>> = const { std::cell::RefCell::new(None) };
    static SIZING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct Frame {
    manager: Manager,
    gfx: Rc<Gfx>,
    glass: Glass,
    layer: smooth_compose::Layer,
    icons: Animations,
    close: CloseHighlight<Action>,
    motion: Motion,
    animations: bool,
    glyph_ticking: bool,
}

impl Frame {
    fn paint(&mut self, h: HWND) -> Result<()> {
        let Self { manager: m, gfx, glass, layer, icons, close, motion, animations, glyph_ticking } = self;
        let animated_icons = *animations && !motion.reduced;
        let k = scale(h);
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(h, &mut r)?;
            let (w, b) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
            m.maximised = IsZoomed(h).as_bool();
            let shape = Shape { rect: rect(0., 0., w, b), radius: if m.maximised { 0. } else { 23. * k } };
            if glass.target().rect != shape.rect || glass.target().radius != shape.radius {
                glass.resize_overlay(w, b)?;
                glass.move_to(shape, None)?;
            }
            if let Err(e) = layer.paint(w / k, b / k, k, |p| m.draw(p, animated_icons.then_some(&*icons))) {
                if !gfx.recover() {
                    return Err(e);
                }
                layer.paint(w / k, b / k, k, |p| m.draw(p, animated_icons.then_some(&*icons)))?;
            }
            if m.hover.is_some_and(|a| !m.spots.iter().any(|s| s.action == a)) {
                m.hover = None;
            }
            icons.reconcile(&glass.content, &m.glyphs)?;
            let hot_glyph = if animated_icons {
                m.hover.filter(|a| !a.is_close()).and_then(|a| m.spots.iter().find(|s| s.action == a)).and_then(|s| m.glyphs.iter().copied().find(|g| s.rect.contains(g.r.cx(), g.r.cy())))
            } else {
                None
            };
            if icons.enter(gfx, &glass.content, k, *motion, hot_glyph)? {
                layer.paint(w / k, b / k, k, |p| m.draw(p, animated_icons.then_some(&*icons)))?;
                icons.reconcile(&glass.content, &m.glyphs)?;
            }
            let close_spot = m.hover.filter(|a| a.is_close()).and_then(|a| m.spots.iter().find(|s| s.action == a)).map(|s| (s.action, s.rect));
            close.show(gfx, &glass.content, k, *motion, *animations, close_spot)?;
            if let Some((a, _)) = close_spot {
                close.press(k, a, m.pressed == Some(a))?;
            }
            if let Some(deadline) = icons.deadline() {
                let ms = deadline.saturating_duration_since(Instant::now()).as_millis().clamp(1, 5000) as u32;
                SetTimer(Some(h), GLYPH_TIMER, ms, None);
                *glyph_ticking = true;
            } else if *glyph_ticking {
                let _ = KillTimer(Some(h), GLYPH_TIMER);
                *glyph_ticking = false;
            }
            m.publish(h, r, k);
        }
        Ok(())
    }
}

pub fn run() -> Result<()> {
    unsafe {
        if let Ok(existing) = FindWindowW(CLASS, None) {
            if IsIconic(existing).as_bool() {
                let _ = ShowWindowAsync(existing, SW_RESTORE);
            }
            wins::front(util::id(existing));
            return Ok(());
        }
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let cfg = Config::parse(&smooth_core::store::read(&crate::app::file("config.toml")).unwrap_or_default());
        let sys = util::system_look();
        smooth_core::i18n::set_language(smooth_core::i18n::resolve(&cfg.general.language, sys.language));
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = match cfg.look.accent.as_str() {
            "windows" => sys.accent.map(|v| smooth_core::color::readable(rgb(v))),
            v => Color::parse(v),
        }
        .unwrap_or(rgb(0x9586ff));
        let motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        let mut manager = Manager::new(dark, accent, cfg.look.tint);
        if let Some(c) = util::contrast() {
            manager.palette = Palette::contrast(c.map(rgb));
        }
        let hi = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: hi.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(Some(hi.into()), TASK_ICON).unwrap_or_default(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread());
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).ok()?;
        let (mut dpi, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        let k = dpi as f32 / 96.;
        let r = info.rcWork;
        let width = (900. * k) as i32;
        let height = (710. * k) as i32;
        let (width, height) = (width.min(r.right - r.left - 16), height.min(r.bottom - r.top - 16));
        let h = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW,
            CLASS,
            &HSTRING::from(tr("Task Manager")),
            WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
            (r.left + r.right - width) / 2,
            (r.top + r.bottom - height) / 2,
            width,
            height,
            None,
            None,
            Some(hi.into()),
            None,
        )?;
        let live = !manager.palette.edges && sys.transparency && cfg.look.glass == config::Glass::Live;
        let on = BOOL(1);
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
        let gfx = Gfx::for_single_window()?;
        gfx.shared.set_locale(smooth_core::i18n::tag());
        if !cfg.look.font.is_empty() && gfx.shared.has_family(&cfg.look.font) {
            gfx.shared.set_family(&cfg.look.font)
        }
        let target = gfx.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(h, false)?;
        let glass = Glass::new(&gfx, (width as f32, height as f32))?;
        let style = GlassStyle::new(&gfx, if live { Backdrop::Live } else { Backdrop::Solid }, k, 0.)?;
        glass.style(&style, &manager.palette)?;
        target.SetRoot(&glass.root)?;
        let layer = gfx.layer()?;
        glass.content.Children()?.InsertAtTop(&layer.visual)?;
        glass.show()?;
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        let frame = Frame { manager, gfx, glass, layer, icons: Animations::default(), close: CloseHighlight::default(), motion, animations: cfg.look.animated_icons, glyph_ticking: false };
        FRAME.set(Some(frame));
        let result = FRAME.with(|cell| pump(h, cell, &style));
        FRAME.set(None);
        uia::forget(util::id(h));
        result
    }
}

fn pump(h: HWND, cell: &std::cell::RefCell<Option<Frame>>, style: &GlassStyle) -> Result<()> {
    unsafe {
        let mut worker = Worker::new(util::id(h));
        let mut ticking = false;
        let mut was_visible = false;
        let mut msg = MSG::default();
        loop {
            let got = GetMessageW(&mut msg, None, 0, 0).0;
            if got <= 0 {
                break;
            }
            let mut slot = cell.borrow_mut();
            let Frame { manager: m, icons, close, glass, glyph_ticking, .. } = slot.as_mut().unwrap();
            let mut dirty = false;
            let mut action = None;
            let visible = IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool();
            let k = scale(h);
            let (x, y) = point(msg.lParam);
            let hit = || m.hit(x as f32 / k, y as f32 / k);
            match msg.message {
                RESIZE if msg.hwnd == h => dirty = true,
                READY if msg.hwnd == h => dirty = worker.receive(m, visible),
                WM_TIMER if msg.hwnd == h && msg.wParam.0 == TIMER => {
                    if visible {
                        worker.request(m)
                    }
                }
                WM_TIMER if msg.hwnd == h && msg.wParam.0 == GLYPH_TIMER => {
                    let _ = KillTimer(Some(h), GLYPH_TIMER);
                    *glyph_ticking = false;
                    dirty = icons.finish(&glass.content, Instant::now());
                }
                WM_MOUSEMOVE if msg.hwnd == h => {
                    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, ..Default::default() };
                    let _ = TrackMouseEvent(&mut track);
                    let hover = hit();
                    dirty = m.hover != hover;
                    m.hover = hover;
                    if let Some(a) = m.pressed.filter(|a| a.is_close()) {
                        close.press(k, a, hover == Some(a))?;
                    }
                }
                LEAVE if msg.hwnd == h => dirty = m.hover.take().is_some(),
                WM_LBUTTONDOWN if msg.hwnd == h => {
                    let _ = SetCapture(h);
                    m.pressed = hit();
                    if m.pressed.is_some() && m.pressed == m.hover {
                        icons.restart_hot();
                        dirty = true;
                    }
                    if let Some(a) = m.pressed.filter(|a| a.is_close()) {
                        close.press(k, a, true)?;
                    }
                }
                WM_LBUTTONUP if msg.hwnd == h => {
                    let _ = ReleaseCapture();
                    let up = hit();
                    if let Some(a) = m.pressed.filter(|a| a.is_close()) {
                        close.press(k, a, false)?;
                    }
                    if m.pressed.take() == up {
                        action = up;
                    }
                }
                WM_MOUSEWHEEL if msg.hwnd == h => {
                    m.scroll(-3 * ((msg.wParam.0 >> 16) as i16).signum() as isize);
                    dirty = true;
                }
                WM_KEYDOWN if msg.hwnd == h => {
                    let key = VIRTUAL_KEY(msg.wParam.0 as u16);
                    if key == VK_RETURN && msg.lParam.0 & (1 << 30) != 0 {
                        continue;
                    }
                    action = m.key(h, key);
                    if action.is_none() {
                        let _ = TranslateMessage(&msg);
                    }
                    dirty = true;
                }
                WM_CHAR if msg.hwnd == h => {
                    if m.focus == Some(Action::Search) && (m.search.len() < 128 || m.search.anchor != m.search.caret) {
                        if let Some(ch) = char::from_u32(msg.wParam.0 as u32).filter(|c| !c.is_control()) {
                            m.search.insert(&ch.to_string());
                            m.offset = 0;
                            m.rebuild();
                            dirty = true;
                        }
                    }
                }
                _ => {
                    drop(slot);
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    slot = cell.borrow_mut();
                }
            }
            let frame = slot.as_mut().unwrap();
            let Frame { manager: m, glass, close, gfx, motion, animations, glyph_ticking, .. } = frame;
            while let Some(event) = win::next() {
                if let win::Ev::Ask(_, id, ask) = event {
                    if let Some(spot) = m.spots.iter().find(|s| s.id == id) {
                        match ask {
                            uia::Ask::Press => action = Some(spot.action),
                            uia::Ask::Focus => m.focus = Some(spot.action),
                            uia::Ask::Text(t) if spot.action == Action::Search => {
                                m.search.set(&t.chars().take(128).collect::<String>());
                                m.offset = 0;
                                m.rebuild();
                            }
                            _ => {}
                        }
                        dirty = true;
                    }
                }
            }
            if let Some(a) = action {
                m.perform_window(h, a);
                if a == Action::Theme {
                    glass.style(style, &m.palette)?
                }
                dirty = true;
            }
            let visible = IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool();
            // Trim once on hide, including when sampling was already paused.
            if was_visible && !visible {
                gfx.trim();
            }
            was_visible = visible;
            if !visible {
                if *glyph_ticking {
                    let _ = KillTimer(Some(h), GLYPH_TIMER);
                    *glyph_ticking = false;
                }
                m.hover = None;
                close.show(gfx, &glass.content, k, *motion, *animations, None)?;
            }
            let active = visible && !m.paused && m.selection.is_none();
            if active != ticking {
                if active {
                    SetTimer(Some(h), TIMER, 1000, None);
                    worker.request(m);
                } else {
                    let _ = KillTimer(Some(h), TIMER);
                }
                ticking = active;
            }
            if !dirty || !visible {
                continue;
            }
            if msg.message == READY || msg.message == WM_MOUSEWHEEL {
                if let Some(Action::Details(id)) = m.hover {
                    // Track the position under the pointer, while the pressed
                    // target stays tied to its original PID and start time.
                    let index = m
                        .spots
                        .iter()
                        .filter_map(|s| match s.action {
                            Action::Details(row) => Some(row),
                            _ => None,
                        })
                        .position(|row| row == id);
                    m.hover = index.and_then(|i| m.rows.get(m.offset + i)).map(|row| Action::Details(row.id));
                }
            }
            frame.paint(h)?;
        }
        Ok(())
    }
}
