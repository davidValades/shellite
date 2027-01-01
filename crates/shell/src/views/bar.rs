//! The bar: the islands and the pill at rest.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::Align;
use smooth_core::agents::Phase;
use smooth_core::badges;
use smooth_core::color::rgb;
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Ai, Count, Detail, DiskShows, Island};
use smooth_core::date::{countdown, minutes, Date};
use smooth_core::feeds::Sky;
use smooth_core::i18n::{plural, span, tr, weekday_short};
use smooth_core::{rect, Rect};

pub const H: f32 = 40.0;
pub const PILL_H: f32 = 46.0;
pub const TOAST_H: f32 = 64.0;
pub const TOAST_EAR: f32 = 18.0;
pub const SLOT: f32 = 42.0;
/// The sprite of the mark, among those of the apps.
const START: &str = "start:";
/// The picture of a screenshot in the pill.
const SHOT_H: f32 = 34.0;
const SHOT_GAP: f32 = 6.0;
pub const SHOT_ROUND: f32 = 10.0;
pub const CODE_SIZE: (f32, f32) = (400.0, 196.0);

/// Lays things out from left to right. Without a painter it only measures.
struct Flow<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    c: Palette,
    x: f32,
    h: f32,
}
impl<'a, 'p> Flow<'_, 'a, 'p> {
    fn add(&mut self, w: f32, f: impl FnOnce(&mut Ui<'a, 'p>, Rect)) {
        let r = rect(self.x, 0.0, w, self.h);
        if let Some(ui) = &mut self.ui {
            f(ui, r);
        }
        self.x += w;
    }
    fn gap(&mut self, w: f32) {
        self.x += w;
    }
    fn text(&mut self, s: &str, size: f32, weight: u16, col: Color) {
        self.sized(s, s, size, weight, col);
    }
    /// Text in the space `like` would take, so that the island does not twitch with every digit.
    fn sized(&mut self, s: &str, like: &str, size: f32, weight: u16, col: Color) {
        let w = self.sh.measure(s, size, weight, None).0;
        let w = if s == like { w } else { w.max(self.sh.measure(like, size, weight, None).0) };
        self.add(w.ceil() + 1.0, |ui, r| ui.text(s, r, size, weight, col));
    }
    fn icon(&mut self, glyph: char, size: f32, col: Color) {
        self.add(size + 2.0, |ui, r| ui.glyph(glyph, r, size, col));
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, i: Island) -> (f32, f32) {
    let h = if i == Island::Pill { PILL_H } else { H };
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h };
    island(&mut f, st, ctx, i);
    (f.x.ceil(), h)
}
pub fn toast_size(st: &State, sh: &Shared) -> (f32, f32) {
    let mut f = Flow { ui: None, sh, c: st.pal, x: 0.0, h: TOAST_H };
    toast_flow(&mut f, st, None);
    let n = st.toast.as_ref().map_or(0, |t| note_buttons(st, &t.note).len()) as f32;
    let row = if n > 0.0 { NOTE_ROW } else { 0.0 };
    (f.x.ceil().max(n * 108.0 + 28.0).max(1.0), TOAST_H + row)
}
/// The height of a row of buttons under a notification.
pub const NOTE_ROW: f32 = 40.0;
/// What can be done with a notification: a glyph, the words and the act.
pub fn note_buttons(st: &State, n: &smooth_platform::notify::Note) -> Vec<(Option<char>, String, Act)> {
    // Writing needs the list in the panel, which can be switched off.
    let reply = n.answer.reply.iter().filter(|_| st.cfg.home.notifications).map(|_| (Some(g::EDIT), tr("Reply").to_string(), Act::NoteReply(n.id)));
    reply.chain(n.answer.buttons.iter().enumerate().map(|(i, b)| (None, b.label.clone(), Act::NotePress(n.id, i)))).collect()
}
pub fn note_row(ui: &mut Ui, n: &smooth_platform::notify::Note, r: Rect) {
    let buttons = note_buttons(ui.st, n);
    let busy = ui.st.answering.contains(&n.id);
    for ((glyph, label, act), r) in buttons.iter().zip(r.columns(buttons.len(), 8.0)) {
        ui.button(r, *glyph, label, if busy { Kind::Quiet } else { Kind::Normal }, act.clone());
    }
}
pub fn toast_draw(ui: &mut Ui) {
    let Some(t) = &ui.st.toast else { return };
    let mut a = ui.p.area();
    let mut row = a;
    let head = a.h.min(TOAST_H);
    a = row.cut_top(head);
    let act = match &t.to {
        To::Sender => Act::NoteOpen(t.note.id),
        To::Thread(id) => Act::Agent(id.clone()),
        To::Update => Act::Open(What::Update),
        To::Drives => Act::Open(What::Quick(Quick::Drives)),
        To::Network => Act::Open(What::Settings(Page::Network)),
        To::Balloon(_) => Act::BalloonOpen,
    };
    let label = format!("{}: {}. {}", t.note.app, t.note.title, t.note.body);
    let s = ui.spot(a, &label, a.h / 2.0, act);
    s.glow = None;
    s.alt = Act::NoteDismiss(t.note.id);
    let (st, c, h) = (ui.st, ui.c, a.h);
    let sh = ui.p.shared();
    toast_flow(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h }, st, Some(a.w));
    if row.h > 0.0 {
        note_row(ui, &t.note, rect(row.x + 14.0, row.y - 4.0, row.w - 28.0, 32.0));
    }
}
pub fn draw(ui: &mut Ui, i: Island) {
    let (st, ctx, c, h) = (ui.st, ui.ctx, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    if let Some(whole) = whole(st, i) {
        let a = ui.p.area();
        let s = ui.spot(a, &whole.0, a.h / 2.0, whole.1);
        s.alt = Act::Open(What::Menu(Menu::Bar));
        s.detail = if i.metric() {
            st.metric_bar()
                .members(i)
                .into_iter()
                .filter(|m| m.metric() && st.available(*m))
                .map(|m| format!("{} {}", super::settings::island_name(m), metric_value(st, m)))
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            detail(st, i)
        };
        s.take = st.shot.map(|s| s.id).filter(|_| i == Island::Pill && st.pill() == Pill::Shot);
        // Without words on it, it says them when pointed at.
        s.tip = match i {
            Island::Ai if st.cfg.ai.detail == Detail::Rings => Some(s.detail.clone()),
            Island::ShowDesktop => Some(s.label.clone()),
            _ => None,
        };
    }
    island(&mut Flow { ui: Some(ui), sh, c, x: 0.0, h }, st, ctx, i);
}

/// What an island says, in words.
fn detail(st: &State, i: Island) -> String {
    let s = &st.stats;
    match i {
        Island::Game => st.game_title.clone().unwrap_or_default(),
        Island::Disk => s.disks.first().map_or(String::new(), |d| match st.cfg.bar.disk {
            DiskShows::Free => format!("{}: {}", d.letter, tr("{} free").replace("{}", &bytes(d.free))),
            DiskShows::Activity => format!("{}: {}", d.letter, tr("{} active").replace("{}", &percent(d.busy))),
        }),
        Island::Network => format!("{} {}, {} {}", tr("Download"), speed(s.down), tr("Upload"), speed(s.up)),
        Island::Ai => {
            let all: Vec<_> = on_bar(st).map(|(p, w)| format!("{} {}", p.name, percent(st.cfg.ai.shown(w.used / 100.0)))).collect();
            let what = if st.cfg.ai.count == Count::Left && !all.is_empty() { format!("{} ", tr("Left:")) } else { String::new() };
            what + &all.join(", ")
        }
        Island::ScreenTime => span(st.screen.total(Date::of(st.now))),
        _ => String::new(),
    }
}

/// The number and the line of a measurement.
type Metric = (Island, Option<i32>, [u8; CHART]);
/// Compare the displayed numbers and quantised lines, without formatting
/// the chart as text or counting bytes that only the open panel shows.
#[derive(Debug, PartialEq)]
pub enum Reading {
    Metrics(Vec<Metric>),
    Disk(String, Option<(u8, bool, bool)>),
    Network(String),
}
impl Reading {
    /// Different enough to paint it now. `step`: by how many points a load has to differ. A processor wanders by a few all the
    /// time, and following that costs more than anything else here. It is painted all the same after a while, see `METERS`.
    pub fn matters(&self, was: &Reading, step: u32) -> bool {
        let (Reading::Metrics(now), Reading::Metrics(was)) = (self, was) else { return self != was };
        let far = |(n, w): (&Metric, &Metric)| match (n.1, w.1) {
            _ if n.0 != w.0 => true,
            (Some(a), Some(b)) => a.abs_diff(b) >= if matches!(n.0, Island::Temperature | Island::GpuTemperature) { 2 } else { step },
            (a, b) => a != b,
        };
        now.len() != was.len() || now.iter().zip(was).any(far)
    }
}

/// What the islands with measurements on the bar show now.
pub fn readings(st: &State) -> Vec<(Island, Reading)> {
    let bar = st.metric_bar();
    let mut out = Vec::new();
    for &i in &bar.order {
        let reading = match i {
            m if m.metric() && bar.leader(m) == m => {
                let members = bar.members(m);
                let mut metrics = Vec::with_capacity(members.len());
                for member in members.into_iter().filter(|x| x.metric() && st.available(*x)) {
                    let line = history::<CHART>(st, member).map(|v| (v * 36.).round() as u8);
                    metrics.push((member, metric_number(st, member), line));
                }
                Reading::Metrics(metrics)
            }
            Island::Disk => {
                let gauge = st.stats.disks.first().map(|d| {
                    let v = if st.cfg.bar.disk == DiskShows::Activity {
                        d.busy
                    } else if d.total > 0 {
                        1.0 - d.free as f32 / d.total as f32
                    } else {
                        0.0
                    };
                    ((v.clamp(0., 1.) * 100.).round() as u8, v > 0.8, v > 0.92)
                });
                Reading::Disk(detail(st, i), gauge)
            }
            Island::Network => Reading::Network(detail(st, i)),
            _ => continue,
        };
        out.push((i, reading));
    }
    out
}

/// Islands that are one big button: what they are called and what they open.
fn whole(st: &State, i: Island) -> Option<(String, Act)> {
    let w = |s: &'static str| Some((tr(s).to_string(), Act::Toggle(What::Widget(i))));
    match i {
        Island::Pill => Some(match st.pill() {
            Pill::Agents => match st.busy_agents()[..] {
                [a] => (format!("{}: {}", a.title, doing(a.phase)), Act::Agent(a.id.clone())),
                _ => ("T3 Code".into(), st.t3().map_or(Act::Toggle(What::Home), |a| Act::App(a.id.clone()))),
            },
            Pill::Shot => (tr("Screenshot").into(), Act::Open(What::Shot)),
            Pill::Code => (format!("{}: {}", tr("Copy"), st.code.as_ref()?.digits), Act::CopyCode),
            Pill::Media => (st.track.as_ref().map(|t| format!("{} – {}", t.title, t.artist))?, Act::Toggle(What::Home)),
            _ => (tr("Home").to_string(), Act::Toggle(What::Home)),
        }),
        Island::Memory | Island::Cpu | Island::Temperature | Island::Graphics | Island::GpuTemperature => Some((tr("Performance").into(), Act::Toggle(What::Performance(i)))),
        Island::Game => w("Game mode"),
        Island::Disk => w("Disks"),
        Island::Network => w("Network"),

        Island::Ai => w("AI limits"),
        Island::Github => w("GitHub"),
        Island::ScreenTime => w("Screen time"),
        Island::Wallpaper => w("Wallpaper"),
        Island::ShowDesktop => Some((super::settings::island_name(i).into(), Act::ShowDesktop)),
        Island::Status | Island::Apps | Island::Tray => None,
    }
}

/// The AI accounts on the bar, each with the limit that stands for it.
pub(super) fn on_bar(st: &State) -> impl Iterator<Item = (&smooth_core::usage::Plan, smooth_core::usage::Window)> {
    let seats = smooth_core::usage::seats(&st.cfg.ai, &st.accounts);
    smooth_core::usage::ordered(&st.cfg.ai, &st.accounts).into_iter().filter(move |&i| seats[i] == smooth_core::config::Seat::Bar).filter_map(|i| {
        let p = &st.accounts[i];
        Some((p, p.main(st.cfg.ai.number, utc(st))?))
    })
}

pub fn percent(v: f32) -> String {
    smooth_core::i18n::percent((v.clamp(0.0, 1.0) * 100.0).round() as u32)
}
pub fn load_color(c: &Palette, v: f32) -> Color {
    if v > 0.92 {
        c.bad
    } else if v > 0.8 {
        c.warn
    } else {
        c.accent
    }
}
/// The empty part next to it. That is all there is to see of a limit with nothing left, so it has to say so.
pub fn load_track(c: &Palette, v: f32) -> Color {
    if v > 0.8 {
        load_color(c, v).alpha(0.3)
    } else {
        c.track
    }
}
/// How far a limit is used, in words.
pub fn limit(ai: &Ai, used: f32) -> String {
    let p = percent(ai.shown(used / 100.0));
    match ai.count {
        Count::Left => tr("{} left").replace("{}", &p),
        Count::Used => p,
    }
}
pub fn speed(v: f64) -> String {
    format!("{}{}", bytes(v as u64), tr("/s"))
}

pub fn metric_value(st: &State, i: Island) -> String {
    let Some(v) = st.samples(i).back() else { return "—".into() };
    if matches!(i, Island::Temperature | Island::GpuTemperature) {
        format!("{:.0} °C", v * 100.)
    } else {
        percent(*v)
    }
}
/// The number in `metric_value`.
fn metric_number(st: &State, i: Island) -> Option<i32> {
    let v = *st.samples(i).back()?;
    Some(if matches!(i, Island::Temperature | Island::GpuTemperature) { (v * 100.).round_ties_even() } else { (v.clamp(0., 1.) * 100.).round() } as i32)
}
fn temperature_level(st: &State, m: Island) -> Option<f32> {
    if !matches!(m, Island::Temperature | Island::GpuTemperature) {
        return None;
    }
    st.samples(m).back().copied().filter(|v| v.is_finite()).map(|v| v.clamp(0., 1.))
}

pub fn metric_icon(ui: &mut Ui, m: Island, r: Rect, size: f32, tint: f32) -> Color {
    let (glyph, base) = metric_style(m, &ui.c);
    let col = base.mix(ui.c.on_accent, tint);
    ui.glyph(glyph, r, size, col);
    if let Some(level) = temperature_level(ui.st, m) {
        // Match the glass in tools/icons/generate.mjs (24-unit viewBox).
        // The bulb is zero and the highest graduation is 100 °C.
        let k = size / 24.;
        let x = r.cx() - 1.7 * k;
        let y = r.cy() + 5.2 * k;
        let height = (2.25 + 9.55 * level) * k;
        ui.p.fill(rect(x - 1.05 * k, y - height, 2.1 * k, height), 1.05 * k, col);
        ui.p.circle(x, y, 2.25 * k, col);
    }
    col
}

fn metric_style(i: Island, c: &Palette) -> (char, Color) {
    let (glyph, tint) = match i {
        Island::Game => (g::GAME, 0x68e8ad),
        Island::Cpu => (g::CPU, 0x73caff),
        Island::Memory => (g::MEMORY, 0xbca4ff),
        Island::GpuTemperature => ('\u{E9CA}', 0x77ebca),
        Island::Temperature => ('\u{E9CA}', 0xffbf80),
        _ => (g::SCREEN, 0x77ebca),
    };
    (glyph, if c.text.luminance() < 0.45 { rgb(tint).mix(Color::BLACK, 0.5) } else { rgb(tint) })
}
pub fn history<const N: usize>(st: &State, i: Island) -> [f32; N] {
    let h = st.samples(i);
    let mut line = [h.front().copied().unwrap_or_default().clamp(0., 1.); N];
    for (point, value) in line.iter_mut().rev().zip(h.iter().rev()) {
        *point = value.clamp(0., 1.);
    }
    line
}

const CHART: usize = 30;
fn gauge(f: &mut Flow, v: f32, glyph: char) {
    let c = f.c;
    f.add(24.0, |ui, r| {
        ui.p.ring(r.cx(), r.cy(), 11.0, 2.4, v, load_color(&c, v), c.track);
        ui.glyph(glyph, r, 10.0, c.dim);
    });
}

pub fn sky_glyph(s: Sky, day: bool) -> &'static str {
    match s {
        Sky::Clear if day => "☀️",
        Sky::Clear => "🌙",
        Sky::Partly if day => "⛅",
        Sky::Partly | Sky::Cloudy => "☁️",
        Sky::Fog => "🌫️",
        Sky::Rain => "🌧️",
        Sky::Snow => "🌨️",
        Sky::Storm => "⛈️",
    }
}
pub fn degrees(st: &State, t: f32) -> String {
    let t = if st.cfg.weather.units == smooth_core::config::Units::Fahrenheit { t * 1.8 + 32.0 } else { t };
    format!("{}°", t.round() as i32)
}
pub fn net_glyph(st: &State) -> char {
    let n = &st.net;
    if n.name.is_empty() {
        g::OFFLINE
    } else if n.wireless {
        g::WIFI[n.bars.min(4) as usize]
    } else {
        g::ETHERNET
    }
}
pub fn volume_glyph(st: &State) -> char {
    let s = &st.sound;
    match (s.volume * 100.0) as u32 {
        _ if s.muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    }
}
pub fn battery_glyph(b: &smooth_platform::power::Battery) -> char {
    let i = (b.percent as usize + 5) / 10;
    if b.plugged {
        g::CHARGING[i.min(10)]
    } else {
        g::BATTERY[i.min(10)]
    }
}

