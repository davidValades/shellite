//! Night light: warmer colours in the evening.
//!
//! Windows has no interface for it. Its settings write two values into the registry, in the format of its cloud store, and
//! `Windows.Shell.BlueLightReduction.dll` takes them from there and colours the screens. The format is documented nowhere;
//! others have worked it out, such as the crate sem-reg. So this module
//!
//! - understands a value only if writing it anew gives the very same bytes, and leaves everything else alone,
//! - writes a value only if it is still the one that was read, and reads it again afterwards,
//! - does nothing when no process has that library loaded, since nobody would carry out what is written.
use crate::util;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{w, Owned, HSTRING};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;

/// Hour and minute.
pub type Time = (u8, u8);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Only when somebody switches it on.
    Never,
    /// From sunset to sunrise.
    Sun,
    Hours(Time, Time),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Night {
    pub on: bool,
    pub plan: Plan,
    /// The hours Windows has written down, also while another plan is in use.
    pub hours: (Time, Time),
    /// Sunset and sunrise, if Windows knows where the computer is.
    pub sun: Option<(Time, Time)>,
}

const STORE: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current";
const SETTINGS: &str = "settings";
const STATE: &str = "bluelightreductionstate";
fn path(what: &str) -> String {
    let name = format!("windows.data.bluelightreduction.{what}");
    format!(r"{STORE}\default${name}\{name}")
}

