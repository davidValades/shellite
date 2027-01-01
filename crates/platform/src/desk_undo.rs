//! Taking back what was done to files on Shellite's own desktop, and doing it again. Nothing that is there is ever written over, and
//! what goes away goes to the bin. It is forgotten when Shellite ends.
use crate::{desk_files, desk_menu, util};
use shellite_look::clash::Plan;
use smooth_core::i18n::tr;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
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
    /// Tells it from the others while nobody has the history locked.
    id: u64,
    pairs: Vec<(PathBuf, PathBuf)>,
    cut: bool,
    /// Windows does it on a thread of its own and does not say when it has ended.
    slow: bool,
    /// Where it comes from did not answer. Only Ctrl+Z asks there again.
    lost: bool,
    /// When the user was told that it may still be at it, and what was there then.
    told: Option<(Instant, Vec<Trace>)>,
    /// How to tell a copy from something else with its name once its source is gone. By the name of the copy.
    marks: HashMap<PathBuf, Mark>,
    /// Comparing took long, so until then a change on the desktop is no reason to do it again. Ctrl+Z always does.
    later: Option<Instant>,
}
/// The source as it was when first seen and, of a folder, which one it is here. A new one of the same name is another.
type Mark = (Stamp, Option<(u64, [u8; 16])>);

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
        // The names were free, so whatever was foreseen for them has not happened. It was stopped, and this is another try.
        let now: Vec<&Path> = match &a {
            Action::Moved(pairs) | Action::Foreseen(Foreseen { pairs, .. }) => pairs.iter().map(|p| p.1.as_path()).collect(),
            Action::Made(paths) => paths.iter().map(PathBuf::as_path).collect(),
            Action::Binned(_) => vec![],
        };
        self.done.retain_mut(|old| match old {
            Action::Foreseen(f) => f.without(&now),
            _ => true,
        });
        Self::put(&mut self.done, a);
    }
    fn put(v: &mut Vec<Action>, a: Action) {
        if v.len() == DEPTH {
            v.remove(0);
        }
        v.push(a);
    }
    fn foreseen(&self) -> Vec<Foreseen> {
        let one = |a: &Action| if let Action::Foreseen(f) = a { Some(f.clone()) } else { None };
        self.done.iter().filter_map(one).collect()
    }
    /// The place of this one, if nothing has been found out about it meanwhile.
    fn find(&mut self, f: &Foreseen) -> Option<usize> {
        self.done.iter().position(|a| matches!(a, Action::Foreseen(o) if o == f))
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
/// Files have come or gone. Looks on a thread of its own: where they come from may take long to answer.
pub(crate) fn look() {
    static TURN: Turn = Turn(AtomicU8::new(0));
    if !history().foreseen().is_empty() {
        TURN.run(|| look_at(&HISTORY, |f| f.seen(false)));
    }
}
/// One thread at a time. Whoever asks meanwhile gets one more round of it, and not a thread that waits.
struct Turn(AtomicU8);
impl Turn {
    fn run(&'static self, f: impl Fn() + Send + 'static) {
        const RUNS: u8 = 1;
        const AGAIN: u8 = 2;
        if self.0.swap(AGAIN, Ordering::AcqRel) == 0 {
            util::thread("desktop drop", move || loop {
                self.0.store(RUNS, Ordering::Release);
                f();
                if self.0.compare_exchange(RUNS, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                    return;
                }
            });
        }
    }
}
/// Whether there is something to take back, and something to do again. Asks no drive, as the menu waits for it.
pub(crate) fn ready() -> (bool, bool) {
    let h = history();
    (!h.done.is_empty(), !h.undone.is_empty())
}

/// What is there of something foreseen.
struct Seen {
    arrived: Vec<(PathBuf, PathBuf)>,
    /// The first one that is not all there.
    missing: Option<PathBuf>,
    lost: bool,
    marks: HashMap<PathBuf, Mark>,
    trace: Vec<Trace>,
    /// One of the files is being written.
    busy: bool,
    /// Something has the name, and it is not known to be ours.
    strange: bool,
}
/// Files and bytes. None: there is nothing.
type Trace = Option<(u64, u64)>;
fn trace(p: &Path) -> Trace {
    let m = p.symlink_metadata().ok()?;
    // Not into a link, which may lead anywhere.
    if !m.is_dir() || m.file_type().is_symlink() {
        return Some((1, m.len()));
    }
    let inside = std::fs::read_dir(p).into_iter().flatten().flatten().filter_map(|e| trace(&e.path()));
    Some(inside.fold((1, 0), |a, b| (a.0 + b.0, a.1 + b.1)))
}
/// Whether somebody has it open to write to it. Windows gives a file its full size before it is full, so that says nothing.
fn written(p: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ};
    let Ok(m) = p.symlink_metadata() else { return false };
    if m.is_dir() && !m.file_type().is_symlink() {
        return std::fs::read_dir(p).into_iter().flatten().flatten().any(|e| written(&e.path()));
    }
    let open = std::fs::File::options().read(true).share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(p);
    open.is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32))
}
/// Which folder this is, whatever its name.
fn which(p: &Path) -> Option<(u64, [u8; 16])> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::*;
    let dir = std::fs::File::options().access_mode(0).custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0).open(p).ok()?;
    let mut id = FILE_ID_INFO::default();
    unsafe { GetFileInformationByHandleEx(HANDLE(dir.as_raw_handle()), FileIdInfo, (&raw mut id).cast(), size_of::<FILE_ID_INFO>() as _) }.ok()?;
    Some((id.VolumeSerialNumber, id.FileId.Identifier))
}
enum Taken {
    Nothing,
    This(Action),
    /// Nothing is taken back by this press, and the user is told why.
    Wait(Why),
}
#[derive(Debug, PartialEq)]
enum Why {
    /// It may still be on its way.
    Coming(PathBuf),
    /// Something has its name, and it may not be ours.
    Unsure(PathBuf),
    /// Nothing of it is there.
    Nothing(PathBuf),
}
impl Why {
    fn text(&self) -> String {
        match self {
            Why::Coming(p) => named(tr("{} may still be on its way. If you stopped it, undo once more in a moment."), p),
            Why::Unsure(p) => named(tr("It is not certain that {} is the copy, so it stays where it is."), p),
            Why::Nothing(p) => named(tr("{} has not arrived. Undoing again goes on to what was done before."), p),
        }
    }
}
/// So long nothing may have changed before it is taken for stopped.
const STILL: Duration = Duration::from_secs(2);
/// Comparing may take this long at every change on the desktop. After more than that it rests ten times as long as it took.
const QUICK: Duration = Duration::from_millis(100);
// A drive may take long to answer, such as one of the network. Nobody has to wait for the history then, so `see` runs without it.