fn pinned_tray(st: &State) -> impl Iterator<Item = usize> + '_ {
    st.cfg.bar.tray_pins.iter().filter_map(|key| st.tray.iter().position(|t| t.available() && t.pin_key == *key))
}

fn tray(f: &mut Flow, st: &State, ctx: Ctx) {
    let pins: Vec<_> = pinned_tray(st).collect();
    if pins.is_empty() {
        return;
    }
    let slots = ((ctx.w * 0.18 / 32.0) as usize).max(2);
    let visible = if pins.len() > slots { slots - 1 } else { pins.len() };
    f.gap(5.0);
    for &i in &pins[..visible] {
        f.add(32.0, |ui, r| super::quick::tray_icon(ui, i, r.center(32.0, 32.0)));
    }
    if visible < pins.len() {
        f.add(36.0, |ui, r| {
            let q = r.center(36.0, 32.0);
            ui.center(&format!("+{}", pins.len() - visible), q, 12.0, 600, ui.c.dim);
            ui.spot(q, tr("In the background"), 11.0, Act::Open(What::Quick(Quick::Main)));
        });
    }
    f.gap(5.0);
}

fn island(f: &mut Flow, st: &State, ctx: Ctx, i: Island) {
    let c = f.c;
    let day = Date::of(st.now);
    match i {
        Island::Pill => return pill(f, st),
        Island::Apps => return apps(f, st, ctx),
        Island::Tray => return tray(f, st, ctx),
        Island::ShowDesktop => return f.add(H, |ui, r| ui.glyph(g::SCREEN, r, 18.0, c.text)),
        Island::Status => {
            f.gap(6.0);
            let chunk = |f: &mut Flow, label: &str, detail: String, act: Act, draw: &mut dyn FnMut(&mut Flow)| {
                let from = f.x;
                // The clickable area goes under what is drawn, so reserve it first.
                f.gap(9.0);
                draw(f);
                f.gap(9.0);
                let r = rect(from, 4.0, f.x - from, f.h - 8.0);
                if let Some(ui) = &mut f.ui {
                    let s = ui.spot(r, label, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::Bar));
                    s.detail = detail;
                }
            };
            if let Some(w) = &st.weather {
                chunk(f, tr("Weather"), degrees(st, w.temp), Act::Toggle(What::Weather), &mut |f| {
                    f.text(sky_glyph(w.sky, w.day), 14.0, 400, c.text);
                    f.gap(5.0);
                    f.text(&degrees(st, w.temp), 13.0, 600, c.text);
                });
            }
            let now = format!("{}, {}", if st.net.name.is_empty() { tr("Not connected") } else { &st.net.name }, percent(st.sound.volume));
            chunk(f, tr("Quick settings"), now, Act::Toggle(What::Quick(Quick::Main)), &mut |f| {
                if !st.in_use.microphone.is_empty() {
                    f.icon(g::MIC, 13.0, c.warn);
                    f.gap(7.0);
                }
                if !st.in_use.camera.is_empty() {
                    f.icon(g::CAMERA, 13.0, c.good);
                    f.gap(7.0);
                }
                f.icon(net_glyph(st), 15.0, if st.net.online { c.text } else { c.dim });
                f.gap(8.0);
                f.icon(volume_glyph(st), 15.0, if st.sound.muted { c.dim } else { c.text });
                if let Some(b) = &st.battery {
                    f.gap(8.0);
                    f.icon(battery_glyph(b), 17.0, if b.percent <= 10 && !b.plugged { c.bad } else { c.text });
                    f.gap(3.0);
                    f.sized(&smooth_core::i18n::percent(b.percent), "88%", 12.5, 400, c.dim);
                }
            });
            let now = smooth_core::i18n::long_date(day) + ", " + &st.clock(minutes(st.now));
            chunk(f, tr("Home"), now, Act::Toggle(What::Home), &mut |f| {
                f.text(&format!("{} {}", weekday_short(day.weekday()), day.d), 13.0, 400, c.dim);
                f.gap(7.0);
                f.sized(&st.clock(minutes(st.now)), &st.clock(20 * 60), 13.5, 600, c.text);
            });
            f.gap(6.0);
            return;
        }
        _ => {}
    }
    f.gap(10.0);
    match i {
        m if m.groupable() => {
            let members = st.metric_bar().members(i);
            let compact = ctx.w < 1400. && st.metric_bar().order.iter().filter(|x| x.metric() && st.available(**x)).count() >= 4;
            if compact {
                f.x = 6.;
            }
            let gap = if compact { 3. } else { 7. };
            let attached = members.iter().any(|m| m.metric() && st.available(*m));
            let mut previous = None;
            for m in members.iter().copied().filter(|x| st.available(*x)) {
                let last = previous.replace(m);
                if m == Island::Game {
                    if last.is_some() {
                        f.gap(4.);
                    }
                    f.add(if attached { 32. } else { 22. }, |ui, r| {
                        ui.glyph(g::GAME, r, 19., if st.game_title.is_some() { c.good } else { c.dim });
                        if i != Island::Game {
                            let spot = ui.spot(r.inset(-3., 0.), tr("Game mode"), 14., Act::Toggle(What::Widget(Island::Game)));
                            spot.detail = st.game_title.clone().unwrap_or_default();
                            spot.alt = Act::Open(What::Menu(Menu::Bar));
                        }
                    });
                    continue;
                }
                if last == Some(Island::Game) {
                    f.gap(4.);
                } else if last.is_some() {
                    f.gap(gap);
                    f.add(1., |ui, r| ui.p.fill(r.inset(0., 11.), 0., c.track));
                    f.gap(gap)
                }
                let (_, col) = metric_style(m, &c);
                let thermal = matches!(m, Island::Temperature | Island::GpuTemperature);
                if compact {
                    f.add(46., |ui, r| {
                        let mut label = rect(r.x, r.y + 4., r.w, 17.);
                        metric_icon(ui, m, label.cut_left(15.), if thermal { 15. } else { 13. }, 0.);
                        ui.center(&metric_value(st, m).replace(" °C", "°"), label, 11., 600, c.text);
                        ui.p.chart(rect(r.x + 2., r.y + 21., r.w - 4., 12.), &history::<CHART>(st, m), 1.3, col, true);
                    });
                    continue;
                }
                f.add(18., |ui, r| {
                    metric_icon(ui, m, r, if thermal { 18. } else { 16. }, 0.);
                });
                f.gap(5.);
                f.add(43., |ui, r| ui.p.chart(r.inset(0., 10.), &history::<CHART>(st, m), 1.5, col, true));
                f.gap(4.);
                f.sized(&metric_value(st, m), if thermal { "100 °C" } else { "100%" }, 12., 600, c.text);
            }
            if compact {
                f.gap(if i == Island::Game { 12. } else { 6. });
                return;
            }
        }
        Island::Disk => {
            let d = st.stats.disks.first().cloned().unwrap_or_default();
            match st.cfg.bar.disk {
                DiskShows::Free => {
                    let v = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                    gauge(f, v, g::DISK);
                    f.gap(8.0);
                    f.text(&bytes(d.free), 13.0, 600, c.text);
                    f.gap(5.0);
                    f.text(tr("free"), 12.5, 400, c.dim);
                }
                DiskShows::Activity => {
                    gauge(f, d.busy, g::DISK);
                    f.gap(8.0);
                    f.sized(&percent(d.busy), "88%", 13.0, 600, c.text);
                }
            }
        }

        Island::Network => {
            for (glyph, v) in [('↓', st.stats.down), ('↑', st.stats.up)] {
                f.icon(if glyph == '↓' { '\u{E74B}' } else { '\u{E74A}' }, 13., c.accent);
                f.gap(4.0);
                f.sized(&speed(v), "88.8 MB/s", 12.5, 400, c.text);
                f.gap(if glyph == '↓' { 8.0 } else { 0.0 });
            }
        }
        Island::Ai => {
            let mut any = false;
            let cfg = &st.cfg.ai;
            if cfg.detail == Detail::Rings && on_bar(st).next().is_some() {
                // One small thing, quiet until a limit is nearly used up. The rest is a click away.
                f.x = (f.h - 24.0) / 2.0;
                f.add(24.0, |ui, r| {
                    for (i, (_, w)) in on_bar(st).take(3).enumerate() {
                        let v = w.used / 100.0;
                        ui.p.ring(r.cx(), r.cy(), 10.6 - 3.7 * i as f32, 2.3, cfg.shown(v), if v > 0.8 { load_color(&c, v) } else { c.dim }, load_track(&c, v));
                    }
                });
                f.x += (f.h - 24.0) / 2.0;
                return;
            }
            for (p, w) in on_bar(st) {
                let v = w.used / 100.0;
                let shown = cfg.shown(v);
                f.gap(if any { 12.0 } else { 0.0 });
                any = true;
                f.add(20.0, |ui, r| ui.p.ring(r.cx(), r.cy(), 8.5, 3.0, shown, load_color(&c, v), load_track(&c, v)));
                f.gap(7.0);
                if cfg.detail == Detail::Names {
                    f.text(&p.name, 12.5, 400, c.dim);
                    f.gap(5.0);
                }
                f.sized(&percent(shown), "88%", 13.0, 600, c.text);
            }
            if !any {
                f.icon(g::BOLT, 14.0, c.dim);
                f.gap(7.0);
                f.text(tr("AI limits"), 12.5, 400, c.dim);
            }
        }
        Island::Github => {
            let today = st.github.iter().find(|d| d.0 == day).map_or(0, |d| d.2);
            f.icon(g::CODE, 14.0, c.dim);
            f.gap(8.0);
            f.text(&today.to_string(), 13.0, 600, c.text);
            f.gap(5.0);
            f.text(tr("today"), 12.5, 400, c.dim);
            f.gap(9.0);
            for i in (0..7).rev() {
                let level = st.github.iter().find(|d| d.0 == day.add(-i)).map_or(0, |d| d.1);
                f.add(10.0, |ui, r| ui.p.fill(r.center(10.0, 10.0), 3.0, level_color(&c, level)));
                f.gap(if i > 0 { 3.0 } else { 0.0 });
            }
        }
        Island::ScreenTime => {
            for (id, _) in st.screen.top(day, 3) {
                f.add(20.0, |ui, r| ui.picture(&IconRef::App(id), r.center(20.0, 20.0)));
                f.gap(3.0);
            }
            f.gap(5.0);
            f.text(&span(st.screen.total(day)), 13.0, 600, c.text);
        }
        Island::Wallpaper => {
            f.x = 5.0;
            f.add(74.0, |ui, r| {
                let r = r.inset(0.0, 5.0);
                match &st.wallpaper {
                    Some(b) => ui.p.image(b, r, r.h / 2.0, 1.0),
                    None => ui.p.fill(r, r.h / 2.0, c.track),
                }
            });
            f.gap(5.0);
            return;
        }
        _ => {}
    }
    f.gap(14.0);
}

