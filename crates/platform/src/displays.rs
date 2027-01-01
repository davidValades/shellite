//! The screens as Windows has them set up, and changing that for a trial.
pub mod badge;
pub mod extras;

use crate::util::{data_dir, text, thread};
use crate::Post;
use smooth_core::screens::{self, Back, End, Mode, Place, Side, Turn};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, GetProcessId};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Screen {
    /// `\\.\DISPLAY1`
    pub id: String,
    /// The handle of the monitor, as the brightness knows it.
    pub monitor: isize,
    /// What is written on the monitor; empty for one that is built in.
    pub name: String,
    pub place: Place,
    pub hz: u32,
    /// How much larger everything is drawn, in hundredths.
    pub scale: u32,
    pub modes: Vec<Mode>,
    pub turn: Turn,
    /// Several monitors show the same.
    pub shared: bool,
    pub more: extras::Extras,
}
impl Screen {
    pub fn main(&self) -> bool {
        (self.place.x, self.place.y) == (0, 0)
    }
}
/// A monitor on its connector, for as long as the computer runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    adapter: (u32, i32),
    id: u32,
}
impl Target {
    fn of(p: &DISPLAYCONFIG_PATH_INFO) -> Target {
        let t = &p.targetInfo;
        Target { adapter: (t.adapterId.LowPart, t.adapterId.HighPart), id: t.id }
    }
    fn luid(&self) -> LUID {
        LUID { LowPart: self.adapter.0, HighPart: self.adapter.1 }
    }
}
/// A monitor that is connected.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Monitor {
    pub target: Target,
    pub name: String,
    /// It shows something.
    pub used: bool,
}
/// One thing to change, by the id of the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Size(String, u32, u32),
    Rate(String, u32),
    Turn(String, Turn),
    Move(String, Side),
    /// To this place, or as near to it as it can be.
    At(String, i32, i32),
    Main(String),
    /// Every monitor shows something of its own.
    Extend,
    /// Every monitor shows the same as the main one.
    Duplicate,
    /// The others go dark.
    Only(Target),
    /// The brighter and wider colours of a monitor.
    Hdr(Target, bool),
}
impl Change {
    fn id(&self) -> &str {
        match self {
            Change::Size(id, ..) | Change::Rate(id, _) | Change::Turn(id, _) | Change::Move(id, _) | Change::At(id, ..) | Change::Main(id) => id,
            Change::Extend | Change::Duplicate | Change::Only(_) | Change::Hdr(..) => "",
        }
    }
}
fn rotation(t: Turn) -> DISPLAYCONFIG_ROTATION {
    match t {
        Turn::Wide => DISPLAYCONFIG_ROTATION_IDENTITY,
        Turn::Tall => DISPLAYCONFIG_ROTATION_ROTATE90,
        Turn::WideFlipped => DISPLAYCONFIG_ROTATION_ROTATE180,
        Turn::TallFlipped => DISPLAYCONFIG_ROTATION_ROTATE270,
    }
}
fn turn(p: &DISPLAYCONFIG_PATH_INFO) -> Turn {
    Turn::ALL.into_iter().find(|t| rotation(*t) == p.targetInfo.rotation).unwrap_or_default()
}

#[derive(Clone)]
struct Setup {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
}
fn query() -> Option<Setup> {
    ask(QDC_ONLY_ACTIVE_PATHS)
}
fn ask(which: QUERY_DISPLAY_CONFIG_FLAGS) -> Option<Setup> {
    for _ in 0..4 {
        let (mut np, mut nm) = (0, 0);
        unsafe {
            GetDisplayConfigBufferSizes(which, &mut np, &mut nm).ok().ok()?;
            let mut s = Setup { paths: vec![Default::default(); np as usize], modes: vec![Default::default(); nm as usize] };
            match QueryDisplayConfig(which, &mut np, s.paths.as_mut_ptr(), &mut nm, s.modes.as_mut_ptr(), None) {
                ERROR_SUCCESS => {
                    s.paths.truncate(np as usize);
                    s.modes.truncate(nm as usize);
                    return Some(s);
                }
                // A screen came in between.
                ERROR_INSUFFICIENT_BUFFER => {}
                _ => return None,
            }
        }
    }
    None
}
fn header<T>(kind: DISPLAYCONFIG_DEVICE_INFO_TYPE, adapter: LUID, id: u32) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: kind, size: size_of::<T>() as u32, adapterId: adapter, id }
}
/// `\\.\DISPLAY1`
fn source_name(p: &DISPLAYCONFIG_PATH_INFO) -> String {
    let mut n = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, p.sourceInfo.adapterId, p.sourceInfo.id),
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo(&mut n.header) } == 0 {
        text(&n.viewGdiDeviceName)
    } else {
        String::new()
    }
}
fn names(t: Target) -> Option<DISPLAYCONFIG_TARGET_DEVICE_NAME> {
    let mut n = DISPLAYCONFIG_TARGET_DEVICE_NAME { header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, t.luid(), t.id), ..Default::default() };
    (unsafe { DisplayConfigGetDeviceInfo(&mut n.header) } == 0).then_some(n)
}
fn target_name(p: &DISPLAYCONFIG_PATH_INFO) -> String {
    names(Target::of(p)).map_or(String::new(), |n| text(&n.monitorFriendlyDeviceName))
}
/// What Windows calls this very monitor at this very plug, also after a restart.
fn device(t: Target) -> Option<String> {
    names(t).map(|n| text(&n.monitorDevicePath)).filter(|p| !p.is_empty())
}
/// The monitors that show something.
#[derive(Clone, Default)]
struct Here {
    all: Vec<(String, Target)>,
    /// Windows would not say what another one is called. So whoever is not in the list may still be there.
    unsure: bool,
}
impl Here {
    /// `name`: nothing if Windows does not say.
    fn of(targets: impl Iterator<Item = Target>, name: impl Fn(Target) -> Option<String>) -> Here {
        let mut h = Here::default();
        for t in targets {
            match name(t) {
                Some(n) => h.all.push((n, t)),
                None => h.unsure = true,
            }
        }
        h
    }
    fn find(&self, monitor: &str) -> Option<Target> {
        self.all.iter().find(|h| h.0 == monitor).map(|h| h.1)
    }
}
fn here() -> Option<Here> {
    query().map(|s| Here::of(s.paths.iter().map(Target::of), |t| names(t).map(|n| text(&n.monitorDevicePath))))
}
fn modes(id: &str) -> Vec<Mode> {
    let id = HSTRING::from(id);
    let mut out = vec![];
    for i in 0.. {
        let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !unsafe { EnumDisplaySettingsExW(&id, ENUM_DISPLAY_SETTINGS_MODE(i), &mut m, Default::default()) }.as_bool() {
            break;
        }
        // Interlaced ones flicker.
        let interlaced = unsafe { m.Anonymous2.dmDisplayFlags } & 2 != 0;
        let x = Mode { w: m.dmPelsWidth, h: m.dmPelsHeight, hz: m.dmDisplayFrequency };
        if m.dmBitsPerPel == 32 && !interlaced && !out.contains(&x) {
            out.push(x);
        }
    }
    out
}

/// What Windows calls the source of a screen that stands upright lies on its side.
fn turned(p: &DISPLAYCONFIG_PATH_INFO, (w, h): (i32, i32)) -> (i32, i32) {
    if turn(p).upright() {
        (h, w)
    } else {
        (w, h)
    }
}

