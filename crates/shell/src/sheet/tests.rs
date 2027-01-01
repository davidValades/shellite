use super::*;
use crate::app::{Run, Services};
use crate::jobs::{Link, Loader};
use crate::win::{Button, Ev};
use smooth_compose::Gfx;
use smooth_platform::util::{Monitor, SystemLook};
use std::sync::mpsc::channel;
use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_ALL;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;

fn monitors(scale: f32) -> Vec<Monitor> {
    vec![
        Monitor { id: 1, name: "Main".into(), x: 0, y: 0, w: 2560, h: 1440, scale: 1.0, primary: true },
        Monitor { id: 2, name: "Right".into(), x: 2560, y: -197, w: 1080, h: 1920, scale, primary: false },
        Monitor { id: 3, name: "Left".into(), x: -1440, y: -120, w: 1440, h: 1080, scale: 1.25, primary: false },
    ]
}

#[test]
fn the_same_screen_first_and_then_the_nearest() {
    let areas = [smooth_core::rect(0., 0., 1920., 1080.), smooth_core::rect(1920., 0., 1920., 1080.)];
    // The screens have changed places, so the nearest is the other one.
    let place = smooth_core::rect(2000., 100., 880., 620.);
    assert_eq!(same_or_near("Right", place, &["Right", "Left"], &areas), Some(0));
    assert_eq!(same_or_near("Gone", place, &["Right", "Left"], &areas), Some(1));
    assert_eq!(same_or_near("Gone", place, &[], &[]), None);
}