/// Seconds since 1970 in UTC; the state keeps local time.
pub fn utc(_: &State) -> i64 {
    smooth_platform::util::now()
}
pub fn level_color(c: &Palette, level: u8) -> Color {
    match level {
        0 => c.track,
        n => c.accent.alpha([0.35, 0.55, 0.78, 1.0][(n as usize - 1).min(3)]),
    }
}

fn apps(f: &mut Flow, st: &State, ctx: Ctx) {
    let c = f.c;
    let icon = st.cfg.bar.icon_size;
    f.gap(5.0);
    f.add(SLOT, |ui, r| {
        let a = r.center(36.0, 32.0);
        ui.out.sprites.push(Sprite { key: START.into(), r: a.center(icon, icon), draw: Drawn::Mark, magnify: true });
        let s = ui.spot(a, tr("Start"), 11.0, Act::Toggle(What::Start));
        s.alt = Act::Open(What::Menu(Menu::Power));
        s.pic = Some(START.into());
    });
    let tasks = st.tasks_on(ctx.monitor);
    let n = tasks.len().min(ctx.apps);
    for t in &tasks[..n] {
        f.add(SLOT, |ui, r| {
            let name = st.app_name(&t.id);
            let on = t.windows.contains(&st.active);
            let alert = st.alert(t);
            let open = if t.windows.is_empty() { String::new() } else { format!(", {}", plural(t.windows.len() as u64, "window", "windows")) };
            let s = ui.spot(r.center(38.0, 34.0), &format!("{name}{open}{}", st.mark_text(t)), 11.0, Act::App(t.id.clone()));
            s.alt = Act::Open(What::Menu(Menu::App(t.id.clone())));
            s.tip = Some(name.clone());
            s.drag = Some(t.id.clone());
            s.pic = s.drag.clone();
            let icon = rect(r.cx() - icon / 2.0, r.cy() - icon / 2.0 - 1.0, icon, icon);
            let default = if st.task_manager.is_some_and(|h| t.windows.contains(&h)) { crate::icons::TASKS } else { &t.id };
            let key = st.cfg.bar.icons.get(&t.id).map_or(default, String::as_str);
            let draw = match ui.st.icon(key) {
                Some(b) => Drawn::Icon(b, 1.0),
                None => Drawn::Letter(name),
            };
            ui.out.sprites.push(Sprite { key: t.id.clone(), r: icon, draw, magnify: true });
            if let Some(b) = st.badge(t).and_then(|m| m.badge.clone()) {
                let side = (icon.w * 0.56).round();
                ui.out.sprites.push(Sprite { key: format!("badge:{}", t.id), r: rect(icon.right() - side * 0.72, icon.bottom() - side * 0.78, side, side), draw: Drawn::Icon(b, 1.0), magnify: false });
            }
            if let Some(p) = st.progress(t) {
                // It takes the place of the dot. Work without a measure is a full line in a weak colour: nothing moves for it.
                let line = rect(r.cx() - 12.0, r.bottom() - 6.0, 24.0, 3.4);
                let col = match p.phase {
                    badges::Phase::Error => c.bad,
                    badges::Phase::Paused => c.warn,
                    _ => c.accent,
                };
                let track = if p.phase == badges::Phase::Busy { col.alpha(0.5) } else { c.track };
                let key = |part: &str| format!("{part}:{}", t.id);
                // Later dots go below earlier ones.
                if p.percent > 0 {
                    ui.out.sprites.push(Sprite { key: key("done"), r: rect(line.x, line.y, (line.w * p.percent as f32 / 100.0).max(line.h), line.h), draw: Drawn::Dot(col), magnify: false });
                }
                ui.out.sprites.push(Sprite { key: key("track"), r: line, draw: Drawn::Dot(track), magnify: false });
            } else if !t.windows.is_empty() {
                let w = if on {
                    16.0
                } else if t.windows.len() > 1 {
                    9.0
                } else {
                    4.0
                };
                let col = if alert {
                    c.warn
                } else if on {
                    c.accent
                } else {
                    c.faint
                };
                ui.out.sprites.push(Sprite { key: format!("dot:{}", t.id), r: rect(r.cx() - w / 2.0, r.bottom() - 6.0, w, 3.4), draw: Drawn::Dot(col), magnify: false });
            }
        });
    }
    if n < tasks.len() {
        f.add(SLOT, |ui, r| {
            let alert = tasks[n..].iter().any(|t| st.alert(t));
            ui.glyph(g::MORE, r, 16.0, if alert { c.warn } else { c.dim });
            ui.spot(r.center(36.0, 32.0), tr("More apps"), 11.0, Act::Toggle(What::Widget(Island::Apps)));
        });
    }
    f.gap(5.0);
}

