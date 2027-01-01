//! File notifications follow a directory object. Its parent tells us when the path points elsewhere.
use super::Host;
use crate::apps::Source;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HANDLE, HWND, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_NOTIFY_CHANGE_LAST_SET};
use windows::Win32::System::Threading::WaitForMultipleObjects;

#[derive(Debug, PartialEq)]
pub(super) enum Change {
    Wake,
    Files,
    Roots,
    /// Something was written to a file. Not watched for any more until `written`, as it can go on for long.
    Written,
}

enum Trigger {
    Files,
    Settings,
    Written,
    Parent(PathBuf, Identity),
}

#[derive(PartialEq)]
enum Identity {
    Missing,
    Known(FILE_ID_INFO),
    Unknown,
}

// A sibling folder being created should not rescan the desktop.
fn identity(path: &Path) -> Identity {
    let dir = match std::fs::OpenOptions::new().access_mode(0).custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL).0).open(path) {
        Ok(dir) => dir,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Identity::Missing,
        Err(_) => return Identity::Unknown,
    };
    let mut id = FILE_ID_INFO::default();
    match unsafe { GetFileInformationByHandleEx(HANDLE(dir.as_raw_handle()), FileIdInfo, (&raw mut id).cast(), size_of::<FILE_ID_INFO>() as _) } {
        Ok(()) => Identity::Known(id),
        Err(_) => Identity::Unknown,
    }
}

pub(super) struct Watches {
    pub host: Option<Host>,
    sources: Vec<(Source, Trigger)>,
    handles: Vec<HANDLE>,
    dirs: Vec<PathBuf>,
}

impl Watches {
    pub fn new(wake: HANDLE) -> Self {
        Self { host: None, sources: Vec::new(), handles: vec![wake], dirs: Vec::new() }
    }

    pub fn reset(&mut self, path: Option<&Path>) {
        self.sources.clear();
        self.handles.truncate(1);
        self.dirs.clear();
        if let Some(dir) = path {
            self.host = None;
            self.folder(dir);
        } else {
            // Subscribe before resolving the paths, so a change during setup is not lost.
            for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                if let Some(s) = Source::reg(root, r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders", REG_NOTIFY_CHANGE_LAST_SET) {
                    self.sources.push((s, Trigger::Settings));
                }
            }
            // Whoever fills or empties the bin writes down here which of its two icons it has now.
            const BIN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\CLSID\{645FF040-5081-101B-9F08-00AA002F954E}\DefaultIcon";
            if let Some(s) = Source::reg(HKEY_CURRENT_USER, BIN, REG_NOTIFY_CHANGE_LAST_SET) {
                self.sources.push((s, Trigger::Files));
            }
            let host = Host::new(HWND::default(), false);
            for dir in &host.folders {
                if !dir.is_empty() {
                    self.folder(Path::new(dir));
                }
            }
            self.host = Some(host);
        }
        self.handles.extend(self.sources.iter().map(|(s, _)| s.handle()));
    }

    /// Whether it matters that somebody writes to a file.
    pub fn written(&mut self, on: bool) {
        if on == self.sources.iter().any(|(_, t)| matches!(t, Trigger::Written)) {
            return;
        }
        if on {
            let all = self.dirs.iter().filter_map(|dir| Source::watch(dir, false, FILE_NOTIFY_CHANGE_LAST_WRITE));
            self.sources.extend(all.map(|s| (s, Trigger::Written)));
        } else {
            self.sources.retain(|(_, t)| !matches!(t, Trigger::Written));
        }
        self.handles.truncate(1);
        self.handles.extend(self.sources.iter().map(|(s, _)| s.handle()));
    }

    fn folder(&mut self, dir: &Path) {
        self.dirs.push(dir.into());
        // A missing sync root may return before its Desktop child does.
        for child in dir.ancestors() {
            let Some(parent) = child.parent() else { break };
            if let Some(s) = Source::watch(parent, false, FILE_NOTIFY_CHANGE_DIR_NAME) {
                self.sources.push((s, Trigger::Parent(child.into(), identity(child))));
                break;
            }
        }
        let changes = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES;
        if let Some(s) = Source::watch(dir, false, changes) {
            self.sources.push((s, Trigger::Files));
        }
    }

    /// `Wake` also when the time is over.
    pub fn wait(&mut self, hidden: bool, timeout: u32) -> Option<Change> {
        let wait = if hidden { &self.handles[..1] } else { &self.handles[..] };
        let end = unsafe { WaitForMultipleObjects(wait, false, timeout) };
        let n = end.0 as usize;
        if n == 0 || end == WAIT_TIMEOUT {
            return Some(Change::Wake);
        }
        if matches!(self.sources.get(n - 1)?.1, Trigger::Written) {
            self.written(false);
            return Some(Change::Written);
        }
        let (source, trigger) = self.sources.get(n - 1)?;
        let armed = source.arm();
        let change = match trigger {
            Trigger::Files => Change::Files,
            Trigger::Parent(path, id) if armed && *id != Identity::Unknown && identity(path) == *id => Change::Wake,
            _ => Change::Roots,
        };
        if !armed {
            self.sources.swap_remove(n - 1);
            self.handles.swap_remove(n);
        }
        Some(change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use windows::core::Owned;
    use windows::Win32::System::Threading::CreateEventW;

    #[test]
    fn watch_recovers_a_missing_parent_and_ignores_siblings() {
        let root = crate::util::long_temp().join(format!("ShelliteRoots-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let desktop = root.join("Cloud").join("Desktop");
        let wake = unsafe { Owned::new(CreateEventW(None, false, false, None).unwrap()) };
        let mut watches = Watches::new(*wake);
        watches.reset(Some(&desktop));
        fs::create_dir(root.join("Other")).unwrap();
        assert_eq!(watches.wait(false, 2000), Some(Change::Wake));
        fs::create_dir(root.join("Cloud")).unwrap();
        assert_eq!(watches.wait(false, 2000), Some(Change::Roots));
        watches.reset(Some(&desktop));
        fs::create_dir(&desktop).unwrap();
        assert_eq!(watches.wait(false, 2000), Some(Change::Roots));
        watches.reset(Some(&desktop));
        let redirected = root.join("Cloud").join("Photos");
        fs::create_dir(&redirected).unwrap();
        assert_eq!(watches.wait(false, 2000), Some(Change::Wake));
        fs::write(desktop.join("new.txt"), b"new").unwrap();
        assert_eq!(watches.wait(true, 0), Some(Change::Wake));
        assert_eq!(watches.wait(false, 2000), Some(Change::Files));
        watches.reset(Some(&redirected));
        fs::write(desktop.join("old.txt"), b"old").unwrap();
        assert_eq!(watches.wait(false, 50), Some(Change::Wake));
        fs::write(redirected.join("new.txt"), b"new").unwrap();
        assert_eq!(watches.wait(false, 2000), Some(Change::Files));
        drop(watches);
        fs::remove_dir_all(root).unwrap();
    }
}
