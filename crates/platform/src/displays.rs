//! The screens as Windows has them set up, and changing that for a trial.
use crate::util::{data_dir, text, thread};
use crate::Post;
use smooth_core::screens::{self, End, Mode, Place, Side};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessId};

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
    /// It stands upright or shows the same as another one. Its size is left to Windows.
    pub special: bool,
}
impl Screen {
    pub fn main(&self) -> bool {
        (self.place.x, self.place.y) == (0, 0)
    }
}
/// One thing to change, by the id of the screen.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Size(String, u32, u32),
    Rate(String, u32),
    Move(String, Side),
    Main(String),
}
impl Change {
    fn id(&self) -> &str {
        match self {
            Change::Size(id, ..) | Change::Rate(id, _) | Change::Move(id, _) | Change::Main(id) => id,
        }
    }
}

#[derive(Clone)]
struct Setup {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
}
fn query() -> Option<Setup> {
    for _ in 0..4 {
        let (mut np, mut nm) = (0, 0);
        unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok().ok()?;
            let mut s = Setup { paths: vec![Default::default(); np as usize], modes: vec![Default::default(); nm as usize] };
            match QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, s.paths.as_mut_ptr(), &mut nm, s.modes.as_mut_ptr(), None) {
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
fn target_name(p: &DISPLAYCONFIG_PATH_INFO) -> String {
    let mut n = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, p.targetInfo.adapterId, p.targetInfo.id),
        ..Default::default()
    };
    if unsafe { DisplayConfigGetDeviceInfo(&mut n.header) } == 0 {
        text(&n.monitorFriendlyDeviceName)
    } else {
        String::new()
    }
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

impl Setup {
    /// Which entry of the list of modes a path shows.
    fn source(&self, p: &DISPLAYCONFIG_PATH_INFO) -> Option<usize> {
        let i = unsafe { p.sourceInfo.Anonymous.modeInfoIdx } as usize;
        self.modes.get(i).filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE).map(|_| i)
    }
    /// Where the screens lie, in the order of the paths.
    fn places(&self) -> Option<Vec<Place>> {
        let place = |p| {
            let m = unsafe { self.modes[self.source(p)?].Anonymous.sourceMode };
            Some(Place { x: m.position.x, y: m.position.y, w: m.width as i32, h: m.height as i32 })
        };
        self.paths.iter().map(place).collect()
    }
    /// Whether a screen shows the same as another one.
    fn shared(&self, i: usize) -> bool {
        let of = |p: &DISPLAYCONFIG_PATH_INFO| (p.sourceInfo.adapterId.LowPart, p.sourceInfo.adapterId.HighPart, p.sourceInfo.id);
        self.paths.iter().enumerate().any(|(k, p)| k != i && of(p) == of(&self.paths[i]))
    }
    /// The same screens elsewhere. `fresh`: one that gets another size or rate. Windows works out its signal anew from
    /// the rate, so the old signal has to go from the list.
    fn with(&self, places: &[Place], fresh: Option<(usize, u32)>) -> Option<Setup> {
        let mut new = Setup { paths: self.paths.clone(), modes: vec![] };
        for (i, p) in new.paths.iter_mut().enumerate() {
            let mut source = self.modes[self.source(&self.paths[i])?];
            let at = places[i];
            let old = unsafe { source.Anonymous.sourceMode };
            source.Anonymous.sourceMode = DISPLAYCONFIG_SOURCE_MODE { width: at.w as u32, height: at.h as u32, position: POINTL { x: at.x, y: at.y }, ..old };
            p.sourceInfo.Anonymous.modeInfoIdx = new.modes.len() as u32;
            new.modes.push(source);
            let target = unsafe { p.targetInfo.Anonymous.modeInfoIdx } as usize;
            match (fresh.filter(|f| f.0 == i), self.modes.get(target)) {
                (None, Some(t)) => {
                    p.targetInfo.Anonymous.modeInfoIdx = new.modes.len() as u32;
                    new.modes.push(*t);
                }
                (rate, _) => {
                    p.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
                    if let Some((_, hz)) = rate {
                        let (n, d) = screens::exact(hz);
                        p.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL { Numerator: n, Denominator: d };
                        p.targetInfo.scanLineOrdering = DISPLAYCONFIG_SCANLINE_ORDERING_UNSPECIFIED;
                        p.targetInfo.scaling = DISPLAYCONFIG_SCALING_PREFERRED;
                    }
                }
            }
        }
        Some(new)
    }
    /// `names`: the ids of the screens in the order of the paths. `modes`: what the screen in question can show.
    fn changed(&self, names: &[String], modes: &[Mode], c: &Change) -> Option<Setup> {
        let i = names.iter().position(|n| n == c.id())?;
        let all = self.places()?;
        let r = self.paths[i].targetInfo.refreshRate;
        let now = screens::among(&screens::rates(modes, (all[i].w as u32, all[i].h as u32)), screens::listed(r.Numerator, r.Denominator));
        match c {
            Change::Size(..) | Change::Rate(..) if self.shared(i) => None,
            Change::Size(_, w, h) => self.with(&screens::resized(&all, i, *w as i32, *h as i32), Some((i, screens::rate_for(modes, (*w, *h), now)?))),
            Change::Rate(_, hz) => {
                let size = (all[i].w as u32, all[i].h as u32);
                modes.contains(&Mode { w: size.0, h: size.1, hz: *hz }).then(|| self.with(&all, Some((i, *hz))))?
            }
            Change::Move(_, s) => self.with(&screens::beside(&all, i, *s), None),
            Change::Main(_) => self.with(&screens::with_main(&all, i), None),
        }
    }
    fn apply(&self, more: SET_DISPLAY_CONFIG_FLAGS) -> bool {
        unsafe { SetDisplayConfig(Some(&self.paths), Some(&self.modes), SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | more) == 0 }
    }
}

