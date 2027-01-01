//! What starts with Windows, and switching off what belongs to the user.
//!
//! Windows keeps its own list of what is switched off in a form it does not document. So an entry that is switched off
//! here leaves the place Windows looks at (the documented `Run` key or the Startup folder) and waits in the folder of
//! Shellite, whole, until it is switched on again.
use crate::desktop::{startup_approved, values, APPROVED, RUN, RUN_32};
use crate::util;

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Id {
    /// A file in the Startup folder, and not a value in the registry.
    pub file: bool,
    pub name: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    /// Switched off here.
    Parked,
    /// Switched off in Windows, which alone can switch it on again.
    Off,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: Id,
    /// The program it starts, where that is known.
    pub program: String,
    pub state: State,
    /// Everybody's, so only an administrator can change it.
    pub shared: bool,
}
impl Entry {
    /// Without the ending of a shortcut.
    pub fn title(&self) -> &str {
        let n = &self.id.name;
        match n.rfind('.') {
            Some(i) if self.id.file && i > 0 => &n[..i],
            _ => n,
        }
    }
}

/// A value of the registry as it was, byte by byte.
#[derive(Clone, Debug, PartialEq)]
struct Value {
    name: String,
    kind: u32,
    bytes: Vec<u8>,
}
/// Where all of it is. Tests have places of their own.
struct Places {
    root: HKEY,
    run: String,
    folder: PathBuf,
    /// Where entries wait that are switched off.
    parked: PathBuf,
    /// How long to wait for somebody else who is changing them.
    patience: Duration,
}
/// Nobody else changes what waits while this lives: no other thread, and no other process, such as the one that
/// uninstalls Shellite. Windows lets go of it when its process ends, however that happens.
pub struct Lock(#[allow(dead_code)] File);
fn wrong(s: &str) -> io::Error {
    io::Error::other(s.to_string())
}
impl Places {
    fn user() -> Option<Places> {
        let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_Startup, KF_FLAG_DEFAULT, None) }.map(util::take).ok()?;
        Some(Places { root: HKEY_CURRENT_USER, run: RUN.into(), folder: folder.into(), parked: util::data_dir().join("startup"), patience: Duration::from_secs(5) })
    }
    fn list(&self) -> PathBuf {
        self.parked.join("run.json")
    }
    fn files(&self) -> PathBuf {
        self.parked.join("files")
    }
    /// A list that is there and cannot be read is an error: writing a new one would lose what waits in it.
    fn waiting(&self) -> io::Result<Vec<Value>> {
        match std::fs::read(self.list()) {
            Ok(b) => Ok(serde_json::from_slice::<Vec<_>>(&b)?.into_iter().map(|(name, kind, bytes)| Value { name, kind, bytes }).collect()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e),
        }
    }
    fn save(&self, list: &[Value]) -> io::Result<()> {
        let list: Vec<_> = list.iter().map(|v| (&v.name, v.kind, &v.bytes)).collect();
        smooth_core::store::save(&self.list(), &list)
    }
    fn has(&self, name: &str) -> bool {
        util::raw_value(self.root, &self.run, name).is_some()
    }
    /// A lock on a file works across sessions, and also between an administrator and everybody else. A named mutex of an
    /// elevated process would shut out the others.
    fn lock(&self) -> io::Result<Lock> {
        std::fs::create_dir_all(&self.parked)?;
        let file = File::options().create(true).truncate(false).write(true).open(self.parked.join("run.lock"))?;
        let since = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Lock(file)),
                Err(TryLockError::WouldBlock) if since.elapsed() < self.patience => std::thread::sleep(Duration::from_millis(10)),
                Err(TryLockError::WouldBlock) => return Err(io::ErrorKind::TimedOut.into()),
                Err(TryLockError::Error(e)) => return Err(e),
            }
        }
    }
    fn set(&self, id: &Id, on: bool) -> io::Result<()> {
        let _lock = self.lock()?;
        self.change(id, on)
    }
    /// Only while the lock is held.
    fn change(&self, id: &Id, on: bool) -> io::Result<()> {
        match (id.file, on) {
            (true, false) => shift(&self.folder, &self.files(), &id.name, true),
            // The program may have put a new one there meanwhile.
            (true, true) => shift(&self.files(), &self.folder, &id.name, false),
            (false, false) => self.park(&id.name),
            (false, true) => self.unpark(&id.name),
        }
    }
    fn park(&self, name: &str) -> io::Result<()> {
        let (kind, bytes) = util::raw_value(self.root, &self.run, name).ok_or_else(|| wrong("gone"))?;
        let before = self.waiting()?;
        let mut list = before.clone();
        list.retain(|v| !v.name.eq_ignore_ascii_case(name));
        let value = Value { name: name.into(), kind: kind.0, bytes };
        list.push(value.clone());
        // Kept before it goes, so that it is never in neither place.
        self.save(&list)?;
        if !self.waiting()?.contains(&value) {
            return Err(wrong("not kept"));
        }
        util::reg_delete(self.root, &self.run, name);
        if self.has(name) {
            self.save(&before)?;
            return Err(wrong("not allowed"));
        }
        Ok(())
    }
    fn unpark(&self, name: &str) -> io::Result<()> {
        let mut list = self.waiting()?;
        let at = list.iter().position(|v| v.name.eq_ignore_ascii_case(name)).ok_or_else(|| wrong("gone"))?;
        if !self.has(name) {
            let v = &list[at];
            let size = v.bytes.len() as u32;
            unsafe { RegSetKeyValueW(self.root, &HSTRING::from(&self.run), &HSTRING::from(&v.name), v.kind, Some(v.bytes.as_ptr().cast()), size) }.ok().map_err(|e| wrong(&e.message()))?;
        }
        list.remove(at);
        self.save(&list)
    }
    /// Those that wait and have not come back by themselves.
    fn parked(&self) -> Vec<Entry> {
        let entry = |file, name: String, program| Entry { id: Id { file, name }, program, state: State::Parked, shared: false };
        let values = self.waiting().unwrap_or_default().into_iter().filter(|v| !self.has(&v.name));
        let mut out: Vec<_> = values.map(|v| entry(false, v.name, program(REG_VALUE_TYPE(v.kind), &v.bytes))).collect();
        let files = names(&self.files()).into_iter().filter(|n| !self.folder.join(n).exists());
        out.extend(files.map(|n| entry(true, n, String::new())));
        out
    }
}
/// Move a file, also to another drive.
fn shift(from: &Path, to: &Path, name: &str, replace: bool) -> io::Result<()> {
    // A name and nothing else.
    if Path::new(name).file_name().is_none_or(|n| n != name) {
        return Err(wrong("not a name"));
    }
    let (a, b) = (from.join(name), to.join(name));
    if !replace && b.exists() {
        return Err(wrong("there is one already"));
    }
    std::fs::create_dir_all(to)?;
    if std::fs::rename(&a, &b).is_ok() {
        return Ok(());
    }
    std::fs::copy(&a, &b)?;
    std::fs::remove_file(&a).inspect_err(|_| {
        let _ = std::fs::remove_file(&b);
    })
}
fn names(dir: &Path) -> Vec<String> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files.map(|f| f.file_name().to_string_lossy().into_owned()).filter(|n| !n.eq_ignore_ascii_case("desktop.ini")).collect()
}
fn program(kind: REG_VALUE_TYPE, bytes: &[u8]) -> String {
    crate::desktop::command(kind, bytes).map(|l| smooth_core::session::split(&l).0).unwrap_or_default()
}

