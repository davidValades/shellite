//! Everything the interface can show, and everything it can ask for.
pub use crate::control::{Ask, Control, Trial};
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, AppsOn, Bar, Config, Island};

use smooth_core::date::{minutes, Date};
use smooth_core::edit::TextBox;
use smooth_core::emoji::{Book, Grid, Line, Memory, Shelf};
use smooth_core::feeds::{Town, Weather};
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct MetricDrag {
    pub source: Island,
    pub dx: f32,
    pub dy: f32,
    pub over: Option<Island>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropTarget {
    IntoGroup { group: usize, index: usize },
    Standalone { group: usize },
}

/// A draft lives only on the Bar page. Groups and order can be freely edited
/// (reordered, merged, or separated one icon at a time) and committed with Done.
pub struct MetricEdit {
    pub groups: Vec<Vec<Island>>,
    hidden: Vec<Island>,
    // The bar follows the prospective drop, while the editor keeps its original hit targets.
    preview_groups: Vec<Vec<Island>>,
    preview: Box<Bar>,
    pub width: f32,
    pub selected: Option<Island>,
    pub motion: Option<(Instant, DropMotion)>,
}

#[derive(Clone)]
pub enum DropMotion {
    Open,
    Close,
    Lift,
    /// Smooth transition from previous visual icon positions `(id, cx_offset, cy_offset)` to `self.groups`.
    Morph {
        from: Vec<(Island, f32, f32)>,
    },
}

impl MetricEdit {
    pub const STEP_IN: f32 = 38.;
    pub const GROUP_GAP: f32 = 70.;
    pub const MERGE_RADIUS: f32 = 24.;

    pub fn new(bar: &Bar, width: f32, animate: bool) -> Self {
        let groups: Vec<Vec<Island>> = bar.metric_groups().into_iter().map(|(id, _)| bar.members(id)).collect();
        Self { preview_groups: groups.clone(), preview: Box::new(bar.clone()), hidden: Vec::new(), groups, width, selected: None, motion: animate.then(|| (Instant::now(), DropMotion::Open)) }
    }

    pub fn hide(&mut self, id: Island, animate: bool) -> bool {
        if !self.groups.iter().any(|g| g.contains(&id)) {
            return false;
        }
        let from = self.centers().into_iter().map(|(m, x)| (m, x, 0.)).collect();
        self.groups = Self::without(&self.groups, id);
        self.hidden.push(id);
        self.selected = None;
        self.motion = (animate && !self.groups.is_empty()).then(|| (Instant::now(), DropMotion::Morph { from }));
        true
    }

    pub fn commit(&self, bar: &mut Bar) {
        bar.order.retain(|i| !self.hidden.contains(i));
        bar.set_metric_groups(&self.groups);
    }

    pub fn ids(&self) -> Vec<Island> {
        self.groups.iter().flatten().copied().collect()
    }

    pub fn is_grouped(&self, id: Island) -> bool {
        self.groups.iter().any(|g| g.len() > 1 && g.contains(&id))
    }

    /// Horizontal offsets relative to `area.cx()` for any group layout.
    pub fn centers_for(groups: &[Vec<Island>], width: f32) -> Vec<(Island, f32)> {
        let mut raw = Vec::new();
        let mut x = 0.;
        for (gi, g) in groups.iter().enumerate() {
            if gi > 0 {
                x += Self::GROUP_GAP;
            }
            for (mi, &id) in g.iter().enumerate() {
                if mi > 0 {
                    x += Self::STEP_IN;
                }
                raw.push((id, x));
            }
        }
        let span = raw.last().map_or(0., |&(_, end)| end);
        let scale = if span > 0. { ((width - 64.) / span).min(1.) } else { 1. };
        let half = span * scale * 0.5;
        raw.into_iter().map(|(id, cx)| (id, cx * scale - half)).collect()
    }

    pub fn centers(&self) -> Vec<(Island, f32)> {
        Self::centers_for(&self.groups, self.width)
    }

    pub fn center_of(&self, id: Island) -> Option<f32> {
        self.centers().into_iter().find(|&(m, _)| m == id).map(|(_, x)| x)
    }

    pub fn progress(&self) -> f32 {
        self.motion.as_ref().map_or(1., |(start, action)| {
            let duration = match action {
                DropMotion::Lift => 0.105,
                DropMotion::Morph { .. } => 0.26,
                DropMotion::Open | DropMotion::Close => 0.24,
            };
            (start.elapsed().as_secs_f32() / duration).min(1.)
        })
    }

    pub fn lift(&self, dx: f32) -> f32 {
        if matches!(self.motion, Some((_, DropMotion::Lift))) {
            let t = self.progress().max((dx.abs() / 22.).min(1.));
            1. - (1. - t).powi(3)
        } else {
            1.
        }
    }

    /// Groups with `src` removed (and any emptied group dropped).
    pub fn without(groups: &[Vec<Island>], src: Island) -> Vec<Vec<Island>> {
        groups
            .iter()
            .filter_map(|g| {
                let kept: Vec<Island> = g.iter().copied().filter(|&m| m != src).collect();
                (!kept.is_empty()).then_some(kept)
            })
            .collect()
    }

    /// Decide whether dragging `src` by `(dx, dy)` lands inside a group or as a standalone island.
    pub fn preview_target(&self, src: Island, dx: f32, dy: f32) -> DropTarget {
        let current = self.centers();
        let orig_x = current.iter().find(|&&(m, _)| m == src).map_or(0., |&(_, x)| x);
        let rest = Self::without(&self.groups, src);
        if rest.is_empty() {
            return DropTarget::Standalone { group: 0 };
        }
        // Keep each remaining icon's actual visual center from `current` so pointer
        // targeting matches what the user sees on screen with zero recentering drift.
        let mut group_spans: Vec<(f32, f32, Vec<f32>)> = Vec::with_capacity(rest.len());
        for g in &rest {
            let xs: Vec<f32> = g.iter().filter_map(|&m| current.iter().find(|&&(id, _)| id == m).map(|&(_, x)| x)).collect();
            if let (Some(&left), Some(&right)) = (xs.first(), xs.last()) {
                group_spans.push((left, right, xs));
            }
        }
        let min_x = group_spans.first().map_or(0., |s| s.0);
        let max_x = group_spans.last().map_or(0., |s| s.1);
        let x = (orig_x + dx).clamp(min_x - 64., max_x + 64.);

        // Pull vertically away (> 36 px) explicitly detaches into a standalone slot.
        if dy.abs() < 36. {
            let mut best: Option<(f32, usize, usize)> = None;
            for (gi, (left, right, xs)) in group_spans.iter().enumerate() {
                if x >= left - Self::MERGE_RADIUS && x <= right + Self::MERGE_RADIUS {
                    let dist = if x < *left {
                        left - x
                    } else if x > *right {
                        x - right
                    } else {
                        0.
                    };
                    let idx = xs.iter().take_while(|&&cx| cx < x).count();
                    if best.is_none_or(|(d, _, _)| dist < d) {
                        best = Some((dist, gi, idx));
                    }
                }
            }
            if let Some((_, group, index)) = best {
                return DropTarget::IntoGroup { group, index };
            }
        }

        // Otherwise land as a standalone island in the open gap / end slot.
        let group = group_spans.iter().take_while(|(left, right, _)| (left + right) * 0.5 < x).count();
        DropTarget::Standalone { group }
    }

    pub fn apply_target(groups: &[Vec<Island>], src: Island, target: DropTarget) -> Vec<Vec<Island>> {
        let mut rest = Self::without(groups, src);
        match target {
            DropTarget::IntoGroup { group, index } => {
                let gi = group.min(rest.len().saturating_sub(1));
                if let Some(g) = rest.get_mut(gi) {
                    let at = index.min(g.len());
                    g.insert(at, src);
                } else {
                    rest.push(vec![src]);
                }
            }
            DropTarget::Standalone { group } => {
                let at = group.min(rest.len());
                rest.insert(at, vec![src]);
            }
        }
        rest
    }

    /// Compute the live visual positions `(id, cx_offset, cy_offset)` of every
    /// icon while dragging `d`, showing neighboring slots opening for `d.source`.
    pub fn drag_positions(&self, d: MetricDrag) -> Vec<(Island, f32, f32)> {
        let target = self.preview_target(d.source, d.dx, d.dy);
        let preview_groups = Self::apply_target(&self.groups, d.source, target);
        let preview_centers = Self::centers_for(&preview_groups, self.width);
        let orig_x = self.center_of(d.source).unwrap_or(0.);
        let min_x = preview_centers.first().map_or(-200., |&(_, x)| x) - 24.;
        let max_x = preview_centers.last().map_or(200., |&(_, x)| x) + 24.;
        let drag_x = (orig_x + d.dx).clamp(min_x, max_x);
        let lift = self.lift(d.dx);
        let drag_y = match target {
            DropTarget::IntoGroup { .. } => (-14. + d.dy * 0.45).clamp(-24., 18.) * lift,
            DropTarget::Standalone { .. } => (d.dy * 0.65).clamp(-28., 28.),
        };
        preview_centers.into_iter().map(|(id, cx)| if id == d.source { (id, drag_x, drag_y) } else { (id, cx, 0.) }).collect()
    }

    pub fn drop_at(&mut self, drag: MetricDrag, last: Option<MetricDrag>, animate: bool) {
        if !self.groups.iter().flatten().any(|&i| i == drag.source) {
            return;
        }
        let target = self.preview_target(drag.source, drag.dx, drag.dy);
        let from_positions = self.drag_positions(last.unwrap_or(drag));
        self.groups = Self::apply_target(&self.groups, drag.source, target);
        self.selected = Some(drag.source);
        self.motion = animate.then(|| (Instant::now(), DropMotion::Morph { from: from_positions }));
    }

    /// Detach ONE specific icon from its group into its own adjacent island.
    pub fn detach(&mut self, id: Island, animate: bool) -> bool {
        let Some((gi, mi)) = self.groups.iter().enumerate().find_map(|(gi, g)| g.iter().position(|&m| m == id).map(|mi| (gi, mi))) else {
            return false;
        };
        if self.groups[gi].len() <= 1 {
            return false;
        }
        let from: Vec<_> = self.centers().into_iter().map(|(m, x)| (m, x, 0.)).collect();
        self.groups[gi].remove(mi);
        let insert_at = if mi == 0 { gi } else { gi + 1 };
        self.groups.insert(insert_at, vec![id]);
        self.selected = Some(id);
        self.motion = animate.then(|| (Instant::now(), DropMotion::Morph { from }));
        true
    }

    /// Toggle grouping for keyboard accessibility (`Space`): detach if grouped,
    /// else merge into an adjacent island.
    pub fn toggle_group(&mut self, id: Island, animate: bool) -> bool {
        if self.is_grouped(id) {
            return self.detach(id, animate);
        }
        let Some(gi) = self.groups.iter().position(|g| g.len() == 1 && g[0] == id) else { return false };
        if self.groups.len() <= 1 {
            return false;
        }
        let from: Vec<_> = self.centers().into_iter().map(|(m, x)| (m, x, 0.)).collect();
        self.groups.remove(gi);
        if gi > 0 {
            self.groups[gi - 1].push(id);
        } else {
            self.groups[0].insert(0, id);
        }
        self.selected = Some(id);
        self.motion = animate.then(|| (Instant::now(), DropMotion::Morph { from }));
        true
    }

    pub fn group_all(&mut self, animate: bool) {
        if self.groups.len() <= 1 {
            return;
        }
        let from: Vec<_> = self.centers().into_iter().map(|(m, x)| (m, x, 0.)).collect();
        let all = self.ids();
        self.groups = vec![all];
        self.motion = animate.then(|| (Instant::now(), DropMotion::Morph { from }));
    }

    pub fn split_all(&mut self, animate: bool) {
        if self.groups.iter().all(|g| g.len() == 1) {
            return;
        }
        let from: Vec<_> = self.centers().into_iter().map(|(m, x)| (m, x, 0.)).collect();
        self.groups = self.ids().into_iter().map(|i| vec![i]).collect();
        self.motion = animate.then(|| (Instant::now(), DropMotion::Morph { from }));
    }

    /// Move `id` one slot left or right across icons/groups (for arrow keys).
    pub fn move_step(&mut self, id: Island, dir: isize, animate: bool) -> bool {
        let Some((gi, mi)) = self.groups.iter().enumerate().find_map(|(gi, g)| g.iter().position(|&m| m == id).map(|mi| (gi, mi))) else {
            return false;
        };
        let from: Vec<_> = self.centers().into_iter().map(|(m, x)| (m, x, 0.)).collect();
        if dir < 0 {
            if mi > 0 {
                self.groups[gi].swap(mi, mi - 1);
            } else if gi > 0 {
                if self.groups[gi].len() > 1 {
                    // Detach to the left edge between gi-1 and gi
                    self.groups[gi].remove(0);
                    self.groups.insert(gi, vec![id]);
                } else {
                    // Standalone: step across previous group
                    self.groups.remove(gi);
                    self.groups[gi - 1].push(id);
                }
            } else {
                return false;
            }
        } else if dir > 0 {
            if mi + 1 < self.groups[gi].len() {
                self.groups[gi].swap(mi, mi + 1);
            } else if gi + 1 < self.groups.len() {
                if self.groups[gi].len() > 1 {
                    self.groups[gi].remove(mi);
                    self.groups.insert(gi + 1, vec![id]);
                } else {
                    self.groups.remove(gi);
                    self.groups[gi].insert(0, id);
                }
            } else {
                return false;
            }
        } else {
            return false;
        }
        self.selected = Some(id);
        self.motion = animate.then(|| (Instant::now(), DropMotion::Morph { from }));
        true
    }
}

/// What the panel of emojis works with. Unpacking the names takes a few milliseconds, keeping them half a megabyte.
pub struct Emoji {
    pub book: Book,
    pub memory: Memory,
    pub shelf: Shelf,
    pub grid: Grid,
    /// Its lines, and where each begins.
    pub lines: Vec<(Line, f32)>,
    pub high: f32,
    /// Which one is chosen.
    pub at: usize,
    /// The window that is written in.
    pub to: isize,
}
impl Emoji {
    /// Show what fits the search, beginning with the first.
    pub fn look(&mut self, query: &str) {
        self.grid = self.book.show(self.shelf, query, &self.memory.recent);
        self.at = 0;
        self.high = 0.0;
        self.lines = self
            .grid
            .lines()
            .into_iter()
            .map(|l| {
                let y = self.high;
                self.high += crate::views::emoji::height(&l, self.shelf);
                (l, y)
            })
            .collect();
    }
    pub fn text(&self, at: usize) -> String {
        self.grid.items.get(at).map_or(String::new(), |i| self.book.toned(*i as usize, self.memory.tone))
    }
    /// What it is called. A letter says itself.
    pub fn name(&self, at: usize) -> &str {
        let Some(i) = self.grid.items.get(at).map(|i| *i as usize) else { return "" };
        Some(self.book.name(i)).filter(|n| !n.is_empty()).unwrap_or(self.book.text(i))
    }
}

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Toast,
    Home,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// Emojis, faces and signs, to put where the user is writing.
    Emoji,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    Quick(Quick),
    Widget(Island),
    Performance(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Arrange(crate::arrange::Pick),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Wifi,
    Bluetooth,
    Sound,
    Power,
    /// What can be taken out.
    Drives,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    MoveWindow(isize, usize),
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    DesktopWidgets,
    Power,
    /// The languages to choose from.
    Language,
    /// Asks before something is done that cannot simply be taken back.
    Confirm(Ask),
    /// One of several: name, whether it is the one in use, and what choosing it does.
    Pick(Vec<(String, bool, Ask)>),
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Home,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    About,
    // What would otherwise be done in the settings of Windows.
    Sound,
    Network,
    Bluetooth,
    Display,
    Power,
    Startup,
    Apps,
    /// The picture and the colours of Windows, and the lock screen.
    Wallpaper,
    Time,
    /// The mouse, the touchpad and the keyboard.
    Input,
    /// Windows at the edges of a screen.
    Snap,
    Access,
    /// What this computer is.
    System,
}
impl Page {
    pub const ALL: [Page; 11] = [Page::General, Page::Look, Page::Bar, Page::Home, Page::Search, Page::Alerts, Page::Keys, Page::Ai, Page::Feeds, Page::Privacy, Page::About];
    /// The pages that stand in for those of Windows, in the order they are listed: what is used most at the top of each
    /// group, and what the computer is at the end.
    pub const WINDOWS: [Page; 13] =
        [Page::Display, Page::Sound, Page::Network, Page::Bluetooth, Page::Input, Page::Wallpaper, Page::Snap, Page::Access, Page::Apps, Page::Startup, Page::Power, Page::Time, Page::System];
    /// The page of Windows this one stands in for.
    pub fn url(self) -> Option<&'static str> {
        Some(match self {
            Page::Sound => "ms-settings:sound",
            Page::Network => "ms-settings:network",
            Page::Bluetooth => "ms-settings:bluetooth",
            Page::Display => "ms-settings:display",
            Page::Power => "ms-settings:powersleep",
            Page::Startup => "ms-settings:startupapps",
            Page::Apps => "ms-settings:appsfeatures",
            Page::Wallpaper => "ms-settings:personalization-background",
            Page::Time => "ms-settings:dateandtime",
            Page::Input => "ms-settings:mousetouchpad",
            Page::Snap => "ms-settings:multitasking",
            Page::Access => "ms-settings:easeofaccess",
            Page::System => "ms-settings:about",
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    Timer,
    WifiPassword,
    /// Where a screen lies: its monitor.
    Place(isize),
    /// The hours of the night light.
    Night,
    /// The number a Bluetooth device wants.
    Pin,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    /// The search in the settings.
    Pages,
    Name,
    Font,
    Filter,
    /// The search in the installed programs.
    Programs,
    /// The search in the time zones.
    Zone,
    /// The search in what was copied.
    Clips,
    /// The one among the emojis.
    Emoji,
    /// An answer to a notification.
    Reply,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    /// Of the microphone.
    Input,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    IconSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// Which programs of Claude tell its limits. Claude Code has to be connected; the app is read as well then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Claude {
    Off,
    App,
    Code,
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    PlaceWindow(crate::arrange::Choice),
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    /// Something from the jump list of an app.
    Jump(String, std::sync::Arc<os::jumps::Jump>),
    /// Pin it to that list, or take it off.
    JumpPin(String, std::sync::Arc<os::jumps::Jump>, bool),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    Basics,
    MoveAccount(String),
    SelectProgram(usize),
    ConfirmPrograms,
    ShowProgram(usize),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    Workspace(smooth_core::desktops::Command),
    OverviewPage(usize),
    ShowDesktop,
    CloseWindow(isize),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Put the one at this place where the user is writing.
    Emoji(usize),
    Shelf(Shelf),
    /// Go to a group of emojis.
    EmojiGroup(u8),
    Tone(u8),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    /// Press one of the buttons of a notification.
    NotePress(u32, usize),
    /// Write an answer to it, or stop doing so.
    NoteReply(u32),
    BalloonOpen,
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    RefreshWifi,
    Bluetooth(bool),
    Connect(String, bool),
    Disconnect,
    Output(String),
    /// Listen with this one.
    Microphone(String),
    Mixer,
    Mute,
    MuteInput,
    MuteApp(String, bool),
    /// Let go of a device that is plugged in.
    /// A button that a program has in the preview of its window: window, button, and whether the preview goes away.
    Press(isize, u32, bool),
    RemoveDrive(String),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    TaskManager,
    Url(String),
    /// A panel of the classic Control Panel, which does not wake the Settings app.
    Classic(&'static str),
    /// A program that comes with Windows.
    Tool(&'static str),
    /// Change something in Windows.
    Control(Ask),
    Reveal(String),
    Copy(String),
    Town(Town),
    EditMetrics(f32),
    FinishMetrics(bool),
    SelectMetric(Island),
    HideMetric(Island),
    GroupAllMetrics,
    SplitAllMetrics,
    Set(Change),
    Autostart(bool),
    /// Sign in without Explorer.
    Desktop(bool),
    DesktopWidget(os::desk_widgets::Command),
    /// Fan at full speed, or back to automatic.
    PawnIO,
    TemperatureService(bool),
    /// Turn the search of Windows itself off for the whole computer, or on again.
    WindowsFeatures(bool),
    Claude(Claude),
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Something shown at the top centre for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    Update,
    /// What can be taken out.
    Drives,
    /// The settings of Windows for networks.
    Network,
    /// The program behind an icon in the notification area.
    Balloon(os::tray::Balloon),
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Shot,
    Code,
    Timer,
    Media,
    /// When it starts, and its title.
    Next(i64, String),
    Idle,
}

pub struct AccountMove {
    pub id: String,
    pub target: Option<String>,
    /// Keyboard and two-click moves leave the card in place.
    pub drag: Option<AccountDrag>,
}

pub struct AccountDrag {
    /// Pointer offset within the card and card top relative to the sheet.
    pub grip: f32,
    pub top: f32,
}

#[derive(Default)]
pub struct Overview {
    pub away: HashMap<isize, AwayWindow>,
    pub current: usize,
    pub groups: Vec<Vec<String>>,
    pub drag: Option<DesktopDrag>,
}

pub struct AwayWindow {
    pub desktop: usize,
    pub pid: u32,
    pub title: String,
    pub app: String,
}

impl AwayWindow {
    pub fn label(&self) -> String {
        format!("{} {} · {}", smooth_core::i18n::tr("Desktop"), self.desktop + 1, self.title)
    }
}

impl Overview {
    pub fn source(&self, h: isize) -> usize {
        self.away.get(&h).map_or(self.current, |w| w.desktop)
    }
}

pub struct DesktopDrag {
    pub window: isize,
    pub target: Option<usize>,
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    /// The colours of a contrast theme, while one is on.
    pub contrast: Option<[u32; 4]>,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub known_games: HashSet<String>,
    pub wins: Vec<os::wins::Win>,
    pub task_manager: Option<isize>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    /// What programs put on their buttons, by window.
    pub marks: HashMap<isize, crate::marks::Mark>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub mixer: bool,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,
    pub drives: Vec<smooth_core::usb::Drive>,
    /// Those Windows has been asked to let go of.
    pub removing: HashSet<String>,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub basics: Option<Basics>,
    pub top: Vec<os::stats::Process>,
    pub memory: VecDeque<f32>,
    pub temperatures: VecDeque<f32>,
    pub graphics: VecDeque<f32>,
    pub gpu_temperatures: VecDeque<f32>,
    pub service_installed: bool,
    pub features: os::search_policy::Choice,
    pub features_busy: bool,
    pub pawn_installed: bool,
    pub pawn_busy: bool,
    pub pawn: Option<std::sync::mpsc::SyncSender<()>>,
    pub pawn_value: Option<f32>,
    pub game_title: Option<String>,
    pub boosting: bool,
    pub metric_edit: Option<MetricEdit>,
    pub metric_drag: Option<MetricDrag>,
    pub metric_goal: Option<(MetricDrag, Instant)>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub accounts: Vec<Plan>,
    pub account_move: Option<AccountMove>,
    pub found: crate::jobs::Found,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    /// What the pages that stand in for Windows settings have read.
    pub control: Control,
    /// The list of pages in the settings.
    pub side: crate::ui::SideAt,
    /// Another size or place for a screen, until somebody confirms it. It outlives the page: changing a screen can
    /// close every panel.
    pub trial: Option<Trial>,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    /// The jump list of the app whose menu is open.
    pub jumps: os::jumps::Found,
    /// Pictures for it, by `Jump::key`. They go with the menu, and nothing is loaded for one that is gone.
    pub jump_icons: HashMap<String, Rc<Bitmap>>,
    pub jump_open: std::sync::Arc<()>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// There while its panel is open.
    pub emoji: Option<Box<Emoji>>,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    /// The notification that is being answered in words.
    pub reply: Option<u32>,
    /// Those whose program has an answer and has not taken it yet.
    pub answering: Vec<u32>,
    pub switch: Vec<isize>,
    pub overview: Option<Overview>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub claude_ready: bool,
    pub autostart: bool,
    /// Signing in starts this program and not Explorer.
    pub desktop: bool,
}

impl State {
    /// Whether anything has to be drawn anew for how Windows looks now.
    pub fn windows_looks(&mut self, look: os::util::SystemLook, contrast: Option<[u32; 4]>) -> bool {
        let before = (std::mem::replace(&mut self.look, look), std::mem::replace(&mut self.contrast, contrast));
        before != (look, contrast)
    }
    /// A contrast theme goes before every colour chosen here.
    pub fn dress(&mut self, dark: bool, accent: Color) {
        self.pal = match self.contrast {
            Some(c) => Palette::contrast(c.map(smooth_core::color::rgb)),
            None => Palette::new(dark, accent, self.cfg.look.tint),
        };
    }
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            contrast: None,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            known_games: HashSet::new(),
            wins: vec![],
            task_manager: None,
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            marks: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            players: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            mixer: false,
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            drives: vec![],
            removing: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            basics: None,
            top: vec![],
            memory: Default::default(),
            temperatures: Default::default(),
            graphics: Default::default(),
            gpu_temperatures: Default::default(),
            service_installed: os::thermal_service::installed(),
            features: Default::default(),
            features_busy: false,
            pawn_installed: os::pawnio::installed(),
            pawn_busy: false,
            pawn: None,
            pawn_value: None,
            game_title: None,
            boosting: false,
            metric_edit: None,
            metric_drag: None,
            metric_goal: None,
            notes: vec![],
            notes_denied: false,
            toast: None,
            code: None,
            shot: None,
            volume_until: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            screen: Default::default(),
            accounts: vec![],
            account_move: None,
            found: Default::default(),
            github: vec![],
            update: Update::default(),
            control: Control::default(),
            side: Default::default(),
            trial: None,
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            jumps: Default::default(),
            jump_icons: Default::default(),
            jump_open: Default::default(),
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            emoji: None,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            reply: None,
            answering: vec![],
            switch: vec![],
            overview: None,
            monitor: 0,
            main: 0,
            claude_ready: false,
            autostart: false,
            desktop: false,
        }
    }
    /// Only layout and painting use this projection. Saving always reads cfg.
    pub fn metric_bar(&self) -> &Bar {
        self.metric_edit.as_ref().map_or(&self.cfg.bar, |edit| &edit.preview)
    }

    pub fn sync_metric_preview(&mut self) -> bool {
        let Some(edit) = &mut self.metric_edit else { return false };
        let groups = match self.metric_drag {
            Some(d) => Cow::Owned(MetricEdit::apply_target(&edit.groups, d.source, edit.preview_target(d.source, d.dx, d.dy))),
            None => Cow::Borrowed(&edit.groups),
        };
        if *groups == edit.preview_groups {
            return false;
        }
        edit.preview_groups = groups.into_owned();
        edit.preview.order.clone_from(&self.cfg.bar.order);
        edit.preview.order.retain(|i| !edit.hidden.contains(i));
        edit.preview.set_metric_groups(&edit.preview_groups);
        true
    }

    pub fn available(&self, i: Island) -> bool {
        match i {
            Island::Temperature => !self.temperatures.is_empty(),
            Island::GpuTemperature => !self.gpu_temperatures.is_empty(),
            Island::Graphics => !self.graphics.is_empty(),
            _ => true,
        }
    }
    pub fn samples(&self, i: Island) -> &VecDeque<f32> {
        match i {
            Island::Memory => &self.memory,
            Island::Temperature => &self.temperatures,
            Island::GpuTemperature => &self.gpu_temperatures,
            Island::Graphics => &self.graphics,
            _ => &self.cpu,
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    pub fn window_icon(&self, hwnd: isize, app: String) -> String {
        if self.task_manager == Some(hwnd) {
            crate::icons::TASKS.to_string()
        } else {
            app
        }
    }

    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// A failed first load leaves the same placeholder on screen. A failed
    /// reload, on the other hand, may have replaced a real picture.
    pub fn put_icon(&self, key: String, picture: Option<Rc<Bitmap>>) -> bool {
        let mut icons = self.icons.borrow_mut();
        let cleared = icons.len() > 500;
        if cleared {
            icons.retain(|k, _| k.starts_with("tray:"));
        }
        let ready = picture.is_some();
        let old = icons.insert(key, picture);
        cleared || ready || old.flatten().is_some()
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn forget_jumps(&mut self) {
        self.jumps = Default::default();
        self.jump_icons = Default::default();
        self.jump_open = Default::default();
    }
    /// What Windows may know an app by when it keeps its jump list.
    pub fn jump_names(&self, id: &str) -> Vec<String> {
        let windows = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.aumid.clone());
        let mut v: Vec<String> = [id.to_string()].into_iter().chain(windows).chain(self.app(id).map(|a| a.target.clone())).collect();
        let mut seen = std::collections::HashSet::new();
        v.retain(|n| !n.is_empty() && seen.insert(n.to_lowercase()));
        v
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Cow<'_, [Task]> {
        if !self.own_only(monitor) {
            return Cow::Borrowed(&self.tasks);
        }
        Cow::Owned(smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor)))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    pub fn has_toast(&self) -> bool {
        self.toast.as_ref().is_some_and(|t| t.until > Instant::now())
    }
    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if shot.is_some() {
            Pill::Shot
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some((start, title)) = self.next_event() {
            Pill::Next(start, title.into())
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// The first event starting within the hour, own ones included.
    fn next_event(&self) -> Option<(i64, &str)> {
        let events = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.title.as_str()));
        // Without a time they are kept at midnight.
        let own = self.own.iter().filter(|e| minutes(e.start) != 0).map(|e| (e.start, e.title.as_str()));
        events.chain(own).filter(|e| (self.now - 300..=self.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

pub struct Basics {
    pub rows: Vec<smooth_core::basics::Program>,
    pub targets: Option<Arc<smooth_core::basics::Targets>>,
    pub memory: Vec<Option<u64>>,
    pub before: Option<u64>,
    pub after: Option<u64>,
}

impl Basics {
    /// Replies are in row order and only make sense for the list that requested them.
    pub fn update_memory(&mut self, targets: &Arc<smooth_core::basics::Targets>, totals: Vec<Option<u64>>) -> bool {
        if self.targets.as_ref().is_some_and(|t| Arc::ptr_eq(t, targets)) && totals != self.memory {
            self.memory = totals;
            true
        } else {
            false
        }
    }
}

impl State {
    /// All taskbar windows across monitors. Those on another virtual desktop stay open, and their program says so.
    pub fn programs(&self) -> Basics {
        use smooth_core::basics::{rows, Candidate, Targets, Window};
        let mut processes = HashMap::new();
        let candidates = self.wins.iter().filter_map(|w| {
            if os::wins::pid(os::util::hwnd(w.hwnd)) != w.pid {
                return None;
            }
            let info = processes.entry(w.pid).or_insert_with(|| os::wins::program_info(w.pid)).as_ref()?;
            let window = Window { hwnd: w.hwnd, pid: w.pid, started: info.started };
            let icon = self.owner.get(&w.hwnd).unwrap_or(&info.exe).clone();
            Some(Candidate { window, exe: info.exe.clone(), name: self.app_name(&icon), icon, elevated: info.elevated })
        });
        let games = std::cell::OnceCell::<HashSet<String>>::new();
        let mut rows = rows(&std::env::var("SystemRoot").unwrap_or_default(), candidates, &self.cfg.basics, |exe| games.get_or_init(|| os::wins::listed_games().collect()).contains(exe));
        for exe in os::desktops::elsewhere().into_iter().filter_map(os::util::process_path).map(|e| e.to_lowercase()) {
            if let Some(r) = rows.iter_mut().find(|r| r.exe == exe) {
                r.elsewhere = true;
            }
        }
        let targets = (!rows.is_empty()).then(|| Arc::new(Targets::new(&rows)));
        let memory = rows.iter().map(|r| self.top.iter().find(|p| p.exe.eq_ignore_ascii_case(&r.exe)).map(|p| p.memory)).collect();
        Basics { rows, targets, memory, before: None, after: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_contrast_theme_is_followed_as_it_comes_changes_and_goes() {
        let look = os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Config::default(), look);
        let accent = smooth_core::color::rgb(0xff0000);
        st.dress(true, accent);
        let usual = st.pal;
        assert!(!st.windows_looks(look, None), "nothing changed, nothing to draw");
        // Two contrast themes can have everything else in common.
        for c in [[0x202020, 0xffffff, 0x8ee3f0, 0x263b50], [0x000000, 0xffff00, 0x00ff00, 0x000000]] {
            assert!(st.windows_looks(look, Some(c)) && !st.windows_looks(look, Some(c)));
            st.dress(true, accent);
            assert!(st.pal.edges);
            assert_eq!([st.pal.solid, st.pal.text, st.pal.accent], [c[0], c[1], c[2]].map(smooth_core::color::rgb));
        }
        assert!(st.windows_looks(look, None));
        st.dress(true, accent);
        assert!(st.pal == usual);
    }
    #[test]
    fn a_late_sample_cannot_change_a_new_list_or_a_result() {
        use smooth_core::basics::{Program, Targets};
        let rows = vec![Program { exe: "app.exe".into(), name: "App".into(), icon: String::new(), windows: vec![], elevated: false, checked: false, game: false, elsewhere: false }];
        let old = Arc::new(Targets::new(&rows));
        let current = Arc::new(Targets::new(&rows));
        let mut b = Basics { rows, targets: Some(current.clone()), memory: vec![None], before: None, after: None };
        assert!(!b.update_memory(&old, vec![Some(11)]));
        assert!(b.update_memory(&current, vec![Some(22)]));
        assert!(!b.update_memory(&current, vec![Some(22)]));
        b.targets = None;
        assert!(!b.update_memory(&current, vec![Some(33)]));
        assert_eq!(b.memory, [Some(22)]);
    }

    #[test]
    fn only_a_change_of_picture_needs_a_redraw() {
        let st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        assert!(!st.put_icon("a".into(), None));
        assert!(st.icon("a").is_none() && st.wanted.borrow().is_empty());
        assert!(st.put_icon("a".into(), Some(Bitmap::new(1, 1, vec![0; 4]))));
        assert!(st.icon("a").is_some());
        assert!(st.put_icon("a".into(), None));
        assert!(!st.put_icon("a".into(), None));
        st.icons.borrow_mut().extend((0..500).map(|i| (i.to_string(), None)));
        assert!(st.put_icon("b".into(), None));
        assert!(st.icon("a").is_none() && st.wanted.borrow().contains("a"));
    }

    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        assert!(matches!(st.tasks_on(2), Cow::Borrowed(_)));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert!(matches!(st.tasks_on(1), Cow::Borrowed(_)));
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
    #[test]
    fn the_pill_shows_events_of_your_own() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start };
        st.now = d.at(14 * 60 + 30);
        st.own = vec![own("Later", d.at(16 * 60)), own("Dentist", d.at(15 * 60))];
        assert_eq!(st.pill(), Pill::Next(d.at(15 * 60), "Dentist".into()));
        st.events = vec![Event { title: "Call".into(), place: String::new(), start: d.at(14 * 60 + 45), end: d.at(15 * 60), all_day: false }];
        assert_eq!(st.pill(), Pill::Next(d.at(14 * 60 + 45), "Call".into()));
        // One without a time is kept at midnight, and does not start then.
        st.now = d.at(23 * 60 + 30);
        st.own = vec![own("Birthday", d.add(1).at(0))];
        assert_eq!(st.next_event(), None);
    }
    #[test]
    fn notifications_leave_the_pill_alone() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let note = os::notify::Note { id: 1, app: "Mail".into(), aumid: String::new(), title: "Hi".into(), body: "Body".into(), at: 0, face: None, link: None, answer: Default::default() };
        st.toast = Some(Toast { note: note.clone(), until: Instant::now() + Duration::from_secs(10), to: To::Sender });
        assert!(st.has_toast());
        assert_eq!(st.pill(), Pill::Idle);
        st.toast = Some(Toast { note, until: Instant::now() - Duration::from_secs(1), to: To::Sender });
        assert!(!st.has_toast());
    }
}