impl Setup {
    /// Which entry of the list of modes a path shows.
    fn source(&self, p: &DISPLAYCONFIG_PATH_INFO) -> Option<usize> {
        let i = unsafe { p.sourceInfo.Anonymous.modeInfoIdx } as usize;
        self.modes.get(i).filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE).map(|_| i)
    }
    /// The paths with a picture of their own. Others show the same as one of them.
    fn own(&self) -> Vec<usize> {
        (0..self.paths.len()).filter(|i| self.first(*i) == *i).collect()
    }
    /// The first path that shows the same as this one.
    fn first(&self, i: usize) -> usize {
        let of = |p: &DISPLAYCONFIG_PATH_INFO| (p.sourceInfo.adapterId.LowPart, p.sourceInfo.adapterId.HighPart, p.sourceInfo.id);
        self.paths.iter().position(|p| of(p) == of(&self.paths[i])).unwrap_or(i)
    }
    /// Where the screens lie, in the order of `own`.
    fn places(&self) -> Option<Vec<Place>> {
        let place = |p| {
            let m = unsafe { self.modes[self.source(p)?].Anonymous.sourceMode };
            let (w, h) = turned(p, (m.width as i32, m.height as i32));
            Some(Place { x: m.position.x, y: m.position.y, w, h })
        };
        self.own().into_iter().map(|i| place(&self.paths[i])).collect()
    }
    /// Whether several monitors show this picture.
    fn shared(&self, i: usize) -> bool {
        (0..self.paths.len()).any(|k| k != i && self.first(k) == self.first(i))
    }
    /// The same screens elsewhere. `fresh`: a screen that gets another size or rate; without a rate Windows picks one.
    /// It works out the signal anew from that, so the old signal has to go from the list.
    fn with(&self, places: &[Place], fresh: Option<(usize, Option<u32>)>) -> Option<Setup> {
        let mut new = Setup { paths: self.paths.clone(), modes: vec![] };
        let own = self.own();
        for i in 0..new.paths.len() {
            let first = self.first(i);
            let k = own.iter().position(|o| *o == first)?;
            let source = if first == i {
                let mut source = self.modes[self.source(&self.paths[i])?];
                let at = places[k];
                let old = unsafe { source.Anonymous.sourceMode };
                let (w, h) = turned(&self.paths[i], (at.w, at.h));
                source.Anonymous.sourceMode = DISPLAYCONFIG_SOURCE_MODE { width: w as u32, height: h as u32, position: POINTL { x: at.x, y: at.y }, ..old };
                new.modes.push(source);
                new.modes.len() as u32 - 1
            } else {
                unsafe { new.paths[first].sourceInfo.Anonymous.modeInfoIdx }
            };
            let p = &mut new.paths[i];
            p.sourceInfo.Anonymous.modeInfoIdx = source;
            let target = unsafe { p.targetInfo.Anonymous.modeInfoIdx } as usize;
            match (fresh.filter(|f| f.0 == k), self.modes.get(target)) {
                (None, Some(t)) => {
                    p.targetInfo.Anonymous.modeInfoIdx = new.modes.len() as u32;
                    new.modes.push(*t);
                }
                (rate, _) => {
                    p.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
                    if let Some((_, hz)) = rate {
                        signal(p, hz);
                    }
                }
            }
        }
        Some(new)
    }
    /// `names`: the ids of the screens in the order of `own`. `modes`: what the screen in question can show.
    fn changed(&self, names: &[String], modes: &[Mode], c: &Change) -> Option<Setup> {
        let i = names.iter().position(|n| n == c.id())?;
        let all = self.places()?;
        let path = self.own()[i];
        let shared = self.shared(path);
        let r = self.paths[path].targetInfo.refreshRate;
        let now = screens::among(&screens::rates(modes, (all[i].w as u32, all[i].h as u32)), screens::listed(r.Numerator, r.Denominator));
        match c {
            // Monitors that show the same may have no rate in common.
            Change::Rate(..) if shared => None,
            Change::Size(_, w, h) => self.with(&screens::resized(&all, i, *w as i32, *h as i32), Some((i, (!shared).then_some(screens::rate_for(modes, (*w, *h), now)?)))),
            Change::Rate(_, hz) => {
                let size = (all[i].w as u32, all[i].h as u32);
                modes.contains(&Mode { w: size.0, h: size.1, hz: *hz }).then(|| self.with(&all, Some((i, Some(*hz)))))?
            }
            Change::Turn(_, t) => {
                let mut s = self.clone();
                for k in (0..s.paths.len()).filter(|k| self.first(*k) == path) {
                    s.paths[k].targetInfo.rotation = rotation(*t);
                }
                let (w, h) = if turn(&self.paths[path]).upright() == t.upright() { (all[i].w, all[i].h) } else { (all[i].h, all[i].w) };
                s.with(&screens::resized(&all, i, w, h), None)
            }
            Change::Move(_, s) => self.with(&screens::beside(&all, i, *s), None),
            Change::At(_, x, y) => self.with(&screens::normal(&all, &screens::dropped(&all, i, (*x, *y), (0, 0))), None),
            Change::Main(_) => self.with(&screens::with_main(&all, i), None),
            Change::Extend | Change::Duplicate | Change::Only(_) | Change::Hdr(..) => None,
        }
    }
    /// Other monitors in use than now. `every`: all paths there could be, as Windows lists them.
    fn shown(&self, every: &[DISPLAYCONFIG_PATH_INFO], c: &Change) -> Option<Setup> {
        let source = |p: &DISPLAYCONFIG_PATH_INFO| (p.sourceInfo.adapterId.LowPart, p.sourceInfo.adapterId.HighPart, p.sourceInfo.id);
        let own = self.own();
        let main = self.places()?.iter().position(|p| (p.x, p.y) == (0, 0)).unwrap_or(0);
        let main = self.paths[*own.get(main)?];
        // The one that is on already keeps its place and its signal.
        let now = |t: Target| self.paths.iter().find(|p| Target::of(p) == t);
        let mut targets: Vec<Target> = self.paths.iter().map(Target::of).collect();
        for p in every.iter().filter(|p| p.targetInfo.targetAvailable.as_bool()) {
            if !targets.contains(&Target::of(p)) {
                targets.push(Target::of(p));
            }
        }
        // The main one comes first, so that the others find its picture.
        targets.sort_by_key(|t| *t != Target::of(&main));
        let mut new = Setup { paths: vec![], modes: vec![] };
        if let Change::Only(t) = c {
            targets.retain(|x| x == t);
        }
        for t in targets {
            let twin = matches!(c, Change::Duplicate) && t != Target::of(&main);
            // Two monitors can have one picture only on the same graphics card.
            let taken: Vec<_> = new.paths.iter().map(source).collect();
            let free = |p: &&DISPLAYCONFIG_PATH_INFO| if twin { source(p) == source(&main) } else { !taken.contains(&source(p)) };
            let old = now(t).filter(free).filter(|_| !twin);
            let mut p = *old.or_else(|| every.iter().filter(|p| Target::of(p) == t).find(free))?;
            p.flags |= DISPLAYCONFIG_PATH_ACTIVE;
            let mut copy = |from: u32, kind| {
                let m = self.modes.get(from as usize).filter(|m| old.is_some() && m.infoType == kind)?;
                new.modes.push(*m);
                Some(new.modes.len() as u32 - 1)
            };
            let (s, g) = unsafe { (p.sourceInfo.Anonymous.modeInfoIdx, p.targetInfo.Anonymous.modeInfoIdx) };
            let s = copy(s, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE);
            let g = copy(g, DISPLAYCONFIG_MODE_INFO_TYPE_TARGET);
            if let (Some(s), Change::Only(_)) = (s, c) {
                new.modes[s as usize].Anonymous.sourceMode.position = POINTL::default();
            }
            let s = if twin { new.paths.iter().find(|q| source(q) == source(&p)).map(|q| unsafe { q.sourceInfo.Anonymous.modeInfoIdx }) } else { s };
            p.sourceInfo.Anonymous.modeInfoIdx = s.unwrap_or(DISPLAYCONFIG_PATH_MODE_IDX_INVALID);
            p.targetInfo.Anonymous.modeInfoIdx = g.unwrap_or(DISPLAYCONFIG_PATH_MODE_IDX_INVALID);
            if old.is_none() {
                // Windows picks what the monitor prefers.
                signal(&mut p, None);
                p.targetInfo.rotation = if twin { main.targetInfo.rotation } else { DISPLAYCONFIG_ROTATION_IDENTITY };
            }
            new.paths.push(p);
        }
        (!new.paths.is_empty()).then_some(new)
    }
    /// The ids of the screens in the order of `own`.
    fn names(&self) -> Vec<String> {
        self.own().into_iter().map(|i| source_name(&self.paths[i])).collect()
    }
    fn apply(&self, more: SET_DISPLAY_CONFIG_FLAGS) -> bool {
        self.try_apply(more).is_ok()
    }
    fn try_apply(&self, more: SET_DISPLAY_CONFIG_FLAGS) -> Result<(), WIN32_ERROR> {
        answer(unsafe { SetDisplayConfig(Some(&self.paths), Some(&self.modes), SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | more) })
    }
    /// What can be seen of it, to notice when somebody sets it up in another way.
    fn look(&self) -> Look {
        let shape = |p: &DISPLAYCONFIG_PATH_INFO| {
            let m = self.source(p).map(|i| unsafe { self.modes[i].Anonymous.sourceMode });
            let r = p.targetInfo.refreshRate;
            let t = Target::of(p);
            ((t.adapter, t.id), p.sourceInfo.id, p.targetInfo.rotation.0, m.map(|m| [m.position.x, m.position.y, m.width as i32, m.height as i32]), screens::listed(r.Numerator, r.Denominator))
        };
        let mut all: Look = self.paths.iter().map(shape).collect();
        all.sort_by_key(|s| (s.0, s.1));
        all
    }
}

/// Each monitor in use: whose picture it has, how it is turned, where and how large that is, and how often it comes.
type Look = Vec<(((u32, i32), u32), u32, i32, Option<[i32; 4]>, u32)>;
fn answer(code: i32) -> Result<(), WIN32_ERROR> {
    if code == 0 {
        Ok(())
    } else {
        Err(WIN32_ERROR(code as u32))
    }
}

/// The rate a monitor gets; without one Windows picks it. A rate without the order of the lines is an invalid parameter
/// to Windows, and so is an order without a rate.
fn signal(p: &mut DISPLAYCONFIG_PATH_INFO, hz: Option<u32>) {
    let (n, d) = hz.map_or((0, 0), screens::exact);
    p.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL { Numerator: n, Denominator: d };
    p.targetInfo.scanLineOrdering = if hz.is_some() { DISPLAYCONFIG_SCANLINE_ORDERING_PROGRESSIVE } else { DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED };
    p.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
}

