//! Taking back what was done to files on Shellite's own desktop, and doing it again. Nothing that is there is ever written over, and
//! what goes away goes to the bin. It is forgotten when Shellite ends.
use crate::{desk_files, desk_menu, util};
use shellite_look::clash::Plan;
use smooth_core::i18n::tr;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;

/// One in the bin: where it was, and what the bin calls it. That is a packed list of bytes, no interface of one thread.
pub(crate) type Binned = (PathBuf, Vec<u8>);

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    /// Moved or renamed, from and to.
    Moved(Vec<(PathBuf, PathBuf)>),
    Binned(Vec<Binned>),
    /// New here: copied, or made.
    Made(Vec<PathBuf>),
    /// Windows was asked for it. It may still be at it, and the user may have stopped it.
    Foreseen(Foreseen),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Foreseen {
    pairs: Vec<(PathBuf, PathBuf)>,
    /// What each of them was, for copies. None: they are moved.
    was: Option<Vec<Option<Stamp>>>,
}

/// So many can be taken back.
const DEPTH: usize = 32;
#[derive(Debug, Default)]
struct History {
    done: Vec<Action>,
    undone: Vec<Action>,
}
impl History {
    fn add(&mut self, a: Action) {
        self.undone.clear();
        Self::put(&mut self.done, a);
    }
    fn put(v: &mut Vec<Action>, a: Action) {
        if v.len() == DEPTH {
            v.remove(0);
        }
        v.push(a);
    }
    /// What Windows was asked for and did not do is passed over.
    fn take(&mut self, again: bool) -> Option<Action> {
        loop {
            match if again { &mut self.undone } else { &mut self.done }.pop()? {
                Action::Foreseen(f) => {
                    if let Some(a) = f.happened() {
                        return Some(a);
                    }
                }
                a => return Some(a),
            }
        }
    }
    /// From now on that is known, and what becomes of the files later changes nothing.
    fn look(&mut self) {
        for a in &mut self.done {
            if let Action::Foreseen(f) = a {
                if let Some(known) = f.complete().then(|| f.happened()).flatten() {
                    *a = known;
                }
            }
        }
    }
    /// What became of the one that was taken.
    fn settle(&mut self, again: bool, b: &mut Back) {
        let (from, to) = if again { (&mut self.undone, &mut self.done) } else { (&mut self.done, &mut self.undone) };
        // Below all others: it may never be possible, and those before it still are.
        if let Some(a) = b.rest.take().filter(|_| from.len() < DEPTH) {
            from.insert(0, a);
        }
        b.inverse.take().into_iter().for_each(|a| Self::put(to, a));
    }
}
static HISTORY: Mutex<History> = Mutex::new(History { done: vec![], undone: vec![] });
fn history() -> std::sync::MutexGuard<'static, History> {
    HISTORY.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn add(a: Action) {
    history().add(a);
}
/// Something was done that cannot be taken back. Otherwise Ctrl+Z would take back what was done before it.
pub(crate) fn forget() {
    *history() = History::default();
}
/// Files have come or gone.
pub(crate) fn look() {
    history().look();
}
/// Whether there is something to take back, and something to do again.
pub(crate) fn ready() -> (bool, bool) {
    let h = history();
    let real = |a: &Action| !matches!(a, Action::Foreseen(f) if f.happened().is_none());
    (h.done.iter().rev().any(real), !h.undone.is_empty())
}

/// Folder or not, how long, and last written when. A copy has the same.
type Stamp = (bool, u64, std::time::SystemTime);
fn stamp(p: &Path) -> Option<Stamp> {
    let m = p.symlink_metadata().ok()?;
    Some((m.is_dir(), if m.is_dir() { 0 } else { m.len() }, m.modified().ok()?))
}
/// Some drives only know the time to two seconds.
fn copied(a: &Stamp, b: &Stamp) -> bool {
    let apart = a.2.duration_since(b.2).unwrap_or_else(|e| e.duration());
    a.0 == b.0 && (a.0 || a.1 == b.1 && apart.as_secs() <= 2)
}
impl Foreseen {
    /// Those that have arrived. Something else with the name of a copy is not ours to take away.
    fn arrived(&self) -> Vec<(PathBuf, PathBuf)> {
        let here = |(n, pair): &(usize, &(PathBuf, PathBuf))| match &self.was {
            None => there(&pair.1),
            Some(was) => was[*n].zip(stamp(&pair.1)).is_some_and(|(a, b)| copied(&a, &b)),
        };
        self.pairs.iter().enumerate().filter(here).map(|(_, p)| p.clone()).collect()
    }
    fn happened(&self) -> Option<Action> {
        brought(self.arrived(), self.was.is_none())
    }
    fn complete(&self) -> bool {
        self.arrived().len() == self.pairs.len() && (self.was.is_some() || self.pairs.iter().all(|p| !there(&p.0)))
    }
}

