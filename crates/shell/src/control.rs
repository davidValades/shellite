//! What the pages that stand in for Windows settings know, and what they can change. Everything is read on a thread
//! when such a page opens, and dropped when it closes.
use crate::app::{App as Shell, Tick};
use crate::jobs::Msg;
use crate::state::{Page, What};
use crate::views::topic;
use smooth_core::config::Snapping;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::screens::{End, Place};
use smooth_platform as os;
use smooth_platform::access::{self, Access};
use smooth_platform::apps::{App, Listed};
use smooth_platform::bluetooth::{self, Step};
use smooth_platform::displays::{
    self,
    extras::{Extras, Habit},
};
use smooth_platform::lock;
use smooth_platform::machine::{self, Machine};
use smooth_platform::night::{self, Night};
use smooth_platform::params::{snap, Windows};
use smooth_platform::pointer::{self, Pointer};
use smooth_platform::power::{Rest, Source, Wait};
use smooth_platform::startup;
use smooth_platform::theme::{self, Theme};
use smooth_platform::util::thread;
use smooth_platform::wallpaper;
use smooth_platform::zones::{self, Zones};
use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::core::GUID;

/// What is asked for one after the other. Two changes at the same time could each write back what the other has just
/// changed, since many things in Windows are kept together.
struct Line<T>(Mutex<(VecDeque<T>, bool)>);
impl<T> Line<T> {
    const fn new() -> Line<T> {
        Line(Mutex::new((VecDeque::new(), false)))
    }
    fn all(&self) -> MutexGuard<'_, (VecDeque<T>, bool)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Whether the caller has to start the one who serves.
    fn join(&self, t: T) -> bool {
        let mut a = self.all();
        a.0.push_back(t);
        !std::mem::replace(&mut a.1, true)
    }
    /// Until nobody is left. `work` also hears who is waiting.
    fn serve(&self, mut work: impl FnMut(T, &dyn Fn(&dyn Fn(&T) -> bool) -> bool)) {
        // Something that went wrong does not hold up everything after it.
        struct Gone<'a, T>(&'a Line<T>);
        impl<T> Drop for Gone<'_, T> {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    self.0.all().1 = false;
                }
            }
        }
        let _gone = Gone(self);
        loop {
            let mut a = self.all();
            let Some(t) = a.0.pop_front() else {
                a.1 = false;
                return;
            };
            drop(a);
            work(t, &|like| self.all().0.iter().any(like));
        }
    }
}
static CHANGES: Line<(Page, Ask)> = Line::new();
static LOCK_PICTURES: Line<(Page, Ask)> = Line::new();

