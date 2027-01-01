//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{Color, Palette};
use smooth_core::config::*;
use smooth_core::date::minutes;
use smooth_core::i18n::{plural, tr};
use smooth_core::release::Version;
use smooth_core::usage::{ordered, seats};
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 880.0;
pub const H: f32 = 620.0;
/// The title and what is next to it. The settings can be moved by it.
pub const HEAD: f32 = 62.0;
const NAV: f32 = 216.0;
pub(super) const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 14.0;
pub const DETAIL_HEIGHT: f32 = 62.0;

#[test]
fn lifted_account_tracks_the_press_inside_the_viewport() {
    let area = rect(242.0, 66.0, 612.0, 538.0);
    let card = preview_rect(area, 200.0);
    assert_eq!(area.y + card.y + 3.0, 200.0);
    assert_eq!(preview_rect(area, 0.0).y, 0.0);
    assert_eq!(preview_rect(area, 800.0).bottom(), area.h);
}

pub fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Bar => (g::APPS, tr("Bar")),
        Page::Home => (g::HOME, tr("Home panel")),
        Page::Search => (g::SEARCH, tr("Start and search")),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Ai => (g::BOLT, tr("AI limits")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::About => (g::INFO, tr("About Shellite")),
        Page::Power => (g::ENERGY, tr("Power")),
        Page::Startup => (g::BOLT, tr("At startup")),
        Page::Apps => (g::APPS, tr("Apps")),
        Page::Wallpaper => (g::PICTURE, tr("Personalisation")),
        Page::Time => (g::CLOCK, tr("Date and time")),
        Page::Display => (g::SCREEN, tr("Display")),
        Page::Sound => (g::SPEAKER, tr("Sound")),
        Page::Network => (g::NETWORK, tr("Network and internet")),
        Page::Bluetooth => (g::BLUETOOTH, "Bluetooth"),
        Page::Input => (g::MOUSE, tr("Mouse and keyboard")),
        Page::Snap => (g::WINDOW, tr("Snap windows")),
        Page::Access => (g::ACCESS, tr("Accessibility")),
        Page::System => (g::COMPUTER, tr("About this PC")),
    }
}
/// What is written above a page in the menu, where a new group begins.
fn group(p: Page) -> Option<&'static str> {
    Some(match p {
        Page::Display => tr("Devices and network"),
        Page::Wallpaper => tr("Look and use"),
        Page::Apps => tr("Computer"),
        _ => return None,
    })
}

