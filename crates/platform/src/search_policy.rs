//! The documented Windows policy "Fully disable Search UI" (Search/DisableSearch in the
//! policy CSP). Without Explorer the Windows shell host still loads the search window and
//! its web helpers after every sign-in, although Shellite has a search of its own.
//! The policy belongs to the whole computer and needs an administrator, so it is only
//! written on an explicit request. A policy that somebody else has set is left alone.
use crate::util;
use std::io::{Error, ErrorKind, Result};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::Registry::{RegDeleteKeyValueW, HKEY, HKEY_LOCAL_MACHINE},
    },
};

const POLICY: (&str, &str) = (r"SOFTWARE\Policies\Microsoft\Windows\Windows Search", "DisableSearch");
/// Says that the value above is ours to take away again.
const OURS: (&str, &str) = (r"SOFTWARE\Shellite", "DisabledWindowsSearch");
pub const OFF: PCWSTR = w!("--windows-search-off");
pub const ON: PCWSTR = w!("--windows-search-on");

/// Whether Shellite has turned the search of Windows off. `None`: another program or an
/// organization has set the policy, and it is not ours to change.
pub fn off() -> Option<bool> {
    off_in(HKEY_LOCAL_MACHINE)
}
/// One case cannot be told apart: our policy is removed by hand, which leaves our mark, and later an organization sets the
/// same value. The value does not say who wrote it. Only an administrator can take the mark away, and nobody asks for one
/// while the search is on. The time the key was written does not help either: any other policy in it changes that, and ours
/// would then look foreign and could not be taken back.
fn off_in(root: HKEY) -> Option<bool> {
    let ours = util::reg_u32(root, OURS.0, OURS.1) == Some(1);
    match util::raw_value(root, POLICY.0, POLICY.1) {
        None => Some(false),
        Some(_) if ours && util::reg_u32(root, POLICY.0, POLICY.1) == Some(1) => Some(true),
        Some(_) => None,
    }
}

/// Called only on an explicit settings or uninstall action.
pub fn request(off: bool) -> Result<()> {
    util::run_self_elevated(if off { OFF } else { ON })
}

/// Runs elevated. Windows reads the policy at the next sign-in.
pub fn set(off: bool) -> Result<()> {
    set_in(HKEY_LOCAL_MACHINE, off)
}
fn set_in(root: HKEY, off: bool) -> Result<()> {
    match (off_in(root), off) {
        (None, _) => return Err(ErrorKind::AlreadyExists.into()),
        (Some(now), want) if now == want => return Ok(()),
        _ => {}
    }
    if off {
        // The mark comes first: a policy without it could never be taken back.
        util::reg_set_u32(root, OURS.0, OURS.1, 1)?;
        util::reg_set_u32(root, POLICY.0, POLICY.1, 1).inspect_err(|_| util::reg_delete(root, OURS.0, OURS.1))?;
    } else {
        delete(root, POLICY)?;
        delete(root, OURS)?;
    }
    Ok(())
}
fn delete(root: HKEY, (path, name): (&str, &str)) -> Result<()> {
    let status = unsafe { RegDeleteKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name)) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    status.ok().map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{RegCloseKey, RegLoadAppKeyW, KEY_ALL_ACCESS, REG_PROCESS_APPKEY};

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

    #[test]
    fn the_policy_goes_in_and_out_without_a_trace() {
        in_a_hive("round", |k| {
            assert_eq!(off_in(k), Some(false));
            set_in(k, false).unwrap();
            assert!(util::raw_value(k, OURS.0, OURS.1).is_none());
            set_in(k, true).unwrap();
            assert_eq!((off_in(k), util::reg_u32(k, POLICY.0, POLICY.1)), (Some(true), Some(1)));
            set_in(k, true).unwrap();
            set_in(k, false).unwrap();
            assert_eq!(off_in(k), Some(false));
            assert!(util::raw_value(k, POLICY.0, POLICY.1).is_none() && util::raw_value(k, OURS.0, OURS.1).is_none());
        });
    }

    #[test]
    fn a_policy_of_somebody_else_stays_as_it_is() {
        in_a_hive("foreign", |k| {
            for value in [0, 1] {
                util::reg_set_u32(k, POLICY.0, POLICY.1, value).unwrap();
                assert_eq!(off_in(k), None);
                assert!(set_in(k, true).is_err() && set_in(k, false).is_err());
                assert_eq!(util::reg_u32(k, POLICY.0, POLICY.1), Some(value));
                assert!(util::raw_value(k, OURS.0, OURS.1).is_none());
            }
            // Changed by an organization after Shellite had set it.
            util::reg_set_u32(k, OURS.0, OURS.1, 1).unwrap();
            util::reg_set_u32(k, POLICY.0, POLICY.1, 0).unwrap();
            assert!(off_in(k).is_none() && set_in(k, false).is_err());
        });
    }

    /// Someone removed the policy by hand: the mark that is left behind claims nothing.
    #[test]
    fn a_mark_alone_does_not_count_as_off() {
        in_a_hive("mark", |k| {
            util::reg_set_u32(k, OURS.0, OURS.1, 1).unwrap();
            assert_eq!(off_in(k), Some(false));
            set_in(k, true).unwrap();
            assert_eq!(off_in(k), Some(true));
        });
    }
}