/// `None`: not read yet.
#[derive(Default)]
pub struct Control {
    pub net: Option<Connections>,
    pub search: Option<Search>,
    pub pairing: Option<Pairing>,
    pub screens: Option<Screens>,
    /// The screen somebody is dragging on the map.
    pub moving: Option<Moving>,
    pub rests: Option<Vec<Wait>>,
    pub startup: Option<Vec<startup::Entry>>,
    pub programs: Option<Vec<Program>>,
    pub desk: Option<Desk>,
    pub zones: Option<Zones>,
    pub pointer: Option<Pointer>,
    pub snap: Option<Vec<(snap::Snap, bool)>>,
    /// Who puts windows to the edges, if Shellite has a say in it.
    pub snapper: Option<Snapping>,
    pub access: Option<Access>,
    pub machine: Option<Machine>,
}
/// The page with the picture and the colours.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desk {
    pub look: wallpaper::Look,
    /// Nothing if this Windows keeps it in a way we do not know.
    pub theme: Option<Theme>,
    /// The picture of the lock screen, if it is one.
    pub lock: Option<String>,
    /// Its pictures change by themselves, and one of the user's would end that.
    pub changing: bool,
}
/// The page with the screens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screens {
    /// Those with a picture of their own, the main one first.
    pub all: Vec<displays::Screen>,
    /// Every monitor that is connected.
    pub monitors: Vec<displays::Monitor>,
    /// Those this Windows knows, and whether they are on.
    pub habits: Vec<(Habit, bool)>,
    /// Nothing if it cannot be set for certain.
    pub night: Option<Night>,
}
impl Screens {
    fn read() -> Screens {
        std::thread::scope(|s| {
            // Looking for who carries it out takes as long as all the rest.
            let night = s.spawn(night::now);
            let habits = Habit::ALL.into_iter().filter_map(|h| Some((h, h.on()?))).collect();
            Screens { all: displays::all(), monitors: displays::monitors(), habits, night: night.join().unwrap_or_default() }
        })
    }
}
/// A screen on its way across the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Moving {
    pub id: String,
    /// Where the pointer took hold of it.
    from: (f32, f32),
    /// The size of a pixel of the desktop on the map.
    scale: f32,
    /// Where all of them would be if it was let go now. The others stay where they are.
    pub places: Vec<Place>,
}
impl Moving {
    /// `drawn`: how wide the screen is on the map.
    pub fn new(all: &[displays::Screen], id: &str, drawn: f32, from: (f32, f32)) -> Option<Moving> {
        let s = all.iter().find(|s| s.id == id)?;
        Some(Moving { id: id.into(), from, scale: drawn / s.place.w.max(1) as f32, places: all.iter().map(|s| s.place).collect() })
    }
    /// The pointer is here now. True if that changes anything.
    pub fn to(&mut self, all: &[displays::Screen], x: f32, y: f32) -> bool {
        let Some(i) = all.iter().position(|s| s.id == self.id) else { return false };
        let places: Vec<_> = all.iter().map(|s| s.place).collect();
        let far = |now: f32, from: f32| ((now - from) / self.scale) as i32;
        let want = (places[i].x + far(x, self.from.0), places[i].y + far(y, self.from.1));
        // A few pixels of the map.
        let new = smooth_core::screens::carried(&places, i, want, (6.0 / self.scale) as i32);
        let changed = new != self.places;
        self.places = new;
        changed
    }
    /// What letting go means, if it is not where it was.
    pub fn end(&self, all: &[displays::Screen]) -> Option<Ask> {
        let i = all.iter().position(|s| s.id == self.id)?;
        let p = self.places.get(i).filter(|p| **p != all[i].place)?;
        Some(Ask::Screen(displays::Change::At(self.id.clone(), p.x, p.y)))
    }
}
/// Something that can be taken off the computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub name: String,
    /// Version, publisher and size, as far as they are known.
    pub about: String,
    /// The app in the Start menu that goes with it.
    pub app: Option<String>,
    pub remove: Remove,
}
impl Program {
    /// Whether it is meant by what somebody has typed.
    pub fn matches(&self, typed: &str) -> bool {
        holds(&self.name, typed)
    }
}
/// Whether a name has in it what somebody typed, whatever the accents.
pub fn holds(name: &str, typed: &str) -> bool {
    plain(name).contains(&plain(typed.trim()))
}
fn plain(s: &str) -> String {
    s.chars().flat_map(|c| smooth_core::search::fold(c).to_lowercase()).collect()
}
/// The list of Windows, and the packages and games that are not on it.
fn programs(apps: &[App], listed: Vec<Listed>) -> Vec<Program> {
    let mut out: Vec<Program> = vec![];
    for l in listed {
        // Steam writes its games into that list too.
        let game = l.entry.key.get(1..).and_then(|k| k.strip_prefix("Steam App "));
        if game.is_some_and(|n| apps.iter().any(|a| matches!(&a.remove, Remove::Steam(s) if s == n))) {
            continue;
        }
        let goes: Vec<&App> = apps.iter().filter(|a| matches!(&a.remove, Remove::Entry(e) if e.key == l.entry.key)).collect();
        let app = goes.iter().find(|a| plain(&a.name) == plain(&l.entry.name)).or(goes.first()).map(|a| a.id.clone());
        let size = if l.size > 0 { crate::ui::bytes(l.size) } else { String::new() };
        let about = [l.version, l.publisher, size].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
        let p = Program { name: l.entry.name.trim().into(), about, app, remove: Remove::Entry(l.entry) };
        // Some write themselves into it twice.
        let twice = |o: &Program| matches!((&o.remove, &p.remove), (Remove::Entry(a), Remove::Entry(b)) if (&a.name, &a.command) == (&b.name, &b.command));
        if !out.iter().any(twice) {
            out.push(p);
        }
    }
    for a in apps {
        // A package can have several apps, and goes with all of them.
        let known = matches!(&a.remove, Remove::Package(_)) && out.iter().any(|p| p.remove == a.remove);
        if matches!(a.remove, Remove::Package(_) | Remove::Steam(_)) && !known {
            let about = if matches!(a.remove, Remove::Steam(_)) { "Steam" } else { "" };
            out.push(Program { name: a.name.clone(), about: about.into(), app: Some(a.id.clone()), remove: a.remove.clone() });
        }
    }
    out.sort_by_cached_key(|p| plain(&p.name));
    out
}
/// A change of the screens that goes back by itself.
pub struct Trial {
    ends: Option<Instant>,
    run: displays::Trial,
}
impl Trial {
    pub fn demo() -> Trial {
        Trial { ends: Some(Instant::now() + Duration::from_secs(12)), run: displays::Trial { answer: std::sync::mpsc::channel().0, done: std::sync::mpsc::channel().1 } }
    }
    /// Whole seconds until it goes back, once the screens have changed.
    pub fn left(&self) -> Option<u64> {
        self.ends.map(|t| (t.saturating_duration_since(Instant::now()).as_secs_f32().ceil()) as u64)
    }
    /// Take it back now and wait until that has happened.
    pub fn give_up(self, limit: Duration) {
        drop(self.run.answer);
        let _ = self.run.done.recv_timeout(limit);
    }
}
/// Looking for Bluetooth devices. Dropping it ends the search.
pub struct Search {
    pub found: Vec<bluetooth::Found>,
    pub going: bool,
    _run: Option<bluetooth::Search>,
}
/// A device that is being paired. Dropping it refuses.
pub struct Pairing {
    pub name: String,
    pub step: Option<Step>,
    reply: Option<bluetooth::Reply>,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Connections {
    pub adapters: Vec<os::net::Adapter>,
    pub saved: Vec<os::net::Saved>,
}

/// Something to change in Windows.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Forget a Wi-Fi network.
    Forget(String),
    /// Connect a Bluetooth device that carries sound, or let go of it.
    Link(GUID, bool),
    /// Remove one: its name, and what Windows calls it.
    Unpair(String, Vec<String>),
    /// Look for new ones.
    Search,
    /// Pair with one: its name, and what Windows calls it.
    Pair(String, String),
    /// The answer to what pairing asks: nothing refuses.
    Answer(Option<String>),
    /// Another size, rate or place for a screen, for a trial.
    Screen(displays::Change),
    /// Whether that stays.
    Keep(bool),
    /// How large things are on a screen, in hundredths.
    Scale(Extras, u32),
    /// The file with the colours of a monitor.
    Profile(Extras, String),
    Habit(Habit, bool),
    /// A number on every screen for a moment.
    Identify,
    /// Look again for what is connected.
    Detect,
    Night(bool),
    Nights(night::Plan),
    /// When the screen goes off or the computer to sleep.
    Rest(Rest, Source, u32),
    /// Whether one of the user's programs starts with Windows.
    Startup(startup::Id, bool),
    Uninstall(Program),
    /// A picture for the desktop. Empty: none.
    Picture(String),
    /// Let the user look for one.
    Browse,
    Fit(wallpaper::Fit),
    /// Around or instead of the picture, 0xRRGGBB.
    Colour(u32),
    /// The mouse, the touchpad or the keyboard.
    Pointer(pointer::Change),
    Snap(snap::Snap, bool),
    Snapper(Snapping),
    /// Only read the page when earlier changes in the queue have finished.
    ReadSnap,
    Access(access::Change),
    /// Dark or light, and transparency.
    Theme(theme::Change),
    /// No path opens the picker. Consent belongs only to this request.
    Lock {
        path: Option<String>,
        confirmed: bool,
    },
    /// A time zone, and whether the clock follows its summer time.
    Zone(String, bool),
}
impl Ask {
    fn line(&self) -> &'static Line<(Page, Ask)> {
        if matches!(self, Ask::Lock { .. }) {
            &LOCK_PICTURES
        } else {
            &CHANGES
        }
    }

    /// What to ask before doing it, and what the button says.
    pub fn question(&self) -> (String, &'static str) {
        match self {
            Ask::Forget(name) => (tr("Forget {}?").replace("{}", name), tr("Forget")),
            Ask::Uninstall(p) => (tr("Uninstall {}?").replace("{}", &p.name), tr("Uninstall")),
            Ask::Unpair(name, _) => (tr("Remove {}?").replace("{}", name), tr("Remove")),
            // A slip of the hand should neither take away an aid nor change how the keys work.
            Ask::Access(access::Change::Aid(a, on)) => {
                let (question, label) = if *on { (tr("Turn on {}?"), tr("Turn on")) } else { (tr("Turn off {}?"), tr("Turn off")) };
                (question.replace("{}", crate::views::control::aid_name(*a)), label)
            }
            Ask::Lock { .. } => (tr("Replace the changing pictures of the lock screen?").into(), tr("Use one picture")),
            // These are not asked about.
            _ => Default::default(),
        }
    }
    /// What to know before the answer, each on a line of its own.
    pub fn notes(&self, now: &Control) -> Vec<String> {
        match self {
            // Whoever does not know it takes the keyboard for broken.
            Ask::Access(access::Change::Aid(access::Aid::Filter, true)) => now.access.as_ref().and_then(|a| a.filter).map_or(vec![], filter_words),
            _ => vec![],
        }
    }
    /// Not on the thread of the interface. The error is what to tell the user besides that it failed.
    fn carry_out(&self) -> Result<(), String> {
        match self {
            Ask::Forget(name) => os::net::forget(name).then_some(()).ok_or_else(|| name.clone()),
            Ask::Link(id, on) => bluetooth::connect(*id, *on).then_some(()).ok_or_else(|| "Bluetooth".into()),
            Ask::Unpair(name, ids) => bluetooth::unpair(ids).then_some(()).ok_or_else(|| name.clone()),
            Ask::Rest(rest, source, secs) => os::power::rest_after(*rest, *source, *secs).then_some(()).ok_or_else(|| tr("Power").into()),
            Ask::Startup(id, on) => startup::set(id, *on).then_some(()).ok_or_else(|| id.name.clone()),
            Ask::Picture(p) => wallpaper::set(p).then_some(()).ok_or_else(|| tr("Wallpaper").into()),
            Ask::Fit(f) => wallpaper::set_fit(*f).then_some(()).ok_or_else(|| tr("Wallpaper").into()),
            Ask::Colour(c) => wallpaper::set_colour(*c).then_some(()).ok_or_else(|| tr("Wallpaper").into()),
            Ask::Pointer(c) => pointer::set(&Windows, *c).then_some(()).ok_or_else(|| tr("Mouse and keyboard").into()),
            Ask::Snap(s, on) => snap::set(&Windows, *s, *on).then_some(()).ok_or_else(|| tr("Snap windows").into()),
            Ask::Snapper(by) => os::arranging::choose(*by).then_some(()).ok_or_else(|| tr("Snap windows").into()),
            Ask::ReadSnap => Ok(()),
            Ask::Access(c) => access::set(&Windows, *c).then_some(()).ok_or_else(|| tr("Accessibility").into()),
            Ask::Theme(c) => theme::set(*c).then_some(()).ok_or_else(|| tr("Colours").into()),
            Ask::Lock { path: Some(p), confirmed } => match lock::set(p, *confirmed, || crate::pick::confirm_lock(&self.question().0)) {
                lock::Outcome::Failed => Err(tr("Lock screen").into()),
                lock::Outcome::Applied | lock::Outcome::Cancelled => Ok(()),
            },
            Ask::Zone(key, follows) => zones::set(key, *follows).then_some(()).ok_or_else(|| tr("Time zone").into()),
            Ask::Scale(s, to) => s.set_scale(*to).then_some(()).ok_or_else(|| tr("Size of text and apps").into()),
            Ask::Profile(s, name) => s.set_profile(name).then_some(()).ok_or_else(|| tr("Colour profile").into()),
            Ask::Habit(h, on) => h.set(*on).then_some(()).ok_or_else(|| tr("Display").into()),
            Ask::Detect => displays::detect().then_some(()).ok_or_else(|| tr("Display").into()),
            Ask::Night(on) => night::set_on(*on).then_some(()).ok_or_else(|| tr("Night light").into()),
            Ask::Nights(p) => {
                let done = night::set_plan(*p);
                // Windows switches it a moment later, if the new plan says so.
                std::thread::sleep(Duration::from_millis(700));
                done.then_some(()).ok_or_else(|| tr("Night light").into())
            }
            // Done where the answers arrive.
            Ask::Browse | Ask::Lock { path: None, .. } | Ask::Search | Ask::Pair(..) | Ask::Answer(_) | Ask::Screen(_) | Ask::Keep(_) | Ask::Identify | Ask::Uninstall(_) => Ok(()),
        }
    }
}

