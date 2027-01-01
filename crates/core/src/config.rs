//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// Who puts windows to the edges of a screen.
    Snapping { Shellite, Windows, Off }
);
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(
    /// What is seen when a window opens, on top of what Windows does or in place of it.
    WindowEffect { None, Halo, Mist, Drop, Blind, Flight, Funnel }
);
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Tray,
    #[serde(alias = "cooling")]
    Temperature,
    Graphics,
    GpuTemperature,
    ShowDesktop,
    Game,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Tray,
        Island::ShowDesktop,
        Island::Temperature,
        Island::Graphics,
        Island::GpuTemperature,
        Island::Game,
    ];
    pub fn groupable(self) -> bool {
        self.metric() || self == Self::Game
    }
    pub fn metric(self) -> bool {
        matches!(self, Self::Cpu | Self::Memory | Self::Temperature | Self::Graphics | Self::GpuTemperature)
    }
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub basics: Vec<String>,
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub desktop_widgets: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    /// Our window in place of the dialog of Windows when a program asks for a file.
    pub file_dialogs: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
    pub statistics: bool,
    pub performance_reports: bool,
    pub error_reports: bool,
    /// Who puts windows to the edges where Shellite is the desktop. Nothing: nobody has chosen yet.
    pub snapping: Option<Snapping>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub animated_icons: bool,
    pub album_colour: bool,
    pub window_effect: WindowEffect,
    /// Also when Shellite minimises a window or brings it back.
    pub effect_minimise: bool,
    /// Our line and colours around the windows of other programs, except around those of these apps.
    pub window_frames: bool,
    pub frames_except: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub groups: Vec<Vec<Island>>,
    pub layout_version: u8,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub disk: DiskShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
}

impl Bar {
    pub fn metric_groups(&self) -> Vec<(Island, usize)> {
        self.order.iter().copied().filter(|i| i.groupable() && self.leader(*i) == *i).map(|i| (i, self.members(i).len())).collect()
    }
    /// Enabled drops, in the same order as the preview (including unavailable sensors).
    pub fn metric_order(&self) -> Vec<Island> {
        self.metric_groups().into_iter().flat_map(|(id, _)| self.members(id)).collect()
    }

    /// Keep group boundaries and the positions of unrelated islands. The owner
    /// occupies the group's slot on the bar even if the gamepad is drawn first.
    pub fn set_metric_order(&mut self, ids: &[Island]) {
        let old = self.metric_order();
        if old == ids || old.len() != ids.len() || !old.iter().all(|i| ids.contains(i)) {
            return;
        }
        let mut slots = Vec::new();
        let mut at = 0;
        for (owner, n) in self.metric_groups() {
            let before = self.members(owner);
            let after = &ids[at..at + n];
            at += n;
            let leader = after.iter().copied().find(|i| i.metric()).unwrap_or(after[0]);
            slots.push((owner, leader));
            slots.extend(before.into_iter().filter(|i| *i != owner).zip(after.iter().copied().filter(|i| *i != leader)));
        }
        for m in self.groups.iter_mut().flatten() {
            if let Some(index) = old.iter().position(|i| i == m) {
                *m = ids[index];
            }
        }
        for item in &mut self.order {
            if let Some((_, new)) = slots.iter().find(|(old, _)| old == item) {
                *item = *new;
            }
        }
    }

    /// Apply a full draft of ordered metric groups (reordering, merging and
    /// detaching in one step) while keeping unrelated bar islands in place.
    pub fn set_metric_groups(&mut self, groups: &[Vec<Island>]) {
        if groups.iter().any(Vec::is_empty) {
            return;
        }
        let flat: Vec<Island> = groups.iter().flatten().copied().collect();
        let old = self.metric_order();
        if flat.len() != old.len() || !old.iter().all(|i| flat.contains(i)) {
            return;
        }
        let mut unique = std::collections::HashSet::with_capacity(flat.len());
        if !flat.iter().all(|i| unique.insert(*i)) {
            return;
        }
        self.groups = groups.iter().filter(|g| g.len() > 1).cloned().collect();
        let mut ordered = Vec::with_capacity(flat.len());
        for g in groups {
            let leader = g.iter().copied().find(|x| x.metric()).unwrap_or(g[0]);
            ordered.push(leader);
            ordered.extend(g.iter().copied().filter(|x| *x != leader));
        }
        let mut next = ordered.into_iter();
        for item in &mut self.order {
            if item.groupable() {
                if let Some(replacement) = next.next() {
                    *item = replacement;
                }
            }
        }
    }