/// From now on it is known what has arrived, and what becomes of the files later changes nothing.
fn look_at(history: &Mutex<History>, see: impl Fn(&Foreseen) -> Seen) {
    let all = history.lock().unwrap_or_else(|e| e.into_inner()).foreseen();
    for f in all.into_iter().filter(|f| !f.lost && f.later.is_none_or(|t| t <= Instant::now())) {
        let begun = Instant::now();
        let seen = see(&f);
        let took = begun.elapsed();
        let mut h = history.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = h.find(&f) {
            if f.slow && seen.missing.is_some() {
                h.done[n] = Action::Foreseen(Foreseen { lost: seen.lost, marks: seen.marks, later: (took >= QUICK).then(|| Instant::now() + took * 10), ..f });
                continue;
            }
            match brought(seen.arrived, f.cut) {
                Some(known) => h.done[n] = known,
                None => drop(h.done.remove(n)),
            }
        }
    }
}
/// What Windows was asked for and did not do is passed over, but not while it may still be at it.
fn take_from(history: &Mutex<History>, again: bool, see: impl Fn(&Foreseen) -> Seen) -> Taken {
    loop {
        let f = {
            let mut h = history.lock().unwrap_or_else(|e| e.into_inner());
            let from = if again { &mut h.undone } else { &mut h.done };
            match from.last() {
                Some(Action::Foreseen(f)) => f.clone(),
                _ => return from.pop().map_or(Taken::Nothing, Taken::This),
            }
        };
        let seen = see(&f);
        let mut h = history.lock().unwrap_or_else(|e| e.into_inner());
        // Somebody else may have found out about it, or done something new.
        if h.find(&f).is_some_and(|n| n + 1 == h.done.len()) {
            if let Some(missing) = seen.missing.filter(|_| f.slow) {
                if !f.told.as_ref().is_some_and(|(when, then)| when.elapsed() >= STILL && *then == seen.trace) || seen.busy {
                    // Pressing again and again does not begin anew, as long as nothing changes.
                    let when = f.told.as_ref().filter(|t| t.1 == seen.trace).map_or_else(Instant::now, |t| t.0);
                    h.done.pop();
                    h.done.push(Action::Foreseen(Foreseen { told: Some((when, seen.trace)), marks: seen.marks, ..f }));
                    return Taken::Wait(Why::Coming(missing));
                }
            }
            h.done.pop();
            if let Some(a) = brought(seen.arrived, f.cut) {
                return Taken::This(a);
            }
            // It is said, and nothing else is taken back by this press. The next one goes on.
            if let Some((_, to)) = f.pairs.into_iter().next().filter(|_| f.slow) {
                return Taken::Wait(if seen.strange { Why::Unsure(to) } else { Why::Nothing(to) });
            }
        }
    }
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
/// Where something came from.
enum Source {
    Is(Stamp),
    Gone,
    /// Nobody answers, such as a drive of the network that is away.
    Dead,
}
fn source(p: &Path) -> Source {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    match p.symlink_metadata() {
        Ok(_) => stamp(p).map_or(Source::Gone, Source::Is),
        Err(e) if e.raw_os_error().is_some_and(|e| [ERROR_FILE_NOT_FOUND.0, ERROR_PATH_NOT_FOUND.0].contains(&(e as u32))) => Source::Gone,
        Err(_) => Source::Dead,
    }
}
impl Foreseen {
    /// False when nothing is left.
    fn without(&mut self, names: &[&Path]) -> bool {
        self.pairs.retain(|p| !names.iter().any(|n| same(n, &p.1)));
        !self.pairs.is_empty()
    }
    /// `press`: the user wants it back, so it also matters how far it is.
    fn seen(&self, press: bool) -> Seen {
        // If one source does not answer, neither will the others.
        let (lost, dead) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
        let marks = std::cell::RefCell::new(self.marks.clone());
        let whole = |(from, to): &(PathBuf, PathBuf)| {
            let source = if dead.get() { Source::Dead } else { source(from) };
            dead.set(matches!(source, Source::Dead));
            if let (Source::Is(a), true) = (&source, self.slow && !self.cut) {
                let mut marks = marks.borrow_mut();
                let mark = marks.entry(to.clone()).or_insert((*a, None));
                if mark.0 .0 && mark.1.is_none() {
                    mark.1 = which(to);
                }
            }
            match (source, stamp(to)) {
                (Source::Is(_), _) if self.cut => false,
                // Something else with the name of a copy is not ours to take away.
                (Source::Is(a), Some(b)) => copied(&a, &b) && !(self.slow && a.0 && trace(from) != trace(to)),
                (Source::Is(_), None) => false,
                (Source::Gone, to) if self.cut => to.is_some(),
                // From a program that has thrown away its own since.
                (_, to) if !self.slow => to.is_some(),
                _ => {
                    lost.set(true);
                    false
                }
            }
        };
        let (mut arrived, rest): (Vec<_>, Vec<_>) = self.pairs.iter().cloned().partition(whole);
        let marks = marks.into_inner();
        let trace = if self.slow && press { rest.iter().map(|p| trace(&p.1)).collect() } else { vec![] };
        let strange = trace.iter().any(Option::is_some);
        // Only asked when it would be taken for stopped.
        let busy = press && self.told.is_some() && rest.iter().any(|p| written(&p.1));
        let missing = rest.first().map(|p| p.1.clone());
        // Half a folder is there, and it is ours. A file is all there or not ours. Its source may be gone.
        let ours = |to: &Path| match (marks.get(to), stamp(to)) {
            (Some((a, id)), Some(b)) if a.0 => b.0 && id.is_some() && *id == which(to),
            (Some((a, _)), Some(b)) => copied(a, &b),
            _ => false,
        };
        if self.slow && !self.cut {
            arrived.extend(rest.into_iter().filter(|p| ours(&p.1)));
        }
        Seen { arrived, missing, lost: lost.get(), marks, trace, busy, strange }
    }
}
/// Windows has been asked for a drop and its answer is back. `known`: what it was going to do, if that can be taken back.
pub(crate) fn dropped(known: Option<Action>, slow: bool) {
    let Some(mut a) = known else { return forget() };
    if let Action::Foreseen(f) = &mut a {
        f.slow = slow;
    }
    add(a);
    look();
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
    static NEXT: AtomicU64 = AtomicU64::new(0);
    (!pairs.is_empty()).then(|| Action::Foreseen(Foreseen { id: NEXT.fetch_add(1, Ordering::Relaxed), pairs, cut, slow: false, lost: false, told: None, marks: HashMap::new(), later: None }))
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
fn named(text: &str, p: &Path) -> String {
    text.replace("{}", &format!("“{}”", p.file_name().unwrap_or(p.as_os_str()).to_string_lossy()))
}
/// Put each where it belongs. `item`: what is moved, if it is still there. `T` is what the history knows about it.
fn put_back<T: Clone>(all: &[T], home: impl Fn(&T) -> &Path, now: impl Fn(&T) -> Option<&Path>, item: impl Fn(&T) -> Result<IShellItem>) -> (Vec<T>, Vec<T>, Option<String>) {
    let (mut go, mut rest, mut error) = (vec![], vec![], None);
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
            // Not before it is known what has arrived.
            Action::Foreseen(_) => Back::default(),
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
        let mut back = match take_from(&HISTORY, again, |f| f.seen(true)) {
            Taken::Nothing => Back::default(),
            Taken::This(a) => reverse(a),
            Taken::Wait(why) => Back { error: Some(why.text()), ..Default::default() },
        };
        history().settle(again, &mut back);
        BUSY.store(false, Ordering::Release);
        if let Some(e) = back.error {
            desk_menu::tell(&e, true);
        }
    });
}

