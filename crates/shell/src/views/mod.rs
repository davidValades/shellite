//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
pub mod bar;
pub mod clips;
pub(crate) mod control;
pub mod emoji;
pub mod home;
pub mod menu;
mod overview;
pub mod quick;
pub mod settings;
pub mod start;
pub mod switcher;
pub mod update;
pub mod welcome;
pub mod widgets;

use crate::state::*;
use crate::ui::{Ctx, Ui};
use smooth_compose::painter::Shared;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u32 = 1;
    pub const MEDIA: u32 = 1 << 1;
    pub const SOUND: u32 = 1 << 2;
    pub const NET: u32 = 1 << 3;
    pub const POWER: u32 = 1 << 4;
    pub const STATS: u32 = 1 << 5;
    pub const APPS: u32 = 1 << 6;
    pub const ICONS: u32 = 1 << 7;
    pub const NOTES: u32 = 1 << 8;
    pub const TRAY: u32 = 1 << 9;
    pub const WEATHER: u32 = 1 << 10;
    pub const AGENDA: u32 = 1 << 11;
    pub const LISTS: u32 = 1 << 12;
    pub const TIMER: u32 = 1 << 13;
    pub const SEARCH: u32 = 1 << 14;
    pub const LIMITS: u32 = 1 << 15;
    pub const GITHUB: u32 = 1 << 16;
    pub const SCREEN: u32 = 1 << 17;
    pub const WALL: u32 = 1 << 18;
    pub const EDIT: u32 = 1 << 19;
    pub const PRIVACY: u32 = 1 << 20;
    pub const PILL: u32 = 1 << 21;
    pub const VIEW: u32 = 1 << 22;
    pub const UPDATE: u32 = 1 << 23;
    pub const PLAYERS: u32 = 1 << 24;
    pub const PROGRAMS: u32 = 1 << 25;
    /// What the islands say. `STATS` is for the panels, which also show what came before.
    pub const MEMORY: u32 = 1 << 26;
    pub const CPU: u32 = 1 << 27;
    pub const DISK: u32 = 1 << 28;
    pub const NETWORK: u32 = 1 << 29;
    pub const TEMPERATURES: u32 = 1 << 30;
    pub const GRAPHICS: u32 = 1 << 31;
    // A thermometer can belong to a group led by the GPU load indicator.
    pub const COOLING: u32 = TEMPERATURES | GRAPHICS;
    pub const METRIC_ISLANDS: u32 = MEMORY | CPU | COOLING | VIEW;
    pub const ALL: u32 = u32::MAX;
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What) -> String {
    use smooth_core::i18n::tr;
    match w {
        What::Home => tr("Home").into(),
        What::Start => tr("Start").into(),
        What::Code => tr("Login code").into(),
        What::Clips => tr("Clipboard").into(),
        What::Emoji => tr("Emojis and symbols").into(),
        What::Shot => tr("Screenshot").into(),
        What::Update => tr("New version").into(),
        What::Quick(_) => tr("Quick settings").into(),
        What::Weather => tr("Weather").into(),
        What::Windows(id) => st.app_name(id),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| x.title.clone()),
        What::Settings(_) => tr("Settings").into(),
        What::Welcome(_) => smooth_core::APP.into(),
        What::Arrange(crate::arrange::Pick::Fill(..)) => tr("Fill the empty space").into(),
        What::Arrange(_) => tr("Arrange windows").into(),
        What::Switcher => tr("Switch windows").into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Menu(Menu::Confirm(ask)) => [vec![ask.question().0], ask.notes(&st.control)].concat().join(" "),
        What::Menu(_) => tr("Menu").into(),
        What::Tip(t) => t.clone(),
        What::Performance(i) if st.cfg.bar.members(*i).len() == 1 => settings::island_name(*i).into(),
        What::Performance(_) => tr("Performance").into(),
        What::Island(i) if i.metric() && st.metric_bar().members(*i).len() > 1 => tr("Performance").into(),
        What::Island(i) | What::Widget(i) => settings::island_name(*i).into(),
        What::Toast => tr("Notifications").into(),
    }
}