    pub fn group_metrics(&mut self) {
        let mut group = self.metric_order();
        group.extend(Island::ALL.iter().copied().filter(|i| i.groupable() && !self.order.contains(i)));
        self.groups = vec![group];
    }

    pub fn split_metrics(&mut self) {
        let ids = self.metric_order();
        self.groups.clear();
        self.set_metric_order(&ids);
    }

    pub fn leader(&self, i: Island) -> Island {
        let Some(group) = self.groups.iter().find(|g| g.contains(&i)) else { return i };
        let enabled = || group.iter().copied().filter(|x| self.order.contains(x));
        enabled().find(|x| x.metric()).or_else(|| enabled().next()).unwrap_or(i)
    }
    pub fn members(&self, i: Island) -> Vec<Island> {
        self.groups.iter().find(|g| g.contains(&i)).map(|g| g.iter().copied().filter(|x| self.order.contains(x)).collect()).unwrap_or_else(|| vec![i])
    }
    pub fn separate(&mut self, i: Island) {
        for g in &mut self.groups {
            g.retain(|m| *m != i)
        }
        self.groups.retain(|g| g.len() > 1);
    }
    pub fn join(&mut self, src: Island, dst: Island) {
        if !src.groupable() || !dst.groupable() || self.leader(src) == self.leader(dst) || !self.order.contains(&src) || !self.order.contains(&dst) {
            return;
        }
        let mut group = self.members(dst);
        let onto_gamepad = group == [Island::Game];
        group.extend(self.members(src));
        if onto_gamepad {
            group.rotate_left(1);
        }
        self.groups.retain(|g| !g.contains(&src) && !g.contains(&dst));
        self.groups.push(group);
    }

    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
            if !self.order.contains(&Island::Tray) {
                let at = self.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.order.insert(at, Island::Tray);
            }
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub detect: bool,
    pub boost: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    /// Read what the Claude app and Claude Code tell.
    pub claude: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
    /// The order accounts appear in the limits panel and on the bar.
    pub account_order: Vec<String>,
}

