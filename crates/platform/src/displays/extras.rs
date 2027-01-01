//! What a monitor has besides its size and its place: how large things are drawn on it, HDR and its colour profile. And
//! three habits of Windows with several monitors.
//!
//! HDR is in `wingdi.h` and the profiles are on Microsoft Learn. The scale and the habits are documented nowhere. They are
//! read and set the way the settings of Windows do it, which is known from reading `SettingsHandlers_PCDisplay.dll` and
//! from projects such as lihas/windows-DPI-scaling-sample. So nothing is offered unless what Windows says makes sense, and
//! whatever is set is read again afterwards.
use super::{header, text, Target};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::ColorSystem::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Extras {
    pub target: Target,
    /// The number of its picture on the graphics card.
    pub source: u32,
    /// The scales it can have, in hundredths. Empty: Windows does not say.
    pub scales: Vec<u32>,
    /// Whether HDR is on; nothing for a monitor without it.
    pub hdr: Option<bool>,
    /// The file name of its colour profile, and of all there are to choose from.
    pub profile: String,
    pub profiles: Vec<String>,
}
pub(super) fn read(target: Target, source: u32, installed: &[String]) -> Extras {
    let hdr = hdr(target);
    let (profile, profiles) = profiles(target, source, hdr == Some(true), installed);
    Extras { target, source, scales: steps(target, source).map_or(vec![], |s| s.0), hdr, profile, profiles }
}

// Scale.

/// What Windows calls steps of the scale.
const SCALES: [u32; 12] = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500];
const GET_SCALE: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(-3);
const SET_SCALE: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(-4);
/// Steps from the scale Windows recommends.
#[repr(C)]
#[derive(Default)]
struct GetScale {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    least: i32,
    now: i32,
    most: i32,
}
#[repr(C)]
#[derive(Default)]
struct SetScale {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    step: i32,
}
/// The scales to choose from and which of them it has. `None` if the numbers cannot be steps of that list.
fn choices(least: i32, now: i32, most: i32) -> Option<(Vec<u32>, usize)> {
    let count = usize::try_from(most.checked_sub(least)?).ok()? + 1;
    let at = usize::try_from(now.checked_sub(least)?).ok().filter(|i| *i < count)?;
    (least <= 0 && most >= 0 && count <= SCALES.len()).then(|| (SCALES[..count].to_vec(), at))
}
fn ask(t: Target, source: u32) -> Option<GetScale> {
    let mut s = GetScale { header: header::<GetScale>(GET_SCALE, t.luid(), source), ..Default::default() };
    (unsafe { DisplayConfigGetDeviceInfo(&mut s.header) } == 0).then_some(s)
}
fn steps(t: Target, source: u32) -> Option<(Vec<u32>, usize)> {
    ask(t, source).and_then(|s| choices(s.least, s.now, s.most))
}
impl Extras {
    /// The scale it has, as far as Windows tells it here.
    pub fn scale(&self) -> Option<u32> {
        steps(self.target, self.source).map(|(all, at)| all[at])
    }
    /// Draw everything larger or smaller on it. Windows remembers it for this monitor.
    pub fn set_scale(&self, to: u32) -> bool {
        let Some(before) = ask(self.target, self.source) else { return false };
        let Some((all, _)) = choices(before.least, before.now, before.most) else { return false };
        let Some(at) = all.iter().position(|s| *s == to) else { return false };
        let set = |step| {
            let s = SetScale { header: header::<SetScale>(SET_SCALE, self.target.luid(), self.source), step };
            !off_limits() && unsafe { DisplayConfigSetDeviceInfo(&s.header) } == 0
        };
        let done = set(before.least + at as i32);
        if done && self.scale() == Some(to) {
            return true;
        }
        if done {
            set(before.now);
        }
        false
    }
}
/// Automatic checks read, and change nothing.
fn off_limits() -> bool {
    cfg!(test) || crate::desktop::testing()
}

// HDR. Since Windows 11 24H2 there is a pair of its own for it. The older one also counts the wider colours of a monitor
// without HDR.

