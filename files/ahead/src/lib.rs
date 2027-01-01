//! The shell and the file manager can both ask the hidden window to open a folder.
//! A start from another program still comes through the file manager's command line.
use std::{env, fs, os::windows::fs::MetadataExt, path::{Path, PathBuf}};
use windows::{core::{w, PWSTR}, Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
    System::{DataExchange::COPYDATASTRUCT, Threading::*},
    UI::{Shell::IsUserAnAdmin, WindowsAndMessaging::*},
}};

pub mod archive;
pub mod namespace;
pub mod route;
pub mod search;

pub const TOLD: usize = 0x5348_4C41;

pub fn single_marker() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("rust-explorer").join("single-window")
}

/// When an update replaces the program, the hidden window still has the old stamp.
pub fn stamp(exe: &Path) -> Option<String> {
    let m = fs::metadata(exe).ok()?;
    Some(format!("{:x}-{:x}", m.last_write_time(), m.len()))
}

pub struct Waiting {
    window: HWND,
    pid: u32,
    version: String,
}

pub fn waiting() -> Option<Waiting> {
    unsafe {
        let window = FindWindowW(w!("ShelliteFilesAhead"), None).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let mut name = [0; 64];
        let n = GetWindowTextW(window, &mut name).max(0) as usize;
        Some(Waiting { window, pid, version: String::from_utf16_lossy(&name[..n]) })
    }
}

impl Waiting {
    pub fn matches(&self, exe: &Path) -> bool {
        stamp(exe).as_ref() == Some(&self.version)
    }

    pub fn retire(&self) {
        unsafe { let _ = PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)); }
    }

    // Do not give a folder or foreground permission to an unrelated window with the same class.
    pub fn belongs_to(&self, exe: &Path) -> bool {
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, self.pid) else { return false };
            let mut path = [0; 1024];
            let mut n = path.len() as u32;
            let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n);
            let _ = CloseHandle(process);
            read.is_ok() && String::from_utf16_lossy(&path[..n as usize]).eq_ignore_ascii_case(&exe.to_string_lossy())
        }
    }

    /// The receiver claims exactly one line. A second sender must take the ordinary launch path.
    pub fn send(&self, args: &[String], cwd: &Path, timeout_ms: u32) -> bool {
        let Some(text) = encode(args, &cwd.to_string_lossy()) else { return false };
        unsafe {
            let mut owner = 0;
            GetWindowThreadProcessId(self.window, Some(&mut owner));
            if owner == 0 || owner != self.pid { return false; }
            let _ = AllowSetForegroundWindow(owner);
            let data = COPYDATASTRUCT { dwData: TOLD, cbData: size_of_val(text.as_slice()) as u32, lpData: text.as_ptr().cast_mut().cast() };
            let mut result = 0;
            SendMessageTimeoutW(self.window, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize),
                SMTO_ABORTIFHUNG | SMTO_BLOCK, timeout_ms, Some(&mut result)).0 != 0 && result == 1
        }
    }
}

// One argument per field, including the executable. The last field is the working directory.
fn encode(args: &[String], cwd: &str) -> Option<Vec<u16>> {
    if args.iter().any(|a| a.contains(['\0', '\x01'])) || cwd.contains(['\0', '\x01']) { return None; }
    let mut text = Vec::new();
    for arg in args {
        text.extend(arg.encode_utf16());
        text.push(1);
    }
    text.extend(cwd.encode_utf16());
    text.push(0);
    Some(text)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Open { Folder, Select, NewWindow }

fn arguments(exe: &Path, target: &Path, how: Open) -> Option<Vec<String>> {
    let path = target.to_str()?;
    // Only the ordinary filesystem and This PC bypass startup's namespace and option handling.
    if !target.is_absolute() && path != "shell:MyComputerFolder" { return None; }
    // An archive may belong to the view of Windows, which has a window of its own. Only an ordinary start tells.
    if how != Open::Select && archive::may_need_windows(target) { return None; }
    let mut args = vec![exe.to_str()?.to_owned()];
    match how {
        Open::Folder => args.push(path.to_owned()),
        Open::Select => args.push(format!("/select,{path}")),
        Open::NewWindow => args.extend(["--new-window".into(), path.to_owned()]),
    }
    Some(args)
}

/// A failed or unsupported request leaves the original command line responsible for opening it.
pub fn try_open(exe: &Path, target: &Path, how: Open, cwd: &Path) -> bool {
    let Some(spare) = waiting() else { return false };
    let Some(args) = arguments(exe, target, how) else { return false };
    // Startup also handles elevation and single-window routing (including a later SelectItem).
    if unsafe { IsUserAnAdmin().as_bool() } || (how != Open::NewWindow && !matches!(single_marker().try_exists(), Ok(false))) {
        return false;
    }
    spare.belongs_to(exe) && spare.matches(exe) && spare.send(&args, cwd, 50)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_lines_preserve_unicode_spaces_commas_and_trailing_slashes() {
        let exe = Path::new(r"C:\Program Files\shellite-files.exe");
        let target = Path::new(r"C:\Fotos, José\日本\");
        for (how, expected) in [
            (Open::Folder, "C:\\Fotos, José\\日本\\"),
            (Open::Select, "/select,C:\\Fotos, José\\日本\\"),
            (Open::NewWindow, "--new-window\x01C:\\Fotos, José\\日本\\"),
        ] {
            let args = arguments(exe, target, how).unwrap();
            let text = encode(&args, r"D:\Work").unwrap();
            assert_eq!(String::from_utf16(&text).unwrap(), format!("{}\x01{expected}\x01D:\\Work\0", exe.display()));
        }
    }

    #[test]
    fn startup_keeps_special_commands_and_malformed_lines() {
        let exe = Path::new("shellite-files.exe");
        for target in ["--bin", "--desktop", "shell:ControlPanelFolder", "", "relative"] {
            assert!(arguments(exe, Path::new(target), Open::Folder).is_none());
        }
        assert!(arguments(exe, Path::new("shell:MyComputerFolder"), Open::Folder).is_some());
        let archive = Path::new(r"C:\a.7z");
        assert!(arguments(exe, archive, Open::Folder).is_none() && arguments(exe, archive, Open::Select).is_some());
        assert!(arguments(exe, Path::new(r"C:\a.zip"), Open::Folder).is_some());
        assert!(encode(&["bad\x01field".to_owned()], "").is_none());
        assert!(encode(&[], "bad\0dir").is_none());
    }
}