/// Reads bytes from the front.
struct Bytes<'a>(&'a [u8]);
impl Bytes<'_> {
    /// Go past these, if they come next.
    fn skip(&mut self, b: &[u8]) -> bool {
        self.0.strip_prefix(b).map(|rest| self.0 = rest).is_some()
    }
    fn byte(&mut self) -> Option<u8> {
        let (b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*b)
    }
    /// Seven bits at a time, the lowest first.
    fn number(&mut self) -> Option<u64> {
        let mut out = 0;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            out |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return Some(out);
            }
        }
        None
    }
    /// A field with hour and minute. Either is left out when it is zero.
    fn time(&mut self, id: u8) -> Option<Option<Time>> {
        if !self.skip(&[0xca, id]) {
            return Some(None);
        }
        let h = if self.skip(&[0x0e]) { self.byte()? } else { 0 };
        let m = if self.skip(&[0x2e]) { self.byte()? } else { 0 };
        (self.skip(&[0]) && h < 24 && m < 60).then_some(Some((h, m)))
    }
}
fn number(mut n: u64, out: &mut Vec<u8>) {
    while n > 0x7f {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}
fn time(id: u8, t: Option<Time>, out: &mut Vec<u8>) {
    let Some((h, m)) = t else { return };
    out.extend([0xca, id]);
    if h > 0 {
        out.extend([0x0e, h]);
    }
    if m > 0 {
        out.extend([0x2e, m]);
    }
    out.push(0);
}

const HEAD: [u8; 4] = [0x43, 0x42, 1, 0];
/// The frame around both values: when it was written, in seconds since 1970, and what.
fn frame(at: u64, body: &[u8]) -> Vec<u8> {
    let mut out = [&HEAD[..], &[0x0a, 2, 1, 0, 0x2a, 6]].concat();
    number(at, &mut out);
    out.extend([0x2a, 0x2b, 0x0e]);
    number(body.len() as u64, &mut out);
    out.extend(body);
    out.extend([0; 3]);
    out
}
fn unframe(all: &[u8]) -> Option<(u64, &[u8])> {
    let mut b = Bytes(all);
    if !b.skip(&HEAD) || !b.skip(&[0x0a, 2, 1, 0, 0x2a, 6]) {
        return None;
    }
    let at = b.number()?;
    if !b.skip(&[0x2a, 0x2b, 0x0e]) {
        return None;
    }
    let len = usize::try_from(b.number()?).ok()?;
    let body = b.0.get(..len)?;
    (frame(at, body) == all).then_some((at, body))
}

/// The value with the plan.
#[derive(Clone, Debug, PartialEq)]
struct Settings {
    planned: bool,
    /// Hours somebody has chosen, instead of sunset and sunrise.
    chosen: bool,
    from: Option<Time>,
    to: Option<Time>,
    /// How warm, as Windows has it.
    warmth: Option<u64>,
    sunset: Option<Time>,
    sunrise: Option<Time>,
}
impl Settings {
    /// While somebody moves the slider for the warmth, Windows adds a field at the end. Then this is not the time to write.
    fn read(body: &[u8]) -> Option<Settings> {
        let mut b = Bytes(body);
        if !b.skip(&HEAD) {
            return None;
        }
        let s = Settings {
            planned: b.skip(&[0x02, 1]),
            chosen: b.skip(&[0xc2, 0x0a, 0]),
            from: b.time(0x14)?,
            to: b.time(0x1e)?,
            warmth: if b.skip(&[0xcf, 0x28]) { Some(b.number()?) } else { None },
            sunset: b.time(0x32)?,
            sunrise: b.time(0x3c)?,
        };
        (s.bytes() == body).then_some(s)
    }
    fn bytes(&self) -> Vec<u8> {
        let mut out = HEAD.to_vec();
        if self.planned {
            out.extend([0x02, 1]);
        }
        if self.chosen {
            out.extend([0xc2, 0x0a, 0]);
        }
        time(0x14, self.from, &mut out);
        time(0x1e, self.to, &mut out);
        if let Some(w) = self.warmth {
            out.extend([0xcf, 0x28]);
            number(w, &mut out);
        }
        time(0x32, self.sunset, &mut out);
        time(0x3c, self.sunrise, &mut out);
        out.push(0);
        out
    }
    fn hours(&self) -> (Time, Time) {
        // What the settings of Windows begin with.
        (self.from.unwrap_or((21, 0)), self.to.unwrap_or((7, 0)))
    }
    fn plan(&self) -> Plan {
        match (self.planned, self.chosen) {
            (false, _) => Plan::Never,
            (true, false) => Plan::Sun,
            (true, true) => Plan::Hours(self.hours().0, self.hours().1),
        }
    }
    fn with(&self, p: Plan) -> Settings {
        let mut s = self.clone();
        s.planned = p != Plan::Never;
        match p {
            Plan::Never => {}
            Plan::Sun => s.chosen = false,
            Plan::Hours(from, to) => (s.chosen, s.from, s.to) = (true, Some(from), Some(to)),
        }
        s
    }
}
/// The value that says whether it is on.
#[derive(Clone, Debug, PartialEq)]
struct State {
    on: bool,
    /// Who switched it last: somebody by hand, or the plan.
    hand: bool,
    /// When, in tenths of a microsecond since 1601.
    since: u64,
}
impl State {
    fn read(body: &[u8]) -> Option<State> {
        let mut b = Bytes(body);
        if !b.skip(&HEAD) {
            return None;
        }
        let (on, hand) = (b.skip(&[0x10, 0]), b.skip(&[0xd0, 0x0a, 2]));
        let s = State { on, hand, since: if b.skip(&[0xc6, 0x14]) { b.number()? } else { return None } };
        (s.bytes() == body).then_some(s)
    }
    fn bytes(&self) -> Vec<u8> {
        let mut out = HEAD.to_vec();
        if self.on {
            out.extend([0x10, 0]);
        }
        if self.hand {
            out.extend([0xd0, 0x0a, 2]);
        }
        out.extend([0xc6, 0x14]);
        number(self.since, &mut out);
        out.push(0);
        out
    }
}

fn data(root: HKEY, what: &str) -> Option<Vec<u8>> {
    util::raw_value(root, &path(what), "Data").filter(|v| v.0 == REG_BINARY).map(|v| v.1)
}
/// `new`: what comes instead of what is there, or nothing if that makes no sense.
fn write(root: HKEY, what: &str, new: impl FnOnce(&[u8]) -> Option<Vec<u8>>) -> bool {
    let Some(old) = data(root, what) else { return false };
    let Some((at, body)) = unframe(&old) else { return false };
    let Some(new) = new(body) else { return false };
    if new == body {
        return true;
    }
    // Windows takes only what is newer than what it has.
    let new = frame((util::now() as u64).max(at + 2), &new);
    // Windows may have written meanwhile.
    data(root, what).as_ref() == Some(&old)
        && unsafe { RegSetKeyValueW(root, &HSTRING::from(path(what)), w!("Data"), REG_BINARY.0, Some(new.as_ptr() as _), new.len() as u32) }.is_ok()
        && data(root, what) == Some(new)
}
fn read(root: HKEY) -> Option<Night> {
    let (settings, state) = (data(root, SETTINGS)?, data(root, STATE)?);
    let s = Settings::read(unframe(&settings)?.1)?;
    let on = State::read(unframe(&state)?.1)?.on;
    Some(Night { on, plan: s.plan(), hours: s.hours(), sun: s.sunset.zip(s.sunrise).filter(|(a, b)| a != b) })
}
fn switch(root: HKEY, on: bool) -> bool {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100) + 116_444_736_000_000_000;
    write(root, STATE, |b| State::read(b).map(|s| if s.on == on { s } else { State { on, hand: true, since } }.bytes()))
}
fn plan(root: HKEY, p: Plan) -> bool {
    write(root, SETTINGS, |b| Settings::read(b).map(|s| s.with(p).bytes()))
}