/// What an agent is up to.
pub fn doing(p: Phase) -> &'static str {
    match p {
        Phase::Question => tr("Waiting for your answer"),
        Phase::Approval => tr("Waiting for your permission"),
        Phase::Failed => tr("Stopped by an error"),
        Phase::Done => tr("Finished"),
        Phase::Working | Phase::Idle => tr("At work"),
    }
}
pub fn greeting(st: &State) -> String {
    let hello = match minutes(st.now) / 60 {
        5..=11 => tr("Good morning"),
        12..=17 => tr("Good afternoon"),
        18..=22 => tr("Good evening"),
        _ => tr("Good night"),
    };
    let name = if st.cfg.general.name.is_empty() { st.user.split(' ').next().unwrap_or("") } else { &st.cfg.general.name };
    if name.is_empty() {
        hello.into()
    } else {
        format!("{hello}, {name}")
    }
}
/// The colour of the album cover, if that is wanted and there is one.
pub fn music_color(st: &State) -> Color {
    st.cover.as_ref().and_then(|c| c.2).filter(|_| st.cfg.look.album_colour && !st.pal.edges).unwrap_or(st.pal.accent)
}

/// Where the picture of a screenshot sits in the pill.
pub fn shot_place(st: &State) -> Option<Rect> {
    let p = st.stash.get(st.shot?.id)?.picture?;
    let w = (SHOT_H * p.w as f32 / p.h.max(1) as f32).clamp(SHOT_H, 64.0).round();
    Some(rect(SHOT_GAP, (PILL_H - SHOT_H) / 2.0, w, SHOT_H))
}

