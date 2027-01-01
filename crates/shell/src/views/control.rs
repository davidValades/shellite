//! The pages that stand in for the settings of Windows. What they show is read when one opens and forgotten when it
//! closes.
use super::bar::{percent, volume_glyph};
use super::quick;
use super::settings::List;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Snapping;
use smooth_core::i18n::tr;
use smooth_core::rect;

pub(super) fn rows(l: &mut List, p: Page) {
    match p {
        Page::Display => display(l),
        Page::Power => power(l),
        Page::Startup => startup(l),
        Page::Apps => apps(l),
        Page::Wallpaper => wallpaper(l),
        Page::Time => time(l),
        Page::Sound => sound(l),
        Page::Network => network(l),
        Page::Bluetooth => bluetooth(l),
        Page::Input => input(l),
        Page::Snap => snap(l),
        Page::Access => access(l),
        Page::System => system(l),
        // The rest belongs to Shellite itself.
        _ => {}
    }
}

/// A slider with a button that mutes.
fn volume(l: &mut List, value: f32, muted: bool, glyph: char, slide: Slide, mute: Act) {
    let title = tr("Volume");
    let sub = if muted { tr("Muted").to_string() } else { percent(value) };
    let w = 300.0;
    let Some(r) = l.row(title, &sub, w) else { return };
    let r = rect(r.right() - w, r.cy() - 16.0, w, 32.0);
    let ui = &mut *l.ui;
    ui.slider(rect(r.x, r.y, r.w - 42.0, r.h), if muted { 0.0 } else { value }, Some(glyph), title, slide);
    ui.icon_button(rect(r.right() - 34.0, r.y, 32.0, 32.0), if muted { g::MUTE } else { g::VOLUME[3] }, if muted { tr("Unmute") } else { tr("Mute") }, mute).role = Role::Toggle(muted);
}