impl General {
    /// The language somebody picked; empty while it is that of Windows.
    pub fn chosen_language(&self) -> &str {
        if self.language == crate::i18n::AUTO {
            ""
        } else {
            &self.language
        }
    }
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            desktop_widgets: false,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            file_dialogs: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
            statistics: false,
            performance_reports: false,
            error_reports: false,
            snapping: None,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            accent: String::new(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            animated_icons: true,
            album_colour: true,
            window_effect: WindowEffect::None,
            effect_minimise: true,
            window_frames: false,
            frames_except: vec![],
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Cpu, Memory, Temperature, Graphics, GpuTemperature, Game, Status, Pill, Apps, Ai],
            groups: vec![vec![Cpu, Memory, Temperature, Graphics, GpuTemperature, Game]],
            layout_version: 1,
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            disk: DiskShows::Free,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, detect: true, boost: false, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, claude: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new(), account_order: vec![] }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        text.parse().map(Self::from_table).unwrap_or_default()
    }

    fn from_table(t: toml::Table) -> Config {
        fn section<T: for<'a> Deserialize<'a> + Default>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            basics: section(&t, "basics"),
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
        };
        // Older bars stored the MiniMonitor entry but had no switches for either GPU sensor.
        // Migrate only that layout. Never re-enable a metric the user has switched off.
        if t.get("bar").is_some_and(|b| b.get("groups").is_none() && b.get("order").and_then(|o| o.as_array()).is_some_and(|items| items.iter().any(|i| i.as_str() == Some("cooling")))) {
            if let Some(at) = c.bar.order.iter().position(|i| *i == Island::Temperature) {
                c.bar.order.splice(at + 1..at + 1, [Island::Graphics, Island::GpuTemperature]);
            }
        }
        // Before the gamepad had its own visibility switch, it followed the last group.
        if t.get("bar").is_some_and(|b| b.get("layout_version").is_none()) && !c.bar.order.contains(&Island::Game) {
            if let Some(at) = c.bar.order.iter().rposition(|i| i.metric()) {
                c.bar.order.insert(at + 1, Island::Game);
                if let Some(group) = c.bar.groups.iter_mut().find(|g| g.contains(&c.bar.order[at]) && !g.contains(&Island::Game)) {
                    group.push(Island::Game);
                }
            }
        }
        c.repair();
        c
    }
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes
    }
    pub fn repair(&mut self) {
        let mut seen = Vec::new();
        for g in &mut self.bar.groups {
            g.retain(|i| {
                if i.groupable() && !seen.contains(i) {
                    seen.push(*i);
                    true
                } else {
                    false
                }
            });
        }
        self.bar.groups.retain(|g| g.len() > 1);
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        let Ok(table) = t.parse() else {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
            return Config::default();
        };
        Self::from_table(table)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn icons_move_by_default_even_in_old_settings() {
        let old = Config::parse("[look]\nmarquee = false");
        assert!(!old.look.marquee && old.look.animated_icons);
        assert!(Config::default().look.animated_icons);
        assert!(!Config::parse("[look]\nanimated_icons = false").look.animated_icons);
    }

    #[test]
    fn windows_keep_their_frames_until_someone_chooses() {
        assert!(!Config::parse("[look]\nmarquee = false").look.window_frames);
        let mut c = Config::default();
        (c.look.window_frames, c.look.frames_except) = (true, vec!["Some.App".into()]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()).look, c.look);
    }

    #[test]
    fn windows_open_as_windows_does_it_until_someone_chooses() {
        let old = Config::parse("[look]\nmarquee = false").look;
        assert_eq!((old.window_effect, old.effect_minimise), (WindowEffect::None, true));
        for e in WindowEffect::ALL {
            let mut c = Config::default();
            c.look.window_effect = *e;
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()).look.window_effect, *e);
        }
        assert_eq!(Config::parse("[look]\nwindow_effect = \"genie\"").look.window_effect, WindowEffect::None);
    }

    #[test]
    fn updates_are_on_unless_someone_turned_them_off() {
        assert!(Config::default().general.updates);
        assert!(Config::parse("[general]\nname = \"Ada\"").general.updates);
        assert!(!Config::parse("[general]\nupdates = false").general.updates);
    }
    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn languages_round_trip() {
        for lang in ["auto", "en", "pl", "ru"] {
            let c = Config::parse(&format!("[general]\nlanguage = \"{lang}\"\n"));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert_eq!(c.general.language, lang);
        }
        assert_eq!(Config::parse("[general]\nlanguage = \"unknown\"\n").general.language, "auto");
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn loading_a_valid_file_keeps_good_values_and_migrates_legacy_groups() {
        let path = std::env::temp_dir().join(format!("smooth-valid-{}.toml", std::process::id()));
        let text = "[look]\ntint='invalid'\nglass='solid'\n[bar]\norder=['cpu','cooling']";
        std::fs::write(&path, text).unwrap();
        let loaded = Config::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, Config::parse(text));
        assert_eq!(loaded.look.glass, Glass::Solid);
        assert!(loaded.bar.order.contains(&Island::Graphics));
        assert!(!path.with_extension("broken.toml").exists());
    }

    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}