// Only the compositor and input windows. No system services, global shortcuts, clipboard or work area changes.
fn private(check: fn(&mut App)) {
    let home = std::path::PathBuf::from(std::env::var_os("SMOOTH_HOME").expect("use an empty SMOOTH_HOME"));
    assert!(smooth_platform::desktop::testing() && home.read_dir().unwrap().next().is_none());
    let desk = std::thread::spawn(move || unsafe {
        let name = HSTRING::from(format!("ShelliteSheet-{}", std::process::id()));
        let desk = CreateDesktopW(&name, None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        SetThreadDesktop(desk).unwrap();
        assert!(GetShellWindow().is_invalid());
        RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = CreateDispatcherQueueController(options).unwrap();
        win::register().unwrap();
        let host = win::host().unwrap();
        let (link, rx) = Link::new(host);
        let to = Services {
            audio: channel().0,
            media: channel().0,
            net: channel().0,
            notes: None,
            light: channel().0,
            power: channel().0,
            stats: channel().0,
            clips: channel().0,
            usb: channel().0,
            loader: Loader::new(&link),
        };
        let look = SystemLook { dark: true, transparency: false, animations: false, h24: true, language: "en", accent: None };
        let state = State::new(Default::default(), look);
        let run = Run { trial: true, hands_off: true, screens: 0 };
        let mut a = App::assemble(run, host, Gfx::new().unwrap(), state, link, rx, to);
        MADE_UP.set(Some(monitors(1.5)));
        a.rebuild();
        a.motion.reduced = true;
        a.settle_now();
        a.open(What::Settings(Page::General), Some(1), None);
        a.settle_now();
        check(&mut a);
        desk.0 as usize
    })
    .join()
    .unwrap();
    unsafe { CloseDesktop(HDESK(desk as _)).unwrap() };
}

#[test]
#[ignore = "run alone with SMOOTH_TEST and an empty SMOOTH_HOME"]
fn the_menu_scrolls_on_a_low_private_desktop() {
    use crate::state::{Field, Page};
    use crate::surface::Place;
    private(|a| {
        // 1080 lines at 225 %.
        MADE_UP.set(Some(vec![Monitor { id: 1, name: "Main".into(), x: 0, y: 0, w: 1920, h: 1080, scale: 2.25, primary: true }]));
        a.rebuild();
        a.close(false);
        a.settle_now();
        a.open(What::Settings(Page::System), Some(1), None);
        a.settle_now();
        let page = |a: &App| a.screens[0].surface(Slot::Sheet).unwrap().page.out.side.clone().expect("more lines than fit");
        let to = |a: &App, p: Page| {
            let f = a.screens[0].surface(Slot::Sheet).unwrap();
            f.page.out.spots.iter().position(|s| matches!(&s.act, Act::Open(What::Settings(x)) if *x == p)).unwrap()
        };
        let shown = |a: &App, i: usize| a.screens[0].surface(Slot::Sheet).unwrap().page.shown(i);
        // The open page is near the end, and it is there.
        assert!(page(a).top > 0 && shown(a, to(a, Page::System)) && !shown(a, to(a, Page::Display)));
        // What is not shown cannot be clicked by accident.
        let hidden = a.screens[0].spot(Slot::Sheet, Place::Chrome(to(a, Page::Display))).unwrap().1;
        let hit = a.screens[0].hit(&a.st, hidden.cx(), hidden.cy()).and_then(|h| h.1);
        assert_ne!(hit, Some(Place::Chrome(to(a, Page::Display))));
        // The keyboard and a screen reader go through all of them, and each is in view once it is reached.
        let side = page(a);
        for i in side.spots.clone().chain([side.spots.start]) {
            a.focus_on(0, Slot::Sheet, Place::Chrome(i));
            a.settle_now();
            assert!(shown(a, i) && a.focus.map(|f| f.2) == Some(Place::Chrome(i)), "{i}");
            let r = a.screens[0].spot(Slot::Sheet, Place::Chrome(i)).unwrap().1;
            assert_eq!(a.screens[0].hit(&a.st, r.cx(), r.cy()).and_then(|h| h.1), Some(Place::Chrome(i)));
        }
        assert_eq!(page(a).top, 0);
        // The wheel over the menu turns the menu.
        let (h, r) = (a.screens[0].input, a.screens[0].spot(Slot::Sheet, Place::Chrome(side.spots.start)).unwrap().1);
        let (x, y) = ((r.cx() * 2.25) as i32, (r.cy() * 2.25) as i32);
        a.input(Ev::Wheel(h, -120, x, y));
        a.settle_now();
        assert!(page(a).top > 0);
        a.input(Ev::Wheel(h, 1200, x, y));
        a.settle_now();
        assert_eq!(page(a).top, 0);
        // What is searched for begins with the best.
        a.input(Ev::Wheel(h, -1200, x, y));
        a.set_field(Some(Field::Pages));
        a.typed('e');
        a.settle_now();
        assert!(a.screens[0].surface(Slot::Sheet).unwrap().page.out.side.as_ref().is_none_or(|s| s.top == 0));
    });
}

fn position(a: &App) -> Rect {
    let s = a.screens.iter().find(|s| s.sheet().is_some()).unwrap();
    s.sheet().unwrap().offset(s.m.x as f32, s.m.y as f32)
}

fn accepts(input: isize, x: i32, y: i32) -> bool {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let h = smooth_platform::util::hwnd(input);
    unsafe {
        let mut r = Default::default();
        GetWindowRect(h, &mut r).unwrap();
        let region = CreateRectRgn(0, 0, 0, 0);
        GetWindowRgn(h, region);
        let hit = PtInRegion(region, x - r.left, y - r.top).as_bool();
        let _ = DeleteObject(region.into());
        hit && x >= r.left && x < r.right && y >= r.top && y < r.bottom
    }
}

fn press(a: &mut App, n: usize, x: i32, y: i32) -> isize {
    let h = a.screens[n].input;
    a.input(Ev::Press(h, Button::Left, x, y));
    assert!(matches!(a.grab, Grab::Sheet(..)) && win::captured());
    h
}

#[test]
#[ignore = "run alone with SMOOTH_TEST and an empty SMOOTH_HOME"]
fn settings_across_a_private_desktop() {
    private(|a| {
        let home = position(a);
        let h = press(a, 0, home.cx() as i32, home.y as i32 + 28);
        let guest = a.screens[1].input;
        let paints = crate::surface::SHEET_PAINTS.get();
        let content = a.screens[0].surface(Slot::Sheet).unwrap().glass.content.clone();
        a.input(Ev::Move(h, 2560, 300));
        a.input(Ev::Release(h, Button::Left, 2560, 300));
        a.settle_now();
        assert_eq!(crate::surface::SHEET_PAINTS.get(), paints);
        assert!(accepts(h, 2559, 400) && accepts(guest, 2560, 400));
        assert!(!accepts(h, 1800, 400) && !accepts(guest, 3100, 400));
        assert_eq!(a.host(), Some(0));
        assert!(!win::captured());
        let r = position(a);
        assert_eq!(r.cx(), 2560.0);
        assert_eq!(a.screens[1].guest().unwrap().offset(2560., -197.), r);
        assert_eq!(a.screens[0].surface(Slot::Sheet).unwrap().glass.content, content);
        let find = |a: &App, want: fn(&Act) -> bool| {
            let s = &a.screens[0];
            let f = s.surface(Slot::Sheet).unwrap();
            f.page
                .order()
                .into_iter()
                .find_map(|p| {
                    let (spot, r) = s.spot(Slot::Sheet, p)?;
                    want(&spot.act).then_some((p, r.cx() as i32, r.cy() as i32))
                })
                .expect("control")
        };
        let click = |a: &mut App, x, y| {
            assert!(x > 2560);
            a.input(Ev::Press(guest, Button::Left, x, y));
            a.input(Ev::Release(guest, Button::Left, x, y));
            a.settle_now();
        };
        let (p, x, y) = find(a, |act| matches!(act, Act::Field(Field::Name)));
        click(a, x, y);
        assert_eq!(a.st.field, Some(Field::Name));
        a.input(Ev::Char('Z'));
        a.settle_now();
        assert!(a.st.draft(Field::Name).contains('Z'));
        crate::uia::check_field(a, guest, p, x, y);
        let (_, x, y) = find(a, |act| matches!(act, Act::Open(What::Menu(Menu::Language))));
        click(a, x, y);
        assert_eq!(a.shown.menu.as_ref().unwrap().monitor, 2);
        a.input(Ev::Key(windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0));
        a.settle_now();
        assert!(a.shown.menu.is_none());
        a.input(Ev::Wheel(guest, -120, 2800, 600));
        let scroll = |a: &App| a.screens[a.host().unwrap()].surface(Slot::Sheet).unwrap().scrolled();
        let at = scroll(a);
        assert!(at > 0.0);
        // The entire round trip happens before the next refresh. There must be no pending arrival.
        let held = press(a, 1, 2680, 300);
        a.input(Ev::Move(held, 3300, 300));
        assert_eq!(a.host(), Some(1));
        assert!(position(a).w > r.w);
        assert_eq!(scroll(a), at);
        a.input(Ev::Move(held, 1100, 300));
        assert_eq!(a.host(), Some(0));
        assert!(a.screens[1].guest().is_none());
        assert!(!accepts(guest, 2560, 400));
        win::capture(None);
        a.input(Ev::Lost);
        assert!(matches!(a.grab, Grab::None) && !win::captured());
        a.close(false);
        a.settle_now();
        a.open(What::Settings(Page::General), Some(2), None);
        a.settle_now();
        assert!((position(a).cx() - 3100.0).abs() <= 1.0);
        assert_eq!(scroll(a), 0.0);
        let r = position(a);
        let held = press(a, 1, r.cx() as i32, r.y as i32 + 30);
        a.input(Ev::Move(held, -600, -60));
        assert_eq!(a.host(), Some(2));
        assert!(position(a).y < 0.);
        let mut changed = monitors(1.0);
        changed.truncate(1);
        changed[0].w = 1280;
        MADE_UP.set(Some(changed));
        a.rebuild();
        a.settle_now();
        assert!(matches!(a.grab, Grab::None) && !win::captured());
        let r = position(a);
        assert!(r.x >= 0. && r.right() <= 1280. && r.y >= 0. && r.bottom() <= 1440.);
        MADE_UP.set(Some(monitors(1.0)));
        a.rebuild();
        a.settle_now();
        let r = position(a);
        let h = press(a, 0, r.cx() as i32, r.y as i32 + 30);
        let before = crate::surface::SHEET_PAINTS.get();
        for x in [2200, 2559, 2560, 2561, 2870, 2700, 2560, 2559, 2000] {
            a.input(Ev::Move(h, x, 300));
            a.settle_now();
            assert_eq!(position(a).cx(), x as f32);
        }
        assert_eq!(crate::surface::SHEET_PAINTS.get(), before);
        a.input(Ev::Release(h, Button::Left, 2560, -197));
        assert!(position(a).y >= -197.0);
        a.close(false);
        a.settle_now();
        assert!(!accepts(a.screens[1].input, 2700, 100));
        assert!(!win::captured());
    });
}

// Run this alone in a release test binary. The same pointer trace runs against the original implementation.
fn pump() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    while win::next().is_some() {}
}
/// Processor time in milliseconds and private bytes of this process.
fn sample() -> (f64, usize) {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::{ProcessStatus::*, Threading::*};
    let p = unsafe { GetCurrentProcess() };
    let (mut a, mut b, mut k, mut u) = Default::default();
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    unsafe {
        GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u).unwrap();
        GetProcessMemoryInfo(p, &mut m as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32).unwrap();
    }
    let ticks = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    ((ticks(k) + ticks(u)) as f64 / 1e4, m.PrivateUsage)
}