/// What Ctrl+Z would do now, without doing it. An error is the one that has to wait.
#[cfg(test)]
pub(crate) fn next_for_test() -> std::result::Result<Option<Action>, PathBuf> {
    match take_from(&HISTORY, false, |f| f.seen(true)) {
        Taken::Nothing => Ok(None),
        Taken::This(a) => Ok(Some(a)),
        Taken::Wait(Why::Coming(p) | Why::Unsure(p) | Why::Nothing(p)) => Err(p),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use shellite_look::clash::Step;
    use std::fs;
    use windows::Win32::System::Ole::*;

    impl History {
        fn with<T>(&mut self, f: impl FnOnce(&Mutex<History>) -> T) -> T {
            let m = Mutex::new(std::mem::take(self));
            let r = f(&m);
            *self = m.into_inner().unwrap();
            r
        }
        pub(crate) fn take(&mut self, again: bool) -> Option<Action> {
            match self.with(|m| take_from(m, again, |f| f.seen(true))) {
                Taken::This(a) => Some(a),
                _ => None,
            }
        }
        pub(crate) fn look(&mut self) {
            self.with(|m| look_at(m, |f| f.seen(false)));
        }
    }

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
            let pairs = |a: Option<Action>| if let Some(Action::Foreseen(f)) = a { (f.pairs, f.cut) } else { panic!("{a:?}") };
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
    /// A drive of the network can take half a minute to say that it is gone.
    #[test]
    fn nobody_waits_for_the_history_while_a_drive_is_asked() {
        with("locked", |d| {
            let (a, desk) = (d.join("from").join("a.txt"), d.join("desk"));
            let asked = std::cell::Cell::new(0);
            let drop = || {
                fs::write(&a, "x").unwrap();
                let note = expected(std::slice::from_ref(&a), &desk, true).unwrap();
                fs::rename(&a, desk.join("a.txt")).unwrap();
                note
            };
            let moved = Some(Action::Moved(vec![(a.clone(), desk.join("a.txt"))]));
            let h = Mutex::new(History::default());
            let see = |f: &Foreseen| {
                asked.set(asked.get() + 1);
                assert!(h.try_lock().is_ok(), "it is locked while the drive is asked");
                f.seen(true)
            };
            let take = || if let Taken::This(a) = take_from(&h, false, see) { Some(a) } else { None };
            h.lock().unwrap().add(drop());
            look_at(&h, see);
            assert_eq!(h.lock().unwrap().done.last(), moved.as_ref());
            assert_eq!((take(), asked.get()), (moved.clone(), 1), "known by now");
            fs::remove_file(desk.join("a.txt")).unwrap();
            h.lock().unwrap().add(drop());
            assert_eq!((take(), asked.get()), (moved, 2));
            fs::remove_file(desk.join("a.txt")).unwrap();
            // Something new is done while the drive is asked. That is the last thing now.
            h.lock().unwrap().add(drop());
            let new = Action::Made(vec![desk.join("new.txt")]);
            let late = |f: &Foreseen| {
                h.lock().unwrap().add(new.clone());
                f.seen(true)
            };
            assert!(matches!(take_from(&h, false, late), Taken::This(a) if a == new));
            assert_eq!(h.lock().unwrap().done.len(), 1);
        });
    }
    /// Windows copies on a thread of its own. Until it is done, or has been still for a while, nothing else is taken back.
    #[test]
    fn what_is_on_its_way_does_not_give_way_to_what_was_before() {
        with("way", |d| {
            let (from, to) = (d.join("from").join("folder"), d.join("desk").join("folder"));
            fs::create_dir(&from).unwrap();
            ["a", "b"].into_iter().for_each(|n| fs::write(from.join(n), "x").unwrap());
            let before = Action::Made(vec!["before".into()]);
            let (h, slow) = (Mutex::new(History::default()), || {
                let Some(Action::Foreseen(f)) = expected(std::slice::from_ref(&from), &d.join("desk"), false) else { panic!() };
                Action::Foreseen(Foreseen { slow: true, ..f })
            });
            let press = || {
                look_at(&h, |f| f.seen(false));
                take_from(&h, false, |f| f.seen(true))
            };
            let waits = || matches!(press(), Taken::Wait(Why::Coming(p)) if p == to);
            h.lock().unwrap().add(before.clone());
            h.lock().unwrap().add(slow());
            assert!(waits(), "nothing is there yet");
            fs::create_dir(&to).unwrap();
            fs::copy(from.join("a"), to.join("a")).unwrap();
            std::thread::sleep(STILL);
            assert!(waits(), "more is there than the last time");
            fs::copy(from.join("b"), to.join("b")).unwrap();
            let whole = Action::Made(vec![to.clone()]);
            assert!(matches!(press(), Taken::This(a) if a == whole));
            fs::remove_dir_all(&to).unwrap();
            // Stopped in the middle, and before the first file.
            for half in [true, false] {
                h.lock().unwrap().add(slow());
                if half {
                    fs::create_dir(&to).unwrap();
                }
                assert!(waits() && waits(), "pressing twice at once does not mean that it was stopped");
                std::thread::sleep(STILL);
                if !half {
                    assert!(matches!(press(), Taken::Wait(Why::Nothing(p)) if p == to), "nobody was told that something else comes next");
                }
                assert!(matches!(press(), Taken::This(a) if a == if half { whole.clone() } else { before.clone() }));
                let _ = fs::remove_dir(&to);
            }
            assert!(matches!(press(), Taken::Nothing));
        });
    }
    /// The icons ask for it at every change. A drive that does not answer must hold neither them nor more than one thread.
    #[test]
    fn looking_waits_for_nobody_and_goes_one_at_a_time() {
        use std::sync::mpsc::channel;
        static TURN: Turn = Turn(AtomicU8::new(0));
        let ((began, begins), (go, goes)) = (channel(), channel::<()>());
        let goes = Mutex::new(goes);
        let first = Mutex::new(Some(move || {
            began.send(()).unwrap();
            let _ = goes.lock().unwrap().recv();
        }));
        let first: &'static _ = Box::leak(Box::new(first));
        let look = || {
            TURN.run(|| {
                let f = first.lock().unwrap();
                f.as_ref().unwrap()()
            });
        };
        let wait = Duration::from_secs(5);
        look();
        begins.recv_timeout(wait).unwrap();
        (0..50).for_each(|_| look());
        assert!(begins.recv_timeout(Duration::from_millis(200)).is_err(), "two at once");
        go.send(()).unwrap();
        begins.recv_timeout(wait).expect("something has changed meanwhile");
        go.send(()).unwrap();
        assert!(begins.recv_timeout(Duration::from_millis(200)).is_err(), "once more is enough");
        look();
        begins.recv_timeout(wait).expect("it can begin anew");
        go.send(()).unwrap();
    }
    #[test]
    fn a_source_is_asked_no_longer_than_it_has_to_be() {
        with("asked", |d| {
            let (from, to) = (d.join("from").join("folder"), d.join("desk").join("folder"));
            let asked = std::cell::Cell::new(0);
            let note = || {
                let Some(Action::Foreseen(f)) = expected(std::slice::from_ref(&from), &d.join("desk"), false) else { panic!() };
                Action::Foreseen(Foreseen { slow: true, ..f })
            };
            let look = |h: &Mutex<History>| {
                asked.set(0);
                (0..3).for_each(|_| {
                    look_at(h, |f| {
                        asked.set(asked.get() + 1);
                        f.seen(false)
                    })
                });
                asked.get()
            };
            let h = Mutex::new(History::default());
            h.lock().unwrap().add(note());
            fs::create_dir(&to).unwrap();
            assert_eq!(look(&h), 1, "it does not answer");
            fs::remove_dir(&to).unwrap();
            fs::create_dir(&from).unwrap();
            fs::write(from.join("a"), "x").unwrap();
            h.lock().unwrap().add(note());
            fs::create_dir(&to).unwrap();
            assert_eq!(look(&h), 3, "still on its way");
            fs::copy(from.join("a"), to.join("a")).unwrap();
            assert_eq!(look(&h), 1, "all of it is there");
            assert_eq!(h.lock().unwrap().done, [Action::Made(vec![to.clone()])]);
        });
    }
    #[test]
    fn what_takes_long_to_compare_is_not_compared_at_every_change() {
        with("often", |d| {
            let from = d.join("from").join("folder");
            fs::create_dir(&from).unwrap();
            fs::write(from.join("a"), "x").unwrap();
            let Some(Action::Foreseen(f)) = expected(std::slice::from_ref(&from), &d.join("desk"), false) else { panic!() };
            let h = Mutex::new(History::default());
            h.lock().unwrap().add(Action::Foreseen(Foreseen { slow: true, ..f }));
            let asked = std::cell::Cell::new(0);
            let see = |f: &Foreseen| {
                asked.set(asked.get() + 1);
                std::thread::sleep(QUICK);
                f.seen(false)
            };
            (0..5).for_each(|_| look_at(&h, see));
            assert_eq!(asked.get(), 1);
            assert!(matches!(take_from(&h, false, see), Taken::Wait(_)));
            assert_eq!(asked.get(), 2, "Ctrl+Z does not rest");
            std::thread::sleep(QUICK * 20);
            look_at(&h, see);
            assert_eq!(asked.get(), 3, "it goes on later");
        });
    }
    /// A large file has its full size from the start.
    #[test]
    fn what_is_being_written_is_not_taken_for_stopped() {
        with("written", |d| {
            let (from, to) = (d.join("from").join("large"), d.join("desk").join("large"));
            fs::write(&from, "the whole").unwrap();
            let Some(Action::Foreseen(f)) = expected(std::slice::from_ref(&from), &d.join("desk"), false) else { panic!() };
            let before = Action::Made(vec!["before".into()]);
            let h = Mutex::new(History::default());
            h.lock().unwrap().add(before.clone());
            h.lock().unwrap().add(Action::Foreseen(Foreseen { slow: true, ..f }));
            let press = || take_from(&h, false, |f| f.seen(true));
            let waits = || matches!(press(), Taken::Wait(Why::Coming(p)) if p == to);
            let writes = fs::File::create(&to).unwrap();
            writes.set_len(9).unwrap();
            writes.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
            assert!(waits());
            std::thread::sleep(STILL);
            assert!(waits() && waits(), "it is open to be written");
            // Nobody writes, and it is not what was to come. It may be a file of the user.
            drop(writes);
            assert!(matches!(press(), Taken::Wait(Why::Unsure(p)) if p == to), "this press takes back nothing, and does not say that it is on its way");
            assert!(matches!(press(), Taken::This(a) if a == before));
            assert!(to.exists());
        });
    }
    /// Such as a stick that was pulled out once all was copied.
    #[test]
    fn a_copy_is_taken_back_without_its_source() {
        with("pulled", |d| {
            let (from, desk) = (d.join("from"), d.join("desk"));
            let all = [from.join("folder"), from.join("file")];
            fs::create_dir(&all[0]).unwrap();
            fs::write(all[0].join("a"), "x").unwrap();
            fs::write(&all[1], "x").unwrap();
            let Some(Action::Foreseen(f)) = expected(&all, &desk, false) else { panic!() };
            let h = Mutex::new(History::default());
            h.lock().unwrap().add(Action::Made(vec!["before".into()]));
            h.lock().unwrap().add(Action::Foreseen(Foreseen { slow: true, ..f }));
            fs::create_dir(desk.join("folder")).unwrap();
            look_at(&h, |f| f.seen(false));
            fs::copy(&all[1], desk.join("file")).unwrap();
            fs::remove_dir_all(&from).unwrap();
            let press = || take_from(&h, false, |f| f.seen(true));
            assert!(matches!(press(), Taken::Wait(_)));
            std::thread::sleep(STILL);
            assert!(matches!(press(), Taken::This(Action::Made(a)) if a == [desk.join("folder"), desk.join("file")]));
        });
    }
    /// The copy was stopped, its source is gone, and somebody else has made something with that name.
    #[test]
    fn what_only_has_the_name_of_a_copy_stays() {
        with("stranger", |d| {
            let (from, desk) = (d.join("from"), d.join("desk"));
            let before = Action::Made(vec!["before".into()]);
            // Whether it was a folder, and whether its source was ever seen.
            let all = [(false, false), (false, true), (true, false), (true, true)].map(|(folder, seen)| {
                let name = format!("{folder} {seen}");
                let (from, to) = (from.join(&name), desk.join(&name));
                if folder {
                    fs::create_dir(&from).unwrap();
                    fs::write(from.join("a"), "x").unwrap();
                } else {
                    fs::write(&from, "x").unwrap();
                }
                let Some(Action::Foreseen(f)) = expected(std::slice::from_ref(&from), &desk, false) else { panic!() };
                let h = Mutex::new(History::default());
                h.lock().unwrap().add(before.clone());
                h.lock().unwrap().add(Action::Foreseen(Foreseen { slow: true, ..f }));
                if folder && seen {
                    fs::create_dir(&to).unwrap();
                }
                if seen {
                    look_at(&h, |f| f.seen(false));
                }
                let other = desk.join("other");
                if folder {
                    fs::remove_dir_all(&from).unwrap();
                    fs::create_dir(&other).unwrap();
                    let _ = fs::remove_dir(&to);
                } else {
                    fs::remove_file(&from).unwrap();
                    fs::write(&other, "not a copy").unwrap();
                }
                fs::rename(other, &to).unwrap();
                look_at(&h, |f| f.seen(false));
                (h, to)
            });
            let press = |h| take_from(h, false, |f| f.seen(true));
            assert!(all.iter().all(|(h, _)| matches!(press(h), Taken::Wait(_))));
            std::thread::sleep(STILL);
            for (h, to) in &all {
                assert!(matches!(press(h), Taken::Wait(Why::Unsure(p)) if p == *to), "{to:?} is taken away");
                assert!(matches!(press(h), Taken::This(a) if a == before));
            }
        });
    }
    /// Both notes are about the same files, and only the last one is right.
    #[test]
    fn a_drop_that_is_done_again_counts_once() {
        with("again", |d| {
            let desk = d.join("desk");
            let (a, b) = (d.join("from").join("a.txt"), d.join("from").join("b.txt"));
            let arrive = |p: &PathBuf| fs::rename(p, desk.join(p.file_name().unwrap())).unwrap();
            let step = |p: &PathBuf| Action::Moved(vec![(p.clone(), desk.join(p.file_name().unwrap()))]);
            // Twice by Windows, and then once by Windows and once by ourselves.
            for ours in [false, true] {
                [&a, &b].into_iter().for_each(|p| fs::write(p, "x").unwrap());
                let mut h = History::default();
                h.add(expected(&[a.clone(), b.clone()], &desk, true).unwrap());
                arrive(&a);
                let again = expected(std::slice::from_ref(&b), &desk, true).unwrap();
                arrive(&b);
                h.add(if ours { step(&b) } else { again });
                h.look();
                assert_eq!([h.take(false), h.take(false), h.take(false)], [Some(step(&b)), Some(step(&a)), None]);
                [&a, &b].into_iter().for_each(|p| fs::remove_file(desk.join(p.file_name().unwrap())).unwrap());
            }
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