fn display(l: &mut List) {
    use smooth_core::screens::{self, Side, Turn};
    use smooth_platform::displays::{extras::Habit, Change};
    use smooth_platform::night::Plan;
    let st = l.ui.st;
    if let Some(t) = &st.trial {
        let Some(left) = t.left() else { return l.note(tr("Loading…")) };
        let sub = tr("It goes back by itself in {}").replace("{}", &smooth_core::i18n::exact(left as i64));
        l.buttons(tr("Keep this picture?"), &sub, &[(tr("Keep"), Kind::Primary, Act::Control(Ask::Keep(true))), (tr("Go back"), Kind::Normal, Act::Control(Ask::Keep(false)))]);
        return;
    }
    let Some(screens) = &st.control.screens else { return l.note(tr("Loading…")) };
    let all = &screens.all;
    if all.len() > 1 {
        arrangement(l, all);
    }
    for (i, s) in all.iter().enumerate() {
        let name = screen_name(&s.name);
        l.section(&if all.len() > 1 { format!("{} · {name}", i + 1) } else { name });
        let ask = |c| Ask::Screen(c);
        let now = (s.place.w as u32, s.place.h as u32);
        let list = screens::sizes(&s.modes, now).into_iter().map(|(w, h)| (format!("{w} × {h}"), (w, h) == now, ask(Change::Size(s.id.clone(), w, h)))).collect();
        l.options(tr("Resolution"), "", list);
        if !s.shared {
            let list = screens::rates(&s.modes, now).into_iter().map(|hz| (rate_name(hz), hz == s.hz, ask(Change::Rate(s.id.clone(), hz)))).collect();
            l.options(tr("Refresh rate"), "", list);
        }
        l.options(tr("Orientation"), "", Turn::ALL.map(|x| (turn_name(x).to_string(), x == s.turn, ask(Change::Turn(s.id.clone(), x)))).into());
        let percent = |v: u32| smooth_core::i18n::percent(v.min(500) as u16);
        if s.more.scales.is_empty() {
            l.button(&format!("{} · {}", tr("Size of text and apps"), percent(s.scale)), tr("Only Windows itself can change this"), tr("Change"), Act::Url("ms-settings:display".into()));
        } else {
            l.options(tr("Size of text and apps"), "", s.more.scales.iter().map(|v| (percent(*v), *v == s.scale, Ask::Scale(s.more.clone(), *v))).collect());
        }
        if let Some(b) = st.screens.iter().find(|b| b.monitor == s.monitor) {
            let w = 258.0;
            if let Some(r) = l.row(tr("Brightness"), "", w) {
                l.ui.slider(rect(r.right() - w, r.cy() - 16.0, w, 32.0), b.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(b.monitor));
            }
        }
        if let Some(on) = s.more.hdr {
            l.switch("HDR", tr("Brighter and richer colours in videos and games"), on, Act::Control(ask(Change::Hdr(s.more.target, !on))));
        }
        if !s.more.profiles.is_empty() {
            let name = |p: &str| smooth_platform::util::file_stem(p);
            l.options(tr("Colour profile"), "", s.more.profiles.iter().map(|p| (name(p), p.eq_ignore_ascii_case(&s.more.profile), Ask::Profile(s.more.clone(), p.clone()))).collect());
        }
        if i > 0 {
            let at = screens::side(&all[0].place, &s.place);
            let to = [(Side::Left, tr("On the left")), (Side::Right, tr("On the right")), (Side::Above, tr("Above")), (Side::Below, tr("Below"))];
            l.options(tr("Place"), tr("Seen from the main screen"), to.map(|(x, name)| (name.to_string(), at == Some(x), ask(Change::Move(s.id.clone(), x)))).into());
            l.field(tr("Exact place"), tr("Pixels to the right and down, then Enter"), Field::Place(s.monitor), &place_name(&s.place));
            l.button(tr("Main screen"), "", tr("Choose"), Act::Control(ask(Change::Main(s.id.clone()))));
        }
    }
    l.section(tr("Several screens"));
    if screens.monitors.len() > 1 {
        let used = screens.monitors.iter().filter(|m| m.used).count();
        let same = all.iter().any(|s| s.shared);
        let mut list = vec![(tr("Extend").to_string(), used > 1 && !same, Ask::Screen(Change::Extend)), (tr("Duplicate").to_string(), same, Ask::Screen(Change::Duplicate))];
        list.extend(screens.monitors.iter().map(|m| (tr("Only {}").replace("{}", &screen_name(&m.name)), used == 1 && m.used, Ask::Screen(Change::Only(m.target)))));
        l.options(tr("Use of the screens"), "", list);
    }
    let mut list = vec![(tr("Detect"), Kind::Normal, Act::Control(Ask::Detect))];
    if all.len() > 1 {
        list.insert(0, (tr("Identify"), Kind::Normal, Act::Control(Ask::Identify)));
    }
    l.buttons(tr("Connected screens"), &screens.monitors.len().to_string(), &list);
    for (h, on) in &screens.habits {
        let name = match h {
            Habit::Remember => tr("Put windows back when a screen returns"),
            Habit::Minimise => tr("Minimise windows when a screen is unplugged"),
            Habit::Ease => tr("Help the pointer across uneven edges"),
        };
        l.switch(name, "", *on, Act::Control(Ask::Habit(*h, !on)));
    }
    l.section(tr("Night light"));
    let Some(n) = screens.night else {
        return l.button(tr("Night light"), tr("Shellite cannot set it safely on this computer"), tr("Open"), Act::Url("ms-settings:nightlight".into()));
    };
    l.switch(tr("Night light"), tr("Warmer colours in the evening"), n.on, Act::Control(Ask::Night(!n.on)));
    let clock = |(h, m): (u8, u8)| st.clock(h as i64 * 60 + m as i64);
    let span = |(a, b)| format!("{} – {}", clock(a), clock(b));
    let chosen = Plan::Hours(n.hours.0, n.hours.1);
    let sun = n.sun.map_or(String::new(), |s| format!("{}: {}", tr("Sunset to sunrise"), span(s)));
    let list = [(tr("Never"), Plan::Never), (tr("Sunset to sunrise"), Plan::Sun), (tr("Fixed hours"), chosen)];
    l.options(tr("Switch on by itself"), &sun, list.map(|(name, p)| (name.to_string(), p == n.plan, Ask::Nights(p))).into());
    if n.plan == chosen {
        l.field(tr("Fixed hours"), tr("From and until, then Enter"), Field::Night, &span(n.hours));
    }
}
fn turn_name(t: smooth_core::screens::Turn) -> &'static str {
    use smooth_core::screens::Turn;
    match t {
        Turn::Wide => tr("Landscape"),
        Turn::Tall => tr("Portrait"),
        Turn::WideFlipped => tr("Landscape, upside down"),
        Turn::TallFlipped => tr("Portrait, upside down"),
    }
}
/// As `screens::read_place` understands it.
fn place_name(p: &smooth_core::screens::Place) -> String {
    format!("{}, {}", p.x, p.y)
}
fn power(l: &mut List) {
    use smooth_platform::power::{waits, Mode, Rest, Source};
    let st = l.ui.st;
    if let Some(m) = st.mode {
        let items = [Mode::Efficiency, Mode::Balanced, Mode::Performance].map(|x| (super::quick::mode_name(x).to_string(), x == m, Act::Mode(x)));
        l.choose(tr("Mode"), "", &items);
    }
    if !st.plans.is_empty() {
        l.section(tr("Plan"));
        for p in &st.plans {
            l.radio(&p.name, p.active, Act::Plan(p.id));
        }
    }
    let Some(all) = &st.control.rests else { return l.note(tr("Loading…")) };
    let name = |secs: u32| if secs == 0 { tr("Never").to_string() } else { smooth_core::i18n::exact(secs as i64) };
    for (rest, title) in [(Rest::Screen, tr("Turn off the screen")), (Rest::Sleep, tr("Go to sleep"))] {
        let mine: Vec<_> = all.iter().filter(|w| w.rest == rest).collect();
        if mine.is_empty() {
            continue;
        }
        l.section(title);
        for w in mine {
            let source = if w.source == Source::Mains { tr("Plugged in") } else { tr("On battery") };
            if w.free {
                l.options(source, "", waits(w.secs).into_iter().map(|s| (name(s), s == w.secs, Ask::Rest(rest, w.source, s))).collect());
            } else {
                l.card(&format!("{source} · {}", name(w.secs)), tr("Set by your organisation"), 0.0, 0.0);
            }
        }
    }
}
fn startup(l: &mut List) {
    use smooth_platform::startup::State;
    let Some(all) = &l.ui.st.control.startup else { return l.note(tr("Loading…")) };
    let (shared, own): (Vec<_>, Vec<_>) = all.iter().partition(|e| e.shared);
    if own.is_empty() {
        l.note(tr("Nothing of yours starts with Windows"));
    }
    for e in own {
        if e.state == State::Off {
            l.button(e.title(), tr("Switched off in Windows"), tr("Open"), Act::Url("ms-settings:startupapps".into()));
        } else {
            let on = e.state == State::On;
            l.switch(e.title(), &e.program, on, Act::Control(Ask::Startup(e.id.clone(), !on)));
        }
    }
    l.section(tr("For everybody and from the Store"));
    for e in shared {
        l.card(e.title(), if e.state == State::On { &e.program } else { tr("Switched off in Windows") }, 0.0, 0.0);
    }
    l.button(tr("Only Windows itself can change this"), "", tr("Open"), Act::Url("ms-settings:startupapps".into()));
}
/// What Windows brings along and Shellite has its own of.
fn features(l: &mut List) {
    use crate::features::{about, offer, Offer};
    let st = l.ui.st;
    let (offer, about) = (offer(st.features, st.desktop), about(st.features));
    l.section("Windows");
    let title = tr("Turn off Windows Search and Widgets");
    match offer {
        Offer::Both => l.buttons(title, &about, &[(tr("Restore"), Kind::Normal, Act::WindowsFeatures(false)), (tr("Turn off both"), Kind::Normal, Act::WindowsFeatures(true))]),
        Offer::Restore => l.button(tr("Windows Search and Widgets"), &about, tr("Restore"), Act::WindowsFeatures(false)),
        Offer::On => l.switch(title, &about, true, Act::WindowsFeatures(false)),
        Offer::Off => l.switch(title, &about, false, Act::WindowsFeatures(true)),
        Offer::Nothing => {
            // Search still leads here when the switch is unavailable.
            let why = if st.features.can_disable() { tr("Only when you sign in without Explorer") } else { &about };
            l.card(tr("Windows Search and Widgets"), why, 0.0, 0.0);
        }
    }
    if offer != Offer::Nothing {
        l.note(tr("If Shellite fails and Explorer comes back, what was turned off stays off until you restore it here"));
    }
    l.note(tr("Microsoft does not document that this works on Windows Home"));
    l.section(tr("Apps"));
}
fn apps(l: &mut List) {
    use smooth_core::removal::Remove;
    features(l);
    let st = l.ui.st;
    let Some(all) = &st.control.programs else { return l.note(tr("Loading…")) };
    l.field(tr("Installed apps"), "", Field::Programs, tr("Search"));
    let typed = st.draft(Field::Programs);
    let found: Vec<_> = all.iter().filter(|p| p.matches(typed)).collect();
    if found.is_empty() {
        l.note(tr("Nothing found"));
    }
    let label = tr("Uninstall");
    let w = l.ui.p.measure(label, 13.0, 600) + 32.0;
    for p in found {
        let Some(r) = l.card(&p.name, &p.about, 38.0, w) else { continue };
        let icon = rect(r.x + super::settings::ROW_PAD, r.cy() - 13.0, 26.0, 26.0);
        l.ui.picture(&p.app.as_ref().map_or(IconRef::Glyph(g::APPS), |id| IconRef::App(id.clone())), icon);
        let ask = Ask::Uninstall(p.clone());
        // Steam asks by itself.
        let act = if matches!(p.remove, Remove::Steam(_)) { Act::Control(ask) } else { Act::Open(What::Menu(Menu::Confirm(ask))) };
        l.ui.button(rect(r.right() - super::settings::ROW_PAD - w, r.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail = p.name.clone();
    }
}
fn wallpaper(l: &mut List) {
    use smooth_platform::wallpaper::Fit;
    let st = l.ui.st;
    let desk = st.control.desk.as_ref();
    let now = desk.map(|d| &d.look);
    l.buttons(
        tr("Picture"),
        &now.map_or(String::new(), |d| smooth_platform::util::file_stem(&d.path)),
        &[(tr("Choose a file"), Kind::Normal, Act::Control(Ask::Browse)), (tr("None"), Kind::Normal, Act::Control(Ask::Picture(String::new())))],
    );
    if let Some((fit, colour)) = now.and_then(|d| d.around) {
        let name = |f| match f {
            Fit::Fill => tr("Fill"),
            Fit::Fit => tr("Fit"),
            Fit::Stretch => tr("Stretch"),
            Fit::Tile => tr("Tile"),
            Fit::Center => tr("Centre"),
            Fit::Span => tr("Across all screens"),
        };
        l.options(tr("Position"), "", Fit::ALL.map(|f| (name(f).to_string(), f == fit, Ask::Fit(f))).into());
        let all = [0x000000, 0x1e1e2e, 0x1f3a5f, 0x14532d, 0x7f1d1d, 0x581c87, 0x6b7280, 0xf3f4f6];
        if let Some(q) = l.row(tr("Background colour"), tr("Around the picture, or without one"), 31.0 * all.len() as f32) {
            for (i, v) in all.into_iter().rev().enumerate() {
                let r = rect(q.right() - 28.0 - 31.0 * i as f32, q.cy() - 13.0, 26.0, 26.0);
                l.ui.p.circle(r.cx(), r.cy(), 10.0, l.ui.c.line);
                l.ui.p.circle(r.cx(), r.cy(), 9.0, smooth_core::color::rgb(v));
                if v == colour {
                    l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, l.ui.c.text, l.ui.c.text);
                }
                l.ui.spot(r, &format!("#{v:06x}"), 13.0, Act::Control(Ask::Colour(v))).role = Role::Radio(v == colour);
            }
        }
    }
    l.section(tr("Colours"));
    let colours = || Act::Url("ms-settings:personalization-colors".into());
    if let Some(d) = desk {
        use smooth_platform::theme::Change;
        match d.theme {
            Some(t) => {
                let ask = |c| Act::Control(Ask::Theme(c));
                let two = |dark: bool, f: fn(bool) -> Change| [(tr("Light").to_string(), !dark, ask(f(false))), (tr("Dark").to_string(), dark, ask(f(true)))];
                l.choose("Windows", "", &two(t.windows_dark, Change::WindowsDark));
                l.choose(tr("Apps"), "", &two(t.apps_dark, Change::AppsDark));
                l.switch(tr("Transparency"), "", t.transparent, ask(Change::Transparent(!t.transparent)));
            }
            None => l.button(tr("Colours"), tr("Shellite cannot set it safely on this computer"), tr("Open"), colours()),
        }
    }
    l.button(tr("Accent colour of Windows"), tr("Only Windows itself can change this"), tr("Open"), colours());
    l.button(tr("Colours of Shellite"), "", tr("Open"), Act::Open(What::Settings(Page::Look)));
    l.section(tr("Lock screen"));
    // Until it is known, as if there were something to lose.
    let changing = desk.is_none_or(|d| d.changing);
    let act = |path| {
        let ask = Ask::Lock { path, confirmed: false };
        if changing {
            Act::Open(What::Menu(Menu::Confirm(ask)))
        } else {
            Act::Control(ask)
        }
    };
    let mut list = vec![(tr("Choose a file"), Kind::Normal, act(None))];
    if let Some(d) = desk.filter(|d| smooth_platform::lock::fits(&d.look.path) && d.lock.as_ref() != Some(&d.look.path)) {
        list.push((tr("Same as the desktop"), Kind::Normal, act(Some(d.look.path.clone()))));
    }
    let about = match desk {
        Some(d) if d.changing => tr("Changes by itself").into(),
        _ => desk.and_then(|d| d.lock.as_ref()).map_or(String::new(), |p| smooth_platform::util::file_stem(p)),
    };
    l.buttons(tr("Picture"), &about, &list);
    l.button(tr("Slideshow and pictures of the day"), tr("Only Windows itself can change this"), tr("Open"), Act::Url("ms-settings:lockscreen".into()));
    l.section(tr("Pictures"));
    for row in st.wallpapers.chunks(4) {
        let Some(r) = l.strip(96.0) else { continue };
        for (p, r) in row.iter().zip(r.columns(4, 8.0)) {
            let r = rect(r.x, r.y + 3.0, r.w, r.h - 8.0);
            match st.icon(&format!("wall:{p}")) {
                Some(b) => l.ui.p.image(&b, r, 12.0, 1.0),
                None => l.ui.p.fill(r, 12.0, l.ui.c.card),
            }
            let on = now.is_some_and(|d| d.path.eq_ignore_ascii_case(p));
            if on {
                l.ui.p.stroke(r, 12.0, 2.5, l.ui.c.accent);
            }
            l.ui.spot(r, &smooth_platform::util::file_stem(p), 12.0, Act::Control(Ask::Picture(p.clone()))).role = Role::Radio(on);
        }
    }
}
fn time(l: &mut List) {
    let st = l.ui.st;
    let now = format!("{} · {}", st.clock(st.now / 60 % 1440), smooth_core::i18n::long_date(st.today()));
    l.button(&now, tr("Setting the clock takes an administrator"), tr("Change"), Act::Classic("timedate.cpl"));
    let Some(z) = &st.control.zones else { return l.note(tr("Loading…")) };
    l.section(tr("Time zone"));
    if let Some(c) = z.current() {
        l.radio(&c.name, true, Act::None);
        if c.summer {
            l.switch(tr("Follow summer time"), "", z.follows, Act::Control(Ask::Zone(c.key.clone(), !z.follows)));
        }
    }
    l.field(tr("Another time zone"), tr("Windows may set it back while it chooses the zone itself"), Field::Zone, tr("Search"));
    let typed = st.draft(Field::Zone);
    for o in z.all.iter().filter(|o| o.key != z.now && crate::control::holds(&o.name, typed)) {
        l.radio(&o.name, false, Act::Control(Ask::Zone(o.key.clone(), true)));
    }
}
/// A list of numbers, and the one in use even if nobody would have offered it.
fn among(all: &[u32], now: u32) -> Vec<u32> {
    let mut v = all.to_vec();
    if let Err(i) = v.binary_search(&now) {
        v.insert(i, now);
    }
    v
}
fn input(l: &mut List) {
    use smooth_platform::pointer::{Change, Pad, Touch, PAGE};
    let Some(p) = &l.ui.st.control.pointer else { return l.note(tr("Loading…")) };
    let ask = |c| Ask::Pointer(c);
    let act = |c| Act::Control(Ask::Pointer(c));
    const SPEEDS: [u32; 11] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20];
    let speeds = |now: u32, f: fn(u32) -> Change| among(&SPEEDS, now).into_iter().map(|v| (v.to_string(), v == now, ask(f(v)))).collect();
    l.section(tr("Mouse"));
    if let Some(now) = p.speed {
        l.options(tr("Pointer speed"), "", speeds(now, Change::Speed));
    }
    if let Some(on) = p.faster {
        l.switch(tr("Enhance pointer precision"), "", on, act(Change::Faster(!on)));
    }
    l.choose(tr("Main button"), "", &[(tr("Left").into(), !p.swapped, act(Change::Swapped(false))), (tr("Right").into(), p.swapped, act(Change::Swapped(true)))]);
    l.options(tr("Time for a double click"), "", among(&[200, 300, 400, 500, 600, 700, 800, 900], p.double).into_iter().map(|v| (format!("{v} ms"), v == p.double, ask(Change::Double(v)))).collect());
    if let Some(now) = p.lines {
        let name = |v: u32| if v == PAGE { tr("One screen").to_string() } else { v.to_string() };
        l.options(tr("Lines for a turn of the wheel"), "", among(&[1, 2, 3, 4, 5, 7, 10, 15, PAGE], now).into_iter().map(|v| (name(v), v == now, ask(Change::Lines(v)))).collect());
    }
    if let Some(now) = p.chars {
        l.options(tr("Characters when it is tilted"), "", among(&[1, 2, 3, 4, 5, 7, 10, 15], now).into_iter().map(|v| (v.to_string(), v == now, ask(Change::Chars(v)))).collect());
    }
    if let Some(on) = p.rings {
        l.switch(tr("Ctrl shows where the pointer is"), "", on, act(Change::Rings(!on)));
    }
    if let Some(on) = p.hides {
        l.switch(tr("Hide the pointer while typing"), "", on, act(Change::Hides(!on)));
    }
    let windows = || Act::Url("ms-settings:devices-touchpad".into());
    match &p.pad {
        Pad::None => {}
        Pad::Unknown => {
            l.section(tr("Touchpad"));
            l.button(tr("Touchpad"), tr("This version of Windows keeps it to itself"), tr("Open"), windows());
        }
        Pad::Old => {
            l.section(tr("Touchpad"));
            l.button(tr("Touchpad"), tr("Only the program of its maker can set it up"), tr("Open"), windows());
        }
        Pad::Here(t) => {
            l.section(tr("Touchpad"));
            if let Some(now) = t.speed() {
                l.options(tr("Pointer speed"), "", speeds(now, Change::PadSpeed));
            }
            if let Some(now) = t.touchy() {
                let names = [tr("Very high"), tr("High"), tr("Middling"), tr("Low"), tr("Very low")];
                l.options(tr("Sensitivity"), "", names.into_iter().enumerate().map(|(i, n)| (n.to_string(), i as u32 == now, ask(Change::Touchy(i as u32)))).collect());
            }
            for x in Touch::ALL {
                let (name, sub) = match x {
                    Touch::Tap => (tr("Tap to click"), ""),
                    Touch::TwoFingers => (tr("Tap with two fingers to right-click"), ""),
                    Touch::Corner => (tr("Right-click in the lower right corner"), ""),
                    Touch::Drag => (tr("Tap twice and move to drag"), ""),
                    Touch::Pan => (tr("Scroll with two fingers"), ""),
                    Touch::Reverse => (tr("Scroll the other way round"), ""),
                    Touch::Zoom => (tr("Pinch to zoom"), ""),
                    Touch::WithMouse => (tr("Keep it on while a mouse is connected"), ""),
                };
                l.switch(name, sub, t.does(x), act(Change::Pad(x, !t.does(x))));
            }
        }
    }
    l.section(tr("Keyboard"));
    if let Some(now) = p.delay {
        // Windows says these times are about right, and that it depends on the keyboard.
        l.options(tr("Wait before a key repeats"), "", (0..4).map(|v| (format!("≈ {} ms", (v + 1) * 250), v == now, ask(Change::Delay(v)))).collect());
    }
    if let Some(now) = p.rate {
        let name = |v: u32| "≈ {}/s".replace("{}", &((2.5 + v as f32 * 27.5 / 31.0).round() as u32).to_string());
        l.options(tr("How fast it repeats"), "", among(&[0, 4, 8, 12, 16, 20, 24, 28, 31], now).into_iter().map(|v| (name(v), v == now, ask(Change::Rate(v)))).collect());
    }
    l.button(tr("Shortcuts of Shellite"), "", tr("Open"), Act::Open(What::Settings(Page::Keys)));
}
fn snap(l: &mut List) {
    use smooth_platform::params::snap::Snap;
    let Some(all) = &l.ui.st.control.snap else { return l.note(tr("Loading…")) };
    let (on, by) = (all.contains(&(Snap::All, true)), l.ui.st.control.snapper);
    if by.is_some() {
        let one = |name: &str, s| (name.to_string(), by == Some(s), Act::Control(Ask::Snapper(s)));
        l.choose(tr("Snap windows"), "", &[one("Shellite", Snapping::Shellite), one("Windows", Snapping::Windows), one(tr("Off"), Snapping::Off)]);
    }
    for (s, now) in all {
        let shown = match s {
            // Where there is a choice of three, it says that already.
            Snap::All => by.is_none(),
            Snap::Edges => by.map_or(on, |b| b != Snapping::Off),
            // These two are Windows itself, whoever looks after the edges. They do nothing without the first.
            Snap::Height | Snap::Loose => on,
        };
        if !shown {
            continue;
        }
        let (name, sub) = match s {
            Snap::All => (tr("Snap windows"), ""),
            Snap::Edges => (tr("When dragged to an edge"), tr("Half, a quarter or all of the screen")),
            Snap::Height => (tr("As high as the screen when an edge is pulled up or down"), ""),
            Snap::Loose => (tr("Drag a full window by its title to make it smaller"), ""),
        };
        l.switch(name, sub, *now, Act::Control(Ask::Snap(*s, !now)));
    }
}
pub fn aid_name(a: smooth_platform::access::Aid) -> &'static str {
    use smooth_platform::access::Aid;
    match a {
        Aid::Contrast => tr("Contrast theme"),
        Aid::Sticky => tr("Sticky keys"),
        Aid::Filter => tr("Filter keys"),
        Aid::Toggle => tr("Toggle keys"),
        Aid::Mouse => tr("Mouse keys"),
    }
}
fn access(l: &mut List) {
    use smooth_platform::access::{Aid, Change};
    let Some(a) = &l.ui.st.control.access else { return l.note(tr("Loading…")) };
    let act = |c| Act::Control(Ask::Access(c));
    let aid = |l: &mut List, which: Aid, sub: &str| {
        if let Some((_, on, _)) = a.aids.iter().find(|x| x.0 == which) {
            l.switch(aid_name(which), sub, *on, Act::Open(What::Menu(Menu::Confirm(Ask::Access(Change::Aid(which, !on))))));
        }
    };
    l.section(tr("Seeing"));
    l.button(tr("Magnifier"), "", tr("Open"), Act::Tool("magnify.exe"));
    l.button(tr("Narrator"), "", tr("Open"), Act::Tool("narrator.exe"));
    aid(l, Aid::Contrast, "");
    if let Some(on) = a.animations {
        l.switch(tr("Animations of Windows"), "", on, act(Change::Animations(!on)));
    }
    if let Some(now) = a.caret {
        l.options(tr("Width of the text cursor"), "", among(&[1, 2, 3, 5, 8, 12, 20], now).into_iter().map(|v| (format!("{v} px"), v == now, Ask::Access(Change::Caret(v)))).collect());
    }
    if let Some(now) = a.messages {
        l.options(
            tr("Notifications of Windows stay for"),
            "",
            among(&[5, 7, 15, 30, 60, 300], now).into_iter().map(|v| (smooth_core::i18n::exact(v as i64), v == now, Ask::Access(Change::Messages(v)))).collect(),
        );
    }
    l.section(tr("Typing and pointing"));
    l.button(tr("On-screen keyboard"), "", tr("Open"), Act::Tool("osk.exe"));
    aid(l, Aid::Sticky, tr("Press Shift, Ctrl or Alt before the other key instead of together"));
    aid(l, Aid::Filter, tr("Ignores short and repeated presses"));
    aid(l, Aid::Toggle, tr("A sound for Caps Lock, Num Lock and Scroll Lock"));
    aid(l, Aid::Mouse, tr("Move the pointer with the number pad"));
    for (which, name) in [(Aid::Sticky, tr("Shift five times asks for sticky keys")), (Aid::Filter, tr("Holding the right Shift asks for filter keys"))] {
        if let Some((_, _, on)) = a.aids.iter().find(|x| x.0 == which) {
            l.switch(name, "", *on, act(Change::Shortcut(which, !on)));
        }
    }
    if let Some(on) = a.letters {
        l.switch(tr("Underline the letters to press in menus"), "", on, act(Change::Letters(!on)));
    }
    l.section(tr("In the settings of Windows"));
    l.button(tr("Size of text"), tr("Only Windows itself can change this"), tr("Open"), Act::Url("ms-settings:easeofaccess-display".into()));
    l.button(tr("Colour filters"), tr("Only Windows itself can change this"), tr("Open"), Act::Url("ms-settings:easeofaccess-colorfilter".into()));
}
/// What the page says, as lines to read or to copy.
fn described(m: &smooth_platform::machine::Machine) -> Vec<(&'static str, String)> {
    let (built_in, usable) = m.memory;
    let memory = format!("{} · {}", bytes(built_in), tr("{} usable").replace("{}", &bytes(usable)));
    let lines = [
        (tr("Name of the computer"), m.name.clone()),
        (tr("Model"), m.model.clone()),
        (tr("Processor"), m.processor.clone()),
        (tr("Memory"), memory),
        (tr("Kind"), if m.arm { "ARM64" } else { "x64" }.into()),
        ("Windows", m.windows.clone()),
        (tr("Version"), format!("{} · {}", m.version, m.build)),
    ];
    lines.into_iter().filter(|x| !x.1.is_empty()).collect()
}
fn system(l: &mut List) {
    let Some(m) = &l.ui.st.control.machine else { return l.note(tr("Loading…")) };
    let lines = described(m);
    for (i, (name, value)) in lines.iter().enumerate() {
        if i == 0 {
            l.button(name, value, tr("Rename"), Act::Tool("SystemPropertiesComputerName.exe"));
        } else {
            l.card(name, value, 0.0, 0.0);
        }
    }
    let all: Vec<_> = lines.iter().map(|(name, value)| format!("{name}: {value}")).collect();
    l.button(tr("For a question or a report"), "", tr("Copy"), Act::Copy(all.join("\r\n")));
    l.button("Windows Update", tr("Only Windows itself can change this"), tr("Open"), Act::Url("ms-settings:windowsupdate".into()));
}
fn screen_name(name: &str) -> String {
    if name.is_empty() { tr("Built-in screen") } else { name }.into()
}
fn rate_name(hz: u32) -> String {
    let s = smooth_core::screens::rate_name(hz);
    format!("{} Hz", if smooth_core::i18n::decimal_comma() { s.replace('.', ",") } else { s })
}
/// The screens as they stand on the desk. Each can be dragged to another place, and a click tells which is which.
fn arrangement(l: &mut List, all: &[smooth_platform::displays::Screen]) {
    let Some(r) = l.strip(250.0) else { return };
    let (r, c) = (r.inset(0.0, 3.0), l.ui.c);
    l.ui.p.fill(r, 14.0, c.card);
    let mut map = r.inset(12.0, 10.0);
    let foot = map.cut_bottom(20.0);
    let edge = |f: fn(&smooth_core::screens::Place) -> i32, max: bool| {
        let v = all.iter().map(|s| f(&s.place));
        if max { v.max() } else { v.min() }.unwrap_or(0) as f32
    };
    // Room around them to drag one to another side. It depends only on where they are, so nothing grows on the way.
    let (dx, dy) = (edge(|p| p.w, true), edge(|p| p.h, true) * 0.3);
    let (x, y) = (edge(|p| p.x, false) - dx, edge(|p| p.y, false) - dy);
    let (w, h) = ((edge(|p| p.right(), true) + dx - x).max(1.0), (edge(|p| p.bottom(), true) + dy - y).max(1.0));
    let k = (map.w / w).min(map.h / h);
    let at = map.center(w * k, h * k);
    let moving = l.ui.st.control.moving.as_ref().filter(|m| m.places.len() == all.len());
    for (i, s) in all.iter().enumerate() {
        let p = moving.map_or(s.place, |m| m.places[i]);
        let held = moving.is_some_and(|m| m.id == s.id);
        let q = rect(at.x + (p.x as f32 - x) * k, at.y + (p.y as f32 - y) * k, p.w as f32 * k, p.h as f32 * k);
        // Two around each other may need more room than there is. What counts is what the line below says.
        let q = rect(q.x.clamp(map.x, (map.right() - q.w).max(map.x)), q.y.clamp(map.y, (map.bottom() - q.h).max(map.y)), q.w, q.h);
        let inner = q.inset(1.5, 1.5);
        l.ui.p.fill(inner, 5.0, if s.main() { c.accent.alpha(0.3) } else { c.track });
        if held {
            l.ui.p.stroke(inner, 5.0, 1.5, c.accent);
        }
        l.ui.center(&(i + 1).to_string(), inner, 15.0, 600, c.text);
        let spot = l.ui.spot(q, &format!("{} · {}", i + 1, screen_name(&s.name)), 5.0, Act::Control(Ask::Identify));
        spot.detail = place_name(&s.place);
        spot.drag = Some(s.id.clone());
    }
    let line = match moving.and_then(|m| Some((m, all.iter().position(|s| s.id == m.id)?))) {
        // As it will be called then: the main one is always at 0, 0.
        Some((m, i)) => {
            let places: Vec<_> = all.iter().map(|s| s.place).collect();
            let after = smooth_core::screens::normal(&places, &m.places);
            let show = if all[i].main() { usize::from(all.len() > 1) } else { i };
            format!("{} · {}", show + 1, place_name(&after[show]))
        }
        None => tr("Drag a screen to where it stands on your desk").into(),
    };
    l.ui.center(&line, foot, 12.0, 400, c.dim);
}