#[test]
#[ignore = "release measurement on a private desktop"]
fn measure_drop() {
    use crate::arrange::Pick;
    use smooth_core::zones::{Drop, Layout};
    use std::time::{Duration, Instant};
    fn rest(a: &mut App, what: &str) {
        for _ in 0..20 {
            pump();
            a.settle_now();
            std::thread::sleep(Duration::from_millis(50));
        }
        let before = sample();
        std::thread::sleep(Duration::from_secs(12));
        let after = sample();
        println!("{what}: cpu_ms_12s={} private_bytes={}", after.0 - before.0, after.1);
    }
    private(|a| {
        a.close(false);
        let all = smooth_platform::util::monitors();
        let m = all[0].id;
        MADE_UP.set(Some(all));
        a.rebuild();
        rest(a, "before");
        let zones: Vec<_> = Layout::ALL.into_iter().flat_map(Layout::zones).collect();
        let mut times = Vec::new();
        for run in 0..6 {
            let t = Instant::now();
            for z in &zones {
                a.show_drop(Some((m, Drop::Handle)));
                a.settle_now();
                pump();
                a.show_drop(Some((m, Drop::Open(Some(*z)))));
                a.settle_now();
                pump();
            }
            if run > 0 {
                times.push(t.elapsed().as_micros());
            }
        }
        println!("28 changes us: {times:?}");
        assert!(matches!(a.shown.drop_bar.as_ref().unwrap().what, What::Arrange(Pick::Bar(None, Drop::Open(_)))));
        rest(a, "open");
        a.show_drop(None);
        rest(a, "closed");
    });
}