/// What bringing these into `dir` is going to do. None if it is not only that, such as when a name is taken.
pub(crate) fn expected(paths: &[PathBuf], dir: &Path, cut: bool) -> Option<Action> {
    let mut names = HashSet::new();
    let mut pairs = vec![];
    for p in paths {
        let name = p.file_name()?;
        let to = dir.join(name);
        if !names.insert(name.to_string_lossy().to_lowercase()) || there(&to) {
            return None;
        }
        pairs.push((p.clone(), to));
    }
    let was = (!cut).then(|| pairs.iter().map(|p| stamp(&p.0)).collect());
    (!pairs.is_empty()).then_some(Action::Foreseen(Foreseen { pairs, was }))
}
fn brought(pairs: Vec<(PathBuf, PathBuf)>, cut: bool) -> Option<Action> {
    (!pairs.is_empty()).then(|| if cut { Action::Moved(pairs) } else { Action::Made(pairs.into_iter().map(|p| p.1).collect()) })
}
/// After this plan, which may have been stopped on the way.
fn planned(plan: &Plan, cut: bool) -> Option<Action> {
    let pairs = plan.steps.iter().filter_map(|s| {
        let to = s.dir.join(s.name.as_deref().map(Path::new).or(s.from.file_name().map(Path::new))?);
        (there(&to) && !(cut && there(&s.from))).then(|| (s.from.clone(), to))
    });
    brought(pairs.collect(), cut)
}
/// Remember what this plan has done. What was written over does not come back.
pub(crate) fn note(plan: &Plan, cut: bool) {
    if plan.steps.iter().any(|s| s.replace) {
        return forget();
    }
    if let Some(a) = planned(plan, cut) {
        add(a);
    }
}

windows::core::link!("shell32.dll" "system" fn SHUpdateRecycleBinIcon());

fn there(p: &Path) -> bool {
    p.symlink_metadata().is_ok()
}
fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

#[derive(Debug, Default)]
struct Back {
    /// Does it again.
    inverse: Option<Action>,
    /// What was not possible yet, but may be later.
    rest: Option<Action>,
    error: Option<String>,
}

/// Move each of them to exactly this name. Windows asks should it be taken after all.
unsafe fn carry(items: &[(IShellItem, &Path)]) -> Result<()> {
    unsafe {
        let o: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        o.SetOperationFlags(FOF_NOCONFIRMMKDIR | FOFX_SHOWELEVATIONPROMPT)?;
        for (item, to) in items {
            let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else { continue };
            // The folder it was in can be gone since.
            let _ = std::fs::create_dir_all(dir);
            let dir: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(dir), None)?;
            o.MoveItem(item, &dir, &HSTRING::from(name), None)?;
        }
        o.PerformOperations()
    }
}
/// Put each where it belongs. `item`: what is moved, if it is still there. `T` is what the history knows about it.
fn put_back<T: Clone>(all: &[T], home: impl Fn(&T) -> &Path, now: impl Fn(&T) -> Option<&Path>, item: impl Fn(&T) -> Result<IShellItem>) -> (Vec<T>, Vec<T>, Option<String>) {
    let (mut go, mut rest, mut error) = (vec![], vec![], None);
    let named = |text: &str, p: &Path| text.replace("{}", &format!("“{}”", p.file_name().unwrap_or(p.as_os_str()).to_string_lossy()));
    for one in all {
        let to = home(one);
        // Only the case of its letters may have changed.
        if there(to) && !now(one).is_some_and(|p| same(p, to)) {
            error.get_or_insert_with(|| named(tr("{} is already there"), to));
            rest.push(one.clone());
            continue;
        }
        match item(one) {
            Ok(i) => go.push((one.clone(), i)),
            Err(_) => {
                error.get_or_insert_with(|| named(tr("{} is no longer there"), now(one).unwrap_or(to)));
            }
        }
    }
    if go.is_empty() {
        return (vec![], rest, error);
    }
    let moves: Vec<_> = go.iter().map(|(one, i)| (i.clone(), home(one))).collect();
    if let Err(e) = unsafe { carry(&moves) } {
        if !desk_files::stopped(&e) {
            error.get_or_insert_with(|| desk_files::why(&e));
        }
    }
    drop(moves);
    let (done, left): (Vec<_>, Vec<_>) = go.into_iter().map(|g| g.0).partition(|one| there(home(one)) && !now(one).is_some_and(|p| !same(p, home(one)) && there(p)));
    rest.extend(left);
    (done, rest, error)
}

