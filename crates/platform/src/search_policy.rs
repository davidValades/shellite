//! Windows Search UI and Widgets are computer policies. Never replace a configured value, and never remove one silently that
//! may belong to somebody else. Each is on its own: what Windows refuses for one does not hold up the other.
//! The search index and Shellite's own search and widgets are independent of these settings.
use crate::util;
use std::io::{Error, ErrorKind, Result};
use windows::{
    core::{w, Owned, HSTRING, PCWSTR},
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, FILETIME},
        System::Registry::*,
    },
};

const MARKS: &str = r"SOFTWARE\Shellite";
#[derive(Clone, Copy)]
struct Policy {
    key: &'static str,
    name: &'static str,
    disabled: u32,
    mark: &'static str,
}
// Policy CSP Search/DisableSearch and NewsAndInterests/AllowNewsAndInterests.
const SEARCH: Policy = Policy { key: r"SOFTWARE\Policies\Microsoft\Windows\Windows Search", name: "DisableSearch", disabled: 1, mark: "DisabledWindowsSearch" };
const WIDGETS: Policy = Policy { key: r"SOFTWARE\Policies\Microsoft\Dsh", name: "AllowNewsAndInterests", disabled: 0, mark: "DisabledWindowsWidgets" };
const BOTH: [Policy; 2] = [SEARCH, WIDGETS];
const OFF: PCWSTR = w!("--windows-features-off");
const ON: PCWSTR = w!("--windows-features-on");
const ALL_ON: PCWSTR = w!("--windows-features-on-all");
/// What the elevated copy is asked to do.
pub fn asked(option: &str) -> Option<Ask> {
    unsafe { [(OFF, Ask::Off), (ON, Ask::Ours), (ALL_ON, Ask::All)].into_iter().find(|(o, _)| o.to_string().is_ok_and(|o| o == option)) }.map(|x| x.1)
}
/// The mark from before the policy is written until Windows has taken it.
const INTENT: &str = "v2-writing";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Value {
    Absent,
    Ours,
    /// It has our value and our mark, but the key was written to since, or we died in between. Only the user can tell.
    Doubtful,
    #[default]
    Managed,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ask {
    Off,
    /// Take back what is surely ours.
    Ours,
    /// And what is doubtful. The user has said so.
    All,
}
/// What touches the policies themselves.
type Step<'a> = &'a dyn Fn(HKEY, Policy) -> Result<()>;
fn write(root: HKEY, p: Policy) -> Result<()> {
    util::reg_set_u32(root, p.key, p.name, p.disabled).map_err(Error::from)
}
fn erase(root: HKEY, p: Policy) -> Result<()> {
    delete(root, p.key, p.name)
}

impl Policy {
    // The registry has no author field. A later write to the key, even to a neighbouring value, makes ours doubtful.
    fn stamp(self, root: HKEY) -> Result<String> {
        let (mut k, mut time) = (HKEY::default(), FILETIME::default());
        unsafe {
            RegOpenKeyExW(root, &HSTRING::from(self.key), None, KEY_QUERY_VALUE, &mut k).ok()?;
            let k = Owned::new(k);
            RegQueryInfoKeyW(*k, None, None, None, None, None, None, None, None, None, None, Some(&mut time)).ok()?;
        }
        Ok(format!("v2-{:08x}{:08x}", time.dwHighDateTime, time.dwLowDateTime))
    }
    fn state(self, root: HKEY) -> Value {
        match util::read_value(root, self.key, self.name, RRF_RT_REG_DWORD) {
            Ok(None) => return Value::Absent,
            Ok(Some(bytes)) if bytes == self.disabled.to_le_bytes() => {}
            _ => return Value::Managed,
        }
        // Earlier releases marked Search with a DWORD. That mark lacks a timestamp.
        if self.mark == SEARCH.mark && util::reg_u32(root, MARKS, self.mark) == Some(1) {
            return Value::Ours;
        }
        match util::reg_text(root, MARKS, self.mark) {
            Some(mark) if self.stamp(root).is_ok_and(|s| s == mark) => Value::Ours,
            Some(_) => Value::Doubtful,
            None => Value::Managed,
        }
    }
    fn disable(self, root: HKEY, write: Step) -> Result<()> {
        if self.state(root) != Value::Absent {
            return Err(ErrorKind::AlreadyExists.into());
        }
        // First of all: whenever this process ends, somebody can tell where the value may come from.
        util::reg_set_text(root, MARKS, self.mark, INTENT)?;
        let done = write(root, self).and_then(|()| self.stamp(root)).and_then(|stamp| util::reg_set_text(root, MARKS, self.mark, &stamp).map_err(Error::from));
        if let Err(e) = done {
            // Half done. If even this fails, the mark stays and the value is doubtful.
            if util::reg_u32(root, self.key, self.name) == Some(self.disabled) {
                delete(root, self.key, self.name)?;
            }
            delete(root, MARKS, self.mark)?;
            return Err(e);
        }
        // A later writer may have come in between.
        if self.state(root) != Value::Ours {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }
    fn restore(self, root: HKEY, all: bool, erase: Step) -> Result<()> {
        let now = self.state(root);
        if now == Value::Ours || all && now == Value::Doubtful {
            erase(root, self)?;
            if self.state(root) != Value::Absent {
                return Err(ErrorKind::InvalidData.into());
            }
        } else if now == Value::Doubtful {
            return Ok(());
        }
        // Nor may an old mark claim what somebody else writes later.
        delete(root, MARKS, self.mark)
    }
}

fn delete(root: HKEY, path: &str, name: &str) -> Result<()> {
    let status = unsafe { RegDeleteKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name)) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    status.ok().map_err(Error::from)
}

/// How the two are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub search: Value,
    pub widgets: Value,
}
impl Choice {
    pub fn each(self) -> [Value; 2] {
        [self.search, self.widgets]
    }
    /// Something can be taken back, perhaps only after a question.
    pub fn ours(self) -> bool {
        self.each().contains(&Value::Ours) || self.doubtful()
    }
    pub fn doubtful(self) -> bool {
        self.each().contains(&Value::Doubtful)
    }
    pub fn can_disable(self) -> bool {
        self.each().contains(&Value::Absent)
    }
}
fn choice(root: HKEY, pair: [Policy; 2]) -> Choice {
    let [search, widgets] = pair.map(|p| p.state(root));
    Choice { search, widgets }
}
pub fn current() -> Choice {
    choice(HKEY_LOCAL_MACHINE, BOTH)
}