const GET_COLORS_2: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(15);
const SET_HDR: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(16);
#[repr(C)]
#[derive(Default)]
struct GetColors2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    bits: u32,
    encoding: i32,
    depth: u32,
    mode: i32,
}
#[repr(C)]
struct SetHdr {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    on: u32,
}
/// Whether it can show HDR and whether that is on.
fn newer(bits: u32) -> Option<bool> {
    (bits & 1 << 4 != 0).then_some(bits & 1 << 5 != 0)
}
fn older(bits: u32) -> Option<bool> {
    (bits & 1 != 0 && bits & 1 << 2 == 0).then_some(bits & 1 << 1 != 0)
}
/// The kind to set it with, and whether it is on.
fn colors(t: Target) -> Option<(DISPLAYCONFIG_DEVICE_INFO_TYPE, Option<bool>)> {
    let mut a = GetColors2 { header: header::<GetColors2>(GET_COLORS_2, t.luid(), t.id), ..Default::default() };
    if unsafe { DisplayConfigGetDeviceInfo(&mut a.header) } == 0 {
        return Some((SET_HDR, newer(a.bits)));
    }
    let mut b =
        DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO { header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, t.luid(), t.id), ..Default::default() };
    (unsafe { DisplayConfigGetDeviceInfo(&mut b.header) } == 0).then(|| (DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE, older(unsafe { b.Anonymous.value })))
}
pub(super) fn hdr(t: Target) -> Option<bool> {
    colors(t)?.1
}
/// Also sent when Windows says that it is so already: what was sent before may still be on its way.
pub(super) fn set_hdr(t: Target, on: bool) -> Result<(), WIN32_ERROR> {
    let Some((kind, Some(_))) = colors(t).filter(|_| !off_limits()) else { return Err(ERROR_NOT_SUPPORTED) };
    let s = SetHdr { header: header::<SetHdr>(kind, t.luid(), t.id), on: on.into() };
    super::answer(unsafe { DisplayConfigSetDeviceInfo(&s.header) })?;
    settled(|| hdr(t) == Some(on), || std::thread::sleep(std::time::Duration::from_millis(100)))
}
/// The monitor needs a moment to switch. Windows has agreed by then and may still name the old state.
fn settled(there: impl Fn() -> bool, mut pause: impl FnMut()) -> Result<(), WIN32_ERROR> {
    for _ in 0..30 {
        if there() {
            return Ok(());
        }
        pause();
    }
    Err(ERROR_TIMEOUT)
}

// Colour profiles.