fn sound(l: &mut List) {
    let st = l.ui.st;
    let s = &st.sound;
    l.section(tr("Play through"));
    for d in &s.devices {
        l.radio(&d.name, d.id == s.device, Act::Output(d.id.clone()));
    }
    if s.devices.is_empty() {
        l.note(tr("No output"));
    } else {
        volume(l, s.volume, s.muted, volume_glyph(st), Slide::Volume, Act::Mute);
    }
    l.section(tr("Microphone"));
    if s.inputs.is_empty() {
        l.note(tr("No microphone"));
    } else {
        for d in &s.inputs {
            l.radio(&d.name, d.id == s.input, Act::Microphone(d.id.clone()));
        }
        if !s.input.is_empty() {
            volume(l, s.input_volume, s.input_muted, g::MIC, Slide::Input, Act::MuteInput);
        }
    }
    l.section(tr("Apps"));
    if let Some(r) = l.strip(quick::session_height(st)) {
        quick::sessions(l.ui, r);
    }
}

/// `866 Mbps`.
fn rate(bits: u64) -> String {
    let (v, unit) = if bits >= 1_000_000_000 { (bits as f64 / 1e9, "Gbps") } else { (bits as f64 / 1e6, "Mbps") };
    let s = if v.fract() < 0.05 || v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {unit}", if smooth_core::i18n::decimal_comma() { s.replace('.', ",") } else { s })
}