/// What the filter keys ask of whoever types, in milliseconds.
fn filter_words((wait, again): (u32, u32)) -> Vec<String> {
    let time = |ms: u32| {
        let n = (ms as f32 / 1000.0).to_string();
        let n = if smooth_core::i18n::decimal_comma() { n.replace('.', ",") } else { n };
        smooth_core::i18n::exact(1).replacen('1', &n, 1)
    };
    let line = |ms: u32, text: &str| (ms > 0).then(|| text.replace("{}", &time(ms)));
    [line(wait, tr("Hold every key for {}.")), line(again, tr("The same key counts again after {}."))].into_iter().flatten().collect()
}

pub enum Answer {
    Connections(Connections),
    /// Bluetooth devices changed.
    Devices,
    Found(Vec<bluetooth::Found>, bool),
    Step(Step),
    Screens(Screens),
    Trial(displays::Event),
    Rests(Vec<Wait>),
    Startup(Vec<startup::Entry>),
    Programs(Vec<Program>),
    Desk(Desk),
    Zones(Zones),
    Pointer(Pointer),
    Snap(Vec<(snap::Snap, bool)>, Option<Snapping>),
    /// It is so now, and is to be so the next time.
    Snapper(Snapping),
    Access(Access),
    Machine(Machine),
    /// Windows refused, and what.
    Refused(String),
}