#[test]
#[ignore = "release measurement on a private desktop"]
fn measure_settings_drag() {
    use std::time::{Duration, Instant};
    private(|a| {
        let r = position(a);
        let h = press(a, 0, r.cx() as i32, r.y as i32 + 28);
        for (start, end) in [(1250, 1850), (2260, 2860)] {
            let mut times = Vec::new();
            for run in 0..6 {
                let t = Instant::now();
                for i in (start..end).step_by(5).chain((start..end).step_by(5).rev()) {
                    a.input(Ev::Move(h, i, 400));
                    a.settle_now();
                    pump();
                }
                if run > 0 {
                    times.push(t.elapsed().as_micros());
                }
            }
            println!("240 moves from {start} us: {times:?}");
        }
        for x in [1280, 2560] {
            a.input(Ev::Move(h, x, 400));
            a.input(Ev::Release(h, Button::Left, x, 400));
            a.settle_now();
            for _ in 0..20 {
                pump();
                a.settle_now();
                std::thread::sleep(Duration::from_millis(50));
            }
            let before = sample();
            std::thread::sleep(Duration::from_secs(12));
            let after = sample();
            println!("x={x} panel={:?} cpu_ms_12s={} private_bytes={}", position(a), after.0 - before.0, after.1);
            if x == 1280 {
                press(a, 0, x, 400);
            }
        }
    });
}