fn network(l: &mut List) {
    let st = l.ui.st;
    let n = &st.net;
    if let Some(on) = n.wifi {
        l.switch("Wi-Fi", if on { "" } else { tr("Off") }, on, Act::Wifi(!on));
        if on && n.blocked {
            l.button(tr("Windows hides the network list"), tr("Allow location access for desktop apps"), tr("Open settings"), Act::Url("ms-settings:privacy-location".into()));
        } else if on && n.networks.is_empty() {
            l.note(tr("Looking for networks…"));
        } else if on {
            if let Some(r) = l.strip(quick::networks_height(st)) {
                quick::networks(l.ui, r);
            }
        }
    }
    l.section(tr("Connections"));
    let Some(c) = &st.control.net else { return l.note(tr("Loading…")) };
    if c.adapters.is_empty() {
        l.note(tr("Not connected"));
    }
    for a in &c.adapters {
        adapter(l, a);
    }
    if !c.saved.is_empty() {
        l.section(tr("Saved networks"));
    }
    for s in &c.saved {
        if s.fixed {
            l.card(&s.name, tr("Managed by your organisation"), 0.0, 0.0);
        } else {
            l.button(&s.name, "", tr("Forget"), Act::Open(What::Menu(Menu::Confirm(Ask::Forget(s.name.clone())))));
        }
    }
}