pub fn topics(st: &State, w: &What) -> u32 {
    use smooth_core::config::Island as I;
    use topic::*;
    match w {
        What::Island(I::Pill) => PILL | MEDIA | TIMER | ICONS | AGENDA | CLOCK | SOUND | LISTS,
        What::Toast => NOTES | ICONS | PILL,
        What::Island(I::Status) => CLOCK | NET | SOUND | POWER | WEATHER | PRIVACY,
        What::Island(I::Tray) => TRAY | ICONS,
        What::Island(I::ShowDesktop) => 0,
        What::Island(I::Apps) | What::Widget(I::Apps) => APPS | ICONS,
        What::Island(I::Game) | What::Widget(I::Game) => POWER | VIEW,
        What::Island(I::Memory) => MEMORY,
        What::Island(I::Cpu) => CPU,
        What::Island(I::Disk) => DISK,
        What::Island(I::Network) => NETWORK,
        What::Island(I::Temperature | I::GpuTemperature) => TEMPERATURES,
        What::Island(I::Graphics) => GRAPHICS,
        What::Widget(I::Memory) if st.basics.is_some() => PROGRAMS | ICONS,
        What::Performance(_) | What::Widget(I::Memory | I::Cpu | I::Disk | I::Network) => STATS | ICONS,
        What::Island(I::Ai) | What::Widget(I::Ai) => LIMITS | CLOCK,
        What::Island(I::Github) | What::Widget(I::Github) => GITHUB,
        What::Island(I::ScreenTime) | What::Widget(I::ScreenTime) => SCREEN | ICONS | VIEW,
        What::Island(I::Wallpaper) | What::Widget(I::Wallpaper) => WALL | ICONS,
        What::Widget(_) => VIEW,
        What::Home => MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | LISTS | EDIT | VIEW | UPDATE,
        What::Start => SEARCH | ICONS | APPS | EDIT | VIEW,
        What::Code => PILL | VIEW,
        What::Clips => LISTS | ICONS | EDIT | VIEW | CLOCK,
        What::Emoji => EDIT | VIEW,
        What::Shot => PILL | LISTS | ICONS | VIEW,
        What::Update => UPDATE | VIEW,
        What::Switcher => VIEW | ICONS | EDIT,
        What::Quick(_) => SOUND | NET | POWER | TRAY | ICONS | VIEW | EDIT | TIMER,
        What::Weather => WEATHER,
        What::Windows(_) => APPS | ICONS | PLAYERS | MEDIA,
        What::Carried(_) => APPS | ICONS,
        What::Menu(_) | What::Arrange(_) => VIEW,
        What::Tip(_) => 0,
        // `SOUND` also stands for the brightness.
        What::Settings(Page::Sound | Page::Display) => VIEW | EDIT | SOUND | ICONS,
        What::Settings(Page::Power) => VIEW | EDIT | POWER,
        What::Settings(Page::Time) => VIEW | EDIT | CLOCK,
        What::Settings(Page::Wallpaper) => VIEW | EDIT | WALL | ICONS,
        What::Settings(Page::Apps) => VIEW | EDIT | ICONS,
        What::Settings(Page::Network | Page::Bluetooth) => VIEW | NET | EDIT,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | UPDATE,
    }
}

/// What a surface is, in two parts: the panel around the list, and the list in it. The month
/// in Home is in neither: opening it only makes the panel taller, painted in place.
#[derive(PartialEq)]
pub enum Key {
    Arrange,
    Pill(Pill),
    Media(String),
    Shot(u64),
    Toast(Option<(u32, String, String)>),
    Home(Tab),
    Clips(smooth_core::stash::Sort),
    Emoji(smooth_core::emoji::Shelf),
    Start(bool),
    Update(std::mem::Discriminant<Stage>),
    Settings(Page),
    Other(What),
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old == new {
        Change::InPlace
    } else if matches!((old, new), (Key::Home(_), Key::Home(_)) | (Key::Clips(_), Key::Clips(_)) | (Key::Emoji(_), Key::Emoji(_)) | (Key::Settings(_), Key::Settings(_))) {
        Change::Content
    } else {
        Change::Page
    }
}

pub fn key(st: &State, w: &What) -> Key {
    use smooth_core::config::Island as I;
    match w {
        What::Island(I::Pill) => match st.pill() {
            Pill::Media => Key::Media(st.track.as_ref().map(|t| t.title.clone()).unwrap_or_default()),
            Pill::Shot => Key::Shot(st.shot.map_or(0, |s| s.id)),
            p => Key::Pill(p),
        },
        What::Toast => Key::Toast(st.toast.as_ref().map(|t| (t.note.id, t.note.title.clone(), t.note.body.clone()))),
        What::Home => Key::Home(st.tab),
        What::Clips => Key::Clips(st.sort),
        What::Emoji => Key::Emoji(st.emoji.as_ref().map_or(Default::default(), |e| e.shelf)),
        // The results are chrome, not a list, and the panel changes size: a page change.
        What::Start => Key::Start(st.draft(Field::Search).is_empty()),
        What::Update => Key::Update(std::mem::discriminant(&st.update.stage)),
        What::Settings(p) => Key::Settings(*p),
        What::Arrange(_) => Key::Arrange,
        w => Key::Other(w.clone()),
    }
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    match w {
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Toast => bar::toast_size(st, sh),
        What::Home => home::size(st, ctx),
        What::Start => start::size(st, ctx),
        What::Code => bar::CODE_SIZE,
        What::Clips => clips::size(ctx),
        What::Emoji => emoji::size(ctx),
        What::Shot => clips::shot_size(st),
        What::Update => update::size(st, sh, ctx),
        What::Switcher => switcher::size(st, ctx),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Performance(_) | What::Widget(_) | What::Weather | What::Windows(_) => widgets::size(st, ctx, w),
        What::Carried(_) => widgets::PREVIEW,
        What::Arrange(p) => p.size(st, ctx),
        What::Menu(m) => menu::size(st, sh, ctx, m),
        What::Tip(t) => (sh.measure(t, 12.5, 400, None).0.min(420.0).ceil() + 22.0 + if swatch(t).is_some() { 22.0 } else { 0.0 }, 30.0),
        What::Settings(_) => (settings::W.min(ctx.w - 24.0), settings::H.min(ctx.h - 90.0)),
        What::Welcome(_) => welcome::SIZE,
    }
}