fn pill(f: &mut Flow, st: &State) {
    let c = f.c;
    match st.pill() {
        Pill::Idle => {
            f.gap(18.0);
            f.add(8.0, |ui, r| ui.p.circle(r.cx(), r.cy(), 3.5, c.accent));
            f.gap(9.0);
            f.text(&greeting(st), 13.5, 600, c.text);
            f.gap(20.0);
        }
        Pill::Agents => {
            let list = st.busy_agents();
            let Some(a) = list.first() else { return };
            let waits = a.phase.waits();
            f.gap(11.0);
            f.add(26.0, |ui, r| match st.t3() {
                Some(a) => ui.picture(&IconRef::App(a.id.clone()), r.center(26.0, 26.0)),
                None => ui.glyph(g::CODE, r, 16.0, c.dim),
            });
            f.gap(10.0);
            let n = list.len() as u64;
            let title = match n {
                1 => a.title.clone(),
                _ if waits => plural(n, "agent waits for you", "agents wait for you"),
                _ => plural(n, "agent at work", "agents at work"),
            };
            let w = f.sh.measure(&title, 13.0, 600, None).0.ceil() + 2.0;
            f.add(w.clamp(60.0, 230.0), |ui, r| {
                if n > 1 {
                    return ui.text(&title, r, 13.0, 600, if waits { c.warn } else { c.text });
                }
                ui.text(&title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(doing(a.phase), rect(r.x, 23.0, r.w, 16.0), 11.5, 400, if waits { c.warn } else { c.dim });
            });
            f.gap(18.0);
        }
        Pill::Media => {
            let Some(t) = &st.track else { return };
            f.gap(8.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                match &st.cover {
                    Some(k) => ui.p.image(&k.1, r, 9.0, 1.0),
                    None => ui.picture(&IconRef::App(t.app.clone()), r),
                }
            });
            f.gap(10.0);
            let w = f.sh.measure(&t.title, 13.0, 600, None).0.max(f.sh.measure(&t.artist, 11.5, 400, None).0).ceil() + 2.0;
            let shown = w.clamp(60.0, 210.0);
            f.add(shown, |ui, r| {
                let full = ui.p.measure(&t.title, 13.0, 600);
                let (title, artist) = if t.artist.is_empty() { (r, None) } else { (rect(r.x, 6.0, r.w, 18.0), Some(rect(r.x, 23.0, r.w, 16.0))) };
                let style = Ui::style(13.0, 600, c.text, Align::Left);
                if full > r.w && st.cfg.look.marquee && st.look.animations {
                    ui.out.marquee = Some((title, t.title.clone(), style));
                } else {
                    ui.p.text(&t.title, title, style);
                }
                if let Some(a) = artist {
                    ui.text(&t.artist, a, 11.5, 400, c.dim);
                }
            });
            f.gap(14.0);
            f.add(26.0, |ui, r| ui.out.wave = Some((r.center(26.0, 20.0), music_color(st))));
            f.gap(16.0);
        }
        Pill::Timer => {
            let Some(t) = &st.timer else { return };
            let left = t.left().as_secs_f32();
            f.gap(10.0);
            f.add(28.0, |ui, r| {
                ui.p.ring(r.cx(), r.cy(), 12.0, 3.0, left / t.total.max(1) as f32, c.accent, c.track);
                ui.glyph(if t.focus { g::FOCUS } else { g::TIMER }, r, 11.0, c.dim);
            });
            f.gap(10.0);
            f.sized(&countdown(left.ceil() as i64), &countdown(t.total), 15.0, 600, c.text);
            f.gap(8.0);
            f.text(
                if t.paused.is_some() {
                    tr("Paused")
                } else if t.focus {
                    tr("Focus")
                } else {
                    tr("Timer")
                },
                12.5,
                400,
                c.dim,
            );
            f.gap(10.0);
            f.add(30.0, |ui, r| {
                let r = r.center(30.0, 30.0);
                let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
                ui.icon_button(r, gl, l, Act::TimerPause);
            });
            f.gap(8.0);
        }
        Pill::Shot => {
            let Some((shot, item, place)) = st.shot.and_then(|s| Some((s, st.stash.get(s.id)?, shot_place(st)?))) else { return };
            f.gap(SHOT_GAP);
            f.add(place.w, |ui, r| {
                let r = r.center(place.w, place.h);
                match item.face().and_then(|p| st.icon(&format!("{}{p}", crate::icons::BIG))) {
                    Some(b) if !shot.away => {
                        ui.p.image(&b, r, SHOT_ROUND, 1.0);
                        ui.p.stroke(r, SHOT_ROUND, 1.0, c.line);
                    }
                    // Its place, until it is there.
                    _ => ui.p.fill(r, SHOT_ROUND, c.track),
                }
            });
            f.gap(11.0);
            let (title, sub) = (tr("Screenshot"), tr("Drag it anywhere"));
            let w = f.sh.measure(title, 13.0, 600, None).0.max(f.sh.measure(sub, 11.5, 400, None).0).ceil() + 2.0;
            f.add(w, |ui, r| {
                ui.text(title, rect(r.x, 6.0, r.w, 18.0), 13.0, 600, c.text);
                ui.text(sub, rect(r.x, 23.0, r.w, 16.0), 11.5, 400, c.dim);
            });
            f.gap(20.0);
        }
        Pill::Code => {
            let Some(k) = &st.code else { return };
            f.gap(18.0);
            f.icon(g::KEY, 14.0, c.dim);
            f.gap(9.0);
            f.text(&spaced(&k.digits), 16.0, 600, c.text);
            f.gap(10.0);
            f.icon(if k.copied { g::CHECK } else { g::COPY }, 14.0, if k.copied { c.good } else { c.dim });
            f.gap(18.0);
        }
        Pill::Volume => {
            let v = if st.sound.muted { 0.0 } else { st.sound.volume };
            f.gap(16.0);
            f.icon(volume_glyph(st), 16.0, c.text);
            f.gap(12.0);
            f.add(130.0, |ui, r| {
                let b = rect(r.x, r.cy() - 3.0, r.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(if v > 0.0 { 6.0 } else { 0.0 }), b.h), 3.0, c.accent);
            });
            f.gap(12.0);
            f.sized(&percent(v), "100%", 13.0, 600, c.text);
            f.gap(16.0);
        }
        Pill::Next(start, title) => {
            let min = (start - st.now + 59) / 60;
            f.gap(16.0);
            f.icon(g::CALENDAR, 15.0, c.accent);
            f.gap(10.0);
            let w = f.sh.measure(&title, 13.0, 600, None).0.min(210.0).ceil() + 1.0;
            f.add(w, |ui, r| ui.text(&title, r, 13.0, 600, c.text));
            f.gap(8.0);
            f.text(&if min > 0 { tr("in {}").replace("{}", &format!("{min} {}", tr("min"))) } else { tr("now").to_string() }, 12.5, 400, c.dim);
            f.gap(18.0);
        }
    }
}