/// From and until, as somebody types them: `21:30 - 7`, `9:30 pm – 7 am`.
pub fn read_hours(s: &str) -> Option<(Time, Time)> {
    let s = s.trim().to_lowercase();
    let (a, b) = s.split_once(['-', '–', '—'])?;
    let one = |s: &str| -> Option<Time> {
        let s = s.trim();
        let digits = s.trim_end_matches(|c: char| c.is_alphabetic() || c == '.' || c.is_whitespace());
        let half = s[digits.len()..].replace(['.', ' ', '\u{a0}', '\u{202f}'], "");
        let (h, m) = digits.split_once([':', '.']).unwrap_or((digits, "0"));
        let (h, m) = (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?);
        let h = match half.as_str() {
            "" | "h" => h,
            "am" | "pm" if (1..=12).contains(&h) => h % 12 + if half == "pm" { 12 } else { 0 },
            _ => return None,
        };
        (h < 24 && m < 60).then_some((h, m))
    };
    // Nothing would be left of a night that ends when it begins.
    one(a).zip(one(b)).filter(|(a, b)| a != b)
}

/// Whether a process of this session carries out what is written: Explorer, or what runs the apps of the Store without it.
fn carried_out() -> bool {
    let session = |pid| {
        let mut s = 0;
        unsafe { ProcessIdToSessionId(pid, &mut s) }.ok().map(|_| s)
    };
    let mine = session(unsafe { GetCurrentProcessId() });
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let all = Owned::new(all);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(*all, &mut e).is_ok();
        while more {
            let host = ["explorer.exe", "ShellAppRuntime.exe"].iter().any(|n| util::text(&e.szExeFile).eq_ignore_ascii_case(n));
            if host && session(e.th32ProcessID) == mine && loaded(e.th32ProcessID) {
                return true;
            }
            more = Process32NextW(*all, &mut e).is_ok();
        }
    }
    false
}
fn loaded(pid: u32) -> bool {
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid) else { return false };
        let all = Owned::new(all);
        let mut e = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
        let mut more = Module32FirstW(*all, &mut e).is_ok();
        while more {
            if util::text(&e.szModule).eq_ignore_ascii_case("Windows.Shell.BlueLightReduction.dll") {
                return true;
            }
            more = Module32NextW(*all, &mut e).is_ok();
        }
    }
    false
}
/// `None`: it cannot be read for certain here, or nobody would carry out a change. Not on the thread of the interface.
pub fn now() -> Option<Night> {
    read(HKEY_CURRENT_USER).filter(|_| carried_out())
}
fn off_limits() -> bool {
    cfg!(test) || crate::desktop::testing()
}
pub fn set_on(on: bool) -> bool {
    !off_limits() && carried_out() && switch(HKEY_CURRENT_USER, on)
}
pub fn set_plan(p: Plan) -> bool {
    !off_limits() && carried_out() && plan(HKEY_CURRENT_USER, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From a real computer.
    const SETTINGS_HEX: &str = "434201000a0201002a06b0dcdbd9062a2b0e23434201000201ca140e1500ca1e0e0700cf288238ca320e112e3b00ca3c0e082e270000000000";
    const STATE_HEX: &str = "434201000a0201002a06fa8cded9062a2b0e1043420100c614faf78693edbbe6ee0100000000";
    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }
    #[test]
    fn what_windows_writes_is_understood() {
        let all = hex(SETTINGS_HEX);
        let (at, body) = unframe(&all).unwrap();
        assert_eq!(at, 1_798_762_032);
        let s = Settings::read(body).unwrap();
        assert_eq!((s.plan(), s.hours(), s.sunset, s.sunrise), (Plan::Sun, ((21, 0), (7, 0)), Some((17, 59)), Some((8, 39))));
        let all = hex(STATE_HEX);
        let s = State::read(unframe(&all).unwrap().1).unwrap();
        assert!(!s.on && !s.hand);
    }
    #[test]
    fn every_plan_comes_back() {
        let all = hex(SETTINGS_HEX);
        let first = Settings::read(unframe(&all).unwrap().1).unwrap();
        for p in [Plan::Never, Plan::Sun, Plan::Hours((0, 0), (23, 59)), Plan::Hours((22, 30), (0, 5))] {
            let s = first.with(p);
            let again = Settings::read(&s.bytes()).unwrap();
            assert_eq!((&again, again.plan()), (&s, p));
            assert_eq!((again.warmth, again.sunset), (first.warmth, first.sunset));
        }
        // Without a plan the hours stay written down.
        assert_eq!(first.with(Plan::Hours((20, 0), (6, 0))).with(Plan::Never).hours(), ((20, 0), (6, 0)));
    }
    #[test]
    fn hours_are_typed_in_either_way() {
        let night = Some(((21, 30), (7, 0)));
        assert!(["21:30 – 07:00", "21.30-7", " 9:30 PM – 7:00 AM ", "9:30 p.m. - 7 a.m."].iter().all(|s| read_hours(s) == night));
        assert_eq!(read_hours("12 am - 12 pm"), Some(((0, 0), (12, 0))));
        assert!(["", "21", "24 - 7", "21:60 - 7", "7 - 7:00", "13 pm - 7", "x - y", "1 - 2 - 3"].iter().all(|s| read_hours(s).is_none()));
    }
    /// Another format, or something cut off: hands off.
    #[test]
    fn anything_strange_is_left_alone() {
        for (all, known) in [(hex(SETTINGS_HEX), (|b| Settings::read(b).is_some()) as fn(&[u8]) -> bool), (hex(STATE_HEX), |b| State::read(b).is_some())] {
            let reads = |v: &[u8]| unframe(v).is_some_and(|(_, b)| known(b));
            assert!(reads(&all));
            for n in 0..all.len() {
                assert!(!reads(&all[..n]), "{n}");
            }
            let (at, body) = unframe(&all).unwrap();
            // The field for a preview, a field nobody knows, and another version.
            let end = body.len() - 1;
            for more in [&[0xc2, 0x46, 1, 0][..], &[0xd0, 0x50, 1, 0]] {
                assert!(!reads(&frame(at, &[&body[..end], more].concat())));
            }
            let mut other = body.to_vec();
            other[2] = 2;
            assert!(!reads(&frame(at, &other)));
            assert!(!reads(&[&all[..], &[0]].concat()));
        }
        let mut late = hex(SETTINGS_HEX);
        let i = late.windows(2).position(|w| w == [0x0e, 0x15]).unwrap();
        late[i + 1] = 24;
        assert!(Settings::read(unframe(&late).unwrap().1).is_none());
    }
    /// In a registry of its own, in a file. That of the user is never opened.
    #[test]
    fn a_change_is_written_once_and_only_over_what_was_read() {
        let file = std::env::temp_dir().join(format!("shellite-night-{}.hiv", std::process::id()));
        let mut root = HKEY::default();
        unsafe { RegLoadAppKeyW(&HSTRING::from(file.as_os_str()), &mut root, KEY_ALL_ACCESS.0, REG_PROCESS_APPKEY, None) }.ok().unwrap();
        let put = |what: &str, v: &[u8]| unsafe { RegSetKeyValueW(root, &HSTRING::from(path(what)), w!("Data"), REG_BINARY.0, Some(v.as_ptr() as _), v.len() as u32) }.ok().unwrap();
        assert_eq!((read(root), switch(root, true), plan(root, Plan::Never)), (None, false, false));
        assert!(data(root, STATE).is_none());
        put(SETTINGS, &hex(SETTINGS_HEX));
        put(STATE, &hex(STATE_HEX));
        let night = read(root).unwrap();
        assert_eq!((night.on, night.plan, night.sun), (false, Plan::Sun, Some(((17, 59), (8, 39)))));
        // What is so already is not written again.
        assert!(switch(root, false) && plan(root, Plan::Sun));
        assert_eq!((data(root, SETTINGS), data(root, STATE)), (Some(hex(SETTINGS_HEX)), Some(hex(STATE_HEX))));
        assert!(switch(root, true) && plan(root, Plan::Hours((22, 30), (6, 0))));
        let night = read(root).unwrap();
        assert_eq!((night.on, night.plan), (true, Plan::Hours((22, 30), (6, 0))));
        // Twice within a second is still newer each time.
        let at = || unframe(&data(root, STATE).unwrap()).unwrap().0;
        let first = at();
        assert!(switch(root, false) && at() > first && !read(root).unwrap().on);
        // Windows writes while we think.
        let other = frame(at() + 5, &State { on: true, hand: false, since: 1 }.bytes());
        let meddled = write(root, STATE, |b| {
            put(STATE, &other);
            State::read(b).map(|s| State { since: 7, ..s }.bytes())
        });
        assert!(!meddled && data(root, STATE) == Some(other));
        // A format from the future stays as it is.
        put(STATE, &[1, 2, 3]);
        assert!(!switch(root, true) && read(root).is_none() && data(root, STATE) == Some(vec![1, 2, 3]));
        unsafe { RegCloseKey(root) }.ok().unwrap();
        for end in ["", ".LOG1", ".LOG2"] {
            let _ = std::fs::remove_file(format!("{}{end}", file.display()));
        }
    }
    /// Only reads. By hand, since it depends on the computer.
    #[test]
    #[ignore]
    fn what_this_computer_has() {
        println!("{:?}, carried out: {}", read(HKEY_CURRENT_USER), carried_out());
    }
}