/// Every monitor that is connected, also those that are switched off.
pub fn monitors() -> Vec<Monitor> {
    let mut out: Vec<Monitor> = vec![];
    let Some(s) = ask(QDC_ALL_PATHS) else { return out };
    for p in s.paths.iter().filter(|p| p.targetInfo.targetAvailable.as_bool()) {
        let (target, used) = (Target::of(p), p.flags & DISPLAYCONFIG_PATH_ACTIVE != 0);
        match out.iter_mut().find(|m| m.target == target) {
            Some(m) => m.used |= used,
            None => out.push(Monitor { target, name: target_name(p), used }),
        }
    }
    out.sort_by_key(|m| m.target.id);
    out
}
/// Have Windows look again at what is connected. Nothing else changes.
pub fn detect() -> bool {
    !cfg!(test) && !crate::desktop::testing() && query().is_some_and(|s| s.apply(SDC_FORCE_MODE_ENUMERATION))
}

/// The screens in use, the main one first. A few milliseconds each.
pub fn all() -> Vec<Screen> {
    let Some(s) = query() else { return vec![] };
    let Some(places) = s.places() else { return vec![] };
    let scales = crate::util::monitors();
    let profiles = extras::installed();
    let mut out: Vec<Screen> = vec![];
    for (i, place) in s.own().into_iter().zip(places) {
        let p = &s.paths[i];
        let id = source_name(p);
        let names: Vec<String> = (0..s.paths.len()).filter(|k| s.first(*k) == i).map(|k| target_name(&s.paths[k])).filter(|n| !n.is_empty()).collect();
        let r = p.targetInfo.refreshRate;
        let modes = modes(&id);
        out.push(Screen {
            name: names.join(" + "),
            place,
            turn: turn(p),
            more: extras::read(Target::of(p), p.sourceInfo.id, &profiles),
            hz: screens::among(&screens::rates(&modes, (place.w as u32, place.h as u32)), screens::listed(r.Numerator, r.Denominator)),
            monitor: scales.iter().find(|m| m.name == id).map_or(0, |m| m.id),
            scale: scales.iter().find(|m| m.name == id).map_or(100, |m| (m.scale * 100.0).round() as u32),
            modes,
            shared: s.shared(i),
            id,
        });
    }
    out.sort_by_key(|s| (!s.main(), s.place.x, s.place.y));
    out
}

/// Which process a trial belongs to. A number alone may be used again, also after the computer was restarted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pid: u32,
    began: u64,
}
impl Owner {
    /// Also of a process that has ended, as long as the handle is open.
    pub fn of(process: HANDLE) -> Option<Owner> {
        let pid = unsafe { GetProcessId(process) };
        Some(Owner { pid, began: crate::wins::started(process).filter(|_| pid != 0)? })
    }
}
/// The note that the screens are on trial. It says whose trial it is, so one of another session, or from before a
/// restart, belongs to nobody who ends now.
fn note() -> PathBuf {
    let mut session = 0;
    let _ = unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    data_dir().join(format!("display-trial-{session}.json"))
}
/// Whether a monitor had HDR on.
type Debt = (String, bool);
/// Windows keeps the brighter colours at once, so the note also says what to put back.
type Bright = Option<Debt>;
fn read_note(path: &Path) -> Option<(Owner, Bright, Option<Look>)> {
    let bytes = std::fs::read(path).ok()?;
    // The first note, also used by earlier versions, predates the change.
    let (pid, began, bright, seen) = serde_json::from_slice(&bytes).or_else(|_| serde_json::from_slice(&bytes).map(|(p, b, h)| (p, b, h, None))).ok()?;
    Some((Owner { pid, began }, bright, seen))
}
fn remember(path: &Path, seen: &Look) -> bool {
    let Some((o, bright, _)) = read_note(path) else { return false };
    smooth_core::store::save(path, &(o.pid, o.began, bright, seen)).is_ok() && read_note(path).is_some_and(|n| n.0 == o && n.2.as_ref() == Some(seen))
}
fn write_note(path: &Path, o: Owner, bright: &Bright) -> bool {
    smooth_core::store::save(path, &(o.pid, o.began, bright)).is_ok() && read_note(path).is_some_and(|n| n.0 == o && n.1 == *bright)
}
/// Windows remembers HDR for a monitor that is unplugged during its trial, and nobody can change that while it is away. So
/// it is noted down here until the monitor is back. The same goes for one that refuses again and again. No trial touches
/// what is written here about another monitor.
fn owed() -> PathBuf {
    data_dir().join("display-owed.json")
}
/// A debt, and which process has had its monitor in front of it since, without being able to put HDR back. Nobody knows what
/// the user has chosen after that process ended.
type Line = (String, bool, Option<(u32, u64)>);
fn read_owed(path: &Path) -> Vec<Line> {
    let Ok(b) = std::fs::read(path) else { return vec![] };
    // Earlier versions wrote down only the debt.
    let earlier = || serde_json::from_slice::<Vec<Debt>>(&b).map(|all| all.into_iter().map(|d| (d.0, d.1, None)).collect());
    serde_json::from_slice(&b).or_else(|_| earlier()).unwrap_or_default()
}
fn write_owed(path: &Path, all: &[Line]) -> bool {
    if all.is_empty() {
        remove_note(path);
        return !path.exists();
    }
    smooth_core::store::save(path, &all).is_ok() && read_owed(path) == all
}
/// What is there already is older, and so it is what the user had.
fn owe(path: &Path, debt: &Debt) -> bool {
    let mut all = read_owed(path);
    if all.iter().any(|d| d.0 == debt.0) {
        return true;
    }
    all.push((debt.0.clone(), debt.1, None));
    write_owed(path, &all)
}
/// The user has decided about this monitor anew.
fn forgive(path: &Path, monitor: &str) -> bool {
    let mut all = read_owed(path);
    let before = all.len();
    all.retain(|d| d.0 != monitor);
    all.len() == before || write_owed(path, &all)
}
type Switch<'a> = &'a dyn Fn(Target, bool) -> Result<(), WIN32_ERROR>;
/// HDR as it was, now or as soon as the monitor is back.
fn hdr_back(debt: &Debt, here: Option<Here>, owed: &Path, set: Switch) -> Result<(), WIN32_ERROR> {
    let here = here.ok_or(ERROR_GEN_FAILURE)?;
    match here.find(&debt.0) {
        Some(t) => set(t, debt.1),
        None if here.unsure => Err(ERROR_GEN_FAILURE),
        None if owe(owed, debt) => Ok(()),
        None => Err(ERROR_WRITE_FAULT),
    }
}
/// However often something happens, one thread looks after it, and looks again if it happened meanwhile.
struct Grouped(AtomicU8);
impl Grouped {
    const IDLE: u8 = 0;
    const BUSY: u8 = 1;
    const ASKED: u8 = 2;
    /// Whether the caller has to start the one who serves.
    fn ask(&self) -> bool {
        self.0.swap(Self::ASKED, SeqCst) == Self::IDLE
    }
    fn serve(&self, mut work: impl FnMut()) {
        loop {
            self.0.store(Self::BUSY, SeqCst);
            work();
            if self.0.compare_exchange(Self::BUSY, Self::IDLE, SeqCst, SeqCst).is_ok() {
                return;
            }
        }
    }
}
/// Screens may have come back. Costs a look for one file, unless one of them was unplugged while it tried HDR out.
pub fn returned() {
    static RETURNS: Grouped = Grouped(AtomicU8::new(Grouped::IDLE));
    if owes() && RETURNS.ask() {
        thread("screens", || RETURNS.serve(collect));
    }
}
/// Automatic checks leave the screens alone.
fn owes() -> bool {
    !cfg!(test) && !crate::desktop::testing() && owed().exists()
}
fn collect() {
    let attempt = || {
        // A trial that is going on is somebody else at it.
        let Some(_one) = claim(&note()).filter(|_| free()) else { return Back::Later };
        let Some(me) = Owner::of(unsafe { GetCurrentProcess() }) else { return Back::Refused };
        settle(&owed(), here(), me, &extras::hdr, &extras::set_hdr)
    };
    screens::take_back(attempt, || std::thread::sleep(AGAIN));
}
/// Those that are still away keep their line, and so do those that refuse. What the user has chosen in Windows since then
/// stays: whoever switched HDR back there needs nobody to do it again, now or later.
fn settle(path: &Path, here: Option<Here>, me: Owner, now: &dyn Fn(Target) -> Option<bool>, set: Switch) -> Back {
    let me = (me.pid, me.began);
    let Some(here) = here else { return Back::Refused };
    let (before, mut end) = (read_owed(path), Back::Done);
    let mut all = before.clone();
    all.retain_mut(|d| {
        let Some(t) = here.find(&d.0) else {
            if here.unsure && end == Back::Done {
                end = Back::Refused;
            }
            return true;
        };
        if now(t) == Some(d.1) || d.2.is_some_and(|who| who != me) {
            return false;
        }
        match set(t, d.1) {
            Ok(()) => return false,
            // Nobody can choose anything while the computer is locked.
            Err(ERROR_ACCESS_DENIED) => end = Back::Later,
            Err(_) => {
                d.2 = Some(me);
                if end == Back::Done {
                    end = Back::Refused;
                }
            }
        }
        true
    });
    if all == before || write_owed(path, &all) {
        end
    } else {
        Back::Refused
    }
}
fn remove_note(path: &Path) {
    // Whoever looks for viruses may hold it for a moment.
    for _ in 0..10 {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(50)),
            _ => return,
        }
    }
}
/// Write the note of another process, for automatic checks.
pub fn pretend(o: Owner) -> bool {
    crate::desktop::testing() && write_note(&note(), o, &None)
}
/// Only one at a time tries the screens out or puts them back. Windows lets go of it when a process ends, however that
/// happens. Without it nothing is changed.
fn claim(note: &Path) -> Option<File> {
    let file = File::options().create(true).truncate(false).write(true).open(note.with_extension("lock")).ok()?;
    let since = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(_) if since.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return None,
        }
    }
}
/// How long to wait before the screens are asked again. It runs only while they wait to be put back.
const AGAIN: Duration = Duration::from_secs(1);