#[test]
#[ignore = "run alone with SMOOTH_TEST and an empty SMOOTH_HOME"]
fn drop_and_fill_on_a_private_desktop() {
    use crate::arrange::Pick;
    use smooth_core::zones::{Drop, Layout};
    use smooth_platform::{tiles, util};
    use windows::core::w;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    private(|a| {
        a.close(false);
        let all = util::monitors();
        let m = all[0].id;
        MADE_UP.set(Some(all));
        a.rebuild();
        a.settle_now();
        let work = tiles::work(m).unwrap();
        let mut handles = vec![];
        for i in 0..3 {
            let hwnd = util::id(unsafe { CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!("Window"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 600, 400, None, None, None, None).unwrap() });
            handles.push(hwnd);
            a.st.wins.push(wins::Win { hwnd, title: format!("Window {i}"), aumid: String::new(), exe: String::new(), pid: std::process::id(), minimized: false, monitor: m });
        }
        let zones: Vec<_> = Layout::Thirds.zones().collect();
        a.show_drop(Some((m, Drop::Handle)));
        a.settle_now();
        a.show_drop(Some((m, Drop::Open(Some(zones[0])))));
        a.settle_now();
        assert_eq!(a.shown.edge, Some((m, zones[0].place(work))));
        a.show_drop(None);
        assert!(a.shown.edge.is_none());
        // The outline of a side stays when the drop closes on the way down.
        let side = Some((m, rect(work.x, work.y, 300., 300.)));
        a.show_drop(Some((m, Drop::Open(None))));
        a.shown.edge = side;
        a.show_drop(Some((m, Drop::Handle)));
        assert_eq!(a.shown.edge, side);
        a.show_drop(None);
        a.shown.edge = None;
        a.open_menu(What::Arrange(Pick::Bar(Some(handles[0]), Drop::Open(Some(zones[0])))), m, 0., 0.);
        a.settle_now();
        assert_eq!(a.screens[0].surface(Slot::Menu).unwrap().page.order().len(), 14);
        assert!(a.arrange_key(VK_RIGHT, false));
        assert_eq!(a.shown.edge, Some((m, zones[1].place(work))));
        a.settle_now();
        assert!(a.arrange_key(VK_RETURN, false));
        for (i, z) in [(1, zones[0]), (2, zones[2])] {
            a.settle_now();
            assert_eq!(a.shown.edge, Some((m, z.place(work))));
            let s = &a.screens[0];
            let f = s.surface(Slot::Menu).unwrap();
            let at = f
                .page
                .order()
                .into_iter()
                .find_map(|p| {
                    let (spot, r) = s.spot(Slot::Menu, p)?;
                    (spot.label == format!("Window {i}")).then_some(r)
                })
                .unwrap();
            let (h, x, y) = (s.input, s.m.x + (at.cx() * s.scale) as i32, s.m.y + (at.cy() * s.scale) as i32);
            a.input(Ev::Press(h, Button::Left, x, y));
            a.input(Ev::Release(h, Button::Left, x, y));
        }
        a.settle_now();
        assert!(a.shown.menu.is_none() && a.shown.edge.is_none() && !win::captured());
        // Every place has its window, so there is no hole to fill.
        for (h, z) in [(handles[1], zones[0]), (handles[0], zones[1]), (handles[2], zones[2])] {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while !tiles::stands(h, m, z) && std::time::Instant::now() < end {
                a.settle_now();
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(tiles::stands(h, m, z));
        }
        a.offer_slots(handles[2], m, zones[2]);
        assert!(a.shown.menu.is_none() && a.shown.edge.is_none());
        for h in handles {
            win::destroy(h);
        }
    });
}

#[test]
#[ignore = "run alone with SMOOTH_TEST and an empty SMOOTH_HOME"]
fn frames_on_a_private_desktop() {
    use smooth_platform::util;
    use std::time::{Duration, Instant};
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::*;
    private(|a| {
        a.close(false);
        assert!(!a.st.cfg.look.window_frames, "off until somebody wants it");
        let m = util::monitors().into_iter().next().unwrap();
        let open = |style, x, y, w, h| util::id(unsafe { CreateWindowExW(WS_EX_APPWINDOW, w!("STATIC"), w!("Window"), style | WS_VISIBLE, x, y, w, h, None, None, None, None).unwrap() });
        let [plain, left_out, game] = [0, 1, 2].map(|i| open(WS_OVERLAPPEDWINDOW, 100 + 40 * i, 100, 600, 400));
        for (hwnd, exe) in [(plain, r"C:\Tools\plain.exe"), (left_out, r"C:\Tools\other.exe"), (game, r"D:\steamapps\common\Some\game.exe")] {
            a.st.wins.push(wins::Win { hwnd, title: "Window".into(), aumid: String::new(), exe: exe.into(), pid: 1, minimized: false, monitor: m.id });
            a.st.owner.insert(hwnd, exe.into());
        }
        a.st.cfg.look.frames_except = vec![r"C:\Tools\other.exe".into()];
        assert_eq!(a.dressed().windows, [(plain, false)], "neither the one left out nor the game");
        a.st.cfg.look.frames_except.clear();
        assert_eq!(a.dressed().windows.len(), 2);
        let line = |h| !unsafe { GetPropW(util::hwnd(h), w!("Shellite.Frames.Line.1")) }.is_invalid();
        a.dress_windows();
        assert!(!line(plain), "nothing while it is off");
        a.st.cfg.look.window_frames = true;
        a.dress_windows();
        let since = Instant::now();
        let until = |what: &str, done: &dyn Fn() -> bool| {
            while !done() {
                assert!(since.elapsed() < Duration::from_secs(8), "{what}");
                let mut msg = MSG::default();
                while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&msg) };
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        until("no line", &|| line(plain) && line(left_out));
        assert!(!line(game));
        a.st.cfg.look.window_frames = false;
        a.dress_windows();
        until("switched off, they go back", &|| !line(plain) && !line(left_out));
        for h in [plain, left_out, game] {
            win::destroy(h);
        }
    });
}
