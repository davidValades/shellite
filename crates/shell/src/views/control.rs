//! The pages that stand in for the settings of Windows. What they show is read when one opens and forgotten when it
//! closes.
use super::bar::{percent, volume_glyph};
use super::quick;
use super::settings::List;
use crate::state::*;
use crate::ui::*;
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
    use smooth_core::screens::{self, Side};
    use smooth_platform::displays::Change;
    let st = l.ui.st;
    if let Some(t) = &st.trial {
        let Some(left) = t.left() else { return l.note(tr("Loading…")) };
        let sub = tr("It goes back by itself in {}").replace("{}", &smooth_core::i18n::exact(left as i64));
        l.buttons(tr("Keep this picture?"), &sub, &[(tr("Keep"), Kind::Primary, Act::Control(Ask::Keep(true))), (tr("Go back"), Kind::Normal, Act::Control(Ask::Keep(false)))]);
        return;
    }
    let Some(all) = &st.control.screens else { return l.note(tr("Loading…")) };
    if all.len() > 1 {
        arrangement(l, all);
    }
    for (i, s) in all.iter().enumerate() {
        let name = screen_name(s);
        l.section(&if all.len() > 1 { format!("{} · {name}", i + 1) } else { name });
        let now = (s.place.w as u32, s.place.h as u32);
        if s.special {
            l.card(&format!("{} × {}", now.0, now.1), tr("Turned and duplicated screens are set up in Windows"), 0.0, 0.0);
        } else {
            let list = screens::sizes(&s.modes, now).into_iter().map(|(w, h)| (format!("{w} × {h}"), (w, h) == now, Ask::Screen(Change::Size(s.id.clone(), w, h)))).collect();
            l.options(tr("Resolution"), "", list);
            let list = screens::rates(&s.modes, now).into_iter().map(|hz| (rate_name(hz), hz == s.hz, Ask::Screen(Change::Rate(s.id.clone(), hz)))).collect();
            l.options(tr("Refresh rate"), "", list);
        }
        if let Some(b) = st.screens.iter().find(|b| b.monitor == s.monitor) {
            let w = 258.0;
            if let Some(r) = l.row(tr("Brightness"), "", w) {
                l.ui.slider(rect(r.right() - w, r.cy() - 16.0, w, 32.0), b.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(b.monitor));
            }
        }
        if i > 0 {
            let at = screens::side(&all[0].place, &s.place);
            let to = [(Side::Left, tr("On the left")), (Side::Right, tr("On the right")), (Side::Above, tr("Above")), (Side::Below, tr("Below"))];
            l.options(tr("Place"), tr("Seen from the main screen"), to.map(|(x, name)| (name.to_string(), at == Some(x), Ask::Screen(Change::Move(s.id.clone(), x)))).into());
            l.button(tr("Main screen"), "", tr("Choose"), Act::Control(Ask::Screen(Change::Main(s.id.clone()))));
        }
        let scale = smooth_core::i18n::percent(s.scale.min(500) as u16);
        l.button(&format!("{} · {scale}", tr("Size of text and apps")), tr("Only Windows itself can change this"), tr("Change"), Act::Url("ms-settings:display".into()));
    }
    l.section("Windows");
    l.button(tr("Night light"), tr("Only Windows itself can change this"), tr("Open"), Act::Url("ms-settings:nightlight".into()));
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
fn apps(l: &mut List) {
    use smooth_core::removal::Remove;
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
    let now = st.control.desk.as_ref();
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
    l.button(tr("Colours of Shellite"), "", tr("Open"), Act::Open(What::Settings(Page::Look)));
    l.button(tr("Colours and dark mode of Windows"), tr("Only Windows itself can change this"), tr("Open"), Act::Url("ms-settings:personalization-colors".into()));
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
fn screen_name(s: &smooth_platform::displays::Screen) -> String {
    if s.name.is_empty() {
        tr("Built-in screen").into()
    } else {
        s.name.clone()
    }
}
fn rate_name(hz: u32) -> String {
    let s = smooth_core::screens::rate_name(hz);
    format!("{} Hz", if smooth_core::i18n::decimal_comma() { s.replace('.', ",") } else { s })
}
/// The screens as they stand on the desk.
fn arrangement(l: &mut List, all: &[smooth_platform::displays::Screen]) {
    let Some(r) = l.strip(150.0) else { return };
    let (r, c) = (r.inset(0.0, 3.0), l.ui.c);
    l.ui.p.fill(r, 14.0, c.card);
    let edge = |f: fn(&smooth_core::screens::Place) -> i32, max: bool| {
        let v = all.iter().map(|s| f(&s.place));
        if max { v.max() } else { v.min() }.unwrap_or(0) as f32
    };
    let (x, y) = (edge(|p| p.x, false), edge(|p| p.y, false));
    let (w, h) = ((edge(|p| p.x + p.w, true) - x).max(1.0), (edge(|p| p.y + p.h, true) - y).max(1.0));
    let k = ((r.w - 40.0) / w).min((r.h - 28.0) / h);
    let at = r.center(w * k, h * k);
    for (i, s) in all.iter().enumerate() {
        let p = s.place;
        let q = rect(at.x + (p.x as f32 - x) * k, at.y + (p.y as f32 - y) * k, p.w as f32 * k, p.h as f32 * k).inset(2.0, 2.0);
        l.ui.p.fill(q, 6.0, if i == 0 { c.accent.alpha(0.3) } else { c.track });
        l.ui.center(&(i + 1).to_string(), q, 15.0, 600, c.text);
    }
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
            let on = d.id == s.input;
            if let Some(r) = l.card(&d.name, if on { tr("In use") } else { "" }, 0.0, 20.0) {
                if on {
                    let c = l.ui.c.accent;
                    l.ui.glyph(g::CHECK, rect(r.right() - 36.0, r.y, 20.0, r.h), 13.0, c);
                }
            }
        }
        if !s.input.is_empty() {
            volume(l, s.input_volume, s.input_muted, g::MIC, Slide::Input, Act::MuteInput);
        }
        l.button(tr("Use another microphone"), tr("Only Windows itself can change this"), tr("Choose"), Act::Classic("mmsys.cpl,,1"));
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
