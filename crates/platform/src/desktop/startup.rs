//! Reserve startup before ShellAppRuntime starts, commit only once our desktop answers.
use super::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;

const MARKS: [&str; 2] = ["RunStuffHasBeenRun", "StartupHasBeenRun"];

/// Only new, session-local markers belong to this supervisor. Never remove an
/// existing Windows marker, even when only one of the two already existed.
pub struct Startup {
    marks: [String; 2],
}

fn reserve(marks: &[String; 2], create: impl Fn(&str) -> bool, release: impl Fn(&str)) -> bool {
    if !create(&marks[0]) {
        return false;
    }
    if !create(&marks[1]) {
        release(&marks[0]);
        return false;
    }
    true
}

fn create(path: &str) -> bool {
    let (mut key, mut how) = (HKEY::default(), REG_CREATE_KEY_DISPOSITION::default());
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, None, REG_OPTION_VOLATILE, KEY_NOTIFY, None, &mut key, Some(&mut how)).is_err() {
            return false;
        }
        let _ = RegCloseKey(key);
    }
    how == REG_CREATED_NEW_KEY
}

fn release(path: &str) {
    let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(path)) };
}

impl Startup {
    pub fn managed() -> bool {
        use windows::Win32::System::{Diagnostics::ToolHelp::*, SystemInformation::GetSystemDirectoryW};
        unsafe {
            let mut dir = [0u16; 512];
            let n = GetSystemDirectoryW(Some(&mut dir)) as usize;
            if n == 0 || n >= dir.len() {
                return false;
            }
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
            let snapshot = Owned::new(snapshot);
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(*snapshot, &mut e).is_ok();
            while more {
                if e.th32ProcessID == std::process::id() {
                    return util::process_path(e.th32ParentProcessID).is_some_and(|p| session::shell_launcher(&p, &String::from_utf16_lossy(&dir[..n])));
                }
                more = Process32NextW(*snapshot, &mut e).is_ok();
            }
            false
        }
    }

    pub fn reserve() -> Option<Self> {
        let mut session = 0;
        if testing() || crate::wins::elevated(std::process::id()) || explorer_is_shell() {
            return None;
        }
        unsafe { ProcessIdToSessionId(std::process::id(), &mut session) }.ok()?;
        let marks = MARKS.map(|name| format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\{name}"));
        reserve(&marks, create, release).then_some(Self { marks })
    }

    /// Consume the reservation before dispatch. A crash or an update must
    /// never replay an unknown prefix of the list.
    pub fn dispatch(self) {
        util::thread("startup", startup);
    }

    pub fn return_to_windows(self) {
        for mark in self.marks.iter().rev() {
            release(mark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn startup_claim_does_not_replace_or_remove_another_owners_markers() {
        let root = std::env::temp_dir().join(format!("ShelliteStart-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let marks = MARKS.map(String::from);
        let claim = || reserve(&marks, |k| fs::create_dir(root.join(k)).is_ok(), |k| fs::remove_dir(root.join(k)).unwrap());
        fs::create_dir(root.join(MARKS[1])).unwrap();
        assert!(!claim());
        assert!(!root.join(MARKS[0]).exists());
        fs::remove_dir(root.join(MARKS[1])).unwrap();
        assert!(claim());
        assert!(!claim());
        for mark in MARKS {
            fs::remove_dir(root.join(mark)).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