fn toast_flow(f: &mut Flow, st: &State, max_w: Option<f32>) {
    let Some(Toast { note: n, .. }) = &st.toast else { return };
    let c = f.c;
    const CHROME: f32 = 18.0 + 32.0 + 13.0 + 8.0 + 30.0 + 14.0;
    f.gap(18.0);
    f.add(32.0, |ui, r| match smooth_core::color::Color::parse(&n.body) {
        _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
        Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
        None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
        None => ui.glyph(g::BELL, r, 20.0, c.dim),
    });
    f.gap(13.0);
    let body = n.body.replace('\n', " · ");
    let title = if n.title.is_empty() { &n.app } else { &n.title };
    let sub = if body.is_empty() { &n.app } else { &body };
    let text_w = f.sh.measure(title, 13.5, 600, None).0.max(f.sh.measure(sub, 12.5, 400, None).0).clamp(150.0, 330.0).ceil() + 2.0;
    let w = max_w.map_or(text_w, |m| text_w.min((m - CHROME).max(40.0)));
    f.add(w, |ui, r| {
        ui.text(title, rect(r.x, 12.0, r.w, 20.0), 13.5, 600, c.text);
        ui.text(sub, rect(r.x, 32.0, r.w, 18.0), 12.5, 400, c.dim);
    });
    f.gap(8.0);
    f.add(30.0, |ui, r| {
        ui.icon_button(r.center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
    });
    f.gap(14.0);
}

/// `482913` → `482 913`.
pub fn spaced(d: &str) -> String {
    let n = d.chars().count();
    if n < 5 || d.contains(['-', ' ']) {
        return d.into();
    }
    d.chars().take(n / 2).chain([' ']).chain(d.chars().skip(n / 2)).collect()
}

/// A one-time code from a notification.
pub fn code(ui: &mut Ui) {
    let Some(k) = &ui.st.code else { return };
    let c = ui.c;
    let mut a = ui.p.area().inset(22.0, 20.0);
    let mut head = a.cut_top(22.0);
    ui.icon_button(head.cut_right(24.0), g::CLOSE, tr("Close"), Act::Close);
    ui.glyph(g::KEY, head.cut_left(18.0), 14.0, c.dim);
    head.cut_left(8.0);
    ui.text(&tr("Code from {}").replace("{}", &k.from), head, 13.0, 400, c.dim);
    a.cut_top(16.0);
    let row = a.cut_top(60.0);
    let n = k.digits.chars().count();
    let half = if n >= 5 { n / 2 } else { n };
    let (w, gap, mid) = (((row.w - 16.0) / n as f32 - 6.0).min(48.0), 6.0, 14.0);
    let total = n as f32 * w + (n as f32 - 1.0) * gap + if half < n { mid - gap } else { 0.0 };
    let mut x = row.cx() - total / 2.0;
    for (i, ch) in k.digits.chars().enumerate() {
        let r = rect(x, row.y, w, row.h);
        ui.p.fill(r, 13.0, if k.copied { c.good.alpha(0.22) } else { c.card });
        ui.center(&ch.to_string(), r, 28.0, 600, if k.copied { c.good } else { c.text });
        x += w + if i + 1 == half { mid } else { gap };
    }
    let b = a.cut_bottom(38.0);
    let (gl, l) = if k.copied { (g::CHECK, tr("Copied")) } else { (g::COPY, tr("Copy")) };
    ui.button(b, Some(gl), l, if k.copied { Kind::Normal } else { Kind::Primary }, Act::CopyCode);
}

#[cfg(test)]
mod tests {
    #[test]
    fn show_desktop_is_a_button_without_a_panel() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let st = State::new(Default::default(), look);
        assert!(matches!(whole(&st, Island::ShowDesktop), Some((_, Act::ShowDesktop))));
    }

    #[test]
    fn thermometer_tracks_each_sensor_and_limits_only_the_fill() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        assert_eq!(temperature_level(&st, Island::Temperature), None);
        st.temperatures.extend([0.75, 0.42]);
        st.gpu_temperatures.push_back(0.83);
        assert_eq!(temperature_level(&st, Island::Temperature), Some(0.42));
        assert_eq!(temperature_level(&st, Island::GpuTemperature), Some(0.83));
        st.temperatures.push_back(1.05);
        assert_eq!(temperature_level(&st, Island::Temperature), Some(1.));
        assert_eq!(metric_value(&st, Island::Temperature), "105 °C");
    }

    #[test]
    fn activity_repaints_when_the_gauge_changes_colour_at_the_same_percent() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order = vec![Island::Disk];
        st.cfg.bar.disk = DiskShows::Activity;
        st.stats.disks.push(smooth_platform::stats::Disk { letter: 'C', busy: 0.799, ..Default::default() });
        let before = readings(&st);
        st.stats.disks[0].busy = 0.801;
        assert_ne!(before, readings(&st));
        let active = readings(&st);
        st.stats.disks[0].total = 100;
        assert_eq!(active, readings(&st));
    }

    #[test]
    fn memory_bytes_do_not_repaint_the_same_percentage_and_line() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order = vec![Island::Memory];
        st.stats.mem_total = 64 << 30;
        st.stats.mem_used = 32 << 30;
        st.memory.push_back(0.5);
        let before = readings(&st);
        st.stats.mem_used += 1 << 28;
        st.memory.push_back(st.stats.mem_used as f32 / st.stats.mem_total as f32);
        assert_eq!(before, readings(&st));
        // The label changes before the next step on the line.
        st.memory.push_back(0.506);
        assert_ne!(before, readings(&st));
    }

    #[test]
    fn a_processor_at_rest_is_not_worth_painting() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order = vec![Island::Cpu, Island::Temperature];
        st.cfg.bar.groups = vec![st.cfg.bar.order.clone()];
        st.cpu.push_back(0.05);
        let matters = |st: &State, was: &[(Island, Reading)]| readings(st)[0].1.matters(&was[0].1, 3);
        let was = readings(&st);
        st.cpu.push_back(0.07);
        assert!(readings(&st) != was && !matters(&st, &was));
        st.cpu.push_back(0.08);
        assert!(matters(&st, &was), "from what was painted, not from the last look");
        let was = readings(&st);
        st.temperatures.push_back(0.61);
        assert!(matters(&st, &was), "a sensor that answers for the first time");
        let was = readings(&st);
        st.temperatures.push_back(0.62);
        assert!(!matters(&st, &was));
        st.temperatures.push_back(0.63);
        assert!(matters(&st, &was));
    }

    #[test]
    fn a_peak_keeps_moving_even_when_the_label_stays_the_same() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order = vec![Island::Cpu];
        st.cpu.extend([0.1, 0.9, 0.1]);
        let before = readings(&st);
        st.cpu.push_back(0.1);
        assert_ne!(before, readings(&st));
        st.cpu.extend([0.1; CHART]);
        let flat = readings(&st);
        st.cpu.push_back(0.1);
        assert_eq!(flat, readings(&st));
    }

    #[test]
    fn a_grouped_thermometer_updates_the_graphics_island() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order = vec![Island::Graphics, Island::GpuTemperature];
        st.cfg.bar.groups = vec![st.cfg.bar.order.clone()];
        st.graphics.push_back(0.25);
        st.gpu_temperatures.push_back(0.52);
        let before = readings(&st);
        st.gpu_temperatures.push_back(0.53);
        let after = readings(&st);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].0, Island::Graphics);
        assert_ne!(before, after);
    }

    #[test]
    fn grouped_reading_tracks_members_and_missing_sensors() {
        use super::*;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.order = vec![Island::Cpu, Island::Memory, Island::Temperature];
        assert!(!st.available(Island::Temperature));
        for i in [Island::Cpu, Island::Memory, Island::Temperature, Island::Graphics, Island::GpuTemperature] {
            assert!(matches!(whole(&st,i),Some((_,Act::Toggle(What::Performance(owner)))) if owner==i));
        }
        let initial = readings(&st);
        assert_eq!(initial.len(), 1);
        assert_eq!(initial[0].0, Island::Cpu);
        st.memory.push_back(0.5);
        let with_ram = readings(&st);
        assert_ne!(initial, with_ram);
        st.temperatures.push_back(0.61);
        assert!(st.available(Island::Temperature));
        assert_ne!(with_ram, readings(&st));
        st.temperatures.clear();
        assert_eq!(with_ram, readings(&st));
    }
    #[test]
    fn codes_are_split_in_half() {
        assert_eq!(super::spaced("482913"), "482 913");
        assert_eq!(super::spaced("1234"), "1234");
        assert_eq!(super::spaced("AB-12-CD"), "AB-12-CD");
    }
}