/// The screens in use, the main one first. A few milliseconds each.
pub fn all() -> Vec<Screen> {
    let Some(s) = query() else { return vec![] };
    let Some(places) = s.places() else { return vec![] };
    let scales = crate::util::monitors();
    let mut out: Vec<Screen> = vec![];
    for (i, (p, place)) in s.paths.iter().zip(places).enumerate() {
        let id = source_name(p);
        if out.iter().any(|o| o.id == id) {
            continue;
        }
        let r = p.targetInfo.refreshRate;
        let turned = ![DISPLAYCONFIG_ROTATION_IDENTITY, DISPLAYCONFIG_ROTATION_ROTATE180].contains(&p.targetInfo.rotation);
        let modes = modes(&id);
        out.push(Screen {
            name: target_name(p),
            place,
            hz: screens::among(&screens::rates(&modes, (place.w as u32, place.h as u32)), screens::listed(r.Numerator, r.Denominator)),
            monitor: scales.iter().find(|m| m.name == id).map_or(0, |m| m.id),
            scale: scales.iter().find(|m| m.name == id).map_or(100, |m| (m.scale * 100.0).round() as u32),
            modes,
            special: turned || s.shared(i),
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
fn read_note(path: &Path) -> Option<Owner> {
    let (pid, began) = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(Owner { pid, began })
}
fn write_note(path: &Path, o: Owner) -> bool {
    smooth_core::store::save(path, &(o.pid, o.began)).is_ok() && read_note(path) == Some(o)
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
    crate::desktop::testing() && write_note(&note(), o)
}
/// A process has ended. If it was trying out a setup of the screens, go back to the one Windows has written down: nobody
/// else is there to do it. Call it for every end, since only the note tells whether the trial was over.
pub fn recover(ended: Option<Owner>, reason: &'static str, code: Option<u32>) {
    // Automatic checks leave the screens alone.
    let test = cfg!(test) || crate::desktop::testing();
    let saved = || {
        test || (0..6).any(|i| {
            // The first moments after a crash, or a screen that is locked, may be in the way.
            std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 500 }));
            written_down()
        })
    };
    if let Some(done) = ended.and_then(|o| recover_at(&note(), o, saved)) {
        crate::recovery::record(
            reason,
            if test {
                "display-simulated"
            } else if done {
                "display-restored"
            } else {
                "display-failed"
            },
            code,
        );
    }
}
/// `None`: that process was not trying anything.
fn recover_at(path: &Path, ended: Owner, restore: impl FnOnce() -> bool) -> Option<bool> {
    (read_note(path)? == ended).then(|| {
        let done = restore();
        if done {
            remove_note(path);
        }
        done
    })
}
fn written_down() -> bool {
    unsafe { SetDisplayConfig(None, None, SDC_APPLY | SDC_USE_DATABASE_CURRENT) == 0 }
}

struct Real(Change);
impl screens::Stage for Real {
    type Before = Setup;
    fn before(&mut self) -> Option<Setup> {
        // Automatic checks never get as far as the screens.
        query().filter(|_| !cfg!(test) && !crate::desktop::testing())
    }
    fn mark(&mut self) -> bool {
        Owner::of(unsafe { GetCurrentProcess() }).is_some_and(|o| write_note(&note(), o))
    }
    fn unmark(&mut self) {
        remove_note(&note());
    }
    fn change(&mut self, before: &Setup) -> bool {
        let names: Vec<String> = before.paths.iter().map(source_name).collect();
        before.changed(&names, &modes(self.0.id()), &self.0).is_some_and(|s| s.apply(Default::default()))
    }
    fn restore(&mut self, before: &Setup) -> bool {
        // A screen may have been unplugged meanwhile. Then what Windows has written down for the rest is right.
        before.apply(Default::default()) || written_down()
    }
    fn keep(&mut self) -> bool {
        query().is_some_and(|s| s.apply(SDC_SAVE_TO_DATABASE))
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
        let end = screens::trial(&mut Real(c), screens::TRIAL, &rx, || post(Event::Waiting));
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
    fn a_duplicated_screen_keeps_its_size() {
        let (mut s, names) = desk();
        s.paths[1].sourceInfo = s.paths[0].sourceInfo;
        assert!(s.shared(0) && s.changed(&names, &MODES, &Change::Size("A".into(), 1280, 720)).is_none());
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
        /// What the guard and the supervisor do once `p` has ended.
        fn recover(&self, o: Owner) -> Option<bool> {
            recover_at(&self.note(), o, || self.put("now", &self.get("saved")))
        }
    }
    impl screens::Stage for Paper {
        type Before = String;
        fn before(&mut self) -> Option<String> {
            Some(self.get("now"))
        }
        fn mark(&mut self) -> bool {
            write_note(&self.note(), Owner::of(unsafe { GetCurrentProcess() }).unwrap())
        }
        fn unmark(&mut self) {
            remove_note(&self.note());
        }
        fn change(&mut self, _: &String) -> bool {
            self.put("now", "invisible")
        }
        fn restore(&mut self, before: &String) -> bool {
            self.put("now", before)
        }
        fn keep(&mut self) -> bool {
            self.put("saved", &self.get("now"))
        }
    }
    const PLACE: &str = "SHELLITE_DISPLAY_TEST";
    /// Only does something when the test below starts it: a Shellite that dies in the middle of a trial, or after one.
    #[test]
    fn dies_during_a_trial() {
        let Some(dir) = std::env::var_os(PLACE).map(PathBuf::from) else { return };
        let die = || unsafe {
            let _ = windows::Win32::System::Threading::TerminateProcess(GetCurrentProcess(), 77);
        };
        let (tx, rx) = channel();
        let keeps = std::env::var_os("KEEPS").is_some();
        screens::trial(&mut Paper(dir), screens::TRIAL, &rx, || {
            if !keeps {
                die();
            }
            tx.send(true).unwrap();
        });
        die();
    }
    #[test]
    fn a_crash_in_the_middle_of_a_trial_is_undone_from_outside() {
        use std::os::windows::io::AsRawHandle;
        let paper = Paper(std::env::temp_dir().join(format!("shellite-display-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&paper.0);
        std::fs::create_dir(&paper.0).unwrap();
        let crash = |keeps: bool| {
            paper.put("now", "good");
            paper.put("saved", "good");
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            c.args(["--exact", "displays::tests::dies_during_a_trial"]).env(PLACE, &paper.0).stdout(std::process::Stdio::null());
            if keeps {
                c.env("KEEPS", "1");
            }
            let mut p = c.spawn().unwrap();
            assert_eq!(p.wait().unwrap().code(), Some(77));
            Owner::of(HANDLE(p.as_raw_handle())).unwrap()
        };
        let dead = crash(false);
        assert_eq!((paper.get("now").as_str(), read_note(&paper.note())), ("invisible", Some(dead)), "nobody is left to take it back");
        // Somebody else who ends, and one with the same number from before a restart.
        for other in [Owner { pid: dead.pid + 4, ..dead }, Owner { began: dead.began - 1, ..dead }] {
            assert_eq!(paper.recover(other), None);
        }
        assert_eq!(recover_at(&paper.note(), dead, || false), Some(false));
        assert_eq!((paper.get("now").as_str(), paper.note().exists()), ("invisible", true));
        assert_eq!(paper.recover(dead), Some(true));
        assert_eq!((paper.get("now").as_str(), paper.note().exists()), ("good", false));
        assert_eq!(paper.recover(dead), None);
        // Once it is confirmed, a crash changes nothing.
        let dead = crash(true);
        assert_eq!((paper.recover(dead), paper.get("now").as_str(), paper.get("saved").as_str()), (None, "invisible", "invisible"));
        std::fs::write(paper.note(), "half a no").unwrap();
        assert_eq!(paper.recover(dead), None);
        std::fs::remove_dir_all(&paper.0).unwrap();
    }
    /// Only reads.
    #[test]
    fn the_screens_of_this_computer_can_be_read() {
        for s in all() {
            assert!(s.id.starts_with(r"\\.\") && s.place.w > 0 && s.hz > 0, "{s:?}");
        }
    }
}
