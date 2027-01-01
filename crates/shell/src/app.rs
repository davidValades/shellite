//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg, StatsAsk};
use crate::overlay::{in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::{bar::Reading, topic};
use crate::win::{self, Call, Ev};
use smooth_compose::{Bitmap, Gfx};
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::Color;
use smooth_core::config::{Agents, Config, DiskShows, Edge, Glass, Hide, Island, MotionSpeed, MotionStyle, Seat, Theme};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::release::{Memory, News, Version};
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Speed, Style};
use smooth_platform as os;
use smooth_platform::{audio, desktop, keys, media, net, notify, power, taskbar, tray, util, wins};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Minute,
    Second,
    Stats,
    Icons,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    Programs,
    /// Is anything covering a screen?
    Look,
    Cover,
    Tip,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// Type the emoji that was chosen there.
    Write,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    /// The rectangle on the desktop has faded.
    Lasso,
    MetricMerge,
    Reveal,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    /// Something of the effects for windows is due: see `effects`.
    Effects,
    Switcher,
    Apps,
    Files,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Github,
    Limits,
    Agents,
    /// Is there a new version?
    Statistics,
    Update,
    /// What an update has left behind can go.
    Clean,
    Save,
    Restyle,
    Display,
    /// A second less to confirm a change of the screens.
    Trial,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 6 * 60 * 60_000;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
    pub places: bool,
    pub emoji: Option<smooth_core::emoji::Memory>,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    /// While something needs them.
    pub notes: Option<Sender<notify::Cmd>>,
    pub light: Sender<power::Cmd>,
    pub power: Sender<power::Pick>,
    pub stats: Sender<StatsAsk>,
    pub clips: Sender<()>,
    pub usb: Sender<os::usb::Cmd>,
    pub loader: Loader,
}
impl Services {
    pub fn notes(&self, c: notify::Cmd) {
        if let Some(to) = &self.notes {
            let _ = to.send(c);
        }
    }
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    pub(crate) host: isize,
    pub to: Services,
    files_ready: bool,
    dialogs: Option<desktop::FileDialogs>,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    next_icons: Instant,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    workspaces: os::desktops::Workspaces,
    walls: HashMap<isize, Rc<Bitmap>>,
    /// Only while icons on the desktop are being chosen with the pointer.
    lasso: Option<crate::lasso::Lasso>,
    landing: Option<crate::landing::Landing>,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// What the islands with measurements were last painted with.
    read: Vec<(Island, Reading)>,
    /// When all of that was painted, however little had changed, and when any of it was.
    read_at: (Instant, Instant),
    /// When the sensors were last asked, and how often since the bar began to show them.
    sensed: (Option<Instant>, u32),
    disks_at: Option<Instant>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// The input window it was on.
    pub over: isize,
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The last key pressed what has the focus, so the letter it makes is not for the field.
    pub key_used: bool,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Whose keyboard it was before a panel took it.
    pub before: isize,
    active: bool,
    tray_menu: Option<TrayMenu>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    pub game: bool,
    visible: bool,
    /// The player whose sound moves the bars.
    listening: Option<String>,
    used: (String, i64),
    /// The last notification shown, and when.
    said: (String, Instant),
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    /// The switcher was called with Win+Tab and stays until something is chosen.
    hidden_apps: HashMap<(isize, u32), String>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    /// Emojis on their way to a window.
    pub writing: Option<crate::emoji::Writing>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    /// What Windows shows the volume in, and whether the pill does it instead.
    bubble: (isize, smooth_core::bubble::Bubble),
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    pub fx: crate::effects::Effects,
    pub frames: crate::frames::Frames,
    /// How often painting has failed since it last went well.
    failures: u32,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    /// The same, with it at the top.
    pub reveal_top: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

fn power_source_changed(before: Option<power::Battery>, after: Option<power::Battery>) -> bool {
    before.map(|b| (b.plugged, b.saver)) != after.map(|b| (b.plugged, b.saver))
}

/// What is said about a new network.
pub fn network_words(j: &net::Joined) -> (String, &'static str) {
    let body = if j.public { tr("Public: other devices cannot see this PC") } else { tr("Private: other devices can see this PC") };
    (tr("New network: {}").replace("{}", &j.name), body)
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let cfg = Config::load(&file("config.toml"));
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.contrast = util::contrast();
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        st.own = store::load(&file("events.json"));
        st.stash = store::load(&file("stash.json"));
        st.screen = store::load(&file("screen.json"));
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        st.desktop = crate::entry::enabled();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            media: media::start(link.post(Msg::Track), link.post(Msg::Players)),
            net: net::start(link.post(Msg::Net)),
            notes: st.cfg.reads_notifications().then(|| notify::start(link.post(Msg::Notes))),
            light: power::brightness(link.post(Msg::Screens)),
            power: power::schemes(link.post(Msg::Schemes)),
            stats: jobs::stats(&link),
            clips: jobs::clips(&link),
            usb: os::usb::start(link.post(Msg::Usb)),
            loader: Loader::new(&link),
        };
        Self::assemble(run, host, gfx, st, link, rx, to).start_services()
    }

    pub(crate) fn assemble(run: Run, host: isize, gfx: Rc<Gfx>, st: State, link: Link, rx: Receiver<Msg>, to: Services) -> App {
        App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            files_ready: false,
            dialogs: None,
            screens: vec![],
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            next_icons: Instant::now(),
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            workspaces: Default::default(),
            walls: HashMap::new(),
            lasso: None,
            landing: None,
            used_up: HashMap::new(),
            read: vec![],
            read_at: (Instant::now(), Instant::now()),
            sensed: (None, 0),
            disks_at: None,
            agents_at: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            over: 0,
            switch_cursor: None,
            key_used: false,
            turned: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            before: 0,
            passing: None,
            active: false,
            tray_menu: None,
            covered: vec![],
            reached: vec![],
            revealed: None,
            game: false,
            visible: true,
            listening: None,
            used: (String::new(), util::now()),
            said: (String::new(), Instant::now()),
            failed: 0,
            tray_click: None,
            starting: vec![],
            switch_all: vec![],
            hidden_apps: HashMap::new(),
            pasting: None,
            writing: None,
            flight: None,
            shots: Default::default(),
            bubble: Default::default(),
            sketch: None,
            taking: None,
            fx: crate::effects::Effects::new(),
            frames: Default::default(),
            failures: 0,
            reveal: false,
            reveal_top: false,
            apps_at: None,
            apps_again: vec![],
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            quit: false,
        }
    }

    fn start_services(self) -> Result<App> {
        let mut a = self;
        let run = a.run;
        a.tidy();
        if a.st.stash.forget_codes() {
            a.unsaved.stash = true;
            a.after(Tick::Save, 1000);
        }
        a.look();
        a.tell_folders();
        a.windows();
        a.build()?;
        // take_over reserves space after asking Explorer to hide its bar. Reserving it
        // in build would queue a strip helper per screen ahead of that request.
        a.take_over();
        if !run.hands_off {
            let link = a.link.clone();
            crate::companion::start(move || link.send(Msg::FilesReady));
        }
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        desktop::on_files_failed(a.link.post(Msg::FilesFailed));
        os::desk_select::on_change(a.link.post(|()| Msg::Selecting));
        os::desk_landing::on_change(a.link.post(|()| Msg::Landing));
        a.refresh_apps();
        a.wallpaper();
        a.power();
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.arrived();
        a.sync_desktop_widgets();
        if !a.st.cfg.general.welcomed && !run.hands_off {
            a.open(What::Welcome(0), None, None);
        }
        a.later(Tick::Trim, 4000);
        Ok(a)
    }
    fn sync_desktop_widgets(&self) {
        if !self.run.trial && !self.run.hands_off {
            let on = self.st.cfg.general.desktop_widgets || std::env::var("SHELLITE_NATIVE_DESKTOP").as_deref() == Ok("1");
            smooth_platform::desktop::set_widgets(on, !self.st.pal.dark);
        }
    }
    pub fn start_peek(&self, topmost: isize) {
        if !self.run.hands_off {
            smooth_platform::desktop::peek(true, topmost);
        }
    }
    pub fn end_peek(&self) {
        smooth_platform::desktop::peek(false, 0);
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        if self.dirty & topic::VIEW != 0 && self.st.sync_metric_preview() {
            self.dirty |= topic::METRIC_ISLANDS;
        }
        if self.dirty != 0 {
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            if let Some(t) = s.tick(now, &self.st, self.motion) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    #[cfg(test)]
    pub fn settle_now(&mut self) {
        self.settle();
    }
    /// What the threads have answered so far.
    #[cfg(test)]
    pub fn hear_now(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            self.message(m);
        }
        self.settle();
    }
    fn refresh(&mut self, dirty: u32) {
        if dirty & topic::ICONS != 0 {
            self.cancel(Tick::Icons);
            self.next_icons = Instant::now() + Duration::from_millis(16);
        }
        let mut failed = false;
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        failed |= self.share(self.motion.panel()).is_err();
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            for s in &mut self.screens {
                s.recover_thumbs();
            }
            self.restyle();
            failed = false;
            for s in &mut self.screens {
                failed |= s.refresh(&self.st, self.motion, &self.shown, topic::ALL).is_err();
            }
            failed |= self.share(None).is_err();
        }
        // Otherwise nothing would paint it again before something changes, which can take a minute.
        self.failures = if failed { self.failures + 1 } else { 0 };
        if let Some(ms) = again(self.failures) {
            self.after(Tick::Restyle, ms);
        }
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        let top = std::mem::take(&mut self.reveal_top);
        if std::mem::take(&mut self.reveal) || top {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what, top)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                let window = self.st.tasks.iter().find(|t| t.id == k).and_then(|t| t.windows.first().copied());
                self.to.loader.load(k, window);
            }
        }
        self.check_focus();
        self.demand();
        crate::uia::publish(self);
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && self.screens.iter().any(|s| s.side == Side::Here && !self.covered.contains(&s.m.id));
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            // The empty list and the result only change on user or window events.
            Some(What::Widget(Island::Memory)) if self.st.basics.as_ref().is_some_and(|b| b.targets.is_none()) => None,
            Some(What::Widget(i) | What::Performance(i)) => Some(*i),
            _ => None,
        };
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Disk | Island::Network | Island::Temperature | Island::Graphics | Island::GpuTemperature);
        let stats = widget.is_some_and(|i| measured(&i)) || bar && self.st.cfg.bar.order.iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's load needs two looks.
            self.after(
                Tick::Stats,
                if self.st.cpu.len() < 2 {
                    250
                } else if widget.is_some() {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.sensed = (None, 0);
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let home = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home);
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if home && playing {
            self.after(Tick::Second, 1000);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let ends = [self.st.volume_until, self.st.toast.as_ref().map(|t| t.until), self.st.code.as_ref().map(|c| c.until), self.st.shot.map(|s| s.until)];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        let player = self.st.track.as_ref().filter(|_| dance).map(|t| t.app.clone());
        if player != self.listening {
            self.listening = player.clone();
            if let Some(app) = player {
                audio::listen(app, self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                self.st.levels = [0.0; os::audio::BANDS];
                let time = if self.motion.reduced { Duration::from_millis(1) } else { Duration::from_millis(250) };
                for s in &self.screens {
                    s.levels(&[0.0; 5], time);
                }
            }
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Icons => self.dirty |= topic::ICONS,
            Tick::Minute => {
                self.st.now = util::local_now();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                self.dirty |= topic::TIMER | if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home) { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(i)) => Some(*i),
                    _ => None,
                };
                let bar = self.visible && self.screens.iter().any(|s| s.side == Side::Here && !self.covered.contains(&s.m.id));
                let disk_bar = bar && self.st.cfg.bar.order.contains(&Island::Disk);
                let disk_activity = widget == Some(Island::Disk) || disk_bar && self.st.cfg.bar.disk == DiskShows::Activity;
                // Free space changes slowly, and asking for it goes all the way to the file system.
                let disks = disk_activity || disk_bar && self.disks_at.is_none_or(|t| t.elapsed() > DISKS);
                if disks {
                    self.disks_at = Some(Instant::now());
                }
                let group = match self.panel() {
                    Some(What::Performance(i)) => self.st.cfg.bar.members(*i),
                    _ => Vec::new(),
                };
                let needs = |i| group.contains(&i) || bar && self.st.cfg.bar.order.contains(&i);
                let open = !group.is_empty() || matches!(self.panel(), Some(What::Settings(Page::Bar)));
                let sense = open || sensors_due(self.sensed.0.map(|t| t.elapsed()), self.sensed.1, self.st.graphics.is_empty());
                if sense {
                    self.sensed = (Some(Instant::now()), self.sensed.1.saturating_add(1));
                }
                let temperature = sense && needs(Island::Temperature);
                if temperature && !self.st.pawn_busy {
                    if let Some(reader) = &self.st.pawn {
                        let _ = reader.try_send(());
                    }
                }
                let ask = StatsAsk {
                    disks,
                    disk_activity,
                    network: widget == Some(Island::Network) || needs(Island::Network),
                    cpu_temperature: temperature && self.st.pawn.is_none(),
                    graphics: sense && needs(Island::Graphics),
                    gpu_panel: group.contains(&Island::Graphics),
                    gpu_temperature: sense && needs(Island::GpuTemperature),
                    processes: match widget {
                        Some(Island::Memory) => match &self.st.basics {
                            None => Some(jobs::Processes::Memory),
                            Some(b) => b.targets.as_ref().map(|t| jobs::Processes::Programs(std::sync::Arc::downgrade(t))),
                        },
                        Some(Island::Cpu) => Some(jobs::Processes::Cpu),
                        _ => None,
                    },
                };
                let _ = self.to.stats.send(ask);
            }
            Tick::Pill => {
                let now = Instant::now();
                let mut changed = self.st.volume_until.is_some_and(|t| t <= now);
                if self.st.toast.as_ref().is_some_and(|t| t.until <= now) {
                    if matches!(self.hover, Some((_, Slot::Toast, _))) {
                        let later = now + Duration::from_secs(1);
                        if let Some(t) = &mut self.st.toast {
                            t.until = later;
                        }
                        self.at(Tick::Pill, later);
                    } else {
                        self.st.toast = None;
                        changed = true;
                    }
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                    changed = true;
                }
                self.shot_expires();
                if changed {
                    self.dirty |= topic::PILL | topic::NOTES;
                }
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Write => self.go_on_writing(),
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Lasso => self.lasso = None,
            Tick::MetricMerge => {
                let editing = self.st.metric_edit.is_some();
                let mut repaint = false;
                if let (Some((goal, last)), Some(current)) = (self.st.metric_goal.take(), self.st.metric_drag.as_mut()) {
                    // Short, time-based tracking also fills in sparse mouse events.
                    let now = Instant::now();
                    let lag = if editing { 0.011 } else { 0.026 };
                    let k = 1. - (-now.duration_since(last).as_secs_f32() / lag).exp();
                    current.dx += (goal.dx - current.dx) * k;
                    current.dy += (goal.dy - current.dy) * k;
                    current.over = None;
                    if (goal.dx - current.dx).hypot(goal.dy - current.dy) > 0.4 {
                        self.st.metric_goal = Some((goal, now));
                        self.after(Tick::MetricMerge, if editing { 8 } else { 12 });
                    } else {
                        *current = goal;
                    }
                    repaint = true;
                }
                if let Some(edit) = self.st.metric_edit.as_mut().filter(|e| e.motion.is_some()) {
                    repaint = true;
                    if edit.progress() < 1. {
                        self.after(Tick::MetricMerge, 10);
                    } else {
                        if matches!(edit.motion.take(), Some((_, DropMotion::Close))) {
                            self.st.metric_edit = None;
                        }
                        self.dirty |= topic::VIEW;
                    }
                }
                if repaint && self.dirty & topic::VIEW == 0 {
                    if self.st.metric_drag.is_some() && self.st.sync_metric_preview() {
                        self.dirty |= topic::METRIC_ISLANDS;
                        return;
                    }
                    let updated = editing && self.screens.iter_mut().any(|s| s.with(&self.st, self.motion, Slot::Sheet, |cx, panel| panel.page.liquid_frame(cx)) == Some(true));
                    if !updated {
                        self.dirty |= topic::VIEW;
                    }
                }
            }
            Tick::Programs => self.refresh_programs(true),
            Tick::Windows => {
                self.windows();
                self.refresh_programs(false);
                self.look_around();
                self.dress_windows();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Effects => self.effects_due(),
            Tick::Look => {
                self.look_around();
                self.after(Tick::Look, 2000);
            }
            Tick::Cover => taskbar::cover_again(),
            Tick::Tip => self.show_tip(),
            Tick::Unhover => {
                if self.soft {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if let Some(s) = self.screens.iter().find(|s| s.side != Side::Here && !self.covered.contains(&s.m.id) && self.at_edge(s)) {
                    self.revealed = Some(s.m.id);
                    self.look_around();
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.st.cfg.search.files && q.chars().count() >= 2 {
                    jobs::files(&self.link, q);
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                let cmd = match self.panel() {
                    Some(What::Quick(Quick::Wifi) | What::Settings(Page::Network)) => net::Cmd::Scan,
                    Some(What::Quick(Quick::Bluetooth) | What::Settings(Page::Bluetooth)) => net::Cmd::Devices,
                    _ => return,
                };
                let _ = self.to.net.send(cmd);
                self.after(Tick::Rescan, 10_000);
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Limits => {
                jobs::limits(&self.link, &self.st.cfg.ai);
                self.after(Tick::Limits, if self.st.cfg.bar.order.contains(&Island::Ai) { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, 2000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Statistics => {
                if !self.run.trial && !self.run.hands_off && crate::telemetry::enabled(&self.st.cfg.general) {
                    crate::telemetry::report(&self.st.cfg.general, self.link.clone());
                    self.after(Tick::Statistics, 86_400_000);
                }
            }
            Tick::Update => {
                if self.st.cfg.general.updates && !self.st.update.busy() {
                    crate::update::look(&self.link);
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Display => self.rebuild(),
            Tick::Trial => self.trial_goes_on(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => {
                self.tray_click = None;
                let ours = self.screens.iter().any(|s| s.input == wins::foreground());
                if !ours && !self.soft && self.tray_menu.is_none() && self.panel().is_some_and(|p| matches!(p, What::Quick(_))) {
                    self.close(false);
                }
            }
            Tick::TrayMenu => self.tray_foreground(true),
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) => {
                let Some(monitor) = self.screens.iter().find(|s| s.input == h).map(|s| s.m.id) else { return };
                self.active = on;
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                // The first click on an icon may bring its program forward; the second one still needs the icon.
                if !on && self.tray_click.is_some() {
                    return;
                }
                // Clicking anywhere else closes what is open. If it is on another screen, the keyboard has only gone there.
                if !on && self.shown.panel.as_ref().is_some_and(|p| p.dismiss_on_blur(monitor, self.soft, self.st.overview.is_some())) {
                    self.close(false);
                } else if !on {
                    if self.shown.menu.as_ref().is_some_and(|p| p.monitor == monitor) {
                        self.close_menu();
                    }
                    if matches!(self.panel(), Some(What::Settings(_) | What::Welcome(_))) && !self.screens.iter().any(|s| s.input == wins::foreground()) {
                        // What is typed now goes elsewhere.
                        self.set_field(None);
                    }
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Elsewhere => self.clicked_elsewhere(),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                if self.st.windows_looks(util::system_look(), util::contrast()) {
                    self.look();
                    self.restyle();
                    self.tell_folders();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Display => {
                self.end_peek();
                self.after(Tick::Display, 400);
            }
            Ev::Resumed => {
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
                self.power();
                self.refresh_power();
            }
            Ev::Visible(on) => {
                if !on {
                    self.end_peek();
                }
                self.screen_time();
                self.visible = on;
                self.to.notes(notify::Cmd::Rest(!on));
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => {
                if self.power() {
                    self.refresh_power();
                }
            }
            Ev::Explorer => {
                self.check_desktop();
                // A new taskbar knows nothing about the old one, nor about our strips.
                if !self.run.trial {
                    taskbar::cover_again();
                }
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Strip => {
                for s in &mut self.screens {
                    s.check_strip(&self.st);
                }
            }
            Ev::Ending => {
                self.workspaces = Default::default();
                self.screen_time();
                self.save();
            }
            Ev::Arrives(h, alpha) => self.arrives(h, alpha),
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Drop(h, files, text) => self.dropped(h, files, text),
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        // HSHELL_WINDOWDESTROYED invalidates a handle even if the same process reuses it.
        if code == 2 {
            if let Some(b) = &mut self.st.basics {
                for p in &mut b.rows {
                    p.forget(h);
                }
            }
        }
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            for s in &self.screens {
                // A tray app's own popup must be free to appear over Quick settings.
                if self.tray_menu.as_ref().is_none_or(|menu| menu.input != s.input) {
                    s.raise();
                }
            }
        }
        let known = self.st.wins.iter().any(|w| w.hwnd == h);
        self.after(Tick::Windows, look_again(code, known, self.shown.panel.is_some()));
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        let h = wins::root_owner(wins::foreground());
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        self.emoji_left(h);
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    /// Draw the rectangle on the desktop where it is now. A failure leaves the icons as chosen, only without the glass.
    fn selecting(&mut self) {
        let Some(band) = os::desk_select::now() else {
            let time = self.motion.content_out();
            if time.is_zero() || self.lasso.as_ref().is_some_and(|l| l.fade(time).is_err()) {
                self.lasso = None;
            } else if self.lasso.is_some() {
                self.later(Tick::Lasso, time.as_millis() as u64 + 20);
            }
            return;
        };
        self.cancel(Tick::Lasso);
        if self.lasso.is_none() {
            let (x, y, ..) = band.rect;
            let on = util::monitors().into_iter().find(|m| (m.x..m.x + m.w).contains(&x) && (m.y..m.y + m.h).contains(&y));
            let scale = on.map_or(1.0, |m| m.scale);
            self.lasso = crate::lasso::Lasso::new(&self.gfx, &self.st.pal, self.st.cfg.look.tint, scale, band.desktop).ok();
        }
        if self.lasso.as_ref().is_some_and(|l| l.follow(band).is_err()) {
            self.lasso = None;
        }
    }

    /// Show where the icons that are dragged would go. Without it they can still be dropped.
    fn landing(&mut self) {
        let Some(now) = os::desk_landing::now() else {
            self.landing = None;
            return;
        };
        if self.landing.is_none() {
            let (x, y) = now.places.first().copied().unwrap_or_default();
            let on = util::monitors().into_iter().find(|m| (m.x..m.x + m.w).contains(&x) && (m.y..m.y + m.h).contains(&y));
            self.landing = crate::landing::Landing::new(&self.gfx, &self.st.pal, self.st.cfg.look.tint, on.map_or(1.0, |m| m.scale), now.desktop).ok();
        }
        if self.landing.as_mut().is_some_and(|l| l.show(&now).is_err()) {
            self.landing = None;
        }
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(k) => self.key(k),
            Msg::Layout((language, name)) => self.say(&name, &language),
            Msg::Players(players) => {
                st.players = players;
                self.dirty |= topic::PLAYERS;
            }
            Msg::Track(t) => {
                let new = t.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = smooth_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                st.track = t;
                self.dirty |= topic::MEDIA;
            }
            Msg::Levels(v) => {
                let playing = st.track.as_ref().is_some_and(|t| t.playing);
                let Some(v) = active_levels(self.listening.is_some(), playing, v) else { return };
                st.levels = v;
                let flat = v == [0.0; os::audio::BANDS];
                for s in self.screens.iter().filter(|s| flat || s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(s) => {
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::Input | Slide::App(_), ..));
                if !mine && st.sound != s {
                    let turned = st.sound.device == s.device && (st.sound.volume, st.sound.muted) != (s.volume, s.muted);
                    st.sound = s;
                    self.dirty |= topic::SOUND;
                    if turned && self.bubble.1.volume(Instant::now()) {
                        self.instead_of_bubble();
                    }
                }
            }
            Msg::Net(n) => {
                if st.net != n {
                    let joined = n.joined.clone().filter(|_| st.net.joined != n.joined);
                    st.net = n;
                    self.dirty |= topic::NET;
                    if let Some(j) = joined {
                        self.new_network(j);
                    }
                    // Addresses follow the connection.
                    if self.panel() == Some(&What::Settings(Page::Network)) {
                        self.read_control(Page::Network);
                    }
                }
            }
            Msg::Control(p, a) => self.control_answer(p, a),
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Schemes((mode, plans)) => {
                if (st.mode, &st.plans) != (mode, &plans) {
                    (st.mode, st.plans) = (mode, plans);
                    self.dirty |= topic::POWER;
                    // Every plan has its own times.
                    if self.panel() == Some(&What::Settings(Page::Power)) {
                        self.read_control(Page::Power);
                    }
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Usb(e) => self.usb(e),
            Msg::Notes(e) => self.notes(e),
            Msg::Answered(id, heard, written) => self.answered(id, heard, written.as_deref()),
            Msg::Tray(e) => self.tray(e),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Foreground) => {
                self.tray_foreground(false);
                self.front_changed();
                self.dress_windows();
                if self.game {
                    self.after(Tick::Windows, 40);
                }
            }
            Msg::Windows(wins::Change::Opened(h, uncovered)) => self.opened(h, uncovered),
            Msg::Windows(wins::Change::Layout(drop)) => self.show_drop(drop),
            Msg::Windows(wins::Change::Placed(h, m, z)) => self.offer_slots(h, m, z),
            Msg::Windows(wins::Change::Edge(at)) => {
                self.shown.edge = at;
                self.dirty |= topic::VIEW;
            }
            Msg::Windows(wins::Change::Moved) => self.after(Tick::Look, 60),
            Msg::Windows(wins::Change::Bubble(h)) => {
                self.bubble.0 = h;
                if self.bubble.1.window(Instant::now()) {
                    self.instead_of_bubble();
                }
            }
            Msg::Windows(wins::Change::Taskbar) => {
                self.check_desktop();
                if !self.run.trial {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::ProgramMemory(targets, totals) => {
                if let Some(b) = &mut st.basics {
                    if b.update_memory(&targets, totals) {
                        self.dirty |= topic::PROGRAMS;
                    }
                }
            }
            Msg::Stats(mut s, top, sample, network) => {
                if s.mem_total > 0 {
                    st.memory.push_back(s.mem_used as f32 / s.mem_total as f32);
                    if st.memory.len() > 60 {
                        st.memory.pop_front();
                    }
                } else {
                    st.memory.clear()
                }
                st.cpu.push_back(s.cpu);
                if network {
                    st.traffic.push_back((s.down as f32, s.up as f32));
                } else {
                    st.traffic.clear();
                }
                while st.cpu.len() > 60 {
                    st.cpu.pop_front();
                }
                while st.traffic.len() > 60 {
                    st.traffic.pop_front();
                }
                if s.disks.is_empty() {
                    // They were not looked at this time.
                    s.disks = std::mem::take(&mut st.stats.disks);
                }
                st.stats = s;
                if let Some(t) = top {
                    st.top = t;
                }
                let preview = matches!(self.shown.panel.as_ref().map(|p| &p.what), Some(What::Settings(Page::Bar)));
                let levels = |st: &State| [Island::Temperature, Island::GpuTemperature].map(|i| st.samples(i).back().filter(|_| st.cfg.bar.order.contains(&i)).map(|v| (v * 100.).round() as i32));
                let before = preview.then(|| levels(st));
                if sample.is_none() {
                    if let Some(value) = st.pawn_value {
                        st.temperatures.push_back(value);
                        if st.temperatures.len() > 60 {
                            st.temperatures.pop_front();
                        }
                    }
                }
                if let Some(sample) = sample {
                    let graphics_missing = st.graphics.is_empty();
                    for (hist, value) in [(&mut st.temperatures, st.pawn_value.or(sample.cpu_temperature)), (&mut st.gpu_temperatures, sample.gpu_temperature)]
                        .into_iter()
                        .chain((!sample.gpu_deferred).then_some((&mut st.graphics, sample.gpu)))
                    {
                        if let Some(v) = value {
                            hist.push_back(v);
                            if hist.len() > 60 {
                                hist.pop_front();
                            }
                        } else {
                            hist.clear()
                        }
                    }
                    if preview && graphics_missing != st.graphics.is_empty() {
                        self.dirty |= topic::VIEW;
                    }
                }
                if before.is_some_and(|old| old != levels(st)) {
                    self.dirty |= topic::VIEW;
                }
                if matches!(self.shown.panel.as_ref().map(|p| &p.what), Some(What::Widget(_) | What::Performance(_))) {
                    self.dirty |= topic::STATS;
                }
                // Painting costs far more than looking, so only what reads differently is painted.
                let now = crate::views::bar::readings(&self.st);
                let step = if self.shown.panel.is_some() { 0 } else { step(self.read_at.0.elapsed(), self.read_at.1.elapsed()) };
                let paint: Vec<Island> = changed(&self.read, &now, step).collect();
                if step == 0 {
                    self.read_at.0 = Instant::now();
                }
                if !paint.is_empty() {
                    self.read_at.1 = Instant::now();
                }
                self.dirty |= paint.iter().map(|i| crate::views::topics(&self.st, &What::Island(*i))).fold(0, |a, b| a | b);
                self.read = painted(std::mem::take(&mut self.read), now, &paint);
                // Painting would ask for the next look, but perhaps there is nothing to paint.
                self.demand();
            }
            Msg::TemperatureSetup(remove, result) => {
                st.pawn_busy = false;
                st.pawn_installed = smooth_platform::pawnio::installed();
                st.service_installed = smooth_platform::thermal_service::installed();
                self.dirty |= topic::VIEW | topic::COOLING | topic::STATS | topic::MEMORY | topic::CPU;
                if let Err(e) = result {
                    self.say(tr("That did not work"), &format!("Shellite · {} · {e}", tr("CPU temperature")));
                } else if !remove && st.service_installed && !st.cfg.bar.order.contains(&Island::Temperature) {
                    self.set(|c| c.bar.order.push(Island::Temperature));
                } else if remove {
                    st.temperatures.clear();
                }
            }
            Msg::Pawn(Ok(Some(value))) => {
                if st.pawn.is_none() {
                    return;
                }
                let first = st.pawn_busy;
                st.pawn_busy = false;
                st.pawn_value = Some(value);
                if first {
                    st.temperatures.clear();
                    st.temperatures.push_back(value);
                    self.dirty |= topic::VIEW | topic::COOLING | topic::CPU | topic::MEMORY | topic::STATS;
                    if !st.cfg.bar.order.contains(&Island::Temperature) {
                        self.set(|c| c.bar.order.push(Island::Temperature));
                    }
                }
            }
            Msg::Pawn(result) => {
                st.pawn_busy = false;
                st.pawn = None;
                st.pawn_value = None;
                st.pawn_installed = smooth_platform::pawnio::installed();
                st.temperatures.clear();
                self.dirty |= topic::VIEW | topic::STATS | topic::COOLING | topic::CPU | topic::MEMORY;
                if let Err(e) = result {
                    self.say(tr("That did not work"), &format!("PawnIO · {e}"))
                }
            }
            Msg::WindowsFeatures(off, r) => {
                self.st.features_busy = false;
                let before = std::mem::replace(&mut self.st.features, smooth_platform::search_policy::current());
                self.dirty |= topic::VIEW;
                if let Some((title, body)) = crate::features::outcome(off, before, self.st.features, r) {
                    self.say(&title, &body);
                }
            }
            Msg::Desktop(r) => {
                self.st.features_busy = false;
                self.st.features = smooth_platform::search_policy::current();
                self.st.desktop = crate::entry::enabled();
                self.dirty |= topic::VIEW;
                if let Err(e) = r {
                    self.say(tr("That did not work"), &e);
                }
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                if st.put_icon(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra))) {
                    // Show an isolated result immediately. Group a burst from the
                    // loaders into one repaint per frame, without moving the deadline.
                    self.at(Tick::Icons, self.next_icons);
                }
            }
            Msg::Apps(v, games) => {
                let changed = st.known_games != games;
                st.known_games = games;
                if st.apps == v {
                    if changed {
                        self.look_around();
                    }
                    return;
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
                if self.panel() == Some(&What::Settings(Page::Apps)) {
                    self.read_control(Page::Apps);
                }
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Selecting => self.selecting(),
            Msg::Landing => self.landing(),
            // The names Windows has for its own places say nothing to anybody.
            Msg::FilesFailed(path) => self.say(&tr("Shellite {} did not start").replace("{}", "Files"), if std::path::Path::new(&path).is_absolute() { &path } else { "" }),
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
                if self.panel() == Some(&What::Settings(Page::Apps)) {
                    self.read_control(Page::Apps);
                }
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Jumps(id, found) => {
                // Another menu may be open by now, or a button of this one held down.
                let there = matches!(&self.shown.menu, Some(Panel { what: What::Menu(Menu::App(open)), .. }) if *open == id);
                if there && !matches!(self.grab, crate::input::Grab::Press { slot: Slot::Menu, .. }) {
                    let keys: std::collections::HashSet<_> = found.groups.iter().flat_map(|g| &g.items).map(|j| j.key()).collect();
                    st.jump_icons.retain(|k, _| keys.contains(k));
                    st.jumps = found;
                    self.dirty |= topic::VIEW;
                    // The lines have new numbers.
                    self.show_focus(None);
                }
            }
            Msg::JumpIcons(id, icons) => {
                if matches!(&self.shown.menu, Some(Panel { what: What::Menu(Menu::App(open)), .. }) if *open == id) {
                    st.jump_icons.extend(icons.into_iter().map(|(k, p)| (k, Bitmap::new(p.w, p.h, p.bgra))));
                    self.dirty |= topic::VIEW;
                }
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::Files(q, v) => {
                if st.draft(Field::Search).trim() == q {
                    st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
                    st.results.extend(v.iter().map(crate::search::file_hit));
                    crate::search::sort(&mut st.results);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) => {
                st.events = v;
                self.dirty |= topic::AGENDA;
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Limits(accounts, found) => {
                if st.found.codex_since != found.codex_since {
                    // A new account's lower usage is not a reset of the previous plan.
                    self.used_up.retain(|(id, _, _), _| id != "codex");
                }
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::FilesReady => {
                self.files_ready = true;
                self.take_dialogs();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::StatisticsDue(seconds) => {
                if crate::telemetry::enabled(&self.st.cfg.general) {
                    self.after(Tick::Statistics, seconds * 1000);
                }
            }
            Msg::Updated(Ok(())) => {
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.keep_timer();
                if smooth_platform::desktop::alone() {
                    self.memory.coming = self.st.update.release.as_ref().map_or_else(String::new, |r| r.version.to_string());
                    let _ = store::save(&crate::update::memory_file(), &self.memory);
                    crate::alone::REPLACED.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                if self.panel() != Some(&What::Update) {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                self.tell_folders();
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
            }),
            Msg::Picked(p) => self.picked(p),
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        smooth_core::i18n::set_language(smooth_core::i18n::resolve(&cfg.general.language, sys.language));
        smooth_core::i18n::set_typed(&util::typed_languages());
        self.gfx.shared.set_locale(smooth_core::i18n::tag());
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = match cfg.look.accent.as_str() {
            "windows" => sys.accent.map(|c| smooth_core::color::readable(smooth_core::color::rgb(c))),
            c => Color::parse(c),
        };
        let accent = accent.unwrap_or(self.st.accent);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        self.st.dress(dark, accent);
        self.listen_for_windows();
        self.dress_windows();
    }
    /// The folder windows are another program: the same font, language and colours for them.
    fn tell_folders(&self) {
        if self.run.hands_off || self.run.trial {
            return;
        }
        let look = &self.st.cfg.look;
        // Until the wallpaper has been looked at, its colour is a guess that every open window would show for a moment.
        let known = !look.accent.is_empty() || self.st.wallpaper.is_some();
        let colours = known.then(|| self.st.pal.folders((!self.solid()).then_some(look.tint)));
        smooth_platform::desk_menu::dress(&self.gfx.shared.text_family(), colours.as_deref());
        let icons = if look.animated_icons && !self.motion.reduced {
            let style = if self.motion.style == Style::Calm { "calm" } else { "normal" };
            let ms = |back| (self.motion.glyph(back).as_secs_f64() * 1000.).round() as u32;
            format!("{style} {} {}", ms(false), ms(true))
        } else {
            "off".into()
        };
        smooth_platform::folders::share_look(&self.gfx.shared.text_family(), self.st.cfg.general.chosen_language(), colours.as_deref(), &icons);
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid(&self) -> bool {
        self.st.contrast.is_some() || !self.st.look.transparency || self.st.cfg.look.glass == Glass::Solid
    }
    fn wallpaper_glass(&self) -> bool {
        self.st.cfg.look.glass == Glass::Wallpaper || (self.st.cfg.look.glass == Glass::Live && !util::win11())
    }
    pub fn restyle(&mut self) {
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let v = if self.wallpaper_glass() { self.screens.iter().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v);
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        #[cfg(test)]
        if let Some(made_up) = crate::sheet::made_up() {
            return made_up;
        }
        let all = util::monitors();
        match self.run.screens {
            0 if self.st.cfg.bar.all_screens => all,
            0 => all.into_iter().take(1).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    fn build(&mut self) -> Result<()> {
        self.screens.clear();
        for m in self.monitors() {
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        self.listen_for_windows();
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.restyle();
        // Both take a while to answer, and the panel that shows them should open complete.
        let _ = self.to.light.send(power::Cmd::Refresh);
        let _ = self.to.power.send(power::Pick::Refresh);
        Ok(())
    }
    /// Screens came, went or changed size.
    pub fn rebuild(&mut self) {
        smooth_platform::displays::returned();
        let same = {
            let now = self.monitors();
            now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m)
        };
        if same {
            if self.gfx.recover() {
                for s in &mut self.screens {
                    s.recover_thumbs();
                }
                self.restyle();
            } else {
                for s in &mut self.screens {
                    s.check_thumbs();
                }
            }
            for s in &mut self.screens {
                s.check_strip(&self.st);
            }
            if self.panel() == Some(&What::Settings(Page::Display)) {
                self.read_control(Page::Display);
            }
            return;
        }
        // What the page has read is shown until it has been read again. Without it there would be no place to go back to.
        let open = self.settings_open();
        let known = std::mem::take(&mut self.st.control);
        self.start_over();
        if self.screens.is_empty() {
            return;
        }
        // The question whether to keep the change went with everything else.
        let asks = What::Settings(Page::Display);
        if let Some(open) = open.filter(|o| self.st.trial.is_none() || o.what == asks) {
            self.bring_back(open);
            self.st.control = crate::control::Control { moving: None, ..known };
        } else if self.st.trial.is_some() {
            self.open(asks, None, None);
        }
    }
    pub fn start_over(&mut self) {
        // A monitor change discards the sheet and its input window together.
        self.clear_switch();
        self.before = 0;
        (self.shown, self.hover, self.pointer, self.focus, self.switch_cursor) = (Shown::default(), None, None, None, None);
        if win::captured() && !matches!(self.grab, crate::input::Grab::None) {
            win::capture(None);
        }
        self.grab = crate::input::Grab::None;
        self.st.account_move = None;
        // The panel that was looking is gone.
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.st.control = Default::default();
        self.gfx.recover();
        if self.build().is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
            } else {
                self.reserve();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && desktop::alone() {
                // Nobody else is here to show anything. Whoever watches over us starts Explorer in the end.
                std::process::exit(crate::guard::PANIC as i32);
            }
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        #[cfg(test)]
        if crate::sheet::made_up().is_some() {
            return;
        }
        self.wallpaper();
        self.look_around();
    }

    /// Something other than the keys has changed the volume, and Windows is about to say so.
    fn instead_of_bubble(&mut self) {
        // Whoever leaves the volume keys to Windows wants its bubble, and in a game nothing of ours is in the way.
        if keys::VOLUME.load(Relaxed) && !self.game {
            wins::hide_bubble(self.bubble.0);
            self.volume_shown();
        }
    }
    fn take_keys(&self) {
        let g = &self.st.cfg.general;
        let on = !self.run.trial && !self.game;
        let win_only = !self.run.trial && self.game && g.win_key;
        keys::WIN_ONLY.store(win_only, Relaxed);
        keys::WIN.store(on && g.win_key, Relaxed);
        let alt_tab = !self.run.trial && g.alt_tab;
        keys::ALT_TAB.store(alt_tab, Relaxed);
        keys::VOLUME.store(on && g.media_keys, Relaxed);
        // The list of Windows does the job when ours has nothing to show.
        // Without Explorer nobody else answers, and ours says where to switch it on.
        let clips = g.clips_key && (self.st.cfg.feeds.clipboard || desktop::alone());
        keys::EMOJI.store(on && desktop::alone(), Relaxed);
        keys::CLIPS.store(on && clips, Relaxed);
        keys::NOTES.store(on && self.st.cfg.home.notifications, Relaxed);
        if win_only || alt_tab || on && (desktop::alone() || g.win_key || g.media_keys || clips) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
    }
    /// Our window where other programs ask for a file.
    fn take_dialogs(&mut self) {
        if !self.files_ready || !self.st.cfg.general.file_dialogs || self.run.trial || self.run.hands_off {
            self.dialogs = None;
        } else if !self.dialogs.as_mut().is_some_and(|d| d.running()) {
            self.dialogs = desktop::FileDialogs::start();
        }
    }
    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        self.take_keys();
        self.take_dialogs();
        let g = &self.st.cfg.general;
        let on = !self.run.trial;
        if on && (g.replace_taskbar || desktop::alone()) {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else if on {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
        }
        self.reserve();
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered, Relaxed);
        let on = c.bar.reserve_space && c.bar.hide == Hide::Never && (c.general.replace_taskbar || desktop::alone()) && !self.run.trial;
        if desktop::alone() && !self.run.trial {
            let positions = self.screens.iter().map(|s| (s.show, s.m.id, (crate::layout::STRIP * s.scale).round() as i32));
            taskbar::positions(positions, c.bar.edge == Edge::Top, c.bar.hide != Hide::Never);
        }
        for s in &mut self.screens {
            s.reserve(&self.st, on);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }

    fn check_desktop(&mut self) {
        if desktop::explorer_returned() {
            if self.st.overview.is_some() {
                self.close(false);
            }
            self.hidden_apps.clear();
            self.workspaces = Default::default();
            self.windows();
        }
    }

    pub fn overview_target(&self, h: isize) -> bool {
        let Some(view) = &self.st.overview else { return true };
        if !self.st.switch.contains(&h) {
            return false;
        }
        if let Some(w) = view.away.get(&h) {
            return self.workspaces.contains_hidden(w.desktop, h, w.pid);
        }
        self.st.wins.iter().any(|w| w.hwnd == h && w.pid == wins::pid(util::hwnd(h)))
    }

    pub fn reveal_target(&mut self, h: isize) -> bool {
        if !self.overview_target(h) {
            return false;
        }
        if let Some(w) = self.st.overview.as_ref().and_then(|v| v.away.get(&h)) {
            let (desktop, pid) = (w.desktop, w.pid);
            self.workspace(smooth_core::desktops::Command::Select(desktop));
            return self.workspaces.current() == desktop && self.st.wins.iter().any(|w| w.hwnd == h && w.pid == pid) && self.overview_target(h);
        }
        true
    }

    pub fn workspace(&mut self, command: smooth_core::desktops::Command) {
        self.check_desktop();
        if !desktop::alone() || self.run.trial || self.run.hands_off {
            return;
        }
        if self.st.overview.is_some() {
            self.cancel_overview_grab();
            self.close_menu();
        } else {
            self.close(false);
        }
        self.finish_coming();
        self.fx.hush();
        let visible: Vec<_> = self.lister.list().iter().filter(|w| !wins::is_shell(w.pid)).map(|w| w.hwnd).collect();
        if let Err(e) = change_workspace(&self.st, &mut self.workspaces, command, &visible) {
            self.say(tr("That did not work"), &e.to_string());
        }
        // Keep only app ids, never captures of hidden windows.
        let mut previous = std::mem::take(&mut self.hidden_apps);
        for key @ (h, _) in self.workspaces.hidden() {
            if let Some(id) = previous.remove(&key).or_else(|| self.st.owner.get(&h).cloned()) {
                self.hidden_apps.insert(key, id);
            }
        }
        if self.st.overview.is_some() {
            self.st.drafts.remove(&Field::Filter);
        }
        self.windows();
        if self.st.overview.is_some() {
            if !self.st.wins.iter().any(|w| w.hwnd == self.before) {
                self.before = self.st.wins.iter().find(|w| !w.minimized && self.st.switch.contains(&w.hwnd)).map_or(0, |w| w.hwnd);
            }
            return;
        }
        if let Some(w) = self.st.wins.iter().find(|w| !w.minimized && !visible.contains(&w.hwnd) && !wins::is_shell(w.pid)) {
            wins::front(w.hwnd);
        }
    }

    fn refresh_overview(&mut self, previous: &[wins::Win]) {
        let selected = self.st.switch.get(self.st.selected).copied();
        self.switch_all = self.st.wins.iter().filter(|w| !wins::is_shell(w.pid)).map(|w| w.hwnd).collect();
        let current = self.workspaces.current();
        let hidden: HashMap<_, _> = self.workspaces.hidden().filter_map(|key| self.hidden_apps.get(&key).map(|id| (key.0, (key.1, id)))).collect();
        let mut away = HashMap::with_capacity(hidden.len());
        let groups = self
            .workspaces
            .groups()
            .iter()
            .enumerate()
            .map(|(i, group)| {
                if i == current {
                    self.switch_all.iter().filter_map(|h| self.st.owner.get(h)).take(3).cloned().collect()
                } else {
                    let mut icons = Vec::new();
                    for &h in group {
                        let Some(&(pid, app)) = hidden.get(&h) else { continue };
                        self.switch_all.push(h);
                        away.insert(h, AwayWindow { desktop: i, pid, title: wins::title(h), app: app.clone() });
                        if icons.len() < 3 {
                            icons.push(app.clone());
                        }
                    }
                    icons
                }
            })
            .collect();
        let Some(view) = &mut self.st.overview else { return };
        view.current = current;
        view.groups = groups;
        let old = std::mem::replace(&mut view.away, away);
        self.filter_switcher();
        if let Some(i) = selected.filter(|h| old.contains_key(h) == self.st.overview.as_ref().is_some_and(|v| v.away.contains_key(h))).and_then(|h| self.st.switch.iter().position(|&w| w == h)) {
            self.st.selected = i;
        }
        // A refresh can filter out a tile or reuse its handle for another process.
        let held = match self.grab {
            crate::input::Grab::Press { slot: Slot::Sheet | Slot::Menu, target, .. } if target != 0 => Some(target),
            _ => self.st.overview.as_ref().and_then(|v| v.drag.as_ref()).map(|d| d.window),
        };
        let stale = |h| {
            !self.st.switch.contains(&h)
                || match (old.get(&h), self.st.overview.as_ref().and_then(|v| v.away.get(&h))) {
                    (Some(a), Some(b)) => a.pid != b.pid || a.desktop != b.desktop,
                    (None, None) => !same_window(h, previous, &self.st.wins),
                    _ => true,
                }
        };
        let close_menu = matches!(&self.shown.menu, Some(Panel { what: What::Menu(Menu::MoveWindow(h, _)), .. }) if stale(*h));
        if held.is_some_and(stale) {
            self.cancel_overview_grab();
        }
        if close_menu {
            self.close_menu();
        }
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            if smooth_platform::apps::folder_window(&w.exe) {
                if let Some(pin) = st.pins().iter().find(|id| smooth_platform::apps::folder_launcher(id)) {
                    owner.insert(w.hwnd, pin.clone());
                    continue;
                }
            }
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || smooth_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        for t in smooth_core::tasks::opened(&st.tasks, &tasks).filter(|t| t.id.contains(":\\") && st.icons.borrow().contains_key(&t.id)) {
            // Its picture was looked for while there was no window to ask.
            self.to.loader.load(t.id.clone(), t.windows.first().copied());
        }
        if tasks != st.tasks || list != st.wins {
            // Win+Tab also shows windows hidden on other desktops.
            st.task_manager = crate::monitor::handle();
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        self.fx.listed(Instant::now(), list.iter().map(|w| w.hwnd));
        let previous = std::mem::replace(&mut st.wins, list);
        (st.owner, st.tasks) = (owner, tasks);
        st.follow_marks(&previous);
        if st.overview.is_some() {
            self.refresh_overview(&previous);
        }
        drop(previous);
        self.activated();
        // The last window of the app that is being looked at is gone, so there is nothing to look at.
        if matches!(self.panel(), Some(What::Windows(id)) if !self.st.owner.values().any(|o| o == id)) {
            self.close(!self.soft);
        }
        if self.fx.closing() {
            self.closed();
        }
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
    }

    /// Step aside on screens where something covers everything; respect the Start and switcher preferences in games.
    pub fn look_around(&mut self) {
        let foreground = wins::foreground();
        // Start takes focus from the game. Keep checking the window it will return to.
        let front = if self.game && self.panel().is_some() && self.before != 0 && self.screens.iter().any(|s| s.input == foreground) { self.before } else { foreground };
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        for s in &self.screens {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = self.st.wins.iter().find(|w| w.monitor == s.m.id && !w.minimized).map(|w| w.hwnd);
            if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id)) {
                covered.push(s.m.id);
            }
        }
        tray::fullscreen(&covered);
        let focused = self.st.wins.iter().find(|w| w.hwnd == front);
        let full = !covered.is_empty() && wins::fullscreen(front).is_some();
        let known = focused.is_some_and(|w| game_exe(&self.st, &w.exe) || full && wins::listed_game(&w.exe.to_lowercase()));
        let os_game = !covered.is_empty() && wins::game_running();
        let front_is_game = full && known || os_game;
        // The user may open the panel, switch monitors or minimise a running game.
        // Keep its name while its window exists. Only boost active gameplay.
        let running = self.st.cfg.games.detect.then(|| running_game(&self.st, front, known || full && os_game)).flatten();
        let active = running.is_some_and(|w| !w.minimized && (w.hwnd == front || covered.contains(&w.monitor) && wins::fullscreen(w.hwnd).is_some()));
        let title = running.map(|w| if w.title.is_empty() { util::file_stem(&w.exe) } else { w.title.clone() });
        if title != self.st.game_title {
            self.st.game_title = title;
            let leader = self.st.metric_bar().leader(Island::Game);
            self.dirty |= topic::VIEW | topic::STATS | crate::views::topics(&self.st, &What::Island(leader));
        }
        let boost = active && self.st.cfg.games.boost && !self.run.trial;
        if boost != self.st.boosting {
            self.st.boosting = boost;
            let _ = self.to.power.send(power::Pick::Game(boost));
        }
        let front_is_shell_overlay = self.game && !front_is_game && wins::shell_overlay(front);
        let game = step_aside_game(self.st.cfg.games.step_aside, self.game, !covered.is_empty(), front_is_game, front_is_shell_overlay);
        let was_game = self.game;
        if game != self.game {
            self.game = game;
            if game {
                self.close(false);
                self.take_keys();
            } else {
                self.take_over();
            }
            self.dirty |= topic::CLOCK;
        }
        // Only the monitor occupied by the game should lose its input window.
        for s in &self.screens {
            let hide = game && covered.contains(&s.m.id);
            if hide != (was_game && self.covered.contains(&s.m.id)) {
                s.vanish(hide);
            }
        }
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = !covered.contains(&m) && self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None) || self.in_tray_menu();
            if !near && !busy {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        // Something fills a screen, or no longer does.
        let around = self.covered != covered;
        self.covered = covered;
        if around {
            self.dress_windows();
        }
        // The settings stay open next to other windows, but not on top of a video.
        let video = matches!(self.panel(), Some(What::Settings(_))).then(|| wins::fullscreen(front)).flatten();
        if video.is_some() && (0..self.screens.len()).any(|n| video == Some(self.screens[n].m.id) && self.part_on(n)) {
            self.close(false);
        }
        self.aside();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id) || self.game && self.covered.is_empty();
            if self.screens[n].keep_off(&self.st, full) && self.st.has_toast() {
                self.dirty |= topic::NOTES;
            }
            let s = &self.screens[n];
            let away = full || self.st.cfg.bar.hide == Hide::Always || self.reached.contains(&id);
            // It does not leave from under the pointer, except for something that is full screen.
            if away && !full && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c))
                || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at))
                || self.shown.drop_bar.as_ref().is_some_and(|p| p.monitor == id)
                || self.shown.edge.is_some_and(|e| e.0 == id);
            // The settings reach over from the next one.
            let part = panel.is_none() && self.part_on(n);
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id) && !part;
            // A screenshot preview can float above the pill while the other islands stay hidden.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if w == s.input);
            let toast_here = !full && self.st.has_toast();
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) && !shot || panel.is_none() && menu,
                middle: panel == Some(true) || part || cargo || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id) || toast_here,
                news: pointed || shot || self.news(full),
            });
            if s.side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now);
        st.volume_until.is_some_and(|t| t > now) || !full && (shot || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(if self.st.cfg.bar.edge == Edge::Bottom { s.m.y + s.m.h - y } else { y - s.m.y })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    fn near(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) < 80.0 * s.scale)
    }

    fn power(&mut self) -> bool {
        let before = self.st.battery;
        let b = power::battery();
        if b != before {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
        power_source_changed(before, b)
    }
    fn refresh_power(&mut self) {
        let _ = self.to.power.send(power::Pick::Refresh);
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        self.st.account_move = None;
        self.end_peek();
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // From one page to the next the settings stay where they are, also across two screens.
        let monitor = match &self.shown.panel {
            Some(p) if matches!((&what, &p.what), (What::Settings(_), What::Settings(_))) && monitor.and_then(|m| self.screens.iter().position(|s| s.m.id == m)).is_some_and(|n| self.part_on(n)) => {
                Some(p.monitor)
            }
            _ => monitor,
        };
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let island = match &what {
            What::Performance(i) => *i,
            What::Widget(i) => self.st.cfg.bar.leader(*i),
            What::Weather | What::Quick(_) => Island::Status,
            What::Start if self.st.cfg.bar.floating_panels => Island::Apps,
            What::Windows(_) => Island::Apps,
            _ => Island::Pill,
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            if !self.st.cfg.bar.floating_panels || crate::overlay::panel_owner(&what).is_none() {
                return s.island(island).or_else(|| s.island(Island::Pill));
            }
            // Keyboard shortcuts and deeper Quick settings pages use the same button as a click.
            let target = if matches!(what, What::Quick(_)) { &What::Quick(Quick::Main) } else { &what };
            let bar = s.surface(Slot::Bar(island)).or_else(|| s.surface(Slot::Bar(Island::Pill)))?;
            let button = bar.page.out.spots.iter().find(|b| matches!(&b.act, Act::Toggle(w) if w == target));
            Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
        });
        if self.game && matches!(what, What::Start | What::Switcher) {
            if let Some(screen) = self.screen(monitor) {
                screen.vanish(false);
            }
        }
        let fresh = self.panel() != Some(&what);
        if fresh {
            self.cancel_sheet_resume();
        }
        if fresh && self.st.overview.is_some() && what != What::Switcher {
            self.clear_switch();
        }
        if fresh {
            self.clear_programs();
            self.end_emoji();
        }
        let was = std::mem::take(&mut self.soft);
        if what != What::Settings(Page::Bar) {
            self.clear_metric_preview();
        }
        self.shown.panel = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        // Win+N can switch tabs inside an already open Home panel.
        if what == What::Home && self.st.cfg.home.notifications {
            self.to.notes(notify::Cmd::Look);
        }
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        // A game can keep recentering the pointer until it loses foreground focus.
        if what == What::Emoji {
            return self.aim_emoji(monitor);
        }
        let switcher = what == What::Switcher;
        if !self.run.hands_off && (!switcher || self.st.overview.is_some() || self.game || wins::fullscreen(wins::foreground()).is_some() || win::cursor_confined()) {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
                if switcher && wins::foreground() == h {
                    win::release_cursor();
                    self.switch_cursor = Some(self.pointer());
                }
            }
        }
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        if self.st.overview.is_some() {
            self.clear_switch();
        }
        self.clear_programs();
        self.end_emoji();
        self.clear_metric_preview();
        self.shown.panel = Some(Panel { what, monitor, from });
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    /// Have ready what a panel is going to show.
    pub fn prepare(&mut self, w: &What) {
        self.st.mixer = false;
        let watch = matches!(w, What::Quick(Quick::Sound) | What::Settings(Page::Sound));
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        self.st.control = Default::default();
        match w {
            What::Start => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                if self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
            }
            What::Clips => self.open_clips(),
            What::Emoji => self.open_emoji(),
            What::Home => {
                self.st.day = self.st.today();
                self.st.now = util::local_now();
            }
            What::Quick(q) => {
                let _ = self.to.power.send(power::Pick::Refresh);
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Main => {
                        let _ = self.to.net.send(net::Cmd::Refresh);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(Island::Game) => {
                let _ = self.to.power.send(power::Pick::Refresh);
            }
            What::Performance(_) | What::Widget(Island::Memory | Island::Cpu | Island::Disk | Island::Network) => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::Settings(p) if Page::WINDOWS.contains(p) => {
                self.st.side.follow = true;
                self.st.drafts.remove(&Field::Pages);
                self.forget_password();
                if *p == Page::Display {
                    let _ = self.to.light.send(power::Cmd::Refresh);
                }
                self.st.drafts.retain(|f, _| !matches!(f, Field::Programs | Field::Zone | Field::Place(_) | Field::Night));
                if *p == Page::Wallpaper {
                    jobs::wallpapers(&self.link);
                }
                if *p == Page::Power {
                    let _ = self.to.power.send(power::Pick::Refresh);
                }
                self.read_control(*p);
            }
            What::Settings(p) => {
                self.st.side.follow = true;
                self.st.drafts.remove(&Field::Pages);
                self.st.pawn_installed = smooth_platform::pawnio::installed();
                self.st.service_installed = smooth_platform::thermal_service::installed();
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font), (Field::Github, &c.feeds.github)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.autostart = crate::install::autostart();
                self.st.desktop = crate::entry::enabled();
                if *p == Page::Apps {
                    self.st.features = smooth_platform::search_policy::current();
                }
                self.st.claude_ready = crate::install::claude_ready();
            }
            _ => {}
        }
    }
    fn clear_metric_preview(&mut self) {
        if self.st.metric_edit.take().is_some() {
            self.dirty |= topic::METRIC_ISLANDS;
        }
        self.st.metric_drag = None;
        self.st.metric_goal = None;
        self.cancel(Tick::MetricMerge);
        if matches!(self.grab, crate::input::Grab::Metric(..)) {
            win::capture(None);
            self.let_go();
        }
    }

    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        if matches!(self.grab, crate::input::Grab::Sheet(..)) {
            win::capture(None);
            self.let_go();
        }
        self.clear_metric_preview();
        self.st.account_move = None;
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        self.cancel_sheet_resume();
        let Some(p) = self.shown.panel.take() else { return };
        self.clear_programs();
        self.end_emoji();
        if p.what == What::Switcher {
            self.clear_switch();
        }
        self.commit_field();
        self.set_field(None);
        self.forget_password();
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.st.control = Default::default();
        self.focus = None;
        self.soft = false;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.input == mine) {
            // The window that was in front may be the one that was just closed.
            let next = Some(self.before).filter(|w| wins::exists(*w)).or_else(|| self.st.wins.iter().find(|w| !w.minimized && wins::exists(w.hwnd)).map(|w| w.hwnd));
            if let Some(w) = next {
                wins::activate(w);
            }
        }
        self.before = 0;
        if self.game && self.covered.contains(&p.monitor) {
            if let Some(screen) = self.screen(p.monitor) {
                screen.vanish(true);
            }
        }
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.as_ref().is_some_and(|p| matches!(p.what, What::Arrange(_))) {
            self.shown.edge = None;
        }
        if self.shown.menu.take().is_some() {
            self.st.forget_jumps();
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.clear_tray_menu();
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.focus = None;
        self.st.forget_jumps();
        if let What::Menu(Menu::App(id)) = &what {
            if !id.starts_with("steam:") {
                jobs::jumps(&self.link, id.clone(), self.st.jump_names(id), std::sync::Arc::downgrade(&self.st.jump_open));
            }
        }
        let (monitor, from) = self.seen_on(monitor, rect(x, y, 0.0, 0.0));
        if self.shown.menu.as_ref().is_some_and(|p| matches!(p.what, What::Arrange(_))) {
            self.shown.edge = None;
        }
        self.shown.menu = Some(Panel { what, monitor, from });
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                if wins::foreground() != h {
                    self.before = wins::foreground();
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        if self.to.notes.is_none() {
            // Read before they were switched off.
            return;
        }
        match e {
            notify::Event::Denied => self.st.notes_denied = true,
            notify::Event::All(v, new) => {
                self.st.notes_denied = false;
                self.st.notes = v;
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    pub fn quiet(&self) -> bool {
        self.st.cfg.alerts.do_not_disturb || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        if self.st.cfg.alerts.in_pill && !self.quiet() {
            self.st.toast = Some(Toast { note: n, until: Instant::now() + secs, to: To::Sender });
            self.dirty |= topic::NOTES;
        }
    }
    /// Explorer would ask whether others may see this computer. Changing that takes an administrator, so the way there has to do.
    fn new_network(&mut self, j: net::Joined) {
        if self.quiet() {
            return;
        }
        let (title, body) = network_words(&j);
        self.say(&title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Network;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note { id: 0, app: smooth_core::APP.into(), aumid: String::new(), title: title.into(), body: body.into(), at: util::now(), face: None, link: None, answer: Default::default() };
        self.st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64), to: To::Sender });
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    fn tray_in_panel(&self) -> bool {
        self.panel() == Some(&What::Quick(Quick::Main))
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 || self.run.hands_off {
            return;
        }
        let panel = self.tray_in_panel();
        if panel && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        // On the bar nothing waits to be closed, so a slow program may take its time.
        self.later(Tick::TrayMenu, if panel { 500 } else { 3000 });
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    /// Is the menu of a tray icon open, or about to be? The bar does not leave from under it.
    fn in_tray_menu(&self) -> bool {
        self.tray_menu.as_ref().is_some_and(|m| matches!(m.focus, MenuFocus::Waiting) || wins::menu_of(m.pid, |h| self.st.wins.iter().any(|w| w.hwnd == h)))
    }
    fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.cancel(Tick::TrayMenu);
    }

    fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let b = t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                self.st.tray = v;
                self.dirty |= topic::TRAY;
            }
            tray::Event::Task(h, news) => self.mark(h, news),
            tray::Event::Balloon { from, title, body } => {
                let exe = util::process_path(wins::pid(util::hwnd(from.hwnd()))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    let note = notify::Note { id: 0, app, aumid: id, title, body, at: util::now(), face: None, link: None, answer: Default::default() };
                    self.toast(note.clone());
                    if let Some(t) = self.st.toast.as_mut().filter(|t| t.note == note) {
                        from.shown();
                        t.to = To::Balloon(from);
                    }
                }
            }
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => self.say(
                        &format!("{name}: {}", tr("limit nearly used up")),
                        &format!("{what}: {}, {}", limit(w.used), tr("resets in {}").replace("{}", &smooth_core::i18n::span(w.resets_at - now))),
                    ),
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = smooth_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        if !self.run.trial && !self.run.hands_off && crate::telemetry::enabled(&self.st.cfg.general) {
            self.after(Tick::Statistics, 60_000);
        }
        if news == Some(News::Updated) && !self.run.trial && !self.run.hands_off && self.st.desktop && smooth_platform::desktop::alone() {
            self.st.features = smooth_platform::search_policy::current();
            let link = self.link.clone();
            util::thread("windows features", move || {
                // First the version before has to see that this one is well.
                std::thread::sleep(Duration::from_secs(12));
                crate::entry::renew_check();
                if let Err(e) = crate::entry::turn_off_replaced_after_update() {
                    link.send(jobs::Msg::WindowsFeatures(true, Err(e)));
                }
            });
        }
        let own = own.to_string();
        match news {
            Some(News::Updated) => self.say_update(&tr("Shellite is now {}").replace("{}", &own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Shellite {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    pub fn look_for_update(&mut self) {
        if !self.st.update.busy() {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            crate::update::look(&self.link);
        }
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing => u.looked = Some(util::local_now()),
            Answer::Silence => {
                if asked {
                    u.stage = Stage::Failed(tr("GitHub does not answer").into());
                }
                self.later(Tick::Update, 30 * 60_000);
            }
        }
        self.dirty |= topic::UPDATE;
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Shellite {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
        let len = smooth_core::i18n::exact(t.total);
        self.say(if t.focus { tr("Focus is over") } else { tr("Time is up") }, &len);
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.settings_changed(&was);
    }

    fn settings_changed(&mut self, was: &Config) {
        self.st.cfg.repair();
        if *was == self.st.cfg {
            return;
        }
        let now = self.st.cfg.clone();
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        if was.look != now.look || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if was.look.theme != now.look.theme {
                self.sync_desktop_widgets();
            }
            if was.look.animated_icons != now.look.animated_icons || was.look.style != now.look.style || was.look.speed != now.look.speed {
                self.tell_folders();
            }
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        if was.general.size != now.general.size || was.bar.edge != now.bar.edge || was.bar.all_screens != now.bar.all_screens {
            let open = self.shown.panel.clone();
            self.start_over();
            // Stay in the settings while trying things out.
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        }
        let g = |c: &Config| {
            let g = &c.general;
            (g.replace_taskbar, g.win_key, g.alt_tab, g.media_keys, g.clips_key && c.feeds.clipboard, c.home.notifications, c.bar.reserve_space, c.bar.hide)
        };
        if g(was) != g(&now) || was.games != now.games {
            self.take_over();
            self.look_around();
        }
        if was.general.desktop_widgets != now.general.desktop_widgets {
            self.sync_desktop_widgets();
        }
        if was.general.file_dialogs != now.general.file_dialogs {
            self.take_dialogs();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if now.reads_notifications() != self.to.notes.is_some() {
            self.to.notes = now.reads_notifications().then(|| notify::start(self.link.post(Msg::Notes)));
            self.st.notes.clear();
            self.st.notes_denied = false;
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai {
            self.after(Tick::Limits, 0);
        }
        if !self.run.trial && !self.run.hands_off && crate::telemetry::changed(&was.general, &now.general) {
            self.cancel(Tick::Statistics);
            if !self.run.trial && !self.run.hands_off && crate::telemetry::enabled(&now.general) {
                self.after(Tick::Statistics, 60_000);
            }
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if (was.bar.order != now.bar.order || was.bar.disk != now.bar.disk) && now.bar.order.contains(&Island::Disk) {
            self.later(Tick::Stats, 0);
        }
        if was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify || was.bar.icon_size != now.bar.icon_size {
            self.after(Tick::Restyle, 0);
        }
        if was.look.window_effect != now.look.window_effect {
            self.show_effect();
        }
        self.dirty = topic::ALL;
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
            if ok {
                self.tell_folders();
            }
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if u.places {
            ok &= store::save(&file("places.json"), &self.fx.places).is_ok();
        }
        if let Some(m) = &u.emoji {
            ok &= store::save(&file("emoji.json"), m).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.end_effects();
        self.undress_windows();
        // Nobody is left to confirm it.
        if let Some(t) = self.st.trial.take() {
            t.give_up(Duration::from_secs(3));
        }
        if self.st.cfg.games.boost || self.st.boosting {
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = self.to.power.send(power::Pick::Finish(tx));
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
        self.workspaces = Default::default();
        crate::views::welcome::forget_mark();
        self.screen_time();
        self.save();
        smooth_platform::desktop::flush();
        audio::stop_listening();
        keys::stop();
        tray::stop();
        self.screens.clear();
        if !self.run.trial {
            taskbar::give_back(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// A panel is about to take the keyboard from this window.
    pub fn take_keyboard(&mut self, from: isize) {
        self.before = from;
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

pub(crate) fn change_workspace(st: &State, spaces: &mut os::desktops::Workspaces, command: smooth_core::desktops::Command, visible: &[isize]) -> std::io::Result<()> {
    use smooth_core::desktops::Command;
    if let Command::Move(h, _) | Command::MoveNew(h) = command {
        let Some(view) = st.overview.as_ref() else { return Ok(()) };
        let valid = match view.away.get(&h) {
            Some(w) => !visible.contains(&h) && spaces.contains_hidden(w.desktop, h, w.pid),
            None => visible.contains(&h) && st.wins.iter().any(|w| w.hwnd == h && w.pid == wins::pid(util::hwnd(h))),
        };
        if !valid || !st.switch.contains(&h) {
            return Ok(());
        }
    }
    spaces.change(command, visible)
}

fn same_window(h: isize, old: &[wins::Win], new: &[wins::Win]) -> bool {
    let Some(w) = old.iter().find(|w| w.hwnd == h) else { return false };
    new.iter().any(|next| next.hwnd == h && next.pid == w.pid)
}

pub(crate) fn game_exe(st: &State, path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let exe = path.to_lowercase();
    exe.contains(r"\steamapps\common\") || st.known_games.contains(&exe) || st.cfg.games.exes.iter().any(|e| !e.is_empty() && exe.ends_with(&e.to_lowercase()))
}

fn running_game(st: &State, front: isize, recognized: bool) -> Option<&wins::Win> {
    let focused = st.wins.iter().find(|w| w.hwnd == front);
    if recognized && focused.is_some() {
        return focused;
    }
    st.wins.iter().filter(|w| game_exe(st, &w.exe)).min_by_key(|w| (w.minimized, w.hwnd != front))
}

/// Whether Smooth should step aside for a game.
/// While already stepped aside, keep hands off as long as a native Windows shell overlay (Start
/// menu, Search, Task View) holds foreground focus so a second `Win` press closes the native menu
/// instead of opening Smooth's bar and Start menu underneath it.
fn step_aside_game(enabled: bool, was_game: bool, covered: bool, front_is_game: bool, front_is_shell_overlay: bool) -> bool {
    enabled && (covered && front_is_game || was_game && front_is_shell_overlay)
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    let mut app = App::new(run)?;
    let arranging = if run.trial || run.hands_off { None } else { os::arranging::Undo::take(app.st.cfg.general.snapping) };
    app.main_loop();
    drop(arranging);
    smooth_platform::desktop::peek(false, 0);
    if !run.trial && !run.hands_off && !desktop::alone() {
        smooth_platform::desktop::set_widgets(false, false);
    }
    Ok(())
}

fn active_levels(listening: bool, playing: bool, incoming: [f32; os::audio::BANDS]) -> Option<[f32; os::audio::BANDS]> {
    (listening && playing).then_some(incoming)
}

/// In how many milliseconds to paint again after so many failures in a row. It gives up when there is no hope.
fn again(failures: u32) -> Option<u64> {
    (1..=5).contains(&failures).then(|| 100 << failures)
}
/// How often the bar asks how much room there is on the disks.
const DISKS: Duration = Duration::from_secs(10);
/// How long the bar may show numbers and lines that are a little off.
const METERS: Duration = Duration::from_secs(9);
/// By how many points a load on the bar has to differ to be painted now, `all` after everything was painted and `any` after
/// something was. A leap is seen at once, the rest a little later.
fn step(all: Duration, any: Duration) -> u32 {
    match any.as_secs() {
        _ if all > METERS => 0,
        0..3 => 10,
        _ => 3,
    }
}
/// How often the bar asks for temperatures and the load of the graphics card. They change slowly, and each is a call into a driver.
const SENSORS: Duration = Duration::from_secs(5);
/// The load needs a few looks before there is a first number, and nobody should wait for that.
fn sensors_due(since: Option<Duration>, looks: u32, no_load: bool) -> bool {
    since.is_none_or(|t| t > SENSORS) || no_load && looks < 5
}
/// The islands that do not read as they did when they were painted, by `step` points or more. 0: by anything at all.
fn changed<'a>(was: &'a [(Island, Reading)], now: &'a [(Island, Reading)], step: u32) -> impl Iterator<Item = Island> + 'a {
    now.iter().filter(move |n| was.iter().find(|w| w.0 == n.0).is_none_or(|w| if step == 0 { n.1 != w.1 } else { n.1.matters(&w.1, step) })).map(|n| n.0)
}
/// What the bar shows after painting only these.
fn painted(was: Vec<(Island, Reading)>, now: Vec<(Island, Reading)>, paint: &[Island]) -> Vec<(Island, Reading)> {
    let mut was: Vec<_> = was.into_iter().filter(|w| !paint.contains(&w.0)).collect();
    now.into_iter().map(|n| was.iter().position(|w| w.0 == n.0).map_or(n, |i| was.swap_remove(i))).collect()
}
/// In how many milliseconds to go through the windows after a message of the shell. Some programs turn a little wheel in
/// their title, many times a second. A new title of a window we know can wait, unless somebody may be looking at it.
fn look_again(code: u32, known: bool, open: bool) -> u64 {
    const REDRAW: u32 = 6;
    if code == REDRAW && known && !open {
        1000
    } else {
        40
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_gesture_stays_with_the_original_process() {
        let window = |hwnd, pid| wins::Win { hwnd, pid, exe: String::new(), title: "Test".into(), aumid: String::new(), minimized: false, monitor: 1 };
        let old = [window(1, 10)];
        assert!(same_window(1, &old, &[window(2, 20), window(1, 10)]));
        assert!(!same_window(1, &old, &[]));
        assert!(!same_window(1, &old, &[window(1, 20)]));
    }

    #[test]
    fn running_game_survives_focus_changes_but_not_exit() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let window = |hwnd, exe: &str| wins::Win { hwnd, exe: exe.into(), title: String::new(), aumid: String::new(), pid: 1, minimized: false, monitor: 1 };
        st.wins = vec![window(1, r"C:\Apps\Browser.exe"), window(2, r"D:\Steam\SteamApps\Common\Example\Game.exe")];
        assert_eq!(running_game(&st, 1, false).unwrap().hwnd, 2);
        st.wins[1].minimized = true;
        assert_eq!(running_game(&st, 99, false).unwrap().hwnd, 2);
        st.wins.pop();
        assert!(running_game(&st, 1, false).is_none());
        st.known_games.insert(r"c:\apps\browser.exe".into());
        assert_eq!(running_game(&st, 99, false).unwrap().hwnd, 1);
    }
    #[test]
    fn a_title_that_moves_does_not_keep_us_busy() {
        assert_eq!(look_again(6, true, false), 1000);
        assert_eq!(look_again(6, false, false), 40, "it may only now belong on the bar");
        assert_eq!(look_again(6, true, true), 40, "the switcher shows it");
        assert_eq!(look_again(1, true, false), 40, "a new window");
    }
    #[test]
    fn only_islands_that_read_differently_are_painted() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.groups.clear();
        st.cfg.bar.order = vec![Island::Memory, Island::Pill, Island::Cpu];
        (st.stats.mem_total, st.stats.mem_used, st.stats.cpu) = (32 << 30, 11 << 30, 0.011);
        st.cpu.push_back(0.011);
        let first = crate::views::bar::readings(&st);
        assert_eq!(first.iter().map(|r| r.0).collect::<Vec<_>>(), [Island::Memory, Island::Cpu]);
        assert_eq!(changed(&[], &first, 0).count(), 2);
        // The processor does next to nothing, and a few bytes more are in use.
        st.stats.mem_used += 1 << 10;
        st.stats.cpu = 0.012;
        st.cpu.push_back(0.012);
        let second = crate::views::bar::readings(&st);
        assert_eq!(changed(&first, &second, 0).count(), 0);
        st.stats.cpu = 0.5;
        st.cpu.push_back(0.5);
        let third = crate::views::bar::readings(&st);
        assert_eq!(changed(&second, &third, 0).collect::<Vec<_>>(), [Island::Cpu]);
        // The line goes on moving to the left, although the number stays.
        st.stats.cpu = 0.012;
        st.cpu.push_back(0.012);
        assert_eq!(changed(&third, &crate::views::bar::readings(&st), 0).collect::<Vec<_>>(), [Island::Cpu]);
    }

    #[test]
    fn failed_painting_is_tried_again_a_few_times() {
        assert_eq!((0..8).map(again).collect::<Vec<_>>(), [None, Some(200), Some(400), Some(800), Some(1600), Some(3200), None, None]);
    }
    #[test]
    fn small_steps_add_up_until_they_are_painted() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.cfg.bar.groups.clear();
        st.cfg.bar.order = vec![Island::Memory, Island::Cpu];
        (st.memory, st.cpu) = ([0.5].into(), [0.05].into());
        let mut shown = crate::views::bar::readings(&st);
        let mut seen = vec![];
        for load in [0.06, 0.07, 0.08, 0.09, 0.08, 0.40] {
            st.cpu.push_back(load);
            let now = crate::views::bar::readings(&st);
            let paint: Vec<_> = changed(&shown, &now, 3).collect();
            seen.push(paint.len());
            assert!(!paint.contains(&Island::Memory));
            shown = painted(shown, now, &paint);
        }
        assert_eq!(seen, [0, 0, 1, 0, 0, 1]);
        assert_eq!(shown, crate::views::bar::readings(&st));
        st.cpu.push_back(0.41);
        let now = crate::views::bar::readings(&st);
        assert_eq!(changed(&shown, &now, 0).collect::<Vec<_>>(), [Island::Cpu], "nothing stays a little off for long");
        st.cfg.bar.order = vec![Island::Cpu];
        let secs = Duration::from_secs;
        assert_eq!([step(secs(2), secs(2)), step(secs(4), secs(4)), step(secs(8), secs(2)), step(secs(10), secs(2))], [10, 3, 10, 0]);
        assert_eq!(painted(shown, crate::views::bar::readings(&st), &[]).len(), 1, "an island that went is forgotten");
    }
    #[test]
    fn the_bar_asks_the_sensors_every_third_time() {
        let secs = |s| Some(Duration::from_secs(s));
        assert!(sensors_due(None, 0, false));
        assert!(!sensors_due(secs(2), 1, false) && !sensors_due(secs(4), 1, false) && sensors_due(secs(6), 1, false));
        assert!(sensors_due(secs(2), 4, true), "until there is a first number");
        assert!(!sensors_due(secs(2), 5, true), "which some computers never have");
    }

    #[test]
    fn step_aside_survives_native_start_menu_until_focus_leaves() {
        // Enter game mode when a fullscreen game covers a screen.
        assert!(step_aside_game(true, false, true, true, false));
        // Native Start opens over a borderless fullscreen game (still covered) -> stay stepped aside.
        assert!(step_aside_game(true, true, true, false, true));
        // Native Start opens after an exclusive fullscreen game minimizes (not covered) -> stay stepped aside.
        assert!(step_aside_game(true, true, false, false, true));
        // Focus leaves native Start for the desktop or a regular app -> exit game mode.
        assert!(!step_aside_game(true, true, false, false, false));
        assert!(!step_aside_game(true, true, true, false, false));
        // Native Start opened outside a game (or over a non-game fullscreen video) -> never enter game mode.
        assert!(!step_aside_game(true, false, false, false, true));
        assert!(!step_aside_game(true, false, true, false, true));
        // Disabling the setting exits game mode immediately even while native Start is open.
        assert!(!step_aside_game(false, true, true, true, false));
        assert!(!step_aside_game(false, true, true, false, true));
    }
    #[test]
    fn stale_levels_after_pause_are_ignored() {
        let live = [0.7, 0.5, 0.9, 0.4, 0.6];
        assert_eq!(active_levels(true, true, live), Some(live));
        assert_eq!(active_levels(false, false, live), None);
        assert_eq!(active_levels(true, false, live), None);
        assert_eq!(active_levels(false, true, live), None);
    }
    fn bat(percent: u8, charging: bool, plugged: bool, saver: bool, minutes: Option<u32>) -> power::Battery {
        power::Battery { percent, charging, plugged, saver, minutes }
    }

    #[test]
    fn power_source_changed_tracks_ac_saver_and_presence() {
        let dc = Some(bat(80, false, false, false, Some(240)));
        let ac = Some(bat(80, false, true, false, Some(240)));
        assert!(power_source_changed(dc, ac));
        assert!(power_source_changed(ac, dc));

        let dc_saver = Some(bat(80, false, false, true, Some(240)));
        assert!(power_source_changed(dc, dc_saver));
        assert!(power_source_changed(dc_saver, dc));

        assert!(power_source_changed(None, dc));
        assert!(power_source_changed(dc, None));
    }

    #[test]
    fn power_source_changed_ignores_level_charging_or_none() {
        let base = Some(bat(80, false, false, false, Some(240)));
        assert!(!power_source_changed(base, Some(bat(79, false, false, false, Some(240)))));
        assert!(!power_source_changed(base, Some(bat(80, false, false, false, Some(230)))));
        assert!(!power_source_changed(base, Some(bat(80, true, false, false, Some(240)))));
        assert!(!power_source_changed(base, Some(bat(81, true, false, false, None))));
        assert!(!power_source_changed(None, None));
    }
}