/// Not on the thread of the interface. `apps`: what is in the Start menu, for the page that wants it.
fn read(p: Page, apps: &[App]) -> Option<Answer> {
    Some(match p {
        Page::Network => Answer::Connections(Connections { adapters: os::net::adapters(), saved: os::net::saved() }),
        Page::Bluetooth => Answer::Devices,
        Page::Display => Answer::Screens(Screens::read()),
        Page::Power => Answer::Rests(os::power::rests()),
        Page::Startup => Answer::Startup(startup::all()),
        Page::Wallpaper => Answer::Desk(Desk { look: wallpaper::look(), theme: theme::now(), lock: lock::picture(), changing: lock::changing() }),
        Page::Time => Answer::Zones(zones::read()),
        Page::Input => Answer::Pointer(pointer::read(&Windows)),
        Page::Snap => Answer::Snap(snap::read(&Windows), os::arranging::by()),
        Page::Access => Answer::Access(access::read(&Windows)),
        Page::System => Answer::Machine(machine::read()),
        Page::Apps => Answer::Programs(programs(apps, os::apps::all_listed())),
        _ => return None,
    })
}

// Reopening Snap must not deliver an older snapshot after a mode change.
fn queued_read(page: Page) -> Option<Ask> {
    (page == Page::Snap).then_some(Ask::ReadSnap)
}

impl Shell {
    fn control_page(&self) -> Option<Page> {
        match self.panel() {
            Some(What::Settings(p)) => Some(*p),
            _ => None,
        }
    }
    pub fn read_control(&mut self, p: Page) {
        let link = self.link.clone();
        if let Some(ask) = queued_read(p) {
            return in_turn(link, p, ask);
        }
        let apps = if p == Page::Apps { self.st.apps.clone() } else { vec![] };
        thread("read settings", move || {
            if let Some(a) = read(p, &apps) {
                link.send(Msg::Control(p, a));
            }
        });
    }
    pub fn control(&mut self, ask: Ask) {
        let Some(p) = self.control_page() else { return };
        self.dirty |= topic::VIEW;
        let c = &mut self.st.control;
        match &ask {
            Ask::Search => {
                let run = bluetooth::Search::start(self.link.post(|(found, going)| Msg::Control(Page::Bluetooth, Answer::Found(found, going))));
                c.search = Some(Search { found: vec![], going: true, _run: Some(run) });
                return;
            }
            Ask::Pair(name, id) => {
                // Devices answer more slowly while somebody looks for others.
                c.search = None;
                let reply = bluetooth::pair(id.clone(), self.link.post(|s| Msg::Control(Page::Bluetooth, Answer::Step(s))));
                c.pairing = Some(Pairing { name: name.clone(), step: None, reply: Some(reply) });
                return;
            }
            Ask::Answer(a) => {
                match (a, &mut c.pairing) {
                    (Some(_), Some(p)) => {
                        if let Some(r) = &p.reply {
                            let _ = r.send(a.clone());
                        }
                        p.step = None;
                    }
                    _ => c.pairing = None,
                }
                return;
            }
            Ask::Uninstall(p) => {
                let p = p.clone();
                if matches!(p.remove, Remove::Package(_)) {
                    self.say(&tr("Uninstalling {}").replace("{}", &p.name), "");
                } else {
                    // Its uninstaller has a window of its own.
                    self.expect();
                    self.close(false);
                }
                let id = p.app.unwrap_or_else(|| format!("listed:{}", p.name));
                crate::jobs::uninstall(&self.link, App { id, name: p.name, remove: p.remove, ..Default::default() });
                return;
            }
            // The window to choose from would open behind the panel.
            Ask::Browse | Ask::Lock { path: None, .. } => self.close(false),
            Ask::Screen(change) => {
                if self.st.trial.is_none() {
                    let run = displays::try_out(change.clone(), self.link.post(|e| Msg::Control(Page::Display, Answer::Trial(e))));
                    self.st.trial = Some(Trial { ends: None, run });
                }
                return;
            }
            Ask::Identify => {
                if let Some(s) = &c.screens {
                    displays::badge::show(s.all.iter().enumerate().map(|(i, s)| (s.monitor, (i + 1).to_string())).collect());
                }
                return;
            }
            Ask::Keep(yes) => {
                if let Some(t) = &mut self.st.trial {
                    let _ = t.run.answer.send(*yes);
                    t.ends = None;
                }
                return;
            }
            _ => {}
        }
        let link = self.link.clone();
        // Somebody may look for a file for a long time, and the other changes do not wait for that.
        match ask {
            // No choice is no refusal.
            Ask::Browse => thread("choose", move || {
                if let Some(path) = crate::pick::file(crate::pick::PICTURES) {
                    in_turn(link, p, Ask::Picture(path));
                }
            }),
            Ask::Lock { path: None, confirmed } => thread("choose", move || {
                if let Some(path) = crate::pick::file(crate::pick::PHOTOS) {
                    in_turn(link, p, Ask::Lock { path: Some(path), confirmed });
                }
            }),
            _ => in_turn(link, p, ask),
        }
    }
    pub fn control_answer(&mut self, p: Page, a: Answer) {
        if let Answer::Refused(what) = &a {
            return self.say(tr("Windows did not allow it"), what);
        }
        if let Answer::Trial(e) = a {
            return self.trial_event(e);
        }
        if let Answer::Snapper(by) = a {
            self.st.cfg.general.snapping = Some(by);
            self.unsaved.config = true;
            return self.after(Tick::Save, 400);
        }
        // Whoever asked may be gone.
        if self.control_page() != Some(p) {
            return;
        }
        let c = &mut self.st.control;
        match a {
            Answer::Connections(n) => c.net = Some(n),
            Answer::Devices => self.after(Tick::Rescan, 0),
            Answer::Found(found, going) => {
                if let Some(s) = &mut c.search {
                    (s.found, s.going) = (found, going);
                }
            }
            Answer::Step(Step::Done(ok)) => {
                if let Some(p) = c.pairing.take() {
                    if !ok {
                        self.say(tr("Could not connect"), &p.name);
                    }
                }
                self.set_field(None);
                self.after(Tick::Rescan, 0);
            }
            Answer::Step(s) => {
                if let Some(p) = &mut c.pairing {
                    p.step = Some(s);
                }
            }
            Answer::Screens(s) => c.screens = Some(s),
            Answer::Rests(r) => c.rests = Some(r),
            Answer::Startup(s) => c.startup = Some(s),
            Answer::Programs(p) => c.programs = Some(p),
            Answer::Desk(d) => c.desk = Some(d),
            Answer::Zones(z) => c.zones = Some(z),
            Answer::Pointer(p) => c.pointer = Some(p),
            Answer::Snap(s, by) => (c.snap, c.snapper) = (Some(s), by),
            Answer::Access(a) => c.access = Some(a),
            Answer::Machine(m) => c.machine = Some(m),
            Answer::Trial(_) | Answer::Refused(_) | Answer::Snapper(_) => {}
        }
        self.dirty |= topic::VIEW;
    }
    fn trial_event(&mut self, e: displays::Event) {
        self.dirty |= topic::VIEW;
        match e {
            displays::Event::Waiting => {
                if let Some(t) = &mut self.st.trial {
                    t.ends = Some(Instant::now() + smooth_core::screens::TRIAL);
                }
                self.after(Tick::Trial, 1000);
            }
            displays::Event::Over(end) => {
                self.st.trial = None;
                self.cancel(Tick::Trial);
                if let Some((title, body)) = outcome(end) {
                    self.say(title, body);
                }
                if self.control_page() == Some(Page::Display) {
                    self.read_control(Page::Display);
                }
            }
        }
    }
    /// Once a second, and only while there is something to confirm.
    pub fn trial_goes_on(&mut self) {
        if self.st.trial.as_ref().is_some_and(|t| t.left().is_some_and(|s| s > 0)) {
            self.dirty |= topic::VIEW;
            self.after(Tick::Trial, 1000);
        }
    }
}