fn bluetooth(l: &mut List) {
    use smooth_platform::bluetooth::Step;
    let st = l.ui.st;
    let Some(on) = st.net.bluetooth else { return l.note(tr("Not available")) };
    l.switch("Bluetooth", if on { "" } else { tr("Off") }, on, Act::Bluetooth(!on));
    if !on {
        return;
    }
    l.section(tr("Devices"));
    if st.net.devices.is_empty() {
        l.note(tr("No paired devices"));
    }
    for d in &st.net.devices {
        let mut sub = if d.connected { tr("Connected").to_string() } else { tr("Paired").to_string() };
        if let Some(b) = d.battery {
            sub += &format!(" · {}", smooth_core::i18n::percent(b));
        }
        let mut list = vec![];
        if let Some(c) = d.container.filter(|_| d.sound) {
            list.push((if d.connected { tr("Disconnect") } else { tr("Connect") }, Kind::Normal, Act::Control(Ask::Link(c, !d.connected))));
        }
        if !d.ids.is_empty() {
            list.push((tr("Remove"), Kind::Normal, Act::Open(What::Menu(Menu::Confirm(Ask::Unpair(d.name.clone(), d.ids.clone()))))));
        }
        l.buttons(&d.name, &sub, &list);
    }
    l.section(tr("Add a device"));
    if let Some(p) = &st.control.pairing {
        let no = (tr("Cancel"), Kind::Normal, Act::Control(Ask::Answer(None)));
        match &p.step {
            None => l.buttons(&p.name, tr("Pairing…"), &[no]),
            Some(Step::Show(pin)) => l.buttons(&p.name, &tr("Type {} on the device").replace("{}", pin), &[no]),
            Some(Step::Match(pin)) => l.buttons(&p.name, &tr("Does the device show {}?").replace("{}", pin), &[(tr("Yes"), Kind::Primary, Act::Control(Ask::Answer(Some(String::new())))), no]),
            Some(Step::Enter) => {
                l.field(&p.name, tr("Type the number that belongs to the device"), Field::Pin, "0000");
                l.buttons("", "", &[(tr("Pair"), Kind::Primary, Act::Submit(Field::Pin)), no]);
            }
            Some(Step::Done(_)) => {}
        }
        return;
    }
    match &st.control.search {
        None => l.button(tr("Look for devices"), tr("Switch on pairing on the device first"), tr("Search"), Act::Control(Ask::Search)),
        Some(s) => {
            for f in &s.found {
                l.button(&f.name, "", tr("Pair"), Act::Control(Ask::Pair(f.name.clone(), f.id.clone())));
            }
            if s.going {
                l.note(tr("Looking for devices…"));
            } else {
                l.button(if s.found.is_empty() { tr("Nothing found") } else { tr("Look for devices") }, "", tr("Try again"), Act::Control(Ask::Search));
            }
        }
    }
}