/// Glyph, name, the page it stands for, and what a click does.
type NavLine = (char, &'static str, Option<Page>, Act);

/// The pages of Shellite, or those that stand in for the settings of Windows.
fn nav_lines(p: Page) -> Vec<NavLine> {
    let open = |x: Page| Act::Open(What::Settings(x));
    let line = |x: Page| (page(x).0, page(x).1, Some(x), open(x));
    if Page::WINDOWS.contains(&p) {
        let mut v = vec![(g::BACK, tr("Back"), None, open(Page::General))];
        v.extend(Page::WINDOWS.map(line));
        v.push((g::WINDOW, tr("More in Windows"), None, Act::Url("ms-settings:".into())));
        v
    } else {
        let mut v: Vec<_> = Page::ALL.map(line).into();
        // What is used most comes first, and About stays the last.
        v.insert(1, (g::WINDOW, "Windows", None, open(Page::WINDOWS[0])));
        v
    }
}

/// How high a line of the menu is, what is written between them, and how many of them there is room for.
fn nav_steps(h: f32, lines: usize, heads: usize) -> (f32, f32, usize) {
    const HEAD: f32 = 24.0;
    const LEAST: f32 = 26.0;
    let step = |heads: usize| ((h - heads as f32 * HEAD) / lines.max(1) as f32).min(40.0);
    if heads > 0 && step(heads) >= LEAST {
        (step(heads), HEAD, lines)
    } else if step(0) >= LEAST {
        (step(0), 0.0, lines)
    } else {
        // The rest is further down. Whole lines fill the room, and none is cut.
        let room = ((h / 30.0) as usize).max(1);
        (h / room as f32, 0.0, room)
    }
}
/// The first line that is shown.
fn nav_top(at: SideAt, lines: usize, room: usize, open: Option<usize>) -> usize {
    let top = at.top.min(lines.saturating_sub(room));
    open.filter(|_| at.follow).map_or(top, |i| following(top, room, i))
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut top = nav.cut_top(46.0);
    top.cut_left(8.0);
    mark(ui, top.cut_left(22.0).center(20.0, 20.0));
    top.cut_left(10.0);
    ui.text(smooth_core::APP, top, 15.0, 600, c.text);
    nav.cut_top(6.0);
    ui.field(nav.cut_top(34.0), Field::Pages, tr("Search settings"), Some(g::SEARCH), 13.0);
    nav.cut_top(6.0);
    let typed = ui.st.draft(Field::Pages).trim();
    let found = !typed.is_empty();
    let lines = if found { crate::search::pages(typed) } else { nav_lines(p) };
    if lines.is_empty() {
        ui.text(tr("Nothing found"), nav.cut_top(40.0).inset(11.0, 0.0), 13.0, 400, c.dim);
    }
    // On a low screen the lines move together, and do without what is written between them.
    let heads = if found { 0 } else { lines.iter().filter(|l| l.2.is_some_and(|p| group(p).is_some())).count() };
    let (step, head, room) = nav_steps(nav.h, lines.len(), heads);
    // What was found begins with the best.
    let at = if found && ui.st.side.follow { SideAt::default() } else { ui.st.side };
    let (count, area) = (lines.len(), nav);
    let first = nav_top(at, count, room, lines.iter().position(|l| l.2 == Some(p)).filter(|_| !found));
    let spots = ui.out.spots.len();
    if count > room {
        nav.w -= 6.0;
        let bar = area.h * room as f32 / count as f32;
        ui.p.fill(rect(area.right() - 2.0, area.y + area.h * first as f32 / count as f32, 3.0, bar), 1.5, c.faint);
        nav.y -= first as f32 * step;
        nav.h = count as f32 * step;
    }
    for (i, (gl, name, x, act)) in lines.into_iter().enumerate() {
        if let Some(t) = x.and_then(group).filter(|_| !found && head > 0.0) {
            ui.text(t, nav.cut_top(head).inset(11.0, 0.0), 11.5, 600, c.faint);
        }
        let r = nav.cut_top(step).inset(0.0, 1.5);
        let on = x == Some(p);
        if on && (first..first + room).contains(&i) {
            ui.out.ring = Some((r, 12.0));
        }
        let s = ui.spot(r, name, 12.0, act);
        if x.is_some() {
            s.role = Role::Radio(on);
        }
        if !(first..first + room).contains(&i) {
            continue;
        }
        let mut q = r.inset(11.0, 0.0);
        ui.glyph(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        q.cut_left(11.0);
        ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
        if x == Some(Page::About) && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - 14.0, r.cy(), 3.5, c.accent);
        }
    }
    if count > room {
        ui.out.side = Some(Side { area, spots: spots..ui.out.spots.len(), top: first, room });
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut a = a.inset(26.0, 16.0);
    let mut head = a.cut_top(42.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    // On these pages nothing is left to do there.
    if let Some(url) = p.url().filter(|_| !matches!(p, Page::Display | Page::Snap)) {
        let label = tr("Open in Windows");
        let w = ui.p.measure(label, 13.0, 600) + 28.0;
        head.cut_right(8.0);
        let r = head.cut_right(w);
        ui.button(r.center(w, 32.0), None, label, Kind::Normal, Act::Url(url.into())).detail = page(p).1.into();
        head.cut_right(8.0);
    }
    ui.text(page(p).1, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List { ui, a: rect(0.0, 0.0, a.w, 1e5), dry: true };
        rows(&mut l, p);
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    rows(&mut List { ui, a, dry: false }, p);
}

pub fn preview_rect(area: Rect, top: f32) -> Rect {
    let y = (top - area.y - 3.0).clamp(0.0, (area.h - DETAIL_HEIGHT).max(0.0));
    rect(0.0, y, area.w, DETAIL_HEIGHT)
}

pub fn dragged_account(st: &State) -> Option<(usize, f32)> {
    let m = st.account_move.as_ref()?;
    let drag = m.drag.as_ref()?;
    let i = st.accounts.iter().position(|p| p.id == m.id)?;
    (st.accounts.len() > 1).then_some((i, drag.top))
}

/// Paint the lifted row on its own layer. Its controls never join the page's hit list.
pub fn account_preview(ui: &mut Ui, i: usize) {
    let a = ui.p.area();
    let st = ui.st;
    let card = a.inset(0.0, 3.0);
    ui.p.fill(card.offset(0.0, 3.0), ROW_RADIUS, smooth_core::color::Color::BLACK.alpha(0.2));
    ui.p.fill(card, ROW_RADIUS, ui.c.solid);
    List { ui, a, dry: false }.account(i, seats(&st.cfg.ai, &st.accounts)[i], &st.accounts[i].id);
}

pub(super) struct List<'u, 'a, 'p> {
    pub(super) ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    /// A strip of the page to draw on freely, or nothing while the page is only being measured.
    pub(super) fn strip(&mut self, h: f32) -> Option<Rect> {
        let r = self.a.cut_top(h);
        (!self.dry).then_some(r)
    }
    /// One of several, like the outputs for sound.
    pub(super) fn radio(&mut self, label: &str, on: bool, act: Act) {
        if let Some(r) = self.strip(44.0) {
            super::quick::choice(self.ui, r.inset(0.0, 2.0), label, on, act);
        }
    }
    pub(super) fn section(&mut self, s: &str) {
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    pub(super) fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, 0.0, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    pub(super) fn card(&mut self, title: &str, sub: &str, leading: f32, ctl: f32) -> Option<Rect> {
        let r = self.a.cut_top(if sub.is_empty() { 50.0 } else { DETAIL_HEIGHT }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let mut q = r.inset(ROW_PAD, 0.0);
        q.cut_left(leading);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 29.0, w, 18.0), 12.0, 400, c.faint);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    pub(super) fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 0.0, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        self.choose(title, sub, &items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect::<Vec<_>>());
    }
    pub(super) fn choose(&mut self, title: &str, sub: &str, items: &[(String, bool, Act)]) {
        self.choice_row(title, sub, items, None);
    }
    fn choice_row(&mut self, title: &str, sub: &str, items: &[(String, bool, Act)], account: Option<(&str, &str)>) {
        let w = items.iter().map(|i| self.ui.p.measure(&i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.62);
        let grip = if account.is_some() { 26.0 } else { 0.0 };
        let Some(row) = self.card(title, sub, grip, w) else { return };
        // Register the row first so the visibility buttons take precedence over dragging.
        if let Some((id, slot)) = account {
            self.account_order(row, title, id, slot);
        }
        let r = rect(row.right() - ROW_PAD - w, row.cy() - 17.0, w, 34.0);
        let from = self.ui.out.spots.len();
        self.ui.segments(r, items);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    /// A choice among many, which opens as a menu under the pointer.
    fn select(&mut self, title: &str, sub: &str, label: &str, widest: f32, menu: Menu) {
        let w = (widest + 52.0).min((self.a.w - 2.0 * ROW_PAD) * 0.5);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 16.0, w, 32.0);
        self.ui.glyph(g::DOWN, rect(r.right() - 30.0, r.y, 20.0, r.h), 12.0, self.ui.c.dim);
        self.ui.button(r.inset(0.0, 0.0), None, label, Kind::Normal, Act::Open(What::Menu(menu))).detail = title.into();
    }
    /// A choice among a few that are only known once Windows was asked.
    pub(super) fn options(&mut self, title: &str, sub: &str, list: Vec<(String, bool, Ask)>) {
        let widest = list.iter().map(|o| self.ui.p.measure(&o.0, 13.0, 600)).fold(0.0, f32::max);
        let label = list.iter().find(|o| o.1).map_or("—".to_string(), |o| o.0.clone());
        self.select(title, sub, &label, widest + 8.0, Menu::Pick(list));
    }
    pub(super) fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    /// Several buttons for one line.
    pub(super) fn buttons(&mut self, title: &str, sub: &str, list: &[(&str, Kind, Act)]) {
        let widths: Vec<f32> = list.iter().map(|b| self.ui.p.measure(b.0, 13.0, 600) + 32.0).collect();
        let w = widths.iter().sum::<f32>() + 8.0 * list.len().saturating_sub(1) as f32;
        let Some(q) = self.row(title, sub, w) else { return };
        let mut r = rect(q.right() - w, q.cy() - 16.0, w, 32.0);
        for ((label, kind, act), w) in list.iter().zip(widths) {
            self.ui.button(r.cut_left(w), None, label, *kind, act.clone()).detail = title.into();
            r.cut_left(8.0);
        }
    }
    fn accounts(&mut self) {
        let st = self.ui.st;
        if self.dry {
            self.a.cut_top(DETAIL_HEIGHT * st.accounts.len() as f32);
            return;
        }
        let ai = &st.cfg.ai;
        let account_seats = seats(ai, &st.accounts);
        let lifted = dragged_account(st).map(|(i, _)| i);
        // Keep drop targets tied to the original slots while their occupants move.
        let slots = ordered(ai, &st.accounts);
        let preview = st.account_move.as_ref().and_then(|m| smooth_core::usage::preview_accounts(ai, &st.accounts, &m.id, m.target.as_deref()?));
        for (&slot, &i) in slots.iter().zip(preview.as_ref().unwrap_or(&slots)) {
            let slot = &st.accounts[slot].id;
            if lifted == Some(i) {
                self.account_gap(i, slot);
            } else {
                self.account(i, account_seats[i], slot);
            }
        }
    }
    fn account_gap(&mut self, i: usize, slot: &str) {
        let row = self.a.cut_top(DETAIL_HEIGHT).inset(0.0, 3.0);
        let c = self.ui.c;
        self.ui.p.fill(row, ROW_RADIUS, c.accent.alpha(0.10));
        self.ui.p.stroke(row.inset(1.0, 1.0), ROW_RADIUS, 1.0, c.accent.alpha(0.45));
        let p = &self.ui.st.accounts[i];
        let spot = self.ui.spot(row, &p.name, ROW_RADIUS, Act::MoveAccount(p.id.clone()));
        spot.drag = Some(slot.into());
    }
    fn account(&mut self, i: usize, seat: Seat, slot: &str) {
        let st = self.ui.st;
        let p = &st.accounts[i];
        let ai = &st.cfg.ai;
        let used = p.main(ai.number, utc(st)).map_or_else(|| "—".into(), |w| limit(ai, w.used));
        let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
        let to = |s: Seat| -> Change {
            let id = p.id.clone();
            Rc::new(move |c: &mut Config| {
                c.ai.accounts.insert(id.clone(), s);
            })
        };
        let items = [(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n.to_string(), seat == s, Act::Set(to(s))));
        self.choice_row(&p.name, &sub, &items, (st.accounts.len() > 1).then_some((&p.id, slot)));
    }
    fn account_order(&mut self, row: Rect, title: &str, id: &str, slot: &str) {
        let moving = self.ui.st.account_move.as_ref();
        let held = moving.is_some_and(|m| m.id == id);
        let c = self.ui.c;
        if held {
            self.ui.p.stroke(row.inset(1.0, 1.0), ROW_RADIUS, 1.5, c.accent);
        }
        let grip = row.x + ROW_PAD + 5.0;
        for x in [grip - 3.0, grip + 3.0] {
            for dy in [-6.0, 0.0, 6.0] {
                self.ui.p.circle(x, row.cy() + dy, 1.55, if held { c.accent } else { c.dim });
            }
        }
        let action = if held {
            tr("Cancel")
        } else if moving.is_some() {
            tr("Move here")
        } else {
            tr("Move")
        };
        let spot = self.ui.spot(row, &format!("{action}: {title}"), ROW_RADIUS, Act::MoveAccount(id.into()));
        spot.drag = Some(slot.into());
    }
    pub(super) fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    pub(super) fn note(&mut self, s: &str) {
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Tray => tr("Tray icons"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Temperature => tr("CPU temperature"),
        Island::Graphics => tr("Graphics"),
        Island::GpuTemperature => tr("GPU temperature"),
        Island::Game => tr("Game mode"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
        Island::ShowDesktop => tr("Show desktop"),
    }
}

fn metric_label(i: Island) -> &'static str {
    if i == Island::Game {
        tr("Gamepad")
    } else {
        island_name(i)
    }
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::Display
        | Page::Sound
        | Page::Network
        | Page::Bluetooth
        | Page::Power
        | Page::Startup
        | Page::Apps
        | Page::Wallpaper
        | Page::Time
        | Page::Input
        | Page::Snap
        | Page::Access
        | Page::System => super::control::rows(l, p),
        Page::General => {
            l.section(tr("Basics"));
            let all = smooth_core::i18n::locales();
            let label = smooth_core::i18n::find(&cfg.general.language).map_or(tr("Auto"), |l| l.name());
            let widest = all.iter().map(|l| l.name()).chain([tr("Auto")]).map(|n| l.ui.p.measure(n, 13.0, 600)).fold(0.0, f32::max);
            l.select(tr("Language"), "", label, widest, Menu::Language);
            l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.pick(tr("Size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, tr("24 h") => Clock::H24, tr("12 h") => Clock::H12));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.switch(tr("Sign in without Explorer"), tr("An experiment. Hold Shift while signing in to get Explorer back."), st.desktop, Act::Desktop(!st.desktop));
            if !st.desktop {
                l.note(&format!("{}: {}", tr("Turn off Windows Search and Widgets"), tr("All users · Administrator required · Next sign-in")));
            }
            l.toggle(tr("Desktop widgets"), tr("Optional account icons on the desktop for Mail, GitHub and Calendar"), cfg.general.desktop_widgets, |c| c.general.desktop_widgets ^= true);
            if cfg.general.desktop_widgets {
                use smooth_core::widgets::{ServiceKind, TileSize, TileStyle};
                use smooth_platform::desk_widgets::{self, Command as WCmd};
                let w = desk_widgets::summary();
                for (kind, on) in [(ServiceKind::Mail, w.mail), (ServiceKind::GitHub, w.github), (ServiceKind::Calendar, w.calendar)] {
                    l.switch(kind.label(), "", on, Act::DesktopWidget(WCmd::ToggleKind(kind, !on)));
                }
                let sizes: Vec<_> = TileSize::ALL.into_iter().map(|s| (s.label().to_string(), w.size == s, Act::DesktopWidget(WCmd::SetSize(s)))).collect();
                l.choose(tr("Size"), "", &sizes);
                let styles: Vec<_> = TileStyle::ALL.into_iter().map(|s| (s.label().to_string(), w.style == s, Act::DesktopWidget(WCmd::SetStyle(s)))).collect();
                l.choose(tr("Style"), "", &styles);
                l.switch(tr("Show names"), "", w.show_label, Act::DesktopWidget(WCmd::SetLabels(!w.show_label)));
            }
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Open and save with Shellite"), tr("In supported dialogs, one click brings back the Windows dialog"), cfg.general.file_dialogs, |c| c.general.file_dialogs ^= true);
            l.toggle(tr("Step aside for games"), tr("Hides the bar in full-screen games. Win and Alt+Tab follow your shortcut settings"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
        }
        Page::Look => {
            l.section(tr("Glass"));
            l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            l.pick(
                tr("Background"),
                tr("Live blurs what is behind; wallpaper costs less"),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            if let Some(q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, None, tr("Tint"), Slide::Tint);
            }
            accent(l);
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            l.section(tr("Motion"));
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            l.toggle(tr("Animate icons"), tr("When the pointer moves over them"), cfg.look.animated_icons, |c| c.look.animated_icons ^= true);
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            effects(l);
            if !matches!(cfg.look.window_effect, WindowEffect::None | WindowEffect::Funnel) {
                l.toggle(tr("Also when minimising and restoring"), tr("From the bar and with the shortcuts of Shellite"), cfg.look.effect_minimise, |c| c.look.effect_minimise ^= true);
            }
            l.section(tr("Windows of other programs"));
            l.toggle(tr("Shellite's colours around them"), tr("Line, corners and the title bar that Windows draws"), cfg.look.window_frames, |c| c.look.window_frames ^= true);
            if cfg.look.window_frames {
                l.note(tr("Programs that draw their own title bar only get the line and the corners. Those that run as administrator stay as they are."));
                let except = &cfg.look.frames_except;
                let open = st.tasks.iter().filter(|t| !t.windows.is_empty()).map(|t| &t.id);
                for id in except.iter().chain(open.filter(|id| !except.contains(id))) {
                    let (app, on) = (id.clone(), !except.contains(id));
                    let act = Act::Set(Rc::new(move |c| {
                        c.look.frames_except.retain(|e| *e != app);
                        if on {
                            c.look.frames_except.push(app.clone());
                        }
                    }));
                    l.switch(&st.app_name(id), "", on, act);
                }
            }
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar => {
            let editing = st.metric_edit.is_some();
            let header = rect(l.a.x + 4., l.a.y + 5., l.a.w - 8., 30.);
            l.section(tr("Islands"));
            let enabled = st.metric_bar().order.iter().filter(|i| i.groupable()).count();
            if !l.dry && (editing || enabled > 0) {
                let mut row = header;
                let label = if editing { tr("Finish editing") } else { tr("Edit") };
                let width = l.ui.p.measure(label, 13., 600) + 48.;
                let (icon, kind, act) = if editing { (g::CHECK, Kind::Primary, Act::FinishMetrics(true)) } else { (g::EDIT, Kind::Normal, Act::EditMetrics(l.a.w)) };
                l.ui.button(row.cut_right(width), Some(icon), label, kind, act);
                if editing {
                    let width = l.ui.p.measure(tr("Cancel"), 13., 600) + 30.;
                    l.ui.button(row.cut_right(width), None, tr("Cancel"), Kind::Quiet, Act::FinishMetrics(false));
                }
            }
            if let Some(edit) = &st.metric_edit {
                if enabled > 1 {
                    let all_grouped = edit.groups.len() == 1;
                    let all_separated = edit.groups.iter().all(|g| g.len() == 1);
                    l.choose(tr("Performance"), "", &[(tr("Group").into(), all_grouped, Act::GroupAllMetrics), (tr("Separate").into(), all_separated, Act::SplitAllMetrics)]);
                    l.note(tr("Drag the icons or use the left and right arrow keys to reorder them."));
                }
            }
            if enabled > 0 {
                l.metric_preview();
            }
            let controls = l.ui.out.spots.len();
            for i in Island::ALL.iter().copied().filter(|i| i.groupable()).chain(Island::ALL.iter().copied().filter(|i| !i.groupable() && !i.fixed() && *i != Island::Tray)) {
                let on = st.metric_bar().order.contains(&i);
                let label = metric_label(i);
                let sub = if on && !st.available(i) { tr("Not available") } else { "" };
                let top = l.a.y;
                if let Some(r) = l.card(label, sub, 0.0, 62.) {
                    l.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, label, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != i) } else { c.bar.order.push(i) })));
                }
                if editing {
                    l.dim_controls(controls, top);
                }
            }
            l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
            if st.service_installed || smooth_platform::pawnio::supported() {
                let title = format!("PawnIO · {}", tr("CPU temperature"));
                if st.pawn_busy {
                    l.note(&format!("{title} …"))
                } else if st.service_installed {
                    l.button(tr("CPU temperature"), tr("Shared reader · Keeps PawnIO when removed"), tr("Uninstall"), Act::TemperatureService(true));
                } else if !crate::READER.is_empty() {
                    l.button(
                        tr("CPU temperature"),
                        if st.pawn_installed { tr("Reader for all users · Administrator required") } else { tr("PawnIO and reader for all users · Administrator required") },
                        if st.pawn_installed { tr("Install reader") } else { tr("Install PawnIO") },
                        Act::TemperatureService(false),
                    );
                } else if !st.pawn_installed {
                    l.button(&title, tr("Optional driver via WinGet"), tr("Install PawnIO"), Act::PawnIO);
                } else {
                    l.switch(&title, tr("Allow the temperature reader for this session"), st.pawn.is_some(), Act::PawnIO);
                }
            }
            if cfg.bar.order.contains(&Island::Disk) {
                l.pick(tr("On the disk island"), "", picks!(cfg.bar.disk, bar.disk; tr("Free space") => DiskShows::Free, tr("Activity") => DiskShows::Activity));
            }
            l.section(tr("Position"));
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
            l.toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
            if cfg.bar.all_screens {
                l.pick(
                    tr("Open apps"),
                    tr("On the bar of each screen"),
                    picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                );
            }
            l.toggle(tr("Floating panels"), tr("Open panels without moving the icons on the bar"), cfg.bar.floating_panels, |c| c.bar.floating_panels ^= true);
            l.pick(
                tr("Hide by itself"),
                tr("Touch the screen edge to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never => l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section(tr("Apps"));
            l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            if let Some(q) = l.row(tr("App icon size"), "", 250.0) {
                let size = cfg.bar.icon_size;
                let slider = rect(q.right() - 198.0, q.cy() - 14.0, 132.0, 28.0);
                let range = Bar::ICON_SIZE_MAX - Bar::ICON_SIZE_MIN;
                l.ui.slider(slider, (size - Bar::ICON_SIZE_MIN) / range, None, tr("App icon size"), Slide::IconSize);
                let color = l.ui.c.text;
                l.ui.right(&format!("{} px", size as u32), rect(q.right() - 58.0, q.y, 58.0, q.h), 12.5, 400, color);
            }
            l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Home => {
            l.section(tr("What the pill opens"));
            l.toggle(tr("Music"), "", cfg.home.media, |c| c.home.media ^= true);
            l.toggle(tr("Timer and focus"), "", cfg.home.timer, |c| c.home.timer ^= true);
            l.toggle(tr("Stash"), tr("Remembers what you copied"), cfg.home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, |c| c.home.notifications ^= true);
            l.toggle(tr("Calendar"), "", cfg.home.calendar, |c| c.home.calendar ^= true);
            l.section(tr("Focus"));
            l.pick(tr("Length"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            l.section(tr("Search"));
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.section(tr("Start"));
            l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Good to know"));
            l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
        }
        Page::Alerts => {
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show at the top"), "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; tr("4 s") => 4, tr("6 s") => 6, tr("10 s") => 10, tr("20 s") => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle(tr("Screenshots"), tr("They wait in the pill for a moment, to be dragged where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
            l.section("T3 Code");
            l.pick(
                tr("Agents"),
                if st.found.t3.is_some() { tr("The pill tells, a click opens the thread") } else { tr("T3 Code is not on this computer") },
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Keys => {
            l.section(tr("Taken over from Windows"));
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+N, Win+B, Win+S"), cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                cfg.general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win", tr("Start and search")),
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + A", tr("Quick settings")),
                ("Win + N", tr("Notifications")),
                ("Win + B", tr("Apps in the background")),
                ("Win + V", tr("What you copied")),
                ("Win + Ctrl + V", tr("Sound")),
                ("Win + Z", tr("Arrange windows")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Ai => {
            l.section(tr("Where the numbers come from"));
            match st.found.t3 {
                Some(n) => {
                    let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits"));
                    l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true)
                }
                None => {
                    l.row("T3 Code", tr("Not on this PC. It knows the limits of all accounts you use in it"), 0.0);
                }
            }
            let (now, sub) = match (cfg.ai.claude, st.claude_ready, st.found.claude) {
                (true, true, _) => (Claude::Code, tr("Connected: limits update while you use it")),
                (true, _, true) => (Claude::App, tr("Claude Code also tells when limits start over")),
                (false, _, true) => (Claude::Off, tr("Nothing is read")),
                _ => (Claude::Off, tr("Reads your limits from Claude Code, never your account")),
            };
            let mut ways = vec![(tr("Off"), Claude::Off), (tr("App"), Claude::App), ("Claude Code", Claude::Code)];
            ways.retain(|w| w.1 != Claude::App || st.found.claude);
            l.choose("Claude", sub, &ways.into_iter().map(|(n, c)| (n.to_string(), now == c, Act::Claude(c))).collect::<Vec<_>>());
            l.toggle("Codex", tr("Reads what it writes down on this PC"), cfg.ai.codex, |c| c.ai.codex ^= true);
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits"),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Something else"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Account order"));
                l.accounts();
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("How much to show"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            let on = cfg.bar.order.contains(&Island::Ai);
            l.switch(tr("Show this island"), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != Island::Ai) } else { c.bar.order.push(Island::Ai) })));
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("Notes, clipboard and screen time live in one folder on this PC and are never sent anywhere."));
            l.note(tr("Login codes are forgotten when Shellite closes, unless you pin one. Notifications are only read while the home panel, the pill or login codes need them."));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            if crate::telemetry::AVAILABLE {
                l.toggle(tr("Share usage statistics"), tr("Daily · random ID, version, taskbar, widgets and file dialogs"), cfg.general.statistics, |c| {
                    c.general.statistics ^= true;
                    c.general.performance_reports = false;
                    c.general.error_reports = false;
                });
                if cfg.general.statistics {
                    l.toggle(tr("Shellite CPU and RAM · Windows"), "", cfg.general.performance_reports, |c| c.general.performance_reports ^= true);
                    l.toggle(tr("Report crashes without logs"), "", cfg.general.error_reports, |c| c.general.error_reports ^= true);
                }
                l.note(tr("Cloudflare · 90 days. Switch off to request deletion."));
            }
            l.section(tr("What goes online"));
            l.note(tr("GitHub is asked for new versions, unless you switch that off. The rest only if you switch it on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser."));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::About => {
            l.section(smooth_core::APP);
            let u = &st.update;
            let title = format!("{} {}", tr("Version"), Version::own());
            let last = || u.looked.map_or(String::new(), |t| tr("looked at {}").replace("{}", &st.clock(minutes(t))));
            match (&u.stage, u.newer()) {
                (Stage::Fetching(_) | Stage::Ready, _) => drop(l.row(&title, tr("Fetching the new version"), 0.0)),
                (_, Some(r)) => l.button(&title, &tr("Shellite {} is here").replace("{}", &r.version.to_string()), tr("See what is new"), Act::Open(What::Update)),
                (Stage::Looking, _) => drop(l.row(&title, tr("Looking for a new version…"), 0.0)),
                (Stage::Failed(e), _) => l.button(&title, e, tr("Look again"), Act::LookForUpdate),
                (Stage::Rest, None) if u.looked.is_some() => l.button(&title, &format!("{} · {}", tr("This is the newest version"), last()), tr("Look again"), Act::LookForUpdate),
                (Stage::Rest, None) => l.button(&title, "", tr("Look for a new one"), Act::LookForUpdate),
            }
            l.toggle(tr("Look for new versions"), tr("Asks GitHub a few times a day; nothing is installed by itself"), cfg.general.updates, |c| c.general.updates ^= true);
            if crate::telemetry::AVAILABLE {
                l.button(tr("Share usage statistics"), "", tr("Privacy"), Act::Open(What::Settings(Page::Privacy)));
            }
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

/// What plays when a window opens, as small pictures: a window above and the icon it came from below.
fn effects(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.window_effect;
    let name = |e| match e {
        WindowEffect::None => tr("None"),
        WindowEffect::Halo => tr("Halo"),
        WindowEffect::Mist => tr("Mist"),
        WindowEffect::Drop => tr("Drop"),
        WindowEffect::Blind => tr("Blind"),
        WindowEffect::Flight => tr("Flight"),
        WindowEffect::Funnel => tr("Funnel"),
    };
    let about = match cur {
        WindowEffect::None => tr("Windows open as they always do"),
        WindowEffect::Halo => tr("Light runs from the icon around the window"),
        WindowEffect::Mist => tr("Glass lies over the window and clears"),
        WindowEffect::Drop => tr("A drop of glass leaves the icon and becomes the window"),
        WindowEffect::Blind => tr("Glass unrolls from the bar and clears"),
        WindowEffect::Flight => tr("The window flies out of its icon and back into it"),
        WindowEffect::Funnel => tr("The window folds into its icon when it is minimised"),
    };
    const COLUMNS: usize = 4;
    const TILE: f32 = 84.0;
    const GAP: f32 = 8.0;
    let lines = WindowEffect::ALL.len().div_ceil(COLUMNS) as f32;
    let mut r = l.a.cut_top(DETAIL_HEIGHT + lines * (TILE + GAP) + 6.0).inset(0.0, 3.0);
    if l.dry {
        return;
    }
    let c = l.ui.c;
    l.ui.p.fill(r, ROW_RADIUS, c.card);
    let mut head = r.cut_top(DETAIL_HEIGHT - 6.0).inset(ROW_PAD, 0.0);
    head.cut_top(9.0);
    l.ui.text(tr("When windows open"), head.cut_top(20.0), 13.5, 400, c.text);
    l.ui.text(about, head.cut_top(18.0), 12.0, 400, c.faint);
    let mut r = r.inset(ROW_PAD, 0.0);
    for line in WindowEffect::ALL.chunks(COLUMNS) {
        let cells = r.cut_top(TILE).columns(COLUMNS, GAP);
        r.cut_top(GAP);
        for (&e, cell) in line.iter().zip(cells) {
            let on = e == cur;
            l.ui.p.fill(cell, 12.0, if on { c.raised } else { c.well });
            if on {
                l.ui.p.stroke(cell, 12.0, 1.8, c.accent);
            }
            let mut a = cell;
            let label = a.cut_bottom(26.0).inset(6.0, 0.0);
            sketch(l.ui, e, a.offset(0.0, 3.0).center(64.0, 46.0));
            l.ui.center(name(e), label.offset(0.0, -2.0), 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
            let s = l.ui.spot(cell, name(e), 12.0, Act::Set(Rc::new(move |c| c.look.window_effect = e)));
            s.role = Role::Radio(on);
            s.detail = tr("When windows open").into();
        }
    }
}
fn sketch(ui: &mut Ui, e: WindowEffect, a: Rect) {
    let c = ui.c;
    let (glass, line) = (c.accent.alpha(0.30), c.accent);
    let window = rect(a.x + 11.0, a.y + 1.0, 42.0, 27.0);
    let icon = rect(a.cx() - 3.5, a.bottom() - 8.0, 7.0, 7.0);
    let plain = |p: &smooth_compose::Painter, r: Rect| {
        p.fill(r, 4.0, c.dim.alpha(0.28));
        p.fill(rect(r.x + 4.0, r.y + 4.0, r.w * 0.36, 2.0), 1.0, c.dim.alpha(0.7));
    };
    let p = &*ui.p;
    match e {
        WindowEffect::None => plain(p, window),
        WindowEffect::Halo => {
            plain(p, window);
            p.stroke(window.inset(-3.0, -3.0), 7.0, 1.6, line);
            p.fill(rect(a.cx() - 0.8, window.bottom() + 3.0, 1.6, icon.y - window.bottom() - 4.0), 0.8, line);
        }
        WindowEffect::Mist => {
            plain(p, window);
            p.fill_gradient(window, 4.0, &[(0.0, line.alpha(0.75)), (1.0, line.alpha(0.05))], true);
        }
        WindowEffect::Drop => {
            p.stroke(window, 4.0, 1.4, line.alpha(0.55));
            for (w, h, y) in [(24.0, 15.0, 10.0), (13.0, 10.0, 24.0)] {
                p.fill(rect(a.cx() - w / 2.0, a.y + y, w, h), 5.0, glass);
            }
        }
        WindowEffect::Blind => {
            p.stroke(window, 4.0, 1.4, line.alpha(0.35));
            for (i, h) in [3.0, 4.5, 6.0].into_iter().enumerate() {
                p.fill(rect(window.x, window.bottom() - 6.0 - i as f32 * 7.5, window.w, h), 1.5, line.alpha(0.75 - 0.2 * i as f32));
            }
            p.fill(rect(window.x, a.bottom() - 13.0, window.w, 2.0), 1.0, line);
        }
        WindowEffect::Flight => {
            for (k, alpha) in [(0.3, 0.18), (0.6, 0.35), (1.0, 0.75)] {
                let (w, h) = (window.w * k, window.h * k);
                let y = icon.y + (window.cy() - icon.y) * k;
                p.fill(rect(a.cx() - w / 2.0, y - h / 2.0, w, h), 4.0 * k, line.alpha(alpha));
            }
        }
        WindowEffect::Funnel => {
            let (top, end) = (window.y, icon.y);
            let n = 24;
            for i in 0..n {
                let t = i as f32 / n as f32;
                let k = 1.0 - t * t * (3.0 - 2.0 * t);
                let w = 5.0 + (window.w - 5.0) * k;
                p.fill(rect(a.cx() - w / 2.0, top + (end - top) * t, w, (end - top) / n as f32 + 0.2), 0.0, line.alpha(0.25 + 0.5 * t));
            }
        }
    }
    p.fill(icon, 2.2, if e == WindowEffect::None { c.dim.alpha(0.6) } else { line });
}

fn accent(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.accent.clone();
    let Some(q) = l.row(tr("Accent"), tr("Automatic follows the wallpaper"), 321.0) else { return };
    let c = l.ui.c;
    let choices = ["", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
    let mut x = q.right();
    for hex in choices.iter().rev() {
        let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 31.0;
        let letter = match *hex {
            "" => "A",
            "windows" => "W",
            _ => "",
        };
        let own = st.look.accent.filter(|_| *hex == "windows").map(|c| smooth_core::color::readable(smooth_core::color::rgb(c)));
        let col = own.or(smooth_core::color::Color::parse(hex)).unwrap_or(st.accent);
        l.ui.p.circle(r.cx(), r.cy(), 10.0, col);
        if !letter.is_empty() {
            l.ui.center(letter, r, 11.0, 600, smooth_core::color::rgb(0x101014));
        }
        if *hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = match *hex {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            _ => hex,
        };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(*hex == cur);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}

impl List<'_, '_, '_> {
    fn dim_controls(&mut self, from: usize, top: f32) {
        if !self.dry {
            self.ui.out.spots.truncate(from);
            self.ui.p.fill(rect(self.a.x, top + 3., self.a.w, self.a.y - top - 6.), ROW_RADIUS, self.ui.c.solid.alpha(0.4));
        }
    }

    fn metric_preview(&mut self) {
        let editing = self.ui.st.metric_edit.is_some();
        let area = self.a.cut_top(if editing { 100. } else { 72. });
        if self.dry {
            return;
        }
        let ui = &mut self.ui;
        if let Some(edit) = &ui.st.metric_edit {
            return edit_preview(ui, area, edit);
        }
        // Outside Edit mode, the preview is a calm read-only mirror of the bar.
        let bar = &ui.st.cfg.bar;
        let groups = bar.metric_groups();
        for (i, r) in preview_layout(area, &groups) {
            ui.p.fill(r, r.h / 2., ui.c.card);
            ui.p.stroke(r, r.h / 2., 1., ui.c.text.alpha(0.12));
            let cells = cells(bar, i, r);
            for pair in cells.windows(2) {
                let x = (pair[0].1.right() + pair[1].1.x) * 0.5;
                ui.p.fill(rect(x - 0.5, r.cy() - 9., 1., 18.), 0., ui.c.track);
            }
            for (m, cell) in cells {
                super::bar::metric_icon(ui, m, cell, 18., 0.);
            }
        }
    }
}

fn drop_row_y(area: Rect) -> f32 {
    area.y + 54.
}

fn edit_preview(ui: &mut Ui, area: Rect, edit: &MetricEdit) {
    let centers = edit.centers();
    if centers.is_empty() {
        return;
    }
    let active = edit.motion.is_some() || ui.st.metric_drag.is_some();
    let closing = matches!(edit.motion, Some((_, DropMotion::Close)));
    let row_y = drop_row_y(area);

    for (index, &(id, cx)) in centers.iter().enumerate() {
        let r = rect(area.cx() + cx - 21., row_y - 21., 42., 42.);
        if !closing {
            let name = metric_label(id);
            let spot = ui.spot(r, name, 21., Act::SelectMetric(id));
            spot.metric = Some(id);
            spot.glow = None;
            spot.tip = Some(name.into());
            spot.detail = format!("{} / {}", index + 1, centers.len());
        }
        if !active && ui.animations.is_some() {
            ui.out.drops.push((id, r));
        }
    }
    if active && ui.layered {
        ui.out.metric_frame = Some(area);
    } else {
        draw_editor(ui, area, edit);
    }
    // Paint and register badges last so the overlapping corner belongs to the button.
    if !active {
        let (fill, ink) = hide_badge_colors(ui.c);
        let rim = if ui.c.dark { Color::WHITE.alpha(0.52) } else { ui.c.accent.alpha(0.36) };
        for (id, cx) in centers {
            let badge = hide_badge(area.cx() + cx, row_y);
            let radius = badge.h / 2.;
            ui.p.fill_gradient(badge, radius, &fill, false);
            ui.p.stroke(badge, radius, 1., rim);
            ui.p.fill(badge.center(10., 2.), 1., ink);
            let label = format!("{} · {}", tr("Hide from the bar"), metric_label(id));
            let spot = ui.spot(badge, &label, radius, Act::HideMetric(id));
            spot.tip = Some(label);
        }
    }
}

fn hide_badge_colors(c: Palette) -> ([(f32, Color); 2], Color) {
    let tint = if c.dark { 0.42 } else { 0.28 };
    let bottom = Color::WHITE.mix(c.accent, tint);
    let top = bottom.mix(Color::WHITE, 0.32);
    ([(0., top), (1., bottom)], Color::BLACK.mix(c.accent, 0.26))
}

fn hide_badge(cx: f32, cy: f32) -> Rect {
    rect(cx - 24., cy - 30., 20., 20.)
}

pub(crate) fn draw_editor(ui: &mut Ui, area: Rect, edit: &MetricEdit) {
    let target_centers = edit.centers();
    if target_centers.is_empty() {
        return;
    }
    let progress = edit.progress();
    let open = match &edit.motion {
        Some((_, DropMotion::Open)) => smooth(progress),
        Some((_, DropMotion::Close)) => 1. - smooth(progress),
        _ => 1.,
    };
    let blend = |a: f32, b: f32| a + (b - a) * open;
    let c = ui.c;
    let fill = c.card.mix(c.solid.mix(c.accent, 0.16), open);
    let rim = c.text.alpha(0.12).mix(c.accent.alpha(0.63), open);
    let side = blend(40., 42.);
    let row_y = drop_row_y(area);

    // Resolve each icon's current visual (cx_offset, cy_offset) and lift factor.
    let mut positions: Vec<(Island, f32, f32, f32)> = if let Some(d) = ui.st.metric_drag {
        let lift = edit.lift(d.dx);
        edit.drag_positions(d).into_iter().map(|(id, x, y)| (id, x, y, if id == d.source { lift } else { 0. })).collect()
    } else if let Some((_, DropMotion::Morph { from })) = &edit.motion {
        let t = smooth(progress);
        target_centers
            .iter()
            .map(|&(id, tx)| {
                let (fx, fy) = from.iter().find(|&&(m, _, _)| m == id).map_or((tx, 0.), |&(_, x, y)| (x, y));
                let cx = fx + (tx - fx) * t;
                let cy = fy * (1. - t);
                (id, cx, cy, 0.)
            })
            .collect()
    } else {
        target_centers.iter().map(|&(id, x)| (id, x, 0., 0.)).collect()
    };

    // Subtle open/close morph between calm bar preview pills and edit drops.
    let mut water: Vec<(Rect, f32)> = Vec::with_capacity(positions.len() * 2);
    if open < 1. {
        let bar = &ui.st.cfg.bar;
        let calm_area = rect(area.x, row_y - 36., area.w, 72.);
        let mut calm_cells = Vec::new();
        for (owner, pill) in preview_layout(calm_area, &bar.metric_groups()) {
            water.push((pill, 1. - open));
            calm_cells.extend(cells(bar, owner, pill));
        }
        for (id, cx, cy, _) in &mut positions {
            if let Some((_, cell)) = calm_cells.iter().find(|&&(m, _)| m == *id) {
                let calm_cx = cell.cx() - area.cx();
                *cx = blend(calm_cx, *cx);
                *cy = blend(cell.cy() - row_y, *cy);
            }
        }
    }

    // Draw destination guide ring when dragging into a new standalone gap.
    if let Some(d) = ui.st.metric_drag {
        let target = edit.preview_target(d.source, d.dx, d.dy);
        if matches!(target, DropTarget::Standalone { .. }) {
            let preview_groups = MetricEdit::apply_target(&edit.groups, d.source, target);
            if preview_groups != edit.groups {
                if let Some((_, slot_x)) = MetricEdit::centers_for(&preview_groups, edit.width).into_iter().find(|&(m, _)| m == d.source) {
                    let guide = rect(area.cx() + slot_x - 21., row_y - 21., 42., 42.);
                    ui.p.stroke(guide, 21., 1.5, c.accent.alpha(0.45));
                }
            }
        }
    }

    let rects: Vec<(Island, Rect, f32)> = positions.iter().map(|&(id, cx, cy, lift)| (id, rect(area.cx() + cx - side * 0.5, row_y + cy - side * 0.5, side, side), lift)).collect();
    let shapes = editor_shapes(&edit.groups, &rects, side, open, ui.st.metric_drag.map(|d| d.source));
    water.extend(shapes.water);
    ui.p.liquid(&water, fill, rim);
    for (bar, alpha) in shapes.dividers {
        ui.p.fill(bar, 0., c.text.alpha(0.13 * alpha));
    }

    // Highlight the currently selected icon inside Edit mode.
    if open >= 0.99 && ui.st.metric_drag.is_none() {
        if let Some(sel) = edit.selected {
            if let Some(&(_, r, _)) = rects.iter().find(|&&(id, _, _)| id == sel) {
                ui.p.stroke(r.inset(-3.5, -3.5), 24.5, 2., c.accent.alpha(0.95));
            }
        }
    }

    if ui.out.drops.is_empty() {
        for &(id, r, lift) in &rects {
            super::bar::metric_icon(ui, id, r, blend(18., 21.) + lift * 2., 0.);
        }
    }
}

struct EditorShapes {
    water: Vec<(Rect, f32)>,
    dividers: Vec<(Rect, f32)>,
}

fn editor_shapes(groups: &[Vec<Island>], rects: &[(Island, Rect, f32)], side: f32, open: f32, dragged: Option<Island>) -> EditorShapes {
    let mut water = Vec::with_capacity(rects.len() * 2);
    let mut dividers = Vec::new();
    let base_groups = dragged.map_or_else(|| groups.to_vec(), |src| MetricEdit::without(groups, src));
    for g in &base_groups {
        let members: Vec<Rect> = g.iter().filter_map(|&m| rects.iter().find(|&&(id, _, _)| id == m).map(|&(_, r, _)| r)).collect();
        let mut start = 0;
        while start < members.len() {
            let mut end = start;
            while end + 1 < members.len() && (members[end + 1].cx() - members[end].cx()).abs() < 52. && (members[end + 1].cy() - members[end].cy()).abs() < 4. {
                end += 1;
            }
            let run = &members[start..=end];
            if run.len() >= 2 {
                let max_gap = run.windows(2).map(|w| (w[1].cx() - w[0].cx()).abs()).fold(0., f32::max);
                let u = ((48. - max_gap) / 10.).clamp(0., 1.);
                if u < 1. {
                    water.extend(run.iter().map(|&r| (r, open * (1. - u))));
                }
                if u > 0. {
                    let (left, right) = (run[0].x, run.last().unwrap().right());
                    water.push((rect(left, run[0].y, right - left, side), open * u));
                    for pair in run.windows(2) {
                        let x = (pair[0].cx() + pair[1].cx()) * 0.5;
                        dividers.push((rect(x - 0.5, run[0].cy() - 10., 1., 20.), open * u));
                    }
                }
            } else {
                water.push((run[0], open));
            }
            start = end + 1;
        }
    }
    if let Some(src) = dragged.and_then(|s| rects.iter().find(|&&(id, _, _)| id == s).map(|&(_, r, _)| r)) {
        water.push((src, open));
    }
    EditorShapes { water, dividers }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn cells(bar: &Bar, id: Island, r: Rect) -> Vec<(Island, Rect)> {
    let members = bar.members(id);
    let n = members.len();
    let w = (r.w / n as f32).min(38.);
    members.into_iter().zip(r.center(w * n as f32, r.h).columns(n, 0.)).collect()
}

fn preview_layout(area: Rect, groups: &[(Island, usize)]) -> Vec<(Island, Rect)> {
    let gap = 24.;
    let width = |count: usize| 32. + 38. * count as f32;
    let total = groups.iter().map(|(_, n)| width(*n)).sum::<f32>() + gap * groups.len().saturating_sub(1) as f32;
    let scale = (area.w / total.max(1.)).min(1.);
    let mut x = area.cx() - total * scale * 0.5;
    groups
        .iter()
        .map(|&(i, n)| {
            let r = rect(x, area.cy() - 20., width(n) * scale, 40.);
            x = r.right() + gap * scale;
            (i, r)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_used_most_is_at_the_top_and_about_at_the_end() {
        // The keyboard and a screen reader follow the same lines.
        let own = nav_lines(Page::General);
        let at = |v: &[NavLine], p: Page| v.iter().position(|l| l.2 == Some(p));
        assert!(at(&own, Page::General) == Some(0) && own[1].1 == "Windows" && own[2].2 == Some(Page::Look));
        assert_eq!(own.last().unwrap().2, Some(Page::About));
        let windows = nav_lines(Page::Sound);
        assert!(windows[0].2.is_none() && windows[1].2 == Some(Page::Display) && windows[2].2 == Some(Page::Sound));
        assert!(matches!(&windows.last().unwrap().3, Act::Url(u) if u == "ms-settings:"));
        assert_eq!(windows[windows.len() - 2].2, Some(Page::System));
        assert!(page(Page::System).1 != page(Page::About).1);
    }
    #[test]
    fn a_low_screen_still_has_the_whole_menu() {
        // 1080 lines at 225 %, 768 at 150 %, and less than that.
        for (h, whole) in [(H, true), (720.0 - 90.0, true), (512.0 - 90.0, false), (480.0 - 90.0, false), (360.0 - 90.0, false)] {
            let area = h.min(H) - 28.0 - 46.0 - 6.0 - 40.0;
            for lines in [12, 15, 17, 40] {
                let (step, head, room) = nav_steps(area, lines, 3);
                let between = if head > 0.0 { head * 3.0 } else { 0.0 };
                assert!(step >= 26.0 && step * room as f32 + between <= area + 0.01, "{h} {lines}: {step} x {room}");
                assert!(!whole || lines > 17 || room == lines);
                // The open page is always there, every line can be reached, and the nearest way is taken.
                for open in 0..lines {
                    let top = nav_top(SideAt { top: 0, follow: true }, lines, room, Some(open));
                    assert!((top..top + room).contains(&open) && top + room <= lines);
                    let side = Side { area: rect(0.0, 0.0, 1.0, 1.0), spots: 5..5 + lines, top, room };
                    assert_eq!(side.to_show(5 + open), None);
                    let end = side.to_show(4 + lines).unwrap_or(top);
                    assert!((end..end + room).contains(&(lines - 1)));
                    assert_eq!((side.turned(100), side.turned(-100), side.to_show(4), side.to_show(5 + lines)), (lines - room, 0, None, None));
                }
            }
        }
        // Somebody who has turned the wheel is not taken back.
        assert_eq!(nav_top(SideAt { top: 4, follow: false }, 17, 8, Some(0)), 4);
        assert_eq!(nav_top(SideAt { top: 40, follow: false }, 17, 8, None), 9);
    }

    #[test]
    fn minus_stays_readable_on_tinted_badges_in_both_themes() {
        for dark in [false, true] {
            for accent in [Color::BLACK, Color::WHITE, Color::from_hsl(165., 1., 0.5), Color::from_hsl(260., 1., 0.5)] {
                let palette = Palette::new(dark, accent, 0.7);
                let (fill, ink) = hide_badge_colors(palette);
                for (_, color) in fill {
                    assert!(color.contrast(ink) >= 4.5);
                    assert!(color.contrast(Color::WHITE) <= palette.accent.contrast(Color::WHITE));
                }
            }
        }
    }

    #[test]
    fn corner_badges_overlap_the_rim_but_leave_each_icon_free_to_drag() {
        let row = rect(0., 0., 612., 100.);
        let cy = drop_row_y(row);
        let mut edit = MetricEdit::new(&Bar::default(), row.w, false);
        for split in [false, true] {
            if split {
                edit.split_all(false);
            }
            let centers = edit.centers();
            for &(_, x) in &centers {
                let cx = row.cx() + x;
                let badge = hide_badge(cx, cy);
                assert!(badge.cx() < cx && badge.cy() < cy);
                assert!(badge.y < cy - 21. && badge.bottom() > cy - 21.);
                assert!(badge.x >= row.x && badge.y >= row.y);
                for &(_, other) in &centers {
                    let dx = ((row.cx() + other - badge.cx()).abs() - badge.w / 2.).max(0.);
                    assert!(dx.hypot(cy - badge.bottom()) >= 10.5);
                }
            }
        }
    }

    #[test]
    fn hiding_a_leader_or_the_last_icon_only_changes_the_draft_until_done() {
        use Island::*;
        let mut bar = Bar { order: vec![Pill, Cpu, Memory, Apps, Game, Status], groups: vec![vec![Cpu, Memory]], ..Bar::default() };
        let mut edit = MetricEdit::new(&bar, 612., false);
        assert!(!edit.hide(Pill, false));
        assert!(edit.hide(Cpu, false));
        assert_eq!(edit.groups, [vec![Memory], vec![Game]]);
        assert!(edit.hide(Game, false));
        assert!(!edit.hide(Game, false));
        assert_eq!(bar.order, [Pill, Cpu, Memory, Apps, Game, Status]);
        edit.commit(&mut bar);
        assert_eq!(bar.order, [Pill, Memory, Apps, Status]);
        assert!(bar.groups.is_empty());
        assert!(edit.hide(Memory, false));
        edit.commit(&mut bar);
        assert_eq!(bar.order, [Pill, Apps, Status]);
        assert!(edit.selected.is_none());
    }

    #[test]
    fn detach_separates_only_the_exact_selected_icon() {
        use Island::*;
        let bar = Bar { order: vec![Cpu, Memory, Temperature, Graphics, Game], groups: vec![vec![Cpu, Memory, Temperature, Graphics]], ..Bar::default() };
        let mut edit = MetricEdit::new(&bar, 612., false);
        assert_eq!(edit.groups, vec![vec![Cpu, Memory, Temperature, Graphics], vec![Game]]);

        // Detaching Graphics (last member, NOT leader) must detach ONLY Graphics!
        assert!(edit.detach(Graphics, false));
        assert_eq!(edit.groups, vec![vec![Cpu, Memory, Temperature], vec![Graphics], vec![Game]]);
        assert_eq!(edit.selected, Some(Graphics));

        // Detaching Memory (middle member) must detach ONLY Memory, leaving Cpu and Temperature grouped!
        assert!(edit.detach(Memory, false));
        assert_eq!(edit.groups, vec![vec![Cpu, Temperature], vec![Memory], vec![Graphics], vec![Game]]);

        // Detaching an already-standalone icon is a no-op.
        assert!(!edit.detach(Game, false));
    }

    #[test]
    fn drag_reorders_merges_and_separates_in_one_unified_draft() {
        use Island::*;
        let mut bar = Bar { order: vec![Cpu, Memory, Disk, Graphics, Game], groups: vec![vec![Cpu, Memory]], ..Bar::default() };
        let original = bar.clone();
        let mut edit = MetricEdit::new(&bar, 612., false);
        assert_eq!(edit.groups, vec![vec![Cpu, Memory], vec![Graphics], vec![Game]]);

        // 1) Drag Graphics left onto Cpu/Memory -> merges into [Cpu, Memory, Graphics]
        let dx_to_mem = edit.center_of(Memory).unwrap() - edit.center_of(Graphics).unwrap() + 10.;
        edit.drop_at(MetricDrag { source: Graphics, dx: dx_to_mem, dy: 0., over: None }, None, false);
        assert_eq!(edit.groups, vec![vec![Cpu, Memory, Graphics], vec![Game]]);

        // 2) Drag Memory far right past Game -> detaches Memory as its own island at the end
        edit.drop_at(MetricDrag { source: Memory, dx: 400., dy: 0., over: None }, None, false);
        assert_eq!(edit.groups, vec![vec![Cpu, Graphics], vec![Game], vec![Memory]]);

        // Draft has NOT mutated bar until Finish editing commits!
        assert_eq!(bar, original);

        // Commit draft atomically
        bar.set_metric_groups(&edit.groups);
        assert_eq!(bar.metric_groups(), [(Cpu, 2), (Game, 1), (Memory, 1)]);
        assert_eq!(bar.members(Cpu), [Cpu, Graphics]);
        assert_eq!(bar.order[2], Disk);
    }

    #[test]
    fn keyboard_arrows_and_space_edit_draft_cleanly() {
        use Island::*;
        let bar = Bar { order: vec![Cpu, Memory, Graphics], groups: vec![vec![Cpu, Memory]], ..Bar::default() };
        let mut edit = MetricEdit::new(&bar, 612., false);
        // Move Memory left swaps with Cpu inside group
        assert!(edit.move_step(Memory, -1, false));
        assert_eq!(edit.groups, vec![vec![Memory, Cpu], vec![Graphics]]);
        // Space on Cpu detaches ONLY Cpu
        assert!(edit.toggle_group(Cpu, false));
        assert_eq!(edit.groups, vec![vec![Memory], vec![Cpu], vec![Graphics]]);
        // Group all & split all work on draft
        edit.group_all(false);
        assert_eq!(edit.groups, vec![vec![Memory, Cpu, Graphics]]);
        edit.split_all(false);
        assert_eq!(edit.groups, vec![vec![Memory], vec![Cpu], vec![Graphics]]);
    }

    #[test]
    fn preview_has_a_single_target_per_enabled_group() {
        use Island::*;
        let area = rect(0., 0., 500., 66.);
        let mut b = Bar::default();
        b.groups.clear();
        let initial = preview_layout(area, &b.metric_groups());
        assert_eq!(initial.len(), 6);
        assert!(initial.windows(2).all(|p| p[0].1.right() < p[1].1.x));
        b.join(Cpu, Memory);
        let joined = preview_layout(area, &b.metric_groups());
        assert_eq!(joined.len(), 5);
        assert!(joined.iter().all(|(m, _)| *m != Cpu));
        assert!(joined.iter().find(|(m, _)| *m == Memory).unwrap().1.w > initial[0].1.w);
        b.separate(Cpu);
        assert_eq!(preview_layout(area, &b.metric_groups()), initial);
    }

    #[test]
    fn separated_islands_stay_apart_with_a_standalone_drop_gap() {
        use Island::*;
        let mut bar = Bar { order: vec![Cpu, Memory, Temperature, Graphics, GpuTemperature, Game], groups: vec![], ..Bar::default() };
        let edit = MetricEdit::new(&bar, 612., false);
        let centers = edit.centers();
        assert_eq!(centers.len(), 6);
        for pair in centers.windows(2) {
            assert!(pair[1].1 - pair[0].1 >= 64., "separated centers too close: {} vs {}", pair[0].1, pair[1].1);
        }

        bar.order = vec![Cpu, Memory, Graphics, Game];
        bar.groups = vec![vec![Cpu, Memory], vec![Graphics, Game]];
        let edit = MetricEdit::new(&bar, 612., false);
        let mem_x = edit.center_of(Memory).unwrap();
        let gpu_x = edit.center_of(Graphics).unwrap();
        let game_x = edit.center_of(Game).unwrap();
        assert!(gpu_x - mem_x > edit.center_of(Memory).unwrap() - edit.center_of(Cpu).unwrap() + 20.);
        let mid_gap_dx = (mem_x + gpu_x) * 0.5 - game_x;
        assert_eq!(edit.preview_target(Game, mid_gap_dx, 0.), DropTarget::Standalone { group: 1 });

        bar.groups = vec![vec![Cpu, Memory, Temperature]];
        bar.order = vec![Cpu, Memory, Temperature, Graphics, Game];
        let edit = MetricEdit::new(&bar, 612., false);
        let rects: Vec<_> = edit.centers().into_iter().map(|(id, cx)| (id, rect(306. + cx - 21., 23., 42., 42.), 0.)).collect();
        let shapes = editor_shapes(&edit.groups, &rects, 42., 1., None);
        assert_eq!(shapes.water.len(), 3);
        assert!((shapes.water[0].0.w - (2. * MetricEdit::STEP_IN + 42.)).abs() < 0.01);
        assert_eq!(shapes.water[1].0.w, 42.);
        assert_eq!(shapes.water[2].0.w, 42.);
        assert_eq!(shapes.dividers.len(), 2);
    }
}
