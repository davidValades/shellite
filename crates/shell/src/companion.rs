//! The file manager lies next to this program and belongs to its version. Whoever updates gets this program alone, so it brings
//! the other one along: it knows the sum of the one that was built with it, and fetches that one if another is there.
use smooth_core::release::{companion_url, Version, LARGEST};
use smooth_platform::util::{sha256, thread};
use smooth_platform::{folders, web};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// The SHA-256 of the file manager of this version, in small letters. Only a published build knows it.
const SUM: Option<&str> = option_env!("SHELLITE_FILES_SHA256");
const FILE: &str = "shellite-files.exe";

/// Whether something else than this is there, or nothing.
fn needed(file: &Path, sum: &str) -> bool {
    std::fs::read(file).map_or(true, |b| sha256(&b) != sum)
}
/// Windows that are open go on with the file they were started from, under its new name.
pub fn put(file: &Path, bytes: &[u8], sum: &str) -> Result<(), String> {
    if sha256(bytes) != sum {
        return Err("What arrived is not what was published".into());
    }
    let (new, old) = (file.with_extension("new.exe"), file.with_extension(format!("{}.old.exe", std::process::id())));
    let write = || {
        let mut f = std::fs::File::create(&new)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if file.exists() {
            std::fs::rename(file, &old)?;
        }
        std::fs::rename(&new, file).inspect_err(|_| drop(std::fs::rename(&old, file)))
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&new);
        e.to_string()
    })?;
    // Not while a window still runs from it. Then `clean` finds it later.
    let _ = std::fs::remove_file(old);
    Ok(())
}
/// What earlier versions have left, as soon as nobody runs it any more.
pub fn clean(dir: &Path) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().to_lowercase();
        if name.starts_with("shellite-files.") && name.ends_with(".old.exe") || name == "shellite-files.new.exe" {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// The previous version may still handle folder windows, but must never receive a new --picker
/// command. Signal the UI only after verifying the local file or installing its replacement.
fn prepare(file: &Path, sum: &str, fetch: impl FnOnce() -> Option<Vec<u8>>, ready: impl FnOnce()) -> bool {
    if !needed(file, sum) {
        ready();
        return false;
    }
    let Some(bytes) = fetch() else { return false };
    if put(file, &bytes, sum).is_err() {
        return false;
    }
    ready();
    true
}

pub fn start(ready: impl FnOnce() + Send + 'static) {
    let Some(sum) = SUM else { return ready() };
    let Ok(exe) = std::env::current_exe() else { return };
    let installed = crate::install::installed(&exe);
    let file = exe.with_file_name(FILE);
    thread("companion", move || {
        let fetch = || {
            // Only the installed copy may replace its neighbour.
            if !installed {
                return None;
            }
            std::thread::sleep(Duration::from_secs(10));
            web::fetch(&companion_url(Version::own()), LARGEST as usize, |_| {}).ok()
        };
        if prepare(&file, sum, fetch, ready) {
            folders::renew_ahead(&file);
        }
        if installed {
            file.parent().inspect(|d| clean(d));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn folder(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("shellite-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(FILE);
        (dir, file)
    }
    #[test]
    fn the_picker_waits_for_the_matching_file_manager_after_an_update() {
        let (dir, file) = folder("picker");
        std::fs::write(&file, b"old").unwrap();
        let sum = sha256(b"new");
        let starts = std::cell::Cell::new(0);
        let ready = || {
            assert_eq!(std::fs::read(&file).unwrap(), b"new");
            starts.set(starts.get() + 1);
        };
        for unavailable in [None, Some(b"wrong".to_vec())] {
            assert!(!prepare(&file, &sum, || unavailable, ready));
            assert_eq!(starts.get(), 0);
            assert_eq!(std::fs::read(&file).unwrap(), b"old");
        }
        assert!(prepare(&file, &sum, || Some(b"new".to_vec()), ready));
        assert_eq!(starts.get(), 1);
        assert!(!prepare(&file, &sum, || panic!("already installed"), ready));
        assert_eq!(starts.get(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_missing_or_different_file_is_needed() {
        let (dir, f) = folder("needed");
        assert!(needed(&f, &sha256(b"new")));
        std::fs::write(&f, b"old").unwrap();
        assert!(needed(&f, &sha256(b"new")));
        assert!(!needed(&f, &sha256(b"old")));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn what_is_not_what_was_published_changes_nothing() {
        let (dir, f) = folder("half");
        std::fs::write(&f, b"old").unwrap();
        assert!(put(&f, b"half", &sha256(b"new")).is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn it_comes_where_there_was_none() {
        let (dir, f) = folder("none");
        put(&f, b"new", &sha256(b"new")).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// A real program, as Windows holds the file of whatever runs.
    #[test]
    fn a_window_that_is_open_goes_on() {
        let (dir, f) = folder("running");
        std::fs::copy(Path::new(&std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe"), &f).unwrap();
        let mut p = std::process::Command::new(&f).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        put(&f, b"new", &sha256(b"new")).unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new");
        assert!(p.try_wait().unwrap().is_none(), "it still runs");
        clean(&dir);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "its file is in use");
        p.kill().unwrap();
        p.wait().unwrap();
        clean(&dir);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