fn taken(p: PWSTR) -> String {
    unsafe {
        let s = if p.is_null() { String::new() } else { p.to_string().unwrap_or_default() };
        LocalFree(Some(HLOCAL(p.0 as _)));
        s
    }
}
/// With HDR on a monitor uses other profiles than without.
fn kind(bright: bool) -> COLORPROFILESUBTYPE {
    if bright {
        CPST_EXTENDED_DISPLAY_COLOR_MODE
    } else {
        CPST_STANDARD_DISPLAY_COLOR_MODE
    }
}
/// Whether the user has a choice of their own for this monitor, or that of everybody counts.
fn scope(t: Target, source: u32) -> WCS_PROFILE_MANAGEMENT_SCOPE {
    unsafe { ColorProfileGetDisplayUserScope(t.luid(), source) }.unwrap_or(WCS_PROFILE_MANAGEMENT_SCOPE_SYSTEM_WIDE)
}
fn profile(t: Target, source: u32, bright: bool) -> String {
    unsafe { ColorProfileGetDisplayDefault(scope(t, source), t.luid(), source, CPT_ICC, kind(bright)) }.map(taken).unwrap_or_default()
}
/// Nothing if Windows does not say.
fn linked(t: Target, source: u32, scope: WCS_PROFILE_MANAGEMENT_SCOPE) -> Option<Vec<String>> {
    let (mut list, mut n) = (std::ptr::null_mut(), 0);
    unsafe {
        ColorProfileGetDisplayList(scope, t.luid(), source, &mut list, &mut n).ok()?;
        if list.is_null() {
            return (n == 0).then(Vec::new);
        }
        let out = (0..n as usize).filter_map(|i| (*list.add(i)).to_string().ok()).collect();
        LocalFree(Some(HLOCAL(list as _)));
        Some(out)
    }
}
/// All that are installed for monitors. Windows can list them as well, but takes half a second to look through the few
/// it comes with.
pub(super) fn installed() -> Vec<String> {
    let (mut dir, mut bytes) = ([0u16; 512], 1024);
    if !unsafe { GetColorDirectoryW(None, Some(PWSTR(dir.as_mut_ptr())), &mut bytes) }.as_bool() {
        return vec![];
    }
    let files = std::fs::read_dir(text(&dir)).into_iter().flatten().flatten();
    files.filter(|f| profile_name(&f.file_name().to_string_lossy()) && for_monitors(&f.path())).map(|f| f.file_name().to_string_lossy().into_owned()).collect()
}
/// Windows also keeps descriptions of printing methods there.
fn profile_name(s: &str) -> bool {
    [".icc", ".icm"].iter().any(|e| s.to_lowercase().ends_with(e))
}
/// The head of the file says what it is for.
fn for_monitors(p: &std::path::Path) -> bool {
    let mut head = [0; 16];
    std::fs::File::open(p).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok() && head[12..] == *b"mntr"
}
fn profiles(t: Target, source: u32, bright: bool, installed: &[String]) -> (String, Vec<String>) {
    let now = profile(t, source, bright);
    // Those Windows ties to the monitor are among them.
    let mut all = installed.to_vec();
    all.push(now.clone());
    all.retain(|p| profile_name(p));
    all.sort_by_key(|p| p.to_lowercase());
    all.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    (now, all)
}
/// The profiles of one monitor that are this user's own, and the one that is in use.
trait Links {
    /// Nothing if Windows does not say.
    fn linked(&self, name: &str) -> Option<bool>;
    /// The one this user has chosen, whether Windows goes by it or not.
    fn chosen(&self) -> String;
    fn in_use(&self) -> String;
    fn choose(&mut self, name: &str) -> bool;
    /// Tie it to the monitor and choose it.
    fn add(&mut self, name: &str) -> bool;
    fn remove(&mut self, name: &str) -> bool;
}
/// Use this profile. If Windows then goes by another one all the same, everything is as it was before.
fn use_profile(l: &mut impl Links, name: &str) -> bool {
    let (known, before) = (l.linked(name), l.chosen());
    let set = if known == Some(true) { l.choose(name) } else { l.add(name) };
    if set && l.in_use().eq_ignore_ascii_case(name) {
        return true;
    }
    // Only what was surely not there before. One that was tied to the monitor already is the user's.
    if known == Some(false) && l.linked(name) == Some(true) {
        l.remove(name);
    }
    if !before.is_empty() && !l.chosen().eq_ignore_ascii_case(&before) {
        l.choose(&before);
    }
    false
}
struct Monitor {
    target: Target,
    source: u32,
    bright: bool,
}
const MINE: WCS_PROFILE_MANAGEMENT_SCOPE = WCS_PROFILE_MANAGEMENT_SCOPE_CURRENT_USER;
impl Links for Monitor {
    fn linked(&self, name: &str) -> Option<bool> {
        linked(self.target, self.source, MINE).map(|all| all.iter().any(|p| p.eq_ignore_ascii_case(name)))
    }
    fn chosen(&self) -> String {
        unsafe { ColorProfileGetDisplayDefault(MINE, self.target.luid(), self.source, CPT_ICC, kind(self.bright)) }.map(taken).unwrap_or_default()
    }
    fn in_use(&self) -> String {
        profile(self.target, self.source, self.bright)
    }
    fn choose(&mut self, name: &str) -> bool {
        unsafe { ColorProfileSetDisplayDefaultAssociation(MINE, &HSTRING::from(name), CPT_ICC, kind(self.bright), self.target.luid(), self.source) }.is_ok()
    }
    fn add(&mut self, name: &str) -> bool {
        unsafe { ColorProfileAddDisplayAssociation(MINE, &HSTRING::from(name), self.target.luid(), self.source, true, self.bright) }.is_ok()
    }
    fn remove(&mut self, name: &str) -> bool {
        unsafe { ColorProfileRemoveDisplayAssociation(MINE, &HSTRING::from(name), self.target.luid(), self.source, self.bright) }.is_ok()
    }
}
impl Extras {
    /// Use this profile, for this user only.
    pub fn set_profile(&self, name: &str) -> bool {
        let may = !off_limits() && self.profiles.iter().any(|p| p == name);
        may && use_profile(&mut Monitor { target: self.target, source: self.source, bright: hdr(self.target) == Some(true) }, name)
    }
}