/// Everything except what comes from the Store. Not on the thread of the interface.
pub fn all() -> Vec<Entry> {
    let state = |root, list: &str, name: &str| match startup_approved(util::read_value(root, &format!(r"{APPROVED}\{list}"), name, RRF_RT_REG_BINARY)) {
        true => State::On,
        false => State::Off,
    };
    let mut out = vec![];
    for (root, path, list) in [(HKEY_CURRENT_USER, RUN, "Run"), (HKEY_LOCAL_MACHINE, RUN, "Run"), (HKEY_LOCAL_MACHINE, RUN_32, "Run32")] {
        // Shellite has a switch of its own.
        for name in values(root, path).into_iter().filter(|n| !n.eq_ignore_ascii_case(smooth_core::APP)) {
            let program = util::raw_value(root, path, &name).map(|(k, b)| program(k, &b)).unwrap_or_default();
            out.push(Entry { program, state: state(root, list, &name), shared: root == HKEY_LOCAL_MACHINE, id: Id { file: false, name } });
        }
    }
    for (root, folder) in [(HKEY_CURRENT_USER, &FOLDERID_Startup), (HKEY_LOCAL_MACHINE, &FOLDERID_CommonStartup)] {
        let Ok(dir) = (unsafe { SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None) }).map(util::take) else { continue };
        for name in names(Path::new(&dir)) {
            out.push(Entry { program: String::new(), state: state(root, "StartupFolder", &name), shared: root == HKEY_LOCAL_MACHINE, id: Id { file: true, name } });
        }
    }
    out.extend(Places::user().map(|p| p.parked()).unwrap_or_default());
    out.sort_by_cached_key(|e| (e.shared, e.title().to_lowercase()));
    out
}
/// Switch one of the user's own on or off. Automatic checks change nothing.
pub fn set(id: &Id, on: bool) -> bool {
    !crate::desktop::testing() && Places::user().is_some_and(|p| p.set(id, on).is_ok())
}
/// Before Shellite goes: nobody else knows about what waits here. Nothing if some of it is not back. Otherwise nobody can
/// add to it until the lock is dropped, so the folder can go.
pub fn give_back() -> Option<Lock> {
    all_back(&Places::user()?)
}
fn all_back(p: &Places) -> Option<Lock> {
    let lock = p.lock().ok()?;
    let back = p.parked().iter().filter(|e| p.change(&e.id, true).is_err()).count() == 0;
    (back && p.waiting().is_ok()).then_some(lock)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A registry and folders that only these tests know.
    fn made(name: &str) -> Places {
        let dir = std::env::temp_dir().join(format!("shellite-startup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("startup")).unwrap();
        let mut root = HKEY::default();
        unsafe { RegLoadAppKeyW(&HSTRING::from(dir.join("hive").as_path()), &mut root, KEY_ALL_ACCESS.0, 0, None) }.ok().unwrap();
        at(&dir, root)
    }
    fn at(dir: &Path, root: HKEY) -> Places {
        Places { root, run: "Run".into(), folder: dir.join("startup"), parked: dir.join("parked"), patience: Duration::from_secs(20) }
    }
    fn end(p: Places) {
        let _ = unsafe { RegCloseKey(p.root) };
        let _ = std::fs::remove_dir_all(p.folder.parent().unwrap());
    }
    fn value(name: &str) -> Id {
        Id { file: false, name: name.into() }
    }
    fn put(p: &Places, name: &str, kind: REG_VALUE_TYPE, text: &str) -> Vec<u8> {
        let b: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        unsafe { RegSetKeyValueW(p.root, w!("Run"), &HSTRING::from(name), kind.0, Some(b.as_ptr().cast()), b.len() as u32) }.ok().unwrap();
        b
    }

    #[test]
    fn a_value_comes_back_exactly_as_it_was() {
        let p = made("value");
        let bytes = put(&p, "Año ☂", REG_EXPAND_SZ, "%SystemRoot%\\a.exe --tray");
        put(&p, "Other", REG_SZ, "other.exe");
        p.set(&value("Año ☂"), false).unwrap();
        assert_eq!(values(p.root, "Run"), ["Other"]);
        let list = p.parked();
        assert!(list.len() == 1 && list[0].state == State::Parked && list[0].program.ends_with("\\a.exe"), "{list:?}");
        p.set(&list[0].id, true).unwrap();
        assert_eq!(util::raw_value(p.root, "Run", "Año ☂"), Some((REG_EXPAND_SZ, bytes)));
        assert!(p.parked().is_empty() && p.set(&value("Año ☂"), true).is_err() && p.set(&value("Missing"), false).is_err());
        end(p);
    }
    #[test]
    fn a_program_that_puts_itself_back_wins() {
        let p = made("again");
        put(&p, "Chat", REG_SZ, "old.exe");
        p.set(&value("Chat"), false).unwrap();
        let new = put(&p, "chat", REG_SZ, "new.exe");
        assert!(p.parked().is_empty(), "it is in the registry, so it is not listed twice");
        p.set(&value("Chat"), true).unwrap();
        assert_eq!(util::raw_value(p.root, "Run", "Chat").unwrap().1, new);
        end(p);
    }
    #[test]
    fn a_list_that_cannot_be_read_is_never_replaced() {
        let p = made("broken");
        put(&p, "Chat", REG_SZ, "chat.exe");
        std::fs::create_dir_all(&p.parked).unwrap();
        std::fs::write(p.list(), "half a li").unwrap();
        assert!(p.set(&value("Chat"), false).is_err() && p.has("Chat") && all_back(&p).is_none());
        assert_eq!(std::fs::read(p.list()).unwrap(), b"half a li");
        end(p);
    }
    #[test]
    fn shortcuts_move_out_and_back() {
        let p = made("file");
        let id = Id { file: true, name: "Notes.lnk".into() };
        std::fs::write(p.folder.join("Notes.lnk"), "link").unwrap();
        p.set(&id, false).unwrap();
        assert!(!p.folder.join("Notes.lnk").exists() && p.parked()[0].title() == "Notes");
        std::fs::write(p.folder.join("Notes.lnk"), "newer").unwrap();
        assert!(p.set(&id, true).is_err() && p.parked().is_empty());
        assert_eq!(std::fs::read(p.folder.join("Notes.lnk")).unwrap(), b"newer");
        std::fs::remove_file(p.folder.join("Notes.lnk")).unwrap();
        p.set(&id, true).unwrap();
        assert_eq!(std::fs::read(p.folder.join("Notes.lnk")).unwrap(), b"link");
        assert!(p.set(&Id { file: true, name: r"..\hive".into() }, false).is_err());
        end(p);
    }
    /// The entries that are neither in the registry or the folder nor among those that wait.
    fn lost(p: &Places, all: &[Id]) -> Vec<String> {
        let parked = p.parked();
        let there = |id: &Id| if id.file { p.folder.join(&id.name).exists() } else { p.has(&id.name) };
        all.iter().filter(|id| !there(id) && !parked.iter().any(|e| e.id == **id)).map(|id| id.name.clone()).collect()
    }
    /// Two of each kind, for two who switch at the same moment.
    fn pairs(p: &Places, n: usize) -> Vec<Id> {
        (0..n * 2)
            .flat_map(|i| {
                put(p, &format!("Value {i}"), REG_SZ, &format!("{i}.exe"));
                std::fs::write(p.folder.join(format!("File {i}.lnk")), i.to_string()).unwrap();
                [value(&format!("Value {i}")), Id { file: true, name: format!("File {i}.lnk") }]
            })
            .collect()
    }
    /// The even or the odd ones.
    fn mine(all: &[Id], who: usize) -> impl Iterator<Item = &Id> {
        all.iter().enumerate().filter(move |(i, _)| i / 2 % 2 == who).map(|(_, id)| id)
    }
    #[test]
    fn two_threads_lose_nothing() {
        let p = made("threads");
        let all = pairs(&p, 20);
        for on in [false, true] {
            let (start, refused) = (std::sync::Barrier::new(2), std::sync::atomic::AtomicUsize::new(0));
            let (root, dir) = (p.root.0 as isize, p.folder.parent().unwrap());
            std::thread::scope(|s| {
                for who in 0..2 {
                    let (all, start, refused) = (&all, &start, &refused);
                    s.spawn(move || {
                        let p = at(dir, HKEY(root as _));
                        for id in mine(all, who) {
                            start.wait();
                            refused.fetch_add(p.set(id, on).is_err() as usize, std::sync::atomic::Ordering::SeqCst);
                        }
                    });
                }
            });
            assert_eq!((lost(&p, &all), refused.into_inner()), (vec![], 0), "switching them {on}");
            assert_eq!(p.parked().len(), if on { 0 } else { all.len() });
        }
        end(p);
    }
    const PLACE: &str = "SHELLITE_STARTUP_TEST";
    /// Only does something when the test below starts it: the other process.
    #[test]
    fn another_process_switches_its_half() {
        let Some(dir) = std::env::var_os(PLACE).map(PathBuf::from) else { return };
        let mut root = HKEY::default();
        unsafe { RegLoadAppKeyW(&HSTRING::from(dir.join("hive").as_path()), &mut root, KEY_ALL_ACCESS.0, 0, None) }.ok().unwrap();
        let p = at(&dir, root);
        let who = std::env::var("WHO").unwrap();
        std::fs::write(dir.join(format!("ready {who}")), "").unwrap();
        while !dir.join("go").exists() {
            std::thread::yield_now();
        }
        let all: Vec<Id> = serde_json::from_slice::<Vec<(bool, String)>>(&std::fs::read(dir.join("all")).unwrap()).unwrap().into_iter().map(|(file, name)| Id { file, name }).collect();
        for id in mine(&all, who.parse().unwrap()) {
            p.set(id, false).unwrap();
        }
        let _ = unsafe { RegCloseKey(root) };
    }
    #[test]
    fn two_processes_lose_nothing() {
        let p = made("processes");
        let dir = p.folder.parent().unwrap();
        let all = pairs(&p, 20);
        std::fs::write(dir.join("all"), serde_json::to_vec(&all.iter().map(|id| (id.file, &id.name)).collect::<Vec<_>>()).unwrap()).unwrap();
        let start = |who: &str| {
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            c.args(["--exact", "startup::tests::another_process_switches_its_half"]).env(PLACE, dir).env("WHO", who);
            c.stdout(std::process::Stdio::null()).spawn().unwrap()
        };
        let both = ["0", "1"].map(start);
        let since = Instant::now();
        while !["ready 0", "ready 1"].iter().all(|f| dir.join(f).exists()) {
            assert!(since.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::write(dir.join("go"), "").unwrap();
        let done = both.map(|mut c| c.wait().unwrap().success());
        assert_eq!((lost(&p, &all), done), (vec![], [true; 2]));
        // And the one that uninstalls finds all of it.
        assert!(all_back(&p).is_some() && p.parked().is_empty() && values(p.root, "Run").len() == 40);
        end(p);
    }
    #[test]
    fn without_the_lock_nothing_changes() {
        let p = made("lock");
        put(&p, "Chat", REG_SZ, "chat.exe");
        put(&p, "Mail", REG_SZ, "mail.exe");
        p.set(&value("Mail"), false).unwrap();
        let hasty = Places { patience: Duration::from_millis(50), ..at(p.folder.parent().unwrap(), p.root) };
        let held = all_back(&p).unwrap();
        p.change(&value("Mail"), false).unwrap();
        let before = std::fs::read(p.list()).unwrap();
        assert!(hasty.set(&value("Chat"), false).is_err() && hasty.set(&value("Mail"), true).is_err() && all_back(&hasty).is_none());
        assert!(p.has("Chat") && !p.has("Mail") && std::fs::read(p.list()).unwrap() == before);
        drop(held);
        assert!(hasty.set(&value("Chat"), false).is_ok());
        end(p);
    }
    #[test]
    fn everything_goes_back_at_the_end() {
        let p = made("end");
        put(&p, "One", REG_SZ, "1.exe");
        put(&p, "Two", REG_SZ, "2.exe");
        std::fs::write(p.folder.join("Notes.lnk"), "link").unwrap();
        for id in [value("One"), value("Two"), Id { file: true, name: "Notes.lnk".into() }] {
            p.set(&id, false).unwrap();
        }
        assert_eq!((p.parked().len(), values(p.root, "Run").len()), (3, 0));
        assert!(all_back(&p).is_some());
        assert!(p.parked().is_empty() && values(p.root, "Run").len() == 2 && p.folder.join("Notes.lnk").exists());
        end(p);
    }
}
