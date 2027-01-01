//! What the pages that stand in for Windows settings know, and what they can change. Everything is read on a thread
//! when such a page opens, and dropped when it closes.
use crate::app::{App as Shell, Tick};
use crate::jobs::Msg;
use crate::state::{Page, What};
use crate::views::topic;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::screens::End;
use smooth_platform as os;
use smooth_platform::apps::{App, Listed};
use smooth_platform::bluetooth::{self, Step};
use smooth_platform::displays;
use smooth_platform::power::{Rest, Source, Wait};
use smooth_platform::startup;
use smooth_platform::util::thread;
use smooth_platform::wallpaper;
use smooth_platform::zones::{self, Zones};
use std::time::{Duration, Instant};
use windows::core::GUID;

/// `None`: not read yet.
#[derive(Default)]
pub struct Control {
    pub net: Option<Connections>,
    pub search: Option<Search>,
    pub pairing: Option<Pairing>,
    pub screens: Option<Vec<displays::Screen>>,
    pub rests: Option<Vec<Wait>>,
    pub startup: Option<Vec<startup::Entry>>,
    pub programs: Option<Vec<Program>>,
    pub desk: Option<wallpaper::Look>,
    pub zones: Option<Zones>,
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
    /// A time zone, and whether the clock follows its summer time.
    Zone(String, bool),
}
impl Ask {
    /// What to ask before doing it, and what the button says.
    pub fn question(&self) -> (String, &'static str) {
        match self {
            Ask::Forget(name) => (tr("Forget {}?").replace("{}", name), tr("Forget")),
            Ask::Uninstall(p) => (tr("Uninstall {}?").replace("{}", &p.name), tr("Uninstall")),
            Ask::Unpair(name, _) => (tr("Remove {}?").replace("{}", name), tr("Remove")),
            // These are not asked about.
            _ => Default::default(),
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
            // No choice is no refusal.
            Ask::Browse => crate::pick::file(crate::pick::PICTURES).is_none_or(|p| wallpaper::set(&p)).then_some(()).ok_or_else(|| tr("Wallpaper").into()),
            Ask::Fit(f) => wallpaper::set_fit(*f).then_some(()).ok_or_else(|| tr("Wallpaper").into()),
            Ask::Colour(c) => wallpaper::set_colour(*c).then_some(()).ok_or_else(|| tr("Wallpaper").into()),
            Ask::Zone(key, follows) => zones::set(key, *follows).then_some(()).ok_or_else(|| tr("Time zone").into()),
            // Done where the answers arrive.
            Ask::Search | Ask::Pair(..) | Ask::Answer(_) | Ask::Screen(_) | Ask::Keep(_) | Ask::Uninstall(_) => Ok(()),
        }
    }
}

pub enum Answer {
    Connections(Connections),
    /// Bluetooth devices changed.
    Devices,
    Found(Vec<bluetooth::Found>, bool),
    Step(Step),
    Screens(Vec<displays::Screen>),
    Trial(displays::Event),
    Rests(Vec<Wait>),
    Startup(Vec<startup::Entry>),
    Programs(Vec<Program>),
    Desk(wallpaper::Look),
    Zones(Zones),
    /// Windows refused, and what.
    Refused(String),
}

/// Not on the thread of the interface. `apps`: what is in the Start menu, for the page that wants it.
fn read(p: Page, apps: &[App]) -> Option<Answer> {
    Some(match p {
        Page::Network => Answer::Connections(Connections { adapters: os::net::adapters(), saved: os::net::saved() }),
        Page::Bluetooth => Answer::Devices,
        Page::Display => Answer::Screens(displays::all()),
        Page::Power => Answer::Rests(os::power::rests()),
        Page::Startup => Answer::Startup(startup::all()),
        Page::Wallpaper => Answer::Desk(wallpaper::look()),
        Page::Time => Answer::Zones(zones::read()),
        Page::Apps => Answer::Programs(programs(apps, os::apps::all_listed())),
        _ => return None,
    })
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
            Ask::Browse => self.close(false),
            Ask::Screen(change) => {
                if self.st.trial.is_none() {
                    let run = displays::try_out(change.clone(), self.link.post(|e| Msg::Control(Page::Display, Answer::Trial(e))));
                    self.st.trial = Some(Trial { ends: None, run });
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
        thread("change settings", move || {
            if let Err(e) = ask.carry_out() {
                link.send(Msg::Control(p, Answer::Refused(e)));
            }
            if let Some(a) = read(p, &[]) {
                link.send(Msg::Control(p, a));
            }
        });
    }
    pub fn control_answer(&mut self, p: Page, a: Answer) {
        if let Answer::Refused(what) = &a {
            return self.say(tr("Windows did not allow it"), what);
        }
        if let Answer::Trial(e) = a {
            return self.trial_event(e);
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
            Answer::Trial(_) | Answer::Refused(_) => {}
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

/// What to say at the end of a trial. Nothing when it went the way somebody chose, or nobody did.
fn outcome(end: End) -> Option<(&'static str, &'static str)> {
    match end {
        End::Kept | End::Restored => None,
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
        zones: Some(Zones { now: "Romance Standard Time".into(), follows: true, ..zones::read() }),
        desk: Some(wallpaper::Look { path: wallpaper::choices(2).pop().unwrap_or_default(), around: Some((wallpaper::Fit::Fill, 0x1e1e2e)) }),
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
            use smooth_core::screens::{Mode, Place};
            let modes = |w, h| [(w, h, 144), (w, h, 60), (w, h, 59), (1280, 720, 60)].map(|(w, h, hz)| Mode { w, h, hz }).to_vec();
            let screen = |id: &str, monitor, name: &str, place: Place, hz, scale| displays::Screen {
                id: id.into(),
                monitor,
                name: name.into(),
                modes: modes(place.w as u32, place.h as u32),
                place,
                hz,
                scale,
                special: false,
            };
            vec![screen("1", 1, "", Place { x: 0, y: 0, w: 1920, h: 1200 }, 60, 125), screen("2", 2, "Desk 27", Place { x: 1920, y: -240, w: 2560, h: 1440 }, 144, 100)]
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