fn some<T>(v: Vec<T>, a: fn(Vec<T>) -> Action) -> Option<Action> {
    (!v.is_empty()).then(|| a(v))
}
/// The file behind something in the bin.
fn in_bin(b: &Binned) -> Option<PathBuf> {
    unsafe { SHGetNameFromIDList(b.1.as_ptr().cast(), SIGDN_DESKTOPABSOLUTEPARSING) }.ok().map(|p| util::take(p).into())
}
/// COM has to be there.
fn reverse(a: Action) -> Back {
    unsafe {
        match a {
            Action::Moved(pairs) => {
                let item = |p: &(PathBuf, PathBuf)| SHCreateItemFromParsingName(&HSTRING::from(p.1.as_path()), None);
                let (done, rest, error) = put_back(&pairs, |p| &p.0, |p| Some(&p.1), item);
                Back { inverse: some(done.into_iter().map(|(a, b)| (b, a)).collect(), Action::Moved), rest: some(rest, Action::Moved), error }
            }
            Action::Binned(items) => {
                let item = |b: &Binned| {
                    // Somebody may have emptied the bin.
                    in_bin(b).filter(|p| there(p)).ok_or(windows::Win32::Foundation::E_FAIL)?;
                    SHCreateItemFromIDList(b.1.as_ptr().cast::<ITEMIDLIST>())
                };
                let (done, rest, error) = put_back(&items, |b| &b.0, |_| None, item);
                // What the bin wrote down about each stays behind when it is moved out.
                for p in done.iter().filter_map(in_bin).filter(|p| !there(p)) {
                    if let Some(rest) = p.file_name().and_then(|n| n.to_str()?.strip_prefix("$R")) {
                        let _ = std::fs::remove_file(p.with_file_name(format!("$I{rest}")));
                    }
                }
                if !done.is_empty() {
                    SHUpdateRecycleBinIcon();
                }
                Back { inverse: some(done.into_iter().map(|b| b.0).collect(), Action::Made), rest: some(rest, Action::Binned), error }
            }
            Action::Made(paths) => {
                let gone = desk_files::throw_away(paths.clone(), false);
                let rest = paths.into_iter().filter(|p| there(p)).collect();
                Back { inverse: some(gone, Action::Binned), rest: some(rest, Action::Made), error: None }
            }
            Action::Foreseen(f) => f.happened().map(reverse).unwrap_or_default(),
        }
    }
}