/// Who puts the screens back, and what of Windows that needs.
trait Hands {
    /// Whether what the user sees is ours to change. While the computer is locked, or somebody asks for an
    /// administrator, Windows turns everybody else away.
    fn free(&self) -> bool;
    fn look(&self) -> Option<Look>;
    fn put_back(&mut self) -> Result<(), WIN32_ERROR>;
    /// What Windows has written down for the monitors that are there now.
    fn saved(&mut self) -> Result<(), WIN32_ERROR>;
}
fn monitors_of(l: &Look) -> Vec<((u32, i32), u32)> {
    l.iter().map(|s| s.0).collect()
}
/// One attempt. `seen`: how the last one left them. If the same monitors are set up differently since then, that is
/// somebody else's choice. Other monitors are nobody's: one was unplugged, or the driver started again and has given all of
/// them new numbers. What is written down is right then, also if somebody did choose to use other ones.
fn attempt(h: &mut impl Hands, seen: &mut Option<Look>) -> Back {
    if !h.free() {
        // The guard can arrive after the lock. Keep the first view it can read, even if nobody
        // has been allowed to try yet. A later choice must survive the unlock.
        if seen.is_none() {
            *seen = h.look();
        }
        return Back::Later;
    }
    let (mut others, now) = (false, h.look());
    if now.as_ref().is_some_and(|l| l.is_empty()) {
        // All of them sleep or are unplugged.
        return Back::Later;
    }
    if let (Some(was), Some(now)) = (&seen, now) {
        others = monitors_of(was) != monitors_of(&now);
        if *was != now && !others {
            return Back::Theirs;
        }
    }
    match if others { h.saved() } else { h.put_back() } {
        Ok(()) => Back::Done,
        Err(e) => {
            // That the monitors are other ones must not be forgotten: what was there before is not for them.
            if let Some(now) = h.look().filter(|_| !others) {
                *seen = Some(now);
            }
            if e == ERROR_ACCESS_DENIED {
                Back::Later
            } else {
                Back::Refused
            }
        }
    }
}
/// The desktop that takes the input is the one this thread belongs to.
fn free() -> bool {
    let name = |d: HDESK| {
        let (mut b, mut n) = ([0u16; 128], 0);
        unsafe { GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(b.as_mut_ptr() as _), size_of_val(&b) as u32, Some(&mut n)) }.is_ok().then(|| text(&b))
    };
    unsafe {
        let Ok(d) = OpenInputDesktop(Default::default(), false, DESKTOP_READOBJECTS) else { return false };
        let seen = name(d);
        let _ = CloseDesktop(d);
        seen.is_some() && seen == GetThreadDesktop(GetCurrentThreadId()).ok().and_then(name)
    }
}

/// The screens are still waiting to be put back.
pub struct Pending(std::thread::JoinHandle<()>);
impl Pending {
    /// Until that is settled. A process that ends sooner leaves them as they are.
    pub fn wait(self) {
        let _ = self.0.join();
    }
}
/// A process has ended. If it was trying out a setup of the screens, go back to the one Windows has written down: nobody
/// else is there to do it. Call it for every end, since only the note tells whether the trial was over.
///
/// That usually takes a moment. If the computer is locked it takes until it is not, and then this comes back first.
pub fn recover(ended: Option<Owner>, reason: &'static str, code: Option<u32>) -> Option<Pending> {
    let (ended, path) = (ended?, note());
    let found = read_note(&path).filter(|n| n.0 == ended);
    if found.is_none() && !owes() {
        return None;
    }
    let seen = found.and_then(|n| n.2);
    let (held, done) = channel::<()>();
    let go = move || {
        let _held = held;
        // Automatic checks leave the screens alone.
        let test = cfg!(test) || crate::desktop::testing();
        let mut w = Written { bright: None, seen, screens: false };
        let restore = |bright: &Bright| {
            w.bright = bright.clone();
            if test {
                Back::Done
            } else {
                w.again()
            }
        };
        if let Some(end) = recover_at(&path, &owed(), ended, restore, || std::thread::sleep(AGAIN)) {
            let what = match end {
                _ if test => "display-simulated",
                Back::Done => "display-restored",
                Back::Theirs => "display-left",
                _ => "display-failed",
            };
            crate::recovery::record(reason, what, code);
        }
        // What that process had given up on.
        if owes() {
            collect();
        }
    };
    let t = std::thread::Builder::new().name("screens".into()).spawn(go).ok()?;
    (done.recv_timeout(Duration::from_millis(2500)) == Err(RecvTimeoutError::Timeout)).then(|| {
        crate::recovery::record(reason, "display-waiting", code);
        Pending(t)
    })
}
/// `None`: that process was not trying anything, or somebody is at it already.
fn recover_at(path: &Path, owed: &Path, ended: Owner, mut restore: impl FnMut(&Bright) -> Back, pause: impl FnMut()) -> Option<Back> {
    let _one = claim(path)?;
    let (_, bright, _) = read_note(path).filter(|n| n.0 == ended)?;
    let end = screens::take_back(|| restore(&bright), pause);
    if matches!(end, Back::Done | Back::Theirs) {
        remove_note(path);
    } else {
        hand_over(path, owed, &bright);
    }
    Some(end)
}
/// Given up. Nobody reads the note of a process that ended long ago, and the next trial writes its own, so HDR moves to
/// where it is safe from both. A setup of the screens stays noted: see `clear`.
fn hand_over(path: &Path, owed: &Path, bright: &Bright) {
    if bright.as_ref().is_some_and(|d| owe(owed, d)) {
        remove_note(path);
    }
}
/// Before another trial: whether nothing is left of an earlier one of this process that could not be taken back. What was
/// then on trial would become what the next one goes back to, and a yes would write it down.
fn clear(path: &Path, owed: &Path, me: Owner, restore: impl FnOnce(&Bright, Option<Look>) -> Back) -> bool {
    let Some((_, bright, seen)) = read_note(path).filter(|n| n.0 == me) else { return true };
    if bright.is_some() {
        hand_over(path, owed, &bright);
    } else if matches!(restore(&bright, seen), Back::Done | Back::Theirs) {
        remove_note(path);
    }
    !path.exists()
}
/// Goes back to what Windows has written down.
struct Written {
    bright: Bright,
    seen: Option<Look>,
    /// The screens are back already.
    screens: bool,
}
impl Written {
    fn again(&mut self) -> Back {
        let mut seen = self.seen.take();
        let b = attempt(self, &mut seen);
        self.seen = seen;
        b
    }
}
impl Hands for Written {
    fn free(&self) -> bool {
        free()
    }
    fn look(&self) -> Option<Look> {
        self.bright.is_none().then(query).flatten().map(|s| s.look())
    }
    fn put_back(&mut self) -> Result<(), WIN32_ERROR> {
        let bright = &self.bright;
        both(&mut self.screens, written_down, || bright.as_ref().map_or(Ok(()), |d| hdr_back(d, here(), &owed(), &extras::set_hdr)))
    }
    fn saved(&mut self) -> Result<(), WIN32_ERROR> {
        self.put_back()
    }
}
/// The picture comes first. It is over when HDR is back as well, and until then the screens are not set up again.
fn both(done: &mut bool, screens: impl FnOnce() -> Result<(), WIN32_ERROR>, hdr: impl FnOnce() -> Result<(), WIN32_ERROR>) -> Result<(), WIN32_ERROR> {
    if !*done {
        screens()?;
        *done = true;
    }
    hdr()
}
fn written_down() -> Result<(), WIN32_ERROR> {
    answer(unsafe { SetDisplayConfig(None, None, SDC_APPLY | SDC_USE_DATABASE_CURRENT) })
}