#[cfg(test)]
mod performance_tests {
    use super::*;
    use Island::*;
    #[test]
    fn drop_merges_groups_without_duplicates_and_keeps_other_islands() {
        let mut b = Bar::default();
        b.groups.clear();
        b.order.retain(|i| *i != GpuTemperature);
        let original = b.order.clone();
        b.join(Memory, Cpu);
        b.join(Graphics, Temperature);
        b.join(Temperature, Cpu);
        b.join(Memory, Cpu);
        b.join(Pill, Cpu);
        assert_eq!(b.members(Cpu), [Cpu, Memory, Temperature, Graphics]);
        assert_eq!(b.order, original);
        b.separate(Cpu);
        assert_eq!(b.leader(Graphics), Memory);
        assert_eq!(b.members(Cpu), [Cpu]);
        b.order.retain(|i| *i != Memory);
        assert_eq!(b.leader(Graphics), Temperature);
        let saved = toml::to_string(&b).unwrap();
        assert_eq!(toml::from_str::<Bar>(&saved).unwrap(), b);
    }
    #[test]
    fn migrate_gpu_only_on_pre_grouping_bars() {
        let old = Config::parse("[bar]\norder=['cpu','cooling','memory']");
        assert_eq!(old.bar.members(Cpu), [Cpu, Memory, Temperature, Graphics, GpuTemperature, Game]);
        let chosen = Config::parse("[bar]\norder=['cpu','temperature']\ngroups=[['cpu','graphics']]");
        assert_eq!(chosen.bar.members(Cpu), [Cpu]);
    }
    #[test]
    fn gamepad_is_independent_and_stays_hidden_after_saving() {
        let mut c = Config::parse("[bar]\norder=['pill','apps','status','cpu','memory','show-desktop']\ngroups=[]");
        assert_eq!(c.bar.members(Game), [Game]);
        assert!(c.bar.order.windows(2).any(|p| p == [Memory, Game]));
        c.bar.join(Cpu, Game);
        assert_eq!(c.bar.members(Game), [Cpu, Game]);
        assert_eq!(c.bar.leader(Game), Cpu);
        c.bar.separate(Game);
        c.bar.order.retain(|i| *i != Game);
        assert!(!Config::parse(&toml::to_string(&c).unwrap()).bar.order.contains(&Game));
    }
    #[test]
    fn edited_drops_survive_reload_with_gamepad_first() {
        let mut c = Config::default();
        c.bar.order = vec![Pill, Cpu, Apps, Game, Memory, Status, Graphics, Temperature];
        c.bar.groups = vec![vec![Cpu, GpuTemperature, Game], vec![Graphics, Temperature]];
        let ids = [Game, Graphics, Temperature, Memory, Cpu];
        c.bar.set_metric_order(&ids);
        let mut b = Config::parse(&toml::to_string(&c).unwrap()).bar;
        assert_eq!(b.metric_order(), ids);
        assert_eq!(b.leader(Game), Graphics);
        assert_eq!(b.groups[0], [Game, GpuTemperature, Graphics]);
        assert_eq!(b.order, [Pill, Graphics, Apps, Game, Temperature, Status, Memory, Cpu]);
        b.split_metrics();
        assert_eq!(b.metric_order(), ids);
        b.group_metrics();
        assert_eq!(b.metric_order(), ids);
    }
    #[test]
    fn metric_edit_ignores_stale_or_invalid_order() {
        let mut b = Bar { order: vec![Cpu, Memory, Game], groups: vec![vec![Cpu, Game]], ..Bar::default() };
        let old = b.clone();
        for ids in [&[Cpu, Memory][..], &[Memory, Memory, Cpu], &[Game, Memory, Disk]] {
            b.set_metric_order(ids);
            assert_eq!(b, old);
        }
    }
    #[test]
    fn set_metric_groups_merges_splits_and_reorders_atomically() {
        let mut b = Bar { order: vec![Pill, Cpu, Memory, Disk, Graphics, Game, Status], groups: vec![vec![Cpu, Memory, Graphics]], ..Bar::default() };
        // Detach only Graphics (non-leader) and merge Game ahead of Cpu.
        b.set_metric_groups(&[vec![Game, Cpu, Memory], vec![Graphics]]);
        assert_eq!(b.metric_groups(), [(Cpu, 3), (Graphics, 1)]);
        assert_eq!(b.members(Cpu), [Game, Cpu, Memory]);
        assert_eq!(b.members(Graphics), [Graphics]);
        assert_eq!(b.order[0], Pill);
        assert_eq!(b.order[3], Disk);
        assert_eq!(b.order[6], Status);
        // Reject stale/empty/duplicate drafts without mutating.
        let snapshot = b.clone();
        b.set_metric_groups(&[vec![Cpu, Memory], vec![]]);
        assert_eq!(b, snapshot);
        b.set_metric_groups(&[vec![Cpu, Cpu, Memory, Graphics]]);
        assert_eq!(b, snapshot);
        b.set_metric_groups(&[vec![Cpu, Memory]]);
        assert_eq!(b, snapshot);
    }
    #[test]
    fn legacy_cooling_is_read_as_temperature() {
        let b: Bar = toml::from_str("order=['cpu','cooling','memory']").unwrap();
        assert_eq!(b.members(Cpu), [Cpu, Memory, Temperature]);
    }
}