fn in_turn(link: crate::jobs::Link, p: Page, ask: Ask) {
    let line = ask.line();
    if !line.join((p, ask)) {
        return;
    }
    thread("change settings", move || {
        line.serve(|(p, ask), waits| {
            if let Err(e) = ask.carry_out() {
                link.send(Msg::Control(p, Answer::Refused(e)));
            } else if let Ask::Snapper(by) = ask {
                link.send(Msg::Control(p, Answer::Snapper(by)));
            }
            // The last one on a page says how everything is now.
            if !waits(&|next| next.0 == p) {
                if let Some(a) = read(p, &[]) {
                    link.send(Msg::Control(p, a));
                }
            }
        });
    });
}

/// What to say at the end of a trial. Nothing when it went the way somebody chose, or nobody did.
fn outcome(end: End) -> Option<(&'static str, &'static str)> {
    match end {
        End::Kept | End::Restored | End::Theirs => None,
        End::Unsaved => Some((tr("That did not work"), tr("Windows could not save the change, so the screen is back as it was"))),
        End::Refused => Some((tr("Windows did not allow it"), tr("Display"))),
        End::Stuck => Some((tr("That did not work"), tr("Restart the computer to get the screen back as it was"))),
    }
}

/// Made up, for pictures of the pages.
pub fn demo() -> Control {
    let saved = |name: &str, fixed| os::net::Saved { name: name.into(), fixed };
    let found = |name: &str| bluetooth::Found { id: name.into(), name: name.into(), low: false };
    Control {
        search: Some(Search { found: vec![found("Speaker"), found("Travel mouse")], going: true, _run: None }),
        pairing: None,
        moving: None,
        zones: Some(Zones { now: "Romance Standard Time".into(), follows: true, ..zones::read() }),
        desk: Some(Desk {
            look: wallpaper::Look { path: wallpaper::choices(2).pop().unwrap_or_default(), around: Some((wallpaper::Fit::Fill, 0x1e1e2e)) },
            theme: Some(Theme { windows_dark: true, apps_dark: false, transparent: true }),
            lock: Some(r"C:\Pictures\Harbour.jpg".into()),
            changing: false,
        }),
        pointer: Some(Pointer {
            speed: Some(10),
            faster: Some(true),
            swapped: false,
            double: 500,
            lines: Some(3),
            chars: Some(3),
            rings: Some(false),
            hides: Some(true),
            delay: Some(1),
            rate: Some(31),
            pad: pointer::Pad::Here(pointer::Touchpad::demo()),
        }),
        snap: Some(snap::Snap::ALL.map(|s| (s, s != snap::Snap::Height)).into()),
        snapper: Some(Snapping::Shellite),
        access: Some(Access {
            filter: Some((1000, 0)),
            aids: access::Aid::ALL.map(|a| (a, a == access::Aid::Toggle, a != access::Aid::Filter)).into(),
            animations: Some(true),
            messages: Some(5),
            caret: Some(1),
            letters: Some(false),
        }),
        machine: Some(Machine {
            name: "HARBOUR".into(),
            model: "Example Book 14".into(),
            processor: "Example Core 9 Processor".into(),
            memory: (34_359_738_368, 33_500_000_000),
            arm: false,
            windows: "Windows 11 Pro".into(),
            version: "26H2".into(),
            build: "26300.10253".into(),
        }),
        programs: Some({
            let program = |name: &str, about: &str, app: Option<&str>| Program { name: name.into(), about: about.into(), app: app.map(String::from), remove: Remove::Entry(Default::default()) };
            vec![
                program("Archive tool 24.08 (x64)", "24.08 · Example Ltd. · 5.6 MB", None),
                program("Chat", "", Some("Chat")),
                program("Notes", "3.2.1 · Example Ltd.", Some("Notes")),
                program("Visual Studio Code", "1.99.3 · Microsoft Corporation · 402 MB", Some("Code")),
            ]
        }),
        startup: Some({
            use startup::State::*;
            let entry = |file, name: &str, program: &str, state, shared| startup::Entry { id: startup::Id { file, name: name.into() }, program: program.into(), state, shared };
            vec![
                entry(false, "Chat", r"C:\Program Files\Chat\chat.exe", On, false),
                entry(true, "Ideas.lnk", "", Parked, false),
                entry(false, "Old helper", r"C:\Program Files\Old helper\helper.exe", Off, false),
                entry(false, "Graphics card", r"C:\Program Files\Graphics\tray.exe", On, true),
                entry(false, "Printer", r"C:\Program Files\Printer\status.exe", Off, true),
            ]
        }),
        rests: Some(
            [(Rest::Screen, Source::Mains, 600), (Rest::Screen, Source::Battery, 300), (Rest::Sleep, Source::Mains, 0), (Rest::Sleep, Source::Battery, 900)]
                .map(|(rest, source, secs)| Wait { rest, source, secs, free: true })
                .into(),
        ),
        screens: Some({
            use displays::{Monitor, Target};
            use smooth_core::screens::{Mode, Turn};
            let modes = |w, h| [(w, h, 144), (w, h, 60), (w, h, 59), (1280, 720, 60)].map(|(w, h, hz)| Mode { w, h, hz }).to_vec();
            let extras = |scales: &[u32], hdr, profile: &str| Extras {
                scales: scales.into(),
                hdr,
                profile: profile.into(),
                profiles: vec![profile.into(), "sRGB Color Space Profile.icm".into()],
                ..Default::default()
            };
            let screen = |id: &str, monitor, name: &str, place: Place, hz, scale, turn, more| displays::Screen {
                id: id.into(),
                monitor,
                name: name.into(),
                modes: modes(place.w as u32, place.h as u32),
                place,
                hz,
                scale,
                turn,
                shared: false,
                more,
            };
            let all = vec![
                screen("1", 1, "", Place { x: 0, y: 0, w: 1920, h: 1200 }, 60, 125, Turn::Wide, extras(&[100, 125, 150], Some(true), "Built-in.icm")),
                screen("2", 2, "Desk 27", Place { x: 1920, y: -240, w: 1440, h: 2560 }, 144, 100, Turn::TallFlipped, extras(&[100, 125, 150, 175], None, "Desk 27.icm")),
            ];
            let monitors = ["", "Desk 27", "Projector"].into_iter().enumerate().map(|(i, name)| Monitor { target: Target::default(), name: name.into(), used: i < 2 }).collect();
            let night = Some(Night { on: true, plan: night::Plan::Hours((21, 30), (7, 0)), hours: ((21, 30), (7, 0)), sun: None });
            Screens { all, monitors, habits: vec![(Habit::Remember, true), (Habit::Minimise, true), (Habit::Ease, false)], night }
        }),
        net: Some(Connections {
            adapters: vec![os::net::Adapter {
                name: "Wi-Fi".into(),
                device: "Wireless adapter".into(),
                speed: 866_700_000,
                addresses: vec![[192, 0, 2, 24].into(), std::net::Ipv6Addr::new(0xfe80, 0, 0, 0, 0x1c2, 0x3ff, 0xfe4, 0x5a6).into()],
                gateways: vec![[192, 0, 2, 1].into()],
                dns: vec![[192, 0, 2, 1].into(), [198, 51, 100, 7].into()],
                mac: "00-00-5E-00-53-01".into(),
            }],
            saved: vec![saved("Lighthouse", false), saved("Harbour Guest", false), saved("Office", true)],
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::removal::Entry;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    #[test]
    fn reopening_snap_uses_the_same_queue_as_changing_the_mode() {
        let change = Ask::Snapper(Snapping::Shellite);
        let open = queued_read(Page::Snap).unwrap();
        assert!(matches!(open, Ask::ReadSnap));
        assert!(std::ptr::eq(change.line(), open.line()));
        assert!(open.carry_out().is_ok());
        assert!(queued_read(Page::Apps).is_none());
    }

    #[test]
    fn waiting_for_the_lock_picture_only_holds_up_the_next_lock_picture() {
        let lock = Ask::Lock { path: Some("first.jpg".into()), confirmed: false }.line();
        let next = Ask::Lock { path: Some("second.jpg".into()), confirmed: true }.line();
        let pointer = Ask::Pointer(pointer::Change::Speed(5)).line();
        let access = Ask::Access(access::Change::Animations(false)).line();
        assert!(std::ptr::eq(lock, next));
        assert!(!std::ptr::eq(lock, pointer));
        assert!(!std::ptr::eq(lock, access));
    }

    #[test]
    fn changes_wait_for_each_other() {
        let (line, busy) = (Line::new(), AtomicBool::new(false));
        // A block of Windows with sixty switches: read whole, changed in one place, written whole.
        let block = Mutex::new([false; 60]);
        let last = Mutex::new(vec![]);
        std::thread::scope(|s| {
            for i in 0..60usize {
                let join = || {
                    if line.join((i % 3, i)) {
                        s.spawn(|| {
                            line.serve(|(page, i), waits| {
                                assert!(!busy.swap(true, SeqCst), "one at a time");
                                let mut all = *block.lock().unwrap();
                                std::thread::sleep(Duration::from_micros(300));
                                all[i] = true;
                                *block.lock().unwrap() = all;
                                if !waits(&|next: &(usize, usize)| next.0 == page) {
                                    last.lock().unwrap().push((page, i));
                                }
                                busy.store(false, SeqCst);
                            })
                        });
                    }
                };
                join();
            }
        });
        assert!(block.lock().unwrap().iter().all(|on| *on), "none is lost");
        // Every page is read after its last change, which was asked for last.
        let last = last.into_inner().unwrap();
        assert!([57, 58, 59].iter().all(|i| last.iter().rev().find(|l| l.0 == i % 3) == Some(&(i % 3, *i))), "{last:?}");
        assert!(line.join((0, 0)), "and the next one starts anew");
    }

    /// Only reads. Run it alone and in release: `cargo test --release -p smooth-shell how_long -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn how_long_reading_takes() {
        thread("measure", || {}); // The first thread pays for more than itself.
        let apps = os::apps::installed();
        for p in Page::WINDOWS {
            let mut v: Vec<f64> = (0..9)
                .map(|_| {
                    let t = Instant::now();
                    let _ = read(p, &apps);
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            v.sort_by(f64::total_cmp);
            println!("{p:?}: median {:.1} ms, longest {:.1} ms", v[4], v[8]);
        }
    }

    #[test]
    fn a_screen_is_dragged_to_an_exact_place() {
        let all = demo().screens.unwrap().all;
        let mut m = Moving::new(&all, "2", 72.0, (500.0, 100.0)).unwrap();
        // A twentieth of its size. Not moved, or hardly: nothing to ask.
        assert!(!m.to(&all, 503.0, 101.0) && m.end(&all).is_none());
        // Over to the left, a little crooked: the height stays.
        assert!(m.to(&all, 320.0, 104.0));
        assert_eq!(m.end(&all), Some(Ask::Screen(displays::Change::At("2".into(), -1440, -240))));
        // The others do not move meanwhile.
        assert_eq!(m.places[0], all[0].place);
        assert!(m.to(&all, 500.0, 130.0));
        assert_eq!(m.end(&all), Some(Ask::Screen(displays::Change::At("2".into(), 1920, 360))));
        // It may be unplugged on the way.
        assert!(!m.to(&all[..1], 0.0, 0.0) && m.end(&all[..1]).is_none());
        assert!(Moving::new(&all, "3", 72.0, (0.0, 0.0)).is_none());
    }
    /// The map under a pretended pointer, on a desktop nobody sees. The screens are made up, and none is changed.
    #[test]
    #[ignore = "needs SMOOTH_HOME to be an empty folder, SMOOTH_TEST, and to run alone"]
    fn the_map_on_a_private_desktop() {
        use crate::app::Run;
        use crate::overlay::Slot;
        use crate::state::Field;
        use crate::win::{Button, Ev};
        use smooth_core::edit::TextBox;
        use windows::core::*;
        use windows::Win32::Foundation::GENERIC_ALL;
        use windows::Win32::System::StationsAndDesktops::*;
        use windows::Win32::System::WinRT::*;
        use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;

        let home = std::path::PathBuf::from(std::env::var_os("SMOOTH_HOME").expect("SMOOTH_HOME"));
        assert!(!home.join("config.toml").exists(), "somebody lives there");
        assert!(os::desktop::testing(), "the real screens would change");
        let mut cfg = smooth_core::config::Config::default();
        (cfg.general.welcomed, cfg.general.updates, cfg.home.notifications, cfg.feeds.clipboard) = (true, false, false, false);
        cfg.save(&home.join("config.toml")).unwrap();
        let run = || unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteMap-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
            let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
            let _queue = CreateDispatcherQueueController(options).unwrap();
            let mut a = Shell::new(Run { trial: true, hands_off: true, screens: 1 }).unwrap();
            a.settle_now();
            a.open(What::Settings(Page::Display), None, None);
            let t = Instant::now();
            while a.st.control.screens.is_none() && t.elapsed() < Duration::from_secs(5) {
                a.hear_now();
            }
            assert!(a.st.control.screens.is_some(), "the page was never read");
            let made_up = |a: &mut Shell| {
                a.st.control.screens = demo().screens;
                a.dirty |= topic::VIEW;
                a.settle_now();
            };
            made_up(&mut a);
            let s = &a.screens[0];
            let (h, scale, m) = (s.input, s.scale, (s.m.x, s.m.y));
            let sheet = s.surface(Slot::Sheet).unwrap();
            // Look for the second screen the way a pointer finds it.
            let (mut found, r) = (None, sheet.rect);
            'all: for y in (r.y as i32..r.bottom() as i32).step_by(6) {
                for x in (r.x as i32..r.right() as i32).step_by(6) {
                    if let Some((Slot::Sheet, Some(p))) = s.hit(&a.st, x as f32, y as f32) {
                        if s.spot(Slot::Sheet, p).is_some_and(|(s, _)| s.drag.as_deref() == Some("2")) {
                            found = s.spot(Slot::Sheet, p).map(|x| x.1);
                            break 'all;
                        }
                    }
                }
            }
            let q = found.expect("the second screen is on the map");
            let px = |x: f32, y: f32| ((x * scale) as i32 + m.0, (y * scale) as i32 + m.1);
            let (x, y) = (q.cx(), q.cy());
            let go = |a: &mut Shell, dx: f32, dy: f32| {
                let (sx, sy) = px(x + dx, y + dy);
                a.input(Ev::Move(h, sx, sy));
                a.settle_now();
            };
            let press = |a: &mut Shell| {
                let (sx, sy) = px(x, y);
                a.input(Ev::Press(h, Button::Left, sx, sy));
            };
            let place = |a: &Shell| a.st.control.moving.as_ref().map(|m| (m.places[1].x, m.places[1].y));
            let left = -(q.w + 1920.0 * q.w / 1440.0);
            // To the other side: the height stays. Esc puts it back.
            press(&mut a);
            go(&mut a, 2.0, 0.0);
            assert_eq!(place(&a), None, "that was hardly a move");
            go(&mut a, left, 3.0);
            assert_eq!(place(&a), Some((-1440, -240)));
            a.input(Ev::Key(VK_ESCAPE.0));
            a.settle_now();
            assert!(place(&a).is_none() && a.st.trial.is_none() && a.panel() == Some(&What::Settings(Page::Display)));
            // Let go there: a trial begins. Here it ends at once, since checks never reach the screens.
            press(&mut a);
            go(&mut a, left, 0.0);
            let (sx, sy) = px(x + left, y);
            a.input(Ev::Release(h, Button::Left, sx, sy));
            assert!(a.st.trial.is_some() && place(&a).is_none());
            let over = |a: &mut Shell| {
                let t = Instant::now();
                while a.st.trial.is_some() && t.elapsed() < Duration::from_secs(5) {
                    a.hear_now();
                }
                assert!(a.st.trial.is_none());
            };
            over(&mut a);
            // The same with the keyboard. What is no place asks nothing.
            made_up(&mut a);
            for (typed, asks) in [("somewhere", false), ("-1440, 197", true)] {
                a.st.drafts.insert(Field::Place(2), TextBox::new(typed));
                a.submit(Field::Place(2));
                assert_eq!((a.st.trial.is_some(), a.st.draft(Field::Place(2)).is_empty()), (asks, asks));
            }
            over(&mut a);
            a.close(true);
            assert!(a.st.control.screens.is_none(), "nothing stays behind");
            // Windows says that the scale has changed. The settings stay open where they were, and nothing else does.
            for (what, stays) in [(What::Settings(Page::Display), true), (What::Settings(Page::General), true), (What::Start, false)] {
                a.close(true);
                a.settle_now();
                if stays {
                    a.screens[0].expect_sheet(40.0);
                }
                a.open(what.clone(), None, None);
                made_up(&mut a);
                let scrolled = a.screens[0].sheet_scrolled();
                assert_eq!(scrolled > 0.0, stays, "{what:?}");
                a.screens[0].m.scale += 0.5;
                a.rebuild();
                a.settle_now();
                assert_eq!((a.panel() == Some(&what), a.screens[0].sheet_scrolled()), (stays, scrolled), "{what:?}");
            }
            a.close(true);
        };
        std::thread::spawn(run).join().unwrap();
    }
    #[test]
    fn filter_keys_say_how_long_to_hold_a_key() {
        let mut now = demo();
        let ask = |on| Ask::Access(access::Change::Aid(access::Aid::Filter, on));
        assert!(ask(true).notes(&now) == ["Hold every key for 1s."]);
        now.access.as_mut().unwrap().filter = Some((500, 2000));
        assert!(ask(true).notes(&now) == ["Hold every key for 0.5s.", "The same key counts again after 2s."]);
        // Nothing to hold, nothing known, and switching it off.
        now.access.as_mut().unwrap().filter = Some((0, 0));
        assert!(ask(true).notes(&now).is_empty());
        now.access.as_mut().unwrap().filter = None;
        assert!(ask(true).notes(&now).is_empty());
        now.access.as_mut().unwrap().filter = Some((1000, 0));
        assert!(ask(false).notes(&now).is_empty());
    }
    #[test]
    fn a_trial_that_goes_wrong_is_explained() {
        assert_eq!((outcome(End::Kept), outcome(End::Restored)), (None, None));
        let said = [End::Unsaved, End::Refused, End::Stuck].map(|e| outcome(e).unwrap());
        assert!(said[0] != said[1] && said[0] != said[2] && said[1] != said[2]);
        assert!(said.iter().all(|(a, b)| smooth_core::i18n::known(a) && smooth_core::i18n::known(b)));
    }
    #[test]
    fn every_program_is_listed_once() {
        let listed = |key: &str, name: &str, command: &str| Listed { entry: Entry { key: key.into(), name: name.into(), command: command.into(), ..Default::default() }, ..Default::default() };
        let app = |id: &str, remove| App { id: id.into(), name: id.into(), remove, ..Default::default() };
        let notes = listed("0notes", "Notes", "n.exe");
        let apps = [
            app("Notes help", Remove::Entry(notes.entry.clone())),
            app("Notes", Remove::Entry(notes.entry.clone())),
            app("Clock", Remove::No),
            app("Mail", Remove::Package("mail_1".into())),
            app("Calendar", Remove::Package("mail_1".into())),
            app("Éire", Remove::Steam("7".into())),
            app("Unknown", Remove::List),
        ];
        let list = [
            Listed { version: "2".into(), size: 1 << 20, ..notes.clone() },
            listed("2again", "Notes", "n.exe"),
            listed("0Steam App 7", "Eire", "steam"),
            listed("0Steam App 8", "Old game", "steam"),
            listed("1a", "Zip", "z.exe"),
        ];
        let all = programs(&apps, list.into());
        assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Éire", "Mail", "Notes", "Old game", "Zip"]);
        assert_eq!((all[2].app.as_deref(), all[4].app.as_deref()), (Some("Notes"), None));
        assert!(all[2].about.starts_with("2 · "));
        assert!(all[0].matches(" eir") && all[0].matches("") && !all[0].matches("mail"));
    }
}