/// Whether one simply takes the place of the other, as colours under a moving pointer do.
pub fn flows(a: &What, b: &What) -> bool {
    matches!((a, b), (What::Arrange(_), What::Arrange(_))) || matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
}
/// A tip that names a colour shows it too.
fn swatch(t: &str) -> Option<smooth_core::color::Color> {
    t.starts_with('#').then(|| smooth_core::color::Color::parse(t)).flatten()
}

/// Corner radius of the glass.
pub fn radius(w: &What, h: f32) -> f32 {
    match w {
        What::Island(_) => (h / 2.0).min(24.0),
        What::Toast => 28.0_f32.min(h / 2.0),
        What::Menu(_) => 18.0,
        What::Carried(_) => 15.0,
        What::Tip(_) => 11.0,
        What::Performance(_) | What::Widget(_) | What::Weather | What::Windows(_) => 24.0,
        _ => 28.0,
    }
}

pub fn draw(ui: &mut Ui, w: &What) {
    match w {
        What::Island(i) => bar::draw(ui, *i),
        What::Toast => bar::toast_draw(ui),
        What::Home => home::draw(ui),
        What::Start => start::draw(ui),
        What::Code => bar::code(ui),
        What::Clips => clips::draw(ui),
        What::Emoji => emoji::draw(ui),
        What::Shot => clips::shot(ui),
        What::Update => update::draw(ui),
        What::Switcher => switcher::draw(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Performance(_) | What::Widget(_) | What::Weather | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::Arrange(p) => p.draw(ui),
        What::Menu(m) => menu::draw(ui, m),
        What::Tip(t) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(16.0).center(16.0, 16.0), 5.0, c);
            }
            ui.center(t, a.inset(6.0, 0.0), 12.5, 400, ui.c.text)
        }
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
    }
}

/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    match w {
        What::Home => home::body(ui),
        What::Start => start::body(ui),
        What::Clips => clips::body(ui),
        What::Emoji => emoji::body(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Update => update::body(ui),
        What::Performance(_) | What::Widget(_) | What::Weather | What::Windows(_) => widgets::body(ui, w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gpu_load_does_not_repaint_separate_thermometers_or_game_controls() {
        use smooth_core::config::Island as I;
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let st = State::new(Default::default(), look);
        let gpu = topics(&st, &What::Island(I::Graphics));
        assert_ne!(gpu & topic::COOLING, 0);
        for i in [I::Temperature, I::GpuTemperature] {
            let heat = topics(&st, &What::Island(i));
            assert_ne!(heat & topic::COOLING, 0);
            assert_eq!(gpu & heat, 0);
        }
        for view in [What::Island(I::Game), What::Widget(I::Game)] {
            assert_eq!(topics(&st, &view) & topic::COOLING, 0);
        }
    }

    #[test]
    fn update_progress_reuses_the_page_but_a_new_stage_replaces_it() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.update.stage = Stage::Fetching(0.1);
        let fetching = key(&st, &What::Update);
        st.update.stage = Stage::Fetching(0.9);
        assert_eq!(change(&fetching, &key(&st, &What::Update)), Change::InPlace);
        st.update.stage = Stage::Ready;
        assert_eq!(change(&fetching, &key(&st, &What::Update)), Change::Page);
    }

    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let home = key(&st, &What::Home);
        st.tab = Tab::Todo;
        let todo = key(&st, &What::Home);
        assert_eq!(change(&home, &todo), Change::Content);
        st.month = true;
        assert_eq!(change(&todo, &key(&st, &What::Home)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Settings(Page::General)), &key(&st, &What::Settings(Page::Look))), Change::Content);
        let clips = key(&st, &What::Clips);
        st.sort = smooth_core::stash::Sort::Pictures;
        assert_eq!(change(&clips, &key(&st, &What::Clips)), Change::Content);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main)), &key(&st, &What::Quick(Quick::Wifi))), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0)), &key(&st, &What::Welcome(1))), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General))), Change::Page);
    }
}