/// Take back the last thing, or do again what was taken back last. One at a time.
pub(crate) fn go(again: bool) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    {
        let h = history();
        if if again { &h.undone } else { &h.done }.is_empty() {
            return BUSY.store(false, Ordering::Release);
        }
    }
    desk_files::worker("desktop undo", move || {
        // A statement of its own, or it would stay locked meanwhile.
        let a = history().take(again);
        let mut back = a.map(reverse).unwrap_or_default();
        history().settle(again, &mut back);
        BUSY.store(false, Ordering::Release);
        if let Some(e) = back.error {
            desk_menu::tell(&e, true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellite_look::clash::Step;
    use std::fs;
    use windows::Win32::System::Ole::*;

    fn with(name: &str, f: impl FnOnce(&Path) + Send + 'static) {
        let dir = util::long_temp().join(format!("shellite-undo-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("from")).unwrap();
        fs::create_dir(dir.join("desk")).unwrap();
        let d = dir.clone();
        let end = std::thread::spawn(move || unsafe {
            OleInitialize(None).unwrap();
            f(&d);
            OleUninitialize();
        });
        let end = end.join();
        fs::remove_dir_all(dir).unwrap();
        end.unwrap();
    }

    #[test]
    fn a_move_goes_back_and_forth() {
        if !crate::away::away("a_move_goes_back_and_forth") {
            return;
        }
        with("move", |d| {
            let (from, to) = (d.join("from").join("a.txt"), d.join("desk").join("b.txt"));
            fs::write(&to, "a").unwrap();
            fs::remove_dir(d.join("from")).unwrap(); // it comes back with the file
            let back = reverse(Action::Moved(vec![(from.clone(), to.clone())]));
            assert!(back.rest.is_none() && back.error.is_none(), "{back:?}");
            assert_eq!((fs::read(&from).unwrap(), to.exists()), (b"a".to_vec(), false));
            let back = reverse(back.inverse.unwrap());
            assert_eq!(back.inverse, Some(Action::Moved(vec![(from.clone(), to.clone())])));
            assert_eq!((fs::read(&to).unwrap(), from.exists()), (b"a".to_vec(), false));
            // Only the case.
            let upper = d.join("desk").join("B.TXT");
            let back = reverse(Action::Moved(vec![(upper, to)]));
            assert!(back.error.is_none() && back.inverse.is_some());
            assert_eq!(fs::read_dir(d.join("desk")).unwrap().next().unwrap().unwrap().file_name(), "B.TXT");
        });
    }
    #[test]
    fn nothing_is_written_over_and_the_rest_is_kept() {
        if !crate::away::away("nothing_is_written_over_and_the_rest_is_kept") {
            return;
        }
        with("taken", |d| {
            let pair = |n: &str| (d.join("from").join(n), d.join("desk").join(n));
            for n in ["a", "b"] {
                fs::write(pair(n).1, "moved").unwrap();
            }
            fs::write(pair("a").0, "other").unwrap();
            let back = reverse(Action::Moved(vec![pair("a"), pair("b"), pair("gone")]));
            assert_eq!((back.inverse, back.rest), (Some(Action::Moved(vec![(pair("b").1, pair("b").0)])), Some(Action::Moved(vec![pair("a")]))));
            assert!(back.error.unwrap().contains("“a”"));
            assert_eq!((fs::read(pair("a").0).unwrap(), fs::read(pair("a").1).unwrap()), (b"other".to_vec(), b"moved".to_vec()));
        });
    }
    #[test]
    fn what_was_done_is_known() {
        with("known", |d| {
            let (a, b) = (d.join("from/a"), d.join("from/b"));
            let desk = d.join("desk");
            fs::write(&a, "").unwrap();
            let pairs = |a: Option<Action>| if let Some(Action::Foreseen(f)) = a { (f.pairs, f.was.is_none()) } else { panic!("{a:?}") };
            assert_eq!(pairs(expected(&[a.clone(), b.clone()], &desk, true)), (vec![(a.clone(), desk.join("a")), (b.clone(), desk.join("b"))], true));
            assert_eq!(pairs(expected(std::slice::from_ref(&a), &desk, false)), (vec![(a.clone(), desk.join("a"))], false));
            assert_eq!(expected(&[a.clone(), d.join("A")], &desk, false), None, "twice the same name");
            fs::write(desk.join("a"), "").unwrap();
            assert_eq!(expected(std::slice::from_ref(&a), &desk, false), None, "it is taken");
            // `b` was never reached, and `a` got another name.
            fs::write(desk.join("a (2)"), "").unwrap();
            let step = |from: &Path, name: Option<&str>| Step { from: from.into(), dir: desk.clone(), name: name.map(Into::into), replace: false };
            let plan = Plan { steps: vec![step(&a, Some("a (2)")), step(&b, None)], merged: vec![] };
            assert_eq!(planned(&plan, false), Some(Action::Made(vec![desk.join("a (2)")])));
            assert_eq!(planned(&plan, true), None, "it is still where it was");
        });
    }
    #[test]
    fn a_new_thing_ends_what_can_be_done_again() {
        let made = |n: usize| Action::Made(vec![n.to_string().into()]);
        let mut h = History::default();
        (0..DEPTH + 2).for_each(|n| h.add(made(n)));
        assert_eq!((h.done.len(), &h.done[0]), (DEPTH, &made(2)));
        let last = h.take(false).unwrap();
        h.settle(false, &mut Back { inverse: Some(last.clone()), rest: Some(made(99)), error: None });
        assert_eq!((h.done.first(), h.done.last(), &h.undone), (Some(&made(99)), Some(&made(DEPTH)), &vec![last.clone()]));
        assert_eq!(h.take(true), Some(last.clone()));
        h.settle(true, &mut Back { inverse: Some(last), ..Default::default() });
        h.undone.push(made(5));
        h.add(made(6));
        assert!(h.undone.is_empty() && h.take(true).is_none());
    }
    /// Windows does it, and the user stops it: on the whole, or after the first file.
    #[test]
    fn a_drop_that_did_not_happen_is_passed_over() {
        if !crate::away::away("a_drop_that_did_not_happen_is_passed_over") {
            return;
        }
        with("stopped", |d| {
            let (from, desk) = (d.join("from"), d.join("desk"));
            let (old, new) = (desk.join("old.txt"), desk.join("new.txt"));
            let (a, b) = (from.join("a.txt"), from.join("b.txt"));
            [&new, &a, &b].into_iter().for_each(|p| fs::write(p, "x").unwrap());
            let all = [a.clone(), b.clone()];
            let mut h = History::default();
            h.add(Action::Moved(vec![(old.clone(), new.clone())]));
            for cut in [true, false] {
                h.add(expected(&all, &desk, cut).unwrap());
                h.look();
            }
            let mut back = reverse(h.take(false).unwrap());
            assert!(back.error.is_none() && back.inverse.is_some() && old.exists(), "{back:?}");
            h.settle(false, &mut back);
            assert!(h.done.is_empty(), "{h:?}");

            // Only the first one was moved.
            h.add(expected(&all, &desk, true).unwrap());
            fs::rename(&a, desk.join("a.txt")).unwrap();
            h.look();
            assert_eq!(h.take(false), Some(Action::Moved(vec![(a.clone(), desk.join("a.txt"))])));
            // Both were copied, and then one of them was written to.
            fs::rename(desk.join("a.txt"), &a).unwrap();
            h.add(expected(&all, &desk, false).unwrap());
            fs::copy(&a, desk.join("a.txt")).unwrap();
            fs::copy(&b, desk.join("b.txt")).unwrap();
            h.look();
            fs::write(desk.join("b.txt"), "something longer").unwrap();
            assert_eq!(h.take(false), Some(Action::Made(vec![desk.join("a.txt"), desk.join("b.txt")])));
            // It was stopped, and the user has made another file with that name.
            fs::remove_file(desk.join("b.txt")).unwrap();
            h.add(expected(std::slice::from_ref(&b), &desk, false).unwrap());
            fs::write(desk.join("b.txt"), "mine, and longer").unwrap();
            h.look();
            assert_eq!(h.take(false), None, "not ours to take away");
        });
    }
    #[test]
    fn what_is_not_possible_does_not_cover_what_was_before() {
        if !crate::away::away("what_is_not_possible_does_not_cover_what_was_before") {
            return;
        }
        with("covered", |d| {
            let at = |n: &str| d.join("desk").join(n);
            let mut h = History::default();
            for (from, to) in [("1", "one"), ("2", "two"), ("taken", "three")] {
                fs::write(at(to), "moved").unwrap();
                h.add(Action::Moved(vec![(at(from), at(to))]));
            }
            fs::write(at("taken"), "other").unwrap();
            let mut press = || {
                let mut back = reverse(h.take(false).unwrap());
                h.settle(false, &mut back);
                back.error.is_some()
            };
            assert_eq!([press(), press(), press()], [true, false, false]);
            assert!(at("1").exists() && at("2").exists());
            // It can still be done once the name is free.
            fs::remove_file(at("taken")).unwrap();
            assert!(!press() && at("taken").exists() && !at("three").exists());
        });
    }
    /// It is put into the real bin for a moment, and taken out of it again.
    #[test]
    #[ignore = "needs a drive with a bin"]
    fn there_and_back_through_the_bin() {
        if !crate::away::away("there_and_back_through_the_bin --ignored") {
            return;
        }
        with("bin", |d| {
            let (file, folder) = (d.join("desk").join("a.txt"), d.join("desk").join("folder"));
            fs::write(&file, "a").unwrap();
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("deep"), "deep").unwrap();
            let back = reverse(Action::Made(vec![file.clone(), folder.clone()]));
            assert!(!file.exists() && !folder.exists() && back.rest.is_none());
            let Some(Action::Binned(items)) = &back.inverse else { panic!("{back:?}") };
            assert_eq!(items.iter().map(|i| &i.0).collect::<HashSet<_>>(), HashSet::from([&file, &folder]));
            let in_bin: Vec<PathBuf> = items.iter().map(|i| in_bin(i).unwrap()).collect();
            // What the bin writes down about each.
            let about = |p: &Path| p.with_file_name(p.file_name().unwrap().to_str().unwrap().replacen("$R", "$I", 1));
            assert!(in_bin.iter().all(|p| p.exists() && about(p).exists()), "{in_bin:?}");
            let back = reverse(back.inverse.unwrap());
            assert!(back.error.is_none() && back.rest.is_none(), "{back:?}");
            assert_eq!((fs::read(&file).unwrap(), fs::read(folder.join("deep")).unwrap()), (b"a".to_vec(), b"deep".to_vec()));
            assert!(in_bin.iter().all(|p| !p.exists() && !about(p).exists()), "left in the bin: {in_bin:?}");
        });
    }
}