/// One connection with its addresses.
fn adapter(l: &mut List, a: &smooth_platform::net::Adapter) {
    const LINE: f32 = 20.0;
    let join = |v: &[std::net::IpAddr]| v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", ");
    let (v4, v6): (Vec<_>, Vec<_>) = a.addresses.iter().partition(|i| i.is_ipv4());
    let speed = if a.speed > 0 { rate(a.speed) } else { String::new() };
    let lines = [("IPv4", join(&v4)), ("IPv6", join(&v6)), (tr("Gateway"), join(&a.gateways)), ("DNS", join(&a.dns)), ("MAC", a.mac.clone()), (tr("Speed"), speed)];
    let lines: Vec<_> = lines.into_iter().filter(|x| !x.1.is_empty()).collect();
    let Some(r) = l.strip(62.0 + lines.len() as f32 * LINE) else { return };
    let (r, c) = (r.inset(0.0, 3.0), l.ui.c);
    let ui = &mut *l.ui;
    ui.p.fill(r, 14.0, c.card);
    let mut q = r.inset(16.0, 9.0);
    ui.text(&a.name, q.cut_top(20.0), 13.5, 400, c.text);
    ui.text(&a.device, q.cut_top(18.0), 12.0, 400, c.faint);
    for (name, value) in lines {
        let mut line = q.cut_top(LINE);
        ui.text(name, line.cut_left(130.0), 12.0, 400, c.dim);
        ui.text(&value, line, 12.0, 400, c.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_are_short() {
        assert_eq!(
            [rate(1_000_000_000), rate(2_500_000_000), rate(866_700_000), rate(54_000_000), rate(6_500_000)].map(|s| s.replace(',', ".")),
            ["1 Gbps", "2.5 Gbps", "867 Mbps", "54 Mbps", "6.5 Mbps"]
        );
    }
}