/// Asks for an administrator once. What came of each of the two, `current` says.
pub fn request(ask: Ask) -> Result<()> {
    if cfg!(test) || crate::desktop::testing() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    util::run_self_elevated(match ask {
        Ask::Off => OFF,
        Ask::Ours => ON,
        Ask::All => ALL_ON,
    })
}
/// Nobody gave the permission.
pub fn cancelled(e: &Error) -> bool {
    e.raw_os_error().is_some_and(|c| c as u32 == ERROR_CANCELLED.0 || c == ERROR_CANCELLED.to_hresult().0)
}
/// Windows let nobody write it, not even an administrator.
pub fn refused(e: &Error) -> bool {
    e.raw_os_error().is_some_and(|c| c as u32 == ERROR_ACCESS_DENIED.0 || c == ERROR_ACCESS_DENIED.to_hresult().0)
}
pub fn set(ask: Ask) -> Result<()> {
    if cfg!(test) || crate::desktop::testing() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    set_in(HKEY_LOCAL_MACHINE, BOTH, ask, &write, &erase)
}
/// Both are tried, whatever comes of the first. Some Windows guard the one for Widgets against every program (UCPD). That
/// is theirs to decide: it is reported and not worked around.
fn set_in(root: HKEY, pair: [Policy; 2], ask: Ask, write: Step, erase: Step) -> Result<()> {
    let [a, b] = pair.map(|p| match ask {
        Ask::Off if p.state(root) == Value::Absent => p.disable(root, write),
        Ask::Off => Ok(()),
        _ => p.restore(root, ask == Ask::All, erase),
    });
    a.and(b)
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{RegCloseKey, RegLoadAppKeyW, KEY_ALL_ACCESS, REG_PROCESS_APPKEY};
    use Value::*;

    // Some Windows installations reject the Widgets policy even under RegLoadAppKey, so another name stands for it.
    const TEST: [Policy; 2] = [SEARCH, Policy { key: r"SOFTWARE\Sample", name: "TestWidgets", ..WIDGETS }];

    /// A hive in a file of its own stands for the settings of the computer.
    fn in_a_hive(name: &str, test: impl FnOnce(HKEY)) {
        let dir = std::env::temp_dir().join(format!("shellite-policy-{name}-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut key = HKEY::default();
        unsafe { RegLoadAppKeyW(&HSTRING::from(dir.join("hive").as_path()), &mut key, KEY_ALL_ACCESS.0, REG_PROCESS_APPKEY, None) }.ok().unwrap();
        test(key);
        let _ = unsafe { RegCloseKey(key) };
        let _ = std::fs::remove_dir_all(dir);
    }
    fn set(k: HKEY, ask: Ask) -> Result<()> {
        set_in(k, TEST, ask, &write, &erase)
    }
    fn states(k: HKEY) -> [Value; 2] {
        choice(k, TEST).each()
    }
    fn value(k: HKEY, p: Policy) -> Option<u32> {
        util::reg_u32(k, p.key, p.name)
    }
    fn marked(k: HKEY, p: Policy) -> bool {
        util::raw_value(k, MARKS, p.mark).is_some()
    }

    #[test]
    fn both_are_reversible_and_only_a_request_changes_them() {
        in_a_hive("pair", |k| {
            assert_eq!(states(k), [Absent; 2]);
            for ask in [Ask::Ours, Ask::Off, Ask::Off, Ask::Ours, Ask::All] {
                set(k, ask).unwrap();
                let off = ask == Ask::Off;
                for p in TEST {
                    assert_eq!((value(k, p), marked(k, p)), (off.then_some(p.disabled), off));
                }
                assert_eq!(states(k), [if off { Ours } else { Absent }; 2]);
            }
        });
        assert!(request(Ask::Off).is_err() && super::set(Ask::Ours).is_err());
        assert_eq!(["--windows-features-off", "--windows-features-on", "--windows-features-on-all", "--windows"].map(asked), [Some(Ask::Off), Some(Ask::Ours), Some(Ask::All), None]);
    }

    #[test]
    fn what_windows_refuses_for_one_does_not_hold_up_the_other() {
        in_a_hive("refused", |k| {
            for (n, p) in TEST.into_iter().enumerate() {
                let guard = |root: HKEY, q: Policy| if q.mark == p.mark { Err(Error::from_raw_os_error(5)) } else { write(root, q) };
                let e = set_in(k, TEST, Ask::Off, &guard, &erase).unwrap_err();
                assert!(refused(&e) && !cancelled(&e));
                let (mut now, mut marks) = ([Ours; 2], [true; 2]);
                (now[n], marks[n]) = (Absent, false);
                assert_eq!((states(k), TEST.map(|p| marked(k, p))), (now, marks));
                // Later it goes through, and the other one stays ours.
                set(k, Ask::Off).unwrap();
                assert_eq!(states(k), [Ours; 2]);
                set(k, Ask::Ours).unwrap();
                assert_eq!(states(k), [Absent; 2]);
            }
        });
    }

    #[test]
    fn never_claim_an_existing_policy_even_with_the_same_value() {
        in_a_hive("foreign", |k| {
            for (i, p) in TEST.into_iter().enumerate() {
                for n in [0, 1, 2] {
                    util::reg_set_u32(k, p.key, p.name, n).unwrap();
                    set(k, Ask::Off).unwrap();
                    let mut now = [Ours; 2];
                    now[i] = Managed;
                    assert_eq!(states(k), now, "only the other one");
                    for ask in [Ask::Ours, Ask::All] {
                        set(k, ask).unwrap();
                        assert_eq!((value(k, p), marked(k, p)), (Some(n), false));
                    }
                }
                util::reg_set_text(k, p.key, p.name, "1").unwrap();
                assert_eq!(p.state(k), Managed);
                delete(k, p.key, p.name).unwrap();
            }
        });
    }

    #[test]
    fn a_later_writer_makes_it_doubtful_and_only_the_user_decides() {
        in_a_hive("later", |k| {
            for (i, p) in TEST.into_iter().enumerate() {
                // Another value: surely theirs.
                set(k, Ask::Off).unwrap();
                util::reg_set_u32(k, p.key, p.name, 1 - p.disabled).unwrap();
                set(k, Ask::All).unwrap();
                assert_eq!((p.state(k), value(k, p), marked(k, p)), (Managed, Some(1 - p.disabled), false));
                delete(k, p.key, p.name).unwrap();
                // A neighbour in the same key. The clock of the registry needs a moment to go on.
                set(k, Ask::Off).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(30));
                util::reg_set_u32(k, p.key, "Neighbour", 1).unwrap();
                let mut now = [Ours; 2];
                now[i] = Doubtful;
                assert_eq!(states(k), now);
                assert!(choice(k, TEST).doubtful() && choice(k, TEST).ours() && !choice(k, TEST).can_disable());
                // Without the word of the user it stays, and it is still known that it may be ours.
                set(k, Ask::Ours).unwrap();
                assert_eq!((p.state(k), marked(k, p)), (Doubtful, true));
                set(k, Ask::All).unwrap();
                assert_eq!((states(k), marked(k, p), util::reg_u32(k, p.key, "Neighbour")), ([Absent; 2], false, Some(1)));
            }
        });
    }

    #[test]
    fn whenever_it_dies_the_value_can_be_taken_back() {
        in_a_hive("dies", |k| {
            for p in TEST {
                // Right after the value was written, which is when the mark does not fit yet.
                let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _ = p.disable(k, &|root, p| {
                        write(root, p)?;
                        std::panic::resume_unwind(Box::new(()))
                    });
                }));
                assert!(died.is_err() && value(k, p) == Some(p.disabled));
                assert_eq!(p.state(k), Doubtful);
                p.restore(k, true, &erase).unwrap();
                // Before that only the mark is there. It claims nothing, and goes with the next request.
                util::reg_set_text(k, MARKS, p.mark, INTENT).unwrap();
                assert_eq!(p.state(k), Absent);
                p.restore(k, false, &erase).unwrap();
                assert!(!marked(k, p));
            }
        });
    }

    #[test]
    fn the_mark_of_an_earlier_release_counts() {
        in_a_hive("legacy", |k| {
            util::reg_set_u32(k, MARKS, SEARCH.mark, 1).unwrap();
            assert_eq!(states(k), [Absent; 2]);
            util::reg_set_u32(k, SEARCH.key, SEARCH.name, 1).unwrap();
            assert_eq!(states(k), [Ours, Absent]);
            set(k, Ask::Off).unwrap();
            assert_eq!(states(k), [Ours; 2]);
            set(k, Ask::Ours).unwrap();
            assert_eq!(states(k), [Absent; 2]);
        });
    }

    #[test]
    fn a_failure_of_the_first_does_not_keep_the_second() {
        in_a_hive("first", |k| {
            for (n, p) in TEST.into_iter().enumerate() {
                set(k, Ask::Off).unwrap();
                let guard = |root: HKEY, q: Policy| if q.mark == p.mark { Err(Error::from_raw_os_error(5)) } else { erase(root, q) };
                assert!(set_in(k, TEST, Ask::Ours, &write, &guard).is_err());
                let mut now = [Absent; 2];
                now[n] = Ours;
                assert_eq!(states(k), now);
                set(k, Ask::Ours).unwrap();
            }
        });
    }
}