// Habits.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Habit {
    /// Windows go back to where they were when a monitor comes back.
    Remember,
    /// The windows of a monitor that is unplugged are minimised.
    Minimise,
    /// The pointer does not get stuck where one monitor is higher than the other.
    Ease,
}
impl Habit {
    pub const ALL: [Habit; 3] = [Habit::Remember, Habit::Minimise, Habit::Ease];
    /// The numbers to read and to set it with, and the value that means on. None of them is in `winuser.h`.
    fn code(self) -> (u32, u32, u32) {
        match self {
            Habit::Remember => (0x202e, 0x202f, 0),
            Habit::Minimise => (0x202a, 0x202b, 0),
            Habit::Ease => (0x2032, 0x2033, 1),
        }
    }
    /// `None`: this Windows does not know it.
    pub fn on(self) -> Option<bool> {
        let (get, _, on) = self.code();
        // Something that is neither, to see whether Windows has answered.
        let mut v = u32::MAX;
        unsafe { SystemParametersInfoW(SYSTEM_PARAMETERS_INFO_ACTION(get), 0, Some(&mut v as *mut _ as _), Default::default()) }.ok()?;
        (v <= 1).then_some(v == on)
    }
    pub fn set(self, to: bool) -> bool {
        let (_, set, on) = self.code();
        let Some(before) = self.on().filter(|_| !off_limits()) else { return false };
        let send = |to| {
            // The value itself stands where others have a pointer.
            let v = if to { on } else { 1 - on };
            unsafe { SystemParametersInfoW(SYSTEM_PARAMETERS_INFO_ACTION(set), 0, Some(v as usize as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }.is_ok()
        };
        set_or_leave(before, to, send, || self.on())
    }
}
/// Set it and read it again. If it is not what was asked for, put back what was there.
fn set_or_leave(before: bool, to: bool, mut send: impl FnMut(bool) -> bool, read: impl Fn() -> Option<bool>) -> bool {
    let sent = send(to);
    let now = read();
    if sent && now == Some(to) {
        return true;
    }
    if now != Some(before) {
        send(before);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_become_scales() {
        // A monitor for which Windows recommends 150 %, and which has 100 %.
        assert_eq!(choices(-2, -2, 3), Some((vec![100, 125, 150, 175, 200, 225], 0)));
        assert_eq!(choices(0, 1, 3), Some((vec![100, 125, 150, 175], 1)));
        for strange in [(0, 4, 3), (0, -1, 3), (1, 1, 3), (-3, -3, -1), (0, 0, 12), (i32::MIN, 0, i32::MAX), (3, 0, 0)] {
            assert_eq!(choices(strange.0, strange.1, strange.2), None, "{strange:?}");
        }
    }
    #[test]
    fn sizes_are_those_of_windows() {
        assert_eq!((size_of::<GetScale>(), size_of::<SetScale>(), size_of::<GetColors2>(), size_of::<SetHdr>()), (32, 24, 36, 24));
    }
    #[test]
    fn wider_colours_are_not_hdr() {
        assert_eq!([0b1, 0b1_0000, 0b11_0000, 0b1100_0011].map(newer), [None, Some(false), Some(true), None]);
        assert_eq!([0b0, 0b1, 0b11, 0b111].map(older), [None, Some(false), Some(true), None]);
    }
    #[test]
    fn a_monitor_may_take_a_moment_to_switch() {
        let waited = std::cell::Cell::new(0);
        let after = |n: u32| {
            waited.set(0);
            (settled(|| waited.get() >= n, || waited.set(waited.get() + 1)), waited.get())
        };
        assert_eq!(after(0), (Ok(()), 0));
        assert_eq!(after(15), (Ok(()), 15));
        assert_eq!(after(u32::MAX), (Err(ERROR_TIMEOUT), 30));
    }
    #[test]
    fn a_habit_that_did_not_take_is_as_before() {
        use std::cell::RefCell;
        // What Windows says after each time it was set.
        let run = |before, to, says: &[Option<bool>], takes: bool| {
            let sent = RefCell::new(vec![]);
            let send = |v| {
                sent.borrow_mut().push(v);
                takes
            };
            let done = set_or_leave(before, to, send, || says[sent.borrow().len() - 1]);
            (done, sent.into_inner())
        };
        assert_eq!(run(false, true, &[Some(true)], true), (true, vec![true]));
        // It cannot be read any more, or changed although Windows says no.
        assert_eq!(run(false, true, &[None], true), (false, vec![true, false]));
        assert_eq!(run(false, true, &[Some(true)], false), (false, vec![true, false]));
        // Nothing has happened, so there is nothing to put back.
        assert_eq!(run(false, true, &[Some(false)], true), (false, vec![true]));
    }
    /// Profiles in memory. `deaf`: Windows goes by the one of everybody, whatever this user chooses.
    #[derive(Clone, Debug, PartialEq)]
    struct Paper {
        mine: Vec<String>,
        chosen: String,
        deaf: bool,
        /// How often Windows does not say what is tied to the monitor.
        mute: std::cell::Cell<u32>,
    }
    impl Links for Paper {
        fn linked(&self, name: &str) -> Option<bool> {
            let left = self.mute.get();
            self.mute.set(left.saturating_sub(1));
            (left == 0).then(|| self.mine.iter().any(|p| p == name))
        }
        fn chosen(&self) -> String {
            self.chosen.clone()
        }
        fn in_use(&self) -> String {
            if self.deaf {
                "everybody.icm".into()
            } else {
                self.chosen.clone()
            }
        }
        fn choose(&mut self, name: &str) -> bool {
            self.chosen = name.into();
            self.mine.iter().any(|p| p == name)
        }
        fn add(&mut self, name: &str) -> bool {
            if !self.mine.iter().any(|p| p == name) {
                self.mine.push(name.into());
            }
            self.choose(name)
        }
        fn remove(&mut self, name: &str) -> bool {
            self.mine.retain(|p| p != name);
            // Windows takes another one by itself.
            self.chosen = self.mine.last().cloned().unwrap_or_default();
            true
        }
    }
    #[test]
    fn a_profile_that_did_not_take_leaves_everything_as_before() {
        let start = Paper { mine: vec!["a.icm".into(), "b.icm".into()], chosen: "a.icm".into(), deaf: true, mute: Default::default() };
        for name in ["b.icm", "new.icm"] {
            let mut p = start.clone();
            assert!(!use_profile(&mut p, name));
            assert_eq!(p, start, "{name}");
            let mut p = Paper { deaf: false, ..start.clone() };
            assert!(use_profile(&mut p, name) && p.chosen == name && p.linked(name) == Some(true));
        }
        // Windows did not say at first that it was tied already. It is not ours to untie.
        let mut p = start.clone();
        p.mute.set(1);
        assert!(!use_profile(&mut p, "b.icm"));
        assert_eq!(p, start);
        // Somebody who had none has none.
        let none = Paper { mine: vec![], chosen: String::new(), deaf: true, mute: Default::default() };
        let mut p = none.clone();
        assert!(!use_profile(&mut p, "new.icm"));
        assert_eq!(p, none);
    }
    #[test]
    fn only_profiles_of_monitors_are_offered() {
        let p = std::env::temp_dir().join(format!("shellite-profile-{}.icc", std::process::id()));
        let of = |kind: &[u8]| {
            std::fs::write(&p, [&[0; 12], kind, &[0; 9]].concat()).unwrap();
            for_monitors(&p)
        };
        assert_eq!([of(b"mntr"), of(b"prtr"), of(b"")], [true, false, false]);
        std::fs::remove_file(&p).unwrap();
        assert!(!for_monitors(&p) && profile_name("A.ICM") && !profile_name("sRGB.cdmp"));
        // Windows comes with this one.
        assert!(installed().iter().any(|n| n.eq_ignore_ascii_case("sRGB Color Space Profile.icm")));
    }
    #[test]
    fn automatic_checks_change_nothing() {
        for s in super::super::all() {
            let before = (s.more.scale(), s.more.hdr);
            assert!(s.more.scales.iter().all(|x| !s.more.set_scale(*x)) && s.more.profiles.iter().all(|p| !s.more.set_profile(p)));
            assert_eq!((s.more.scale(), hdr(s.more.target)), before);
        }
        assert!(Habit::ALL.iter().all(|h| !h.set(true) && !h.set(false)));
    }
    /// Only reads. By hand, since it needs real monitors.
    #[test]
    #[ignore]
    fn what_windows_says_here() {
        for s in super::super::all() {
            println!("{} {:?} {} % {:?}", s.name, s.turn, s.scale, s.more);
            println!("   scale {:?}, raw {:?}", s.more.scale(), ask(s.more.target, s.more.source).map(|g| (g.least, g.now, g.most)));
            println!("   scope {:?}, colours {:?}", scope(s.more.target, s.more.source), colors(s.more.target));
            assert_eq!(s.more.scale(), Some(s.scale));
        }
        println!("{:?}", super::super::monitors());
        println!("{:?}", Habit::ALL.map(|h| (h, h.on())));
    }
}