struct Real {
    change: Change,
    /// What the brighter colours were like before.
    bright: Bright,
    seen: Option<Look>,
    /// Held from the note on.
    one: Option<File>,
}
/// Goes back to what was there before.
struct Earlier<'a>(&'a Change, &'a Bright, &'a Setup);
impl Hands for Earlier<'_> {
    fn free(&self) -> bool {
        free()
    }
    fn look(&self) -> Option<Look> {
        // Switching HDR may change the signal by itself. That is nobody's choice.
        self.1.is_none().then(query).flatten().map(|s| s.look())
    }
    fn put_back(&mut self) -> Result<(), WIN32_ERROR> {
        if let Some(d) = self.1 {
            return hdr_back(d, here(), &owed(), &extras::set_hdr);
        }
        // A screen may have been unplugged meanwhile. Then what Windows has written down for the rest is right.
        let more = if *self.0 == Change::Extend { SDC_SAVE_TO_DATABASE } else { Default::default() };
        self.2.try_apply(more).or_else(|e| written_down().map_err(|f| if e == ERROR_ACCESS_DENIED { e } else { f }))
    }
    fn saved(&mut self) -> Result<(), WIN32_ERROR> {
        written_down()
    }
}
impl screens::Stage for Real {
    type Before = Setup;
    fn before(&mut self) -> Option<Setup> {
        // Automatic checks never get as far as the screens.
        let real = !cfg!(test) && !crate::desktop::testing();
        // What the page knew may be old. Going back would then switch what nobody has changed.
        if let Change::Hdr(t, on) = self.change {
            self.bright = device(t).filter(|_| extras::hdr(t) == Some(!on)).map(|d| (d, !on));
            self.bright.as_ref()?;
        }
        if !real {
            return None;
        }
        self.one = Some(claim(&note())?);
        let me = Owner::of(unsafe { GetCurrentProcess() })?;
        clear(&note(), &owed(), me, |bright, seen| Written { bright: bright.clone(), seen, screens: false }.again()).then(query).flatten()
    }
    fn mark(&mut self) -> bool {
        self.one.is_some() && Owner::of(unsafe { GetCurrentProcess() }).is_some_and(|o| write_note(&note(), o, &self.bright))
    }
    fn unmark(&mut self) {
        remove_note(&note());
    }
    fn change(&mut self, before: &Setup) -> bool {
        let changed = self.apply(before);
        if changed && self.bright.is_none() {
            // Once the desktop is locked even a read can fail with access denied.
            self.seen = query().map(|s| s.look());
            if let Some(seen) = &self.seen {
                return remember(&note(), seen);
            }
        }
        changed
    }
    fn restore(&mut self, before: &Setup) -> Back {
        attempt(&mut Earlier(&self.change, &self.bright, before), &mut self.seen)
    }
    fn pause(&mut self) {
        std::thread::sleep(AGAIN);
    }
    fn give_up(&mut self) {
        hand_over(&note(), &owed(), &self.bright);
    }
    fn keep(&mut self) -> bool {
        // Windows has written down the brighter colours already.
        match &self.bright {
            Some(d) => forgive(&owed(), &d.0),
            None => query().is_some_and(|s| s.apply(SDC_SAVE_TO_DATABASE)),
        }
    }
}
impl Real {
    fn apply(&self, before: &Setup) -> bool {
        let new = match self.change {
            Change::Hdr(t, on) => return extras::set_hdr(t, on).is_ok(),
            // Windows still knows where the monitors were when each last had a picture of its own, and writes down at once
            // that this is so again. After a crash they all stay on, which hides nothing from anybody.
            Change::Extend if unsafe { SetDisplayConfig(None, None, SDC_APPLY | SDC_TOPOLOGY_EXTEND) } == 0 => return true,
            Change::Extend | Change::Duplicate | Change::Only(_) => ask(QDC_ALL_PATHS).and_then(|all| before.shown(&all.paths, &self.change)),
            _ => before.changed(&before.names(), &modes(self.change.id()), &self.change),
        };
        new.is_some_and(|s| s.apply(Default::default()))
    }
}
/// How a trial goes on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The screens have changed and the time runs.
    Waiting,
    Over(End),
}
/// A change that goes back by itself. Dropping `answer` takes it back at once, and `done` closes when it is over.
pub struct Trial {
    pub answer: Sender<bool>,
    pub done: Receiver<()>,
}
pub fn try_out(c: Change, post: Post<Event>) -> Trial {
    let (answer, rx) = channel();
    let (held, done) = channel();
    thread("screens", move || {
        let end = screens::trial(&mut Real { change: c, bright: None, seen: None, one: None }, screens::TRIAL, &rx, || post(Event::Waiting));
        drop(held);
        post(Event::Over(end));
    });
    Trial { answer, done }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two screens side by side, made up. Nothing here reaches Windows.
    fn desk() -> (Setup, [String; 2]) {
        let mut s = Setup { paths: vec![], modes: vec![] };
        for (i, (x, w, h)) in [(0, 1920, 1080), (1920, 1280, 720)].into_iter().enumerate() {
            let mut source = DISPLAYCONFIG_MODE_INFO { infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, id: i as u32, ..Default::default() };
            source.Anonymous.sourceMode = DISPLAYCONFIG_SOURCE_MODE { width: w, height: h, position: POINTL { x, y: 0 }, ..Default::default() };
            let target = DISPLAYCONFIG_MODE_INFO { infoType: DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, id: 10 + i as u32, ..Default::default() };
            let mut p = DISPLAYCONFIG_PATH_INFO::default();
            p.sourceInfo.id = i as u32;
            // Windows lists the target first.
            p.targetInfo.Anonymous.modeInfoIdx = s.modes.len() as u32;
            p.sourceInfo.Anonymous.modeInfoIdx = s.modes.len() as u32 + 1;
            p.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL { Numerator: 60000, Denominator: 1001 };
            s.modes.extend([target, source]);
            s.paths.push(p);
        }
        (s, ["A".into(), "B".into()])
    }
    const MODES: [Mode; 3] = [Mode { w: 1920, h: 1080, hz: 59 }, Mode { w: 1920, h: 1080, hz: 144 }, Mode { w: 1280, h: 720, hz: 60 }];
    fn target(s: &Setup, i: usize) -> u32 {
        unsafe { s.paths[i].targetInfo.Anonymous.modeInfoIdx }
    }
    #[test]
    fn another_size_drops_only_the_old_signal_of_that_screen() {
        let (s, names) = desk();
        let n = s.changed(&names, &MODES, &Change::Size("A".into(), 1280, 720)).unwrap();
        let p = n.places().unwrap();
        assert_eq!(((p[0].w, p[0].h), (p[1].x, p[1].w)), ((1280, 720), (1280, 1280)));
        assert_eq!(target(&n, 0), DISPLAYCONFIG_PATH_MODE_IDX_INVALID);
        // It has no 59.94 in that size.
        let r = n.paths[0].targetInfo.refreshRate;
        assert_eq!((r.Numerator, r.Denominator), (60, 1));
        assert_eq!(n.paths[0].targetInfo.scanLineOrdering, DISPLAYCONFIG_SCANLINE_ORDERING_PROGRESSIVE);
        assert_eq!((n.modes.len(), n.modes[target(&n, 1) as usize].id), (3, 11));
        // The one before is untouched, to go back to.
        assert_eq!(s.places().unwrap()[0].w, 1920);
    }
    #[test]
    fn only_what_the_screen_can_show_is_tried() {
        let (s, names) = desk();
        let to = |c: Change| s.changed(&names, &MODES, &c);
        let n = to(Change::Rate("A".into(), 144)).unwrap();
        assert_eq!((n.paths[0].targetInfo.refreshRate.Numerator, n.places()), (144, s.places()));
        assert!(to(Change::Rate("A".into(), 75)).is_none());
        assert!(to(Change::Size("A".into(), 5, 5)).is_none());
        assert!(to(Change::Main("gone".into())).is_none());
    }
    #[test]
    fn moving_keeps_every_signal() {
        let (s, names) = desk();
        let n = s.changed(&names, &[], &Change::Move("B".into(), Side::Left)).unwrap();
        assert_eq!((n.places().unwrap()[1].x, n.modes.len()), (-1280, 4));
        let n = s.changed(&names, &[], &Change::Main("B".into())).unwrap();
        let p = n.places().unwrap();
        assert_eq!((p[0].x, p[1].x, n.modes.len()), (-1920, 0, 4));
        assert!((0..2).all(|i| n.modes[target(&n, i) as usize].infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET));
    }
    #[test]
    fn an_upright_screen_is_higher_than_wide() {
        let (mut s, names) = desk();
        s.paths[0].targetInfo.rotation = DISPLAYCONFIG_ROTATION_ROTATE90;
        let p = s.places().unwrap()[0];
        assert_eq!((p.w, p.h), (1080, 1920));
        // Windows lists its sizes upright, too, but takes them lying down.
        let n = s.changed(&names, &[Mode { w: 720, h: 1280, hz: 60 }], &Change::Size("A".into(), 720, 1280)).unwrap();
        let (p, m) = (n.places().unwrap(), unsafe { n.modes[n.source(&n.paths[0]).unwrap()].Anonymous.sourceMode });
        assert_eq!(((p[0].w, p[0].h), p[1].x, (m.width, m.height)), ((720, 1280), 1920 - 360, (1280, 720)));
    }
    #[test]
    fn a_duplicated_screen_keeps_its_size() {
        let (mut s, names) = desk();
        s.paths[1].sourceInfo = s.paths[0].sourceInfo;
        assert!(s.shared(0) && s.shared(1) && s.places().unwrap().len() == 1);
        let n = s.changed(&names[..1], &MODES, &Change::Size("A".into(), 1280, 720)).unwrap();
        assert!(n.places().unwrap()[0].w == 1280 && n.modes.len() == 1, "one picture for both");
        for p in &n.paths {
            assert_eq!((p.targetInfo.refreshRate.Denominator, p.targetInfo.scanLineOrdering), (0, DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED));
            assert_eq!(unsafe { (p.sourceInfo.Anonymous.modeInfoIdx, p.targetInfo.Anonymous.modeInfoIdx) }, (0, DISPLAYCONFIG_PATH_MODE_IDX_INVALID));
        }
        assert!(s.changed(&names[..1], &MODES, &Change::Rate("A".into(), 144)).is_none());
    }
    #[test]
    fn turning_a_screen_swaps_its_sides_and_keeps_the_signal() {
        let (mut s, names) = desk();
        let at = s.source(&s.paths[1]).unwrap();
        s.modes[at].Anonymous.sourceMode.position = POINTL { x: 1920, y: -197 };
        let n = s.changed(&names, &[], &Change::Turn("B".into(), Turn::Tall)).unwrap();
        let p = n.places().unwrap();
        assert_eq!((p[1].x, p[1].y, p[1].w, p[1].h), (1920, -197, 720, 1280));
        let m = unsafe { n.modes[n.source(&n.paths[1]).unwrap()].Anonymous.sourceMode };
        assert_eq!((m.width, m.height, turn(&n.paths[1])), (1280, 720, Turn::Tall));
        assert_eq!(n.modes[target(&n, 1) as usize].id, 11);
        // Upside down it is as wide as before, and back again everything is as it was.
        let u = n.changed(&names, &[], &Change::Turn("B".into(), Turn::TallFlipped)).unwrap();
        assert_eq!((u.places(), turn(&u.paths[1])), (n.places(), Turn::TallFlipped));
        assert_eq!(u.changed(&names, &[], &Change::Turn("B".into(), Turn::Wide)).unwrap().places(), s.places());
    }
    #[test]
    fn a_screen_goes_exactly_where_it_is_dropped() {
        let (s, names) = desk();
        let to = |id: &str, x, y| s.changed(&names, &[], &Change::At(id.into(), x, y)).unwrap().places().unwrap().iter().map(|p| (p.x, p.y)).collect::<Vec<_>>();
        assert_eq!(to("B", 1920, -197), [(0, 0), (1920, -197)]);
        assert_eq!(to("B", -1280, 33), [(0, 0), (-1280, 33)]);
        // The main one stays at 0, 0, so the other one moves instead.
        assert_eq!(to("A", 3200, 50), [(0, 0), (-1280, -50)]);
    }
    /// What Windows would list for the two: each on either source, and a third that is not connected.
    fn every(s: &Setup) -> Vec<DISPLAYCONFIG_PATH_INFO> {
        let mut out = vec![];
        for (t, p) in s.paths.iter().enumerate() {
            for source in 0..2 {
                let mut p = *p;
                (p.sourceInfo.id, p.targetInfo.targetAvailable, p.flags) = (source, true.into(), u32::from(source == t as u32));
                out.push(p);
            }
        }
        out.push(DISPLAYCONFIG_PATH_INFO { targetInfo: DISPLAYCONFIG_PATH_TARGET_INFO { id: 99, ..Default::default() }, ..Default::default() });
        out
    }
    #[test]
    fn screens_can_be_shown_together_or_alone() {
        let (mut s, _) = desk();
        (s.paths[0].targetInfo.id, s.paths[1].targetInfo.id) = (10, 11);
        let all = every(&s);
        let one = s.shown(&all, &Change::Only(Target::of(&s.paths[1]))).unwrap();
        assert_eq!((one.paths.len(), one.paths[0].targetInfo.id), (1, 11));
        assert_eq!(one.places().unwrap()[0], Place { x: 0, y: 0, w: 1280, h: 720 });
        // The one that stays on keeps everything, and Windows works out the other.
        let both = one.shown(&all, &Change::Extend).unwrap();
        assert_eq!((both.paths.len(), both.own().len(), both.modes.len()), (2, 2, 2));
        assert!(both.paths.iter().all(|p| p.flags & DISPLAYCONFIG_PATH_ACTIVE != 0));
        let fresh = both.paths.iter().find(|p| p.targetInfo.id == 10).unwrap();
        assert_eq!(unsafe { (fresh.sourceInfo.Anonymous.modeInfoIdx, fresh.targetInfo.Anonymous.modeInfoIdx) }, (DISPLAYCONFIG_PATH_MODE_IDX_INVALID, DISPLAYCONFIG_PATH_MODE_IDX_INVALID));
        let same = s.shown(&all, &Change::Duplicate).unwrap();
        assert!(same.own() == [0] && same.shared(0) && same.paths[0].targetInfo.id == 10 && same.places().unwrap()[0].w == 1920);
        // Also when Windows lists the main one last.
        let mut turned = s.clone();
        turned.paths.reverse();
        let other = turned.shown(&all, &Change::Duplicate).unwrap();
        assert!(other.own() == [0] && other.paths[0].targetInfo.id == 10 && other.places() == same.places());
        // And apart again.
        let apart = same.shown(&all, &Change::Extend).unwrap();
        assert_eq!((apart.own().len(), apart.places()), (2, None));
        assert_eq!(s.shown(&all, &Change::Extend).unwrap().places(), s.places());
        assert!(s.shown(&all, &Change::Only(Target { id: 99, ..Default::default() })).is_none());
    }
    /// Screens that are files: what shows now, and what Windows has written down.
    struct Paper(PathBuf);
    impl Paper {
        fn put(&self, name: &str, what: &str) -> bool {
            std::fs::write(self.0.join(name), what).is_ok()
        }
        fn get(&self, name: &str) -> String {
            std::fs::read_to_string(self.0.join(name)).unwrap_or_default()
        }
        fn note(&self) -> PathBuf {
            self.0.join("note.json")
        }
        fn owed(&self) -> PathBuf {
            self.0.join("owed.json")
        }
        /// What the guard and the supervisor do once `p` has ended.
        fn recover(&self, o: Owner) -> Option<Back> {
            recover_at(&self.note(), &self.owed(), o, |_| self.saved(), || {})
        }
        fn saved(&self) -> Back {
            assert!(self.note().exists());
            self.put("now", &self.get("saved"));
            Back::Done
        }
    }
    impl screens::Stage for Paper {
        type Before = String;
        fn before(&mut self) -> Option<String> {
            Some(self.get("now"))
        }
        fn mark(&mut self) -> bool {
            write_note(&self.note(), Owner::of(unsafe { GetCurrentProcess() }).unwrap(), &bright())
        }
        fn unmark(&mut self) {
            remove_note(&self.note());
        }
        fn change(&mut self, _: &String) -> bool {
            self.put("now", "invisible")
        }
        fn restore(&mut self, before: &String) -> Back {
            let left: u32 = self.get("locked").parse().unwrap_or(0);
            if left > 0 {
                // Ended by somebody while it is still at it.
                if std::env::var_os("LOCKED").is_some() && left == 1 {
                    die();
                }
                self.put("locked", &(left - 1).to_string());
                return Back::Later;
            }
            self.put("now", before);
            Back::Done
        }
        fn pause(&mut self) {}
        fn give_up(&mut self) {}
        fn keep(&mut self) -> bool {
            self.put("saved", &self.get("now"))
        }
    }
    fn bright() -> Bright {
        Some((r"\\?\DISPLAY#ABC1234#5&1".into(), true))
    }
    const PLACE: &str = "SHELLITE_DISPLAY_TEST";
    fn die() {
        let _ = unsafe { windows::Win32::System::Threading::TerminateProcess(GetCurrentProcess(), 77) };
    }
    /// Only does something when the test below starts it: a Shellite that dies in the middle of a trial, or after one.
    #[test]
    fn dies_during_a_trial() {
        let Some(dir) = std::env::var_os(PLACE).map(PathBuf::from) else { return };
        let (tx, rx) = channel();
        let [keeps, locked] = ["KEEPS", "LOCKED"].map(|n| std::env::var_os(n).is_some());
        let _one = claim(&Paper(dir.clone()).note()).unwrap();
        screens::trial(&mut Paper(dir), screens::TRIAL, &rx, || {
            if !keeps && !locked {
                die();
            }
            tx.send(keeps).unwrap();
        });
        die();
    }
    #[test]
    fn a_crash_in_the_middle_of_a_trial_is_undone_from_outside() {
        use std::os::windows::io::AsRawHandle;
        let paper = Paper(std::env::temp_dir().join(format!("shellite-display-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&paper.0);
        std::fs::create_dir(&paper.0).unwrap();
        let crash = |how: &str| {
            paper.put("now", "good");
            paper.put("saved", "good");
            paper.put("locked", "4");
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            c.args(["--exact", "displays::tests::dies_during_a_trial"]).env(PLACE, &paper.0).stdout(std::process::Stdio::null());
            c.env(how, "1");
            let mut p = c.spawn().unwrap();
            assert_eq!(p.wait().unwrap().code(), Some(77));
            Owner::of(HANDLE(p.as_raw_handle())).unwrap()
        };
        let dead = crash("NOTHING");
        assert_eq!((paper.get("now").as_str(), read_note(&paper.note())), ("invisible", Some((dead, bright(), None))), "nobody is left to take it back");
        // Somebody else who ends, and one with the same number from before a restart.
        for other in [Owner { pid: dead.pid + 4, ..dead }, Owner { began: dead.began - 1, ..dead }] {
            assert_eq!(paper.recover(other), None);
        }
        // Refused for good: HDR stays noted where the next Shellite finds it.
        let mut n = 0;
        let refuse = |b: &Bright| {
            n += 1;
            assert_eq!(*b, bright());
            Back::Refused
        };
        assert_eq!(recover_at(&paper.note(), &paper.owed(), dead, refuse, || {}), Some(Back::Refused));
        assert_eq!((n, paper.get("now").as_str(), paper.note().exists()), (screens::TRIES, "invisible", false));
        assert_eq!(read_owed(&paper.owed()), [bright().map(|d| (d.0, d.1, None)).unwrap()]);
        remove_note(&paper.owed());
        let dead = crash("NOTHING");
        assert_eq!(paper.recover(dead), Some(Back::Done));
        assert_eq!((paper.get("now").as_str(), paper.note().exists()), ("good", false));
        assert_eq!(paper.recover(dead), None);
        // Once it is confirmed, a crash changes nothing.
        let dead = crash("KEEPS");
        assert_eq!((paper.recover(dead), paper.get("now").as_str(), paper.get("saved").as_str()), (None, "invisible", "invisible"));
        // It dies while the computer is locked and it is still waiting to take it back. Whoever comes next waits as well.
        let dead = crash("LOCKED");
        assert_eq!((paper.get("now").as_str(), paper.get("locked").as_str(), paper.note().exists()), ("invisible", "1", true));
        let mut locked = 5_000;
        let restore = |_: &Bright| {
            locked -= 1;
            if locked > 0 {
                Back::Later
            } else {
                // Meanwhile nobody else gets hold of it, neither another one who puts it back nor a new trial.
                assert!(paper.recover(dead).is_none() && claim(&paper.note()).is_none());
                paper.saved()
            }
        };
        assert_eq!(recover_at(&paper.note(), &paper.owed(), dead, restore, || {}), Some(Back::Done));
        assert_eq!((paper.get("now").as_str(), paper.note().exists()), ("good", false));
        // What somebody has chosen since is theirs.
        let dead = crash("NOTHING");
        let mut p = Pretend { free: true, x: 0, answers: vec![], ..Default::default() };
        assert!(remember(&paper.note(), &p.look().unwrap()));
        p.x = 5;
        let (owner, hdr, mut seen) = read_note(&paper.note()).unwrap();
        assert_eq!((owner, hdr), (dead, bright()));
        assert_eq!(recover_at(&paper.note(), &paper.owed(), dead, |_| attempt(&mut p, &mut seen), || {}), Some(Back::Theirs));
        assert_eq!((paper.get("now").as_str(), paper.note().exists()), ("invisible", false));
        std::fs::write(paper.note(), "half a no").unwrap();
        assert_eq!(paper.recover(dead), None);
        std::fs::remove_dir_all(&paper.0).unwrap();
    }
    /// Screens that answer as they are told.
    #[derive(Default)]
    struct Pretend {
        free: bool,
        x: i32,
        answers: Vec<u32>,
        asked: u32,
        /// The graphics card and its plugs, and how often what is written down was asked for.
        plugs: Option<Vec<(u32, u32)>>,
        saved: u32,
    }
    impl Hands for Pretend {
        fn free(&self) -> bool {
            self.free
        }
        fn look(&self) -> Option<Look> {
            let one = |(card, plug)| (((card, 0), plug), 0, 1, Some([self.x, 0, 1920, 1080]), 60);
            Some(self.plugs.clone().unwrap_or(vec![(0, 0)]).into_iter().map(one).collect())
        }
        fn put_back(&mut self) -> Result<(), WIN32_ERROR> {
            self.asked += 1;
            answer(self.answers.remove(0) as i32)
        }
        fn saved(&mut self) -> Result<(), WIN32_ERROR> {
            self.saved += 1;
            answer(self.answers.remove(0) as i32)
        }
    }
    #[test]
    fn an_unplugged_monitor_or_another_driver_is_nobodys_choice() {
        // Unplugged, plugged in, and both with new numbers after the driver has started again.
        for plugs in [vec![(1, 1)], vec![(1, 1), (1, 2), (1, 3)], vec![(2, 1), (2, 2)]] {
            let mut p = Pretend { free: false, plugs: Some(vec![(1, 1), (1, 2)]), answers: vec![5, 0], ..Default::default() };
            let mut seen = None;
            assert_eq!(attempt(&mut p, &mut seen), Back::Later);
            // For a moment there is none at all.
            (p.free, p.plugs) = (true, Some(vec![]));
            assert_eq!((attempt(&mut p, &mut seen), p.asked + p.saved), (Back::Later, 0));
            (p.plugs, p.x) = (Some(plugs), 7);
            assert_eq!((attempt(&mut p, &mut seen), p.saved), (Back::Later, 1), "it is not settled");
            // Again with the same ones, and with yet another.
            p.answers.insert(0, 31);
            assert_eq!((attempt(&mut p, &mut seen), p.saved, p.asked), (Back::Refused, 2, 0));
            p.plugs.as_mut().unwrap().push((9, 9));
            assert_eq!((attempt(&mut p, &mut seen), p.saved, p.asked), (Back::Done, 3, 0));
        }
    }
    #[test]
    fn nobody_is_asked_while_the_computer_is_locked_and_a_later_choice_stays() {
        let mut p = Pretend { free: false, x: 0, answers: vec![5, 31, 0], ..Default::default() };
        let mut seen = None;
        for _ in 0..100 {
            assert_eq!(attempt(&mut p, &mut seen), Back::Later);
        }
        assert_eq!(p.asked, 0);
        // Turned away at the last moment is no refusal, and everything else is.
        p.free = true;
        assert_eq!([(); 3].map(|_| attempt(&mut p, &mut seen)), [Back::Later, Back::Refused, Back::Done]);
        // The first time it goes back whatever there is. After that somebody may have chosen something else.
        let mut p = Pretend { free: true, x: 0, answers: vec![31, 0], ..Default::default() };
        let mut seen = None;
        assert_eq!(attempt(&mut p, &mut seen), Back::Refused);
        p.x = 5;
        assert_eq!((attempt(&mut p, &mut seen), p.asked), (Back::Theirs, 1));
        // The lock may have come before the first attempt.
        let mut p = Pretend { free: false, x: 0, answers: vec![0], ..Default::default() };
        let mut seen = None;
        assert_eq!(attempt(&mut p, &mut seen), Back::Later);
        p.x = 5;
        p.free = true;
        assert_eq!((attempt(&mut p, &mut seen), p.asked), (Back::Theirs, 0));
    }
    #[test]
    fn hdr_goes_back_when_the_monitor_does() {
        use std::cell::RefCell;
        let path = std::env::temp_dir().join(format!("shellite-owed-{}.json", std::process::id()));
        let [a, b] = [1, 2].map(|id| (format!("monitor {id}"), Target { id, ..Default::default() }));
        let set = RefCell::new(vec![]);
        let with = |code: u32| {
            let set = &set;
            move |t: Target, on| {
                set.borrow_mut().push((t.id, on));
                answer(code as i32)
            }
        };
        let (debt, all) = ((a.0.clone(), false), Here { all: vec![a.clone(), b.clone()], unsure: false });
        // It is there.
        assert_eq!(hdr_back(&debt, Some(all.clone()), &path, &with(0)), Ok(()));
        assert!(!path.exists() && set.take() == [(1, false)]);
        // Windows does not say what is there, which is not the same as nothing.
        assert!(hdr_back(&debt, None, &path, &with(0)).is_err() && !path.exists());
        // Nor is a monitor away only because Windows does not say what it is called.
        let unsure = Here::of([a.1, b.1].into_iter(), |t| (t == b.1).then(|| b.0.clone()));
        assert!(unsure.unsure && hdr_back(&debt, Some(unsure.clone()), &path, &with(0)).is_err() && !path.exists());
        let me = Owner { pid: 7, began: 70 };
        let on = |_: Target| Some(true);
        // Unplugged: that is the end of the trial, and it is remembered. Another monitor at the same plug is left alone.
        let other = Here { all: vec![("another".into(), a.1), b.clone()], unsure: false };
        assert_eq!(hdr_back(&debt, Some(other.clone()), &path, &with(0)), Ok(()));
        assert_eq!((settle(&path, Some(other), me, &on, &with(0)), read_owed(&path)), (Back::Done, vec![(debt.0.clone(), debt.1, None)]));
        assert!(set.take().is_empty());
        // Back while the computer is locked, or not ready yet: it stays noted until it has worked.
        for (code, end, left) in [(5, Back::Later, 1), (1460, Back::Refused, 1), (0, Back::Done, 0), (0, Back::Done, 0)] {
            assert_eq!((settle(&path, Some(all.clone()), me, &on, &with(code)), read_owed(&path).len()), (end, left));
        }
        assert!(!path.exists() && set.take() == [(1, false); 3]);
        // What the user chooses for it later counts.
        assert!(owe(&path, &(a.0.clone(), true)) && owe(&path, &(b.0.clone(), true)));
        assert_eq!(settle(&path, Some(unsure), me, &|_| None, &with(1460)), Back::Refused);
        // The first one is what the user had, and a trial since then began with what was left of the earlier one.
        assert!(owe(&path, &(b.0.clone(), false)) && forgive(&path, &a.0));
        assert_eq!(read_owed(&path), [(b.0.clone(), true, Some((7, 70)))]);
        assert!(forgive(&path, &b.0) && !path.exists() && forgive(&path, &b.0));
    }
    #[test]
    fn a_debt_does_not_undo_what_the_user_chose_since() {
        let path = std::env::temp_dir().join(format!("shellite-chosen-{}.json", std::process::id()));
        let screen = ("monitor".to_string(), Target { id: 1, ..Default::default() });
        let here = || Some(Here { all: vec![screen.clone()], unsure: false });
        let (debt, me, next) = ((screen.0.clone(), false), Owner { pid: 7, began: 70 }, Owner { pid: 7, began: 71 });
        let asked = std::cell::Cell::new(0);
        let with = |code: i32| {
            let asked = &asked;
            move |_: Target, _: bool| {
                asked.set(asked.get() + 1);
                answer(code)
            }
        };
        let look = |who, on: bool, code| (settle(&path, here(), who, &|_| Some(on), &with(code)), path.exists(), asked.take());
        // Switched back in Windows. Nothing is sent, and switching it on later is left alone.
        assert!(owe(&path, &debt));
        assert_eq!(look(me, true, 31), (Back::Refused, true, 1));
        assert_eq!(look(me, false, 0), (Back::Done, false, 0));
        assert_eq!(look(me, true, 0), (Back::Done, false, 0));
        // It was there and refused, and then nobody was watching.
        assert!(owe(&path, &debt));
        assert_eq!(look(me, true, 31), (Back::Refused, true, 1));
        assert_eq!(look(next, true, 0), (Back::Done, false, 0));
        // While the computer is locked nobody can have chosen anything.
        assert!(owe(&path, &debt));
        assert_eq!(look(me, true, 5), (Back::Later, true, 1));
        assert_eq!(look(next, true, 0), (Back::Done, false, 1));
        // As an earlier version wrote it.
        std::fs::write(&path, serde_json::to_vec(&[&debt]).unwrap()).unwrap();
        assert_eq!(look(next, true, 0), (Back::Done, false, 1));
    }
    #[test]
    fn another_trial_leaves_what_is_still_to_be_put_back() {
        let dir = std::env::temp_dir().join(format!("shellite-left-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (note, owed) = (dir.join("note.json"), dir.join("owed.json"));
        let me = Owner::of(unsafe { GetCurrentProcess() }).unwrap();
        let other = Owner { began: me.began + 1, ..me };
        let never = |_: &Bright, _: Option<Look>| -> Back { panic!("nothing to put back") };
        // HDR of one monitor was given up. A trial of another one comes and goes.
        assert!(write_note(&note, me, &bright()));
        hand_over(&note, &owed, &bright());
        assert!(!note.exists() && clear(&note, &owed, me, never));
        assert!(write_note(&note, me, &None));
        remove_note(&note);
        let line = || bright().map(|d| (d.0, d.1, None)).unwrap();
        assert_eq!(read_owed(&owed), [line()]);
        // The same if there was no time to move it.
        remove_note(&owed);
        assert!(write_note(&note, me, &bright()) && clear(&note, &owed, me, never));
        assert_eq!((read_owed(&owed), note.exists()), (vec![line()], false));
        // A setup that could not be taken back lets nobody else begin until it has been.
        assert!(write_note(&note, me, &None));
        hand_over(&note, &owed, &None);
        assert!(!clear(&note, &owed, me, |_, _| Back::Refused) && !clear(&note, &owed, me, |_, _| Back::Later) && note.exists());
        assert!(clear(&note, &owed, me, |_, _| Back::Done) && !note.exists());
        assert!(write_note(&note, me, &None) && clear(&note, &owed, me, |_, _| Back::Theirs) && !note.exists());
        // One from before a restart changes nothing.
        assert!(write_note(&note, other, &None) && clear(&note, &owed, me, never));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn many_events_need_one_thread() {
        let (g, running, runs) = (Grouped(AtomicU8::new(Grouped::IDLE)), AtomicU8::new(0), AtomicU8::new(0));
        let started = AtomicU8::new(0);
        std::thread::scope(|s| {
            let (go, wait) = channel::<()>();
            let event = |wait: Option<Receiver<()>>| {
                if g.ask() {
                    started.fetch_add(1, SeqCst);
                    let (g, running, runs) = (&g, &running, &runs);
                    s.spawn(move || {
                        g.serve(|| {
                            assert_eq!(running.fetch_add(1, SeqCst), 0);
                            // The computer is locked meanwhile.
                            if let Some(w) = &wait {
                                let _ = w.recv();
                            }
                            runs.fetch_add(1, SeqCst);
                            running.fetch_sub(1, SeqCst);
                        });
                    });
                }
            };
            event(Some(wait));
            while running.load(SeqCst) == 0 {
                std::thread::yield_now();
            }
            (0..200).for_each(|_| event(None));
            drop(go);
        });
        assert_eq!((started.load(SeqCst), runs.load(SeqCst)), (1, 2), "once for the first and once for all the others");
        assert!(g.ask(), "and the next one starts anew");
    }
    #[test]
    fn it_is_over_when_hdr_is_back_as_well() {
        let (mut done, mut set_up) = (false, 0);
        let mut go = |screens: u32, hdr: u32| {
            let set = || {
                set_up += 1;
                answer(screens as i32)
            };
            (both(&mut done, set, || answer(hdr as i32)).is_ok(), set_up)
        };
        assert_eq!([go(31, 0), go(0, 1460), go(0, 1460), go(0, 0)], [(false, 1), (false, 2), (false, 2), (true, 2)]);
    }
    #[test]
    fn another_setup_looks_different() {
        let (s, names) = desk();
        let look = s.look();
        assert!(look.len() == 2 && s.look() == look);
        let mut turned = s.clone();
        turned.paths.reverse();
        assert_eq!(turned.look(), look, "in whatever order Windows lists them");
        for c in [Change::Size("A".into(), 1280, 720), Change::Rate("A".into(), 144), Change::Move("B".into(), Side::Left), Change::Turn("B".into(), Turn::Tall)] {
            assert_ne!(s.changed(&names, &MODES, &c).unwrap().look(), look, "{c:?}");
        }
    }
    /// Another desktop than the one in front of the user is the same as a locked computer: Windows says no to both. Changes nothing.
    #[test]
    fn a_desktop_nobody_sees_is_not_free() {
        let there = std::thread::spawn(|| unsafe {
            let d = CreateDesktopW(&HSTRING::from(format!("ShelliteFree-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(d).unwrap();
            free()
        });
        assert!(!there.join().unwrap());
    }
    /// Asks Windows about every change the page offers and carries out none. By hand, since it needs real monitors.
    #[test]
    #[ignore]
    fn windows_takes_every_change_on_offer() {
        let s = query().unwrap();
        let every = ask(QDC_ALL_PATHS).unwrap();
        let names = s.names();
        let mut refused = vec![];
        let mut check = |what: String, n: Option<Setup>| {
            let code = n.map_or(-1, |n| unsafe { SetDisplayConfig(Some(&n.paths), Some(&n.modes), SDC_VALIDATE | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES) });
            println!("{code} {what}");
            if code != 0 {
                refused.push(what);
            }
        };
        for (id, p) in names.iter().zip(s.places().unwrap()) {
            let (ms, size) = (modes(id), (p.w as u32, p.h as u32));
            let sizes = screens::sizes(&ms, size).into_iter().map(|(w, h)| Change::Size(id.clone(), w, h));
            let rates = screens::rates(&ms, size).into_iter().map(|hz| Change::Rate(id.clone(), hz));
            let turns = Turn::ALL.map(|t| Change::Turn(id.clone(), t));
            let sides = [Side::Left, Side::Right, Side::Above, Side::Below].map(|x| Change::Move(id.clone(), x));
            let near = [(p.x, p.y), (p.x, p.y - 1), (p.x, p.y + 197), (p.x + 300, p.y - 5000), (-5000, p.y)].map(|(x, y)| Change::At(id.clone(), x, y));
            for c in sizes.chain(rates).chain(turns).chain(sides).chain(near).chain([Change::Main(id.clone())]) {
                check(format!("{c:?}"), s.changed(&names, &ms, &c));
            }
        }
        for c in [Change::Extend, Change::Duplicate] {
            check(format!("{c:?}"), s.shown(&every.paths, &c));
        }
        for m in monitors() {
            let one = s.shown(&every.paths, &Change::Only(m.target)).unwrap();
            check(format!("only {}", m.name), Some(one.clone()));
            // What comes after that, as far as it can be asked beforehand.
            check(format!("all again after only {}", m.name), one.shown(&every.paths, &Change::Extend));
        }
        let same = s.shown(&every.paths, &Change::Duplicate).unwrap();
        check("apart again".into(), same.shown(&every.paths, &Change::Extend));
        for (w, h) in screens::sizes(&modes(&names[0]), (0, 0)) {
            check(format!("both at {w} × {h}"), same.changed(&same.names(), &modes(&names[0]), &Change::Size(same.names()[0].clone(), w, h)));
        }
        assert!(refused.is_empty(), "{refused:#?}");
    }
    /// The tests above and the settings of Windows call the same thing upright. By hand, since it needs real monitors.
    #[test]
    #[ignore]
    fn windows_names_the_turns_alike() {
        for (id, p) in query().iter().flat_map(|s| s.own().into_iter().map(|i| (source_name(&s.paths[i]), s.paths[i]))) {
            let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            assert!(unsafe { EnumDisplaySettingsExW(&HSTRING::from(&id), ENUM_CURRENT_SETTINGS, &mut m, Default::default()) }.as_bool());
            println!("{id}: {:?} {:?}", turn(&p), unsafe { m.Anonymous1.Anonymous2.dmDisplayOrientation });
        }
    }
    /// Only reads.
    #[test]
    fn the_screens_of_this_computer_can_be_read() {
        for s in all() {
            assert!(s.id.starts_with(r"\\.\") && s.place.w > 0 && s.hz > 0, "{s:?}");
        }
    }
}
