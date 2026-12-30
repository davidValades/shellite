//! rust-explorer: a folder window follows its folder. The active folder is looked at again and again rather than watched: an open
//! handle on it would keep its parent folders from being renamed and its drive from being ejected.

use super::load::load_rows;
use super::poll::{ScanGuard, View, network_due, network_path, snapshot};
use super::reader::{Answer, front};
use super::rows::{rows_changed_from, rows_sorted, rows_sorted_complete};
use super::select::{selected, selection_indices};
use super::pictures;
use crate::*;
use std::cell::Cell;
use std::sync::atomic::AtomicU32;
use std::time::{Duration, Instant, SystemTime};

/// An in-place refresh carries a fingerprint and may omit all folders. Never load it as a complete list.
pub(crate) struct Changed { view: View, now: Option<SystemTime>, rows: Vec<Row>, network: bool, in_place: Option<u64> }

thread_local! {
    static LAST_NETWORK_SCAN: Cell<Option<Instant>> = const { Cell::new(None) };
    static SHOWN: Cell<(u32, u64)> = const { Cell::new((0, 0)) }; // the listing and the `print` its rows were compared with last
}
static LOOK_MS: AtomicU32 = AtomicU32::new(0); // how long reading the folder took then

/// A file written in place leaves the folder's own time alone, so its size and date show only when the folder is read again:
/// so seldom that it takes 1 % of the time.
fn look_due(last: Option<Instant>, now: Instant, took_ms: u32) -> bool {
    last.is_none_or(|last| now.duration_since(last) >= Duration::from_millis(took_ms as u64 * 100))
}

fn print_of(rows: &[Row]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    for r in rows.iter().filter(|r| !r.dir) { (&r.name, r.size, r.time).hash(&mut h); }
    h.finish()
}

/// Fingerprint in directory order. A different order can cause an extra pass,
/// but never changes the visual order. No rows or sort keys are kept while idle.
fn file_print(dir: &Path, mut rows: Option<&mut Vec<Row>>) -> Option<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    super::rows::visit_files(dir, |e, m| {
        let name = e.file_name();
        (&name, m.map(fs::Metadata::len), m.map(|m| m.last_write_time())).hash(&mut h);
        if let Some(v) = &mut rows {
            v.push(row(name.into_string().unwrap_or_else(|n| exact::show_name(&n)), m));
        }
    })?;
    Some(h.finish())
}

/// `dir` was deleted or renamed. A share or a drive that is away with all its folders does not count: it can come back.
pub(super) fn gone(dir: &Path) -> bool {
    exact::metadata(dir).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) && dir.ancestors().last().is_some_and(Path::is_dir)
}

/// A local poll job dispatched to the single reusable poll worker so timer 11 does not spawn a new OS thread every 1.5s.
struct LocalPoll { _guard: ScanGuard<'static>, view: View, foreground: bool, shown: (u32, u64), hw: isize, seen: Option<SystemTime> }

// Only slow down full scans after an unchanged fingerprint. The directory timestamp is
// still checked every tick, including in background windows (create, delete, rename).
#[derive(Default)]
struct FileChecks { last: Option<(u32, Instant, bool)> }

impl FileChecks {
    fn due(&self, era: u32, foreground: bool, now: Instant, took_ms: u32) -> bool {
        let Some((previous, last, unchanged)) = self.last else { return true };
        if previous != era { return true; }
        if unchanged && !foreground && now.duration_since(last) < Duration::from_secs(6) { return false; }
        look_due(Some(last), now, took_ms)
    }
}

fn run_local_poll(job: LocalPoll, checks: &mut FileChecks) {
    let LocalPoll { _guard, view, foreground, shown, hw, seen } = job;
    if !wm::LISTING.is_live(view.era) { return; }
    let start = Instant::now();
    let now = changed_at(&view.dir);
    if now.is_some() && now == seen && !checks.due(view.era, foreground, start, LOOK_MS.load(Relaxed)) { return; }
    let updates = !desk() && now.is_some() && now == seen;
    if updates {
        if shown.0 == view.era && file_print(&view.dir, None) == Some(shown.1) {
            checks.last = Some((view.era, start, true));
            LOOK_MS.store(start.elapsed().as_millis() as u32, Relaxed);
            return;
        }
        let mut rows = Vec::new();
        let Some(print) = file_print(&view.dir, Some(&mut rows)) else { return };
        checks.last = Some((view.era, start, false));
        LOOK_MS.store(start.elapsed().as_millis() as u32, Relaxed);
        if wm::LISTING.is_live(view.era) {
            let _ = wm::ROWS.post(hw, Answer::Changed(Changed { view, now, rows, network: false, in_place: Some(print) }));
        }
        return;
    }
    let rows = rows_sorted(&view.dir, view.sort);
    let Some(rows) = rows else {
        if !gone(&view.dir) { return; }
        std::thread::sleep(Duration::from_secs(1)); // a build can delete its folder only to make it again
        if gone(&view.dir) && wm::LISTING.is_live(view.era) { let _ = wm::ROWS.post(hw, Answer::Gone(view)); }
        return;
    };
    LOOK_MS.store(start.elapsed().as_millis() as u32, Relaxed);
    // The desktop combines several sources and still needs its full list.
    let in_place = (now == seen).then(|| print_of(&rows));
    if in_place == Some(shown.1) && shown.0 == view.era { return; }
    if wm::LISTING.is_live(view.era) {
        let _ = wm::ROWS.post(hw, Answer::Changed(Changed { view, now, rows, network: false, in_place }));
    }
}

fn send_local_poll(job: LocalPoll) {
    use std::sync::{Mutex, mpsc::{SyncSender, TrySendError, sync_channel}};
    static TX: Mutex<Option<SyncSender<LocalPoll>>> = Mutex::new(None);
    let Ok(mut slot) = TX.lock() else { return };
    if slot.is_none() {
        let (tx, rx) = sync_channel::<LocalPoll>(1);
        if std::thread::Builder::new().name("local-poll".into()).spawn(move || {
            let mut checks = FileChecks::default();
            while let Ok(job) = rx.recv() { run_local_poll(job, &mut checks); }
        }).is_ok() { *slot = Some(tx); }
    }
    if let Some(tx) = slot.as_ref() && matches!(tx.try_send(job), Err(TrySendError::Disconnected(_))) {
        *slot = None;
    }
}

fn capacity_due(last: Option<Instant>, now: Instant, drives: bool) -> bool {
    let interval = Duration::from_secs(if drives { 4 } else { 15 });
    last.is_none_or(|t| now.duration_since(t) >= interval)
}

// Reuse the folder's timer. A slow disk cannot block navigation or build up a queue of reads.
fn ask_capacity(h: HWND) {
    thread_local! { static LAST: Cell<Option<Instant>> = const { Cell::new(None) }; }
    static BUSY: AtomicBool = AtomicBool::new(false);
    let drives = showing_drives();
    if !drives && ui::section_folded(ui::Section::Drives) { return; }
    let now = Instant::now();
    if !capacity_due(LAST.get(), now, drives) { return; }
    let Some(guard) = ScanGuard::claim(&BUSY) else { return };
    let Some(read) = ui::capacity_request() else { return };
    let hw = h as isize;
    if std::thread::Builder::new().name("free-space".into()).spawn(move || {
        let _guard = guard;
        let _ = wm::ROWS.post(hw, Answer::Capacity(read()));
    }).is_ok() { LAST.set(Some(now)); }
}

pub(super) fn capacity_ready(batch: ui::Capacities) {
    if !ui::apply_capacity(batch) { return; }
    let drives = showing_drives();
    if drives { unsafe { InvalidateRect(ST.with_borrow(|st| st.list), ptr::null(), 0); } }
    if drives || cur_dir().parent().is_none() { details::refresh(); }
}

#[test]
fn capacity_refresh_is_slower_when_only_the_side_pane_needs_it() {
    let start = Instant::now();
    assert!(capacity_due(None, start, false));
    assert!(!capacity_due(Some(start), start + Duration::from_millis(1500), true));
    assert!(capacity_due(Some(start), start + Duration::from_secs(5), true));
    assert!(!capacity_due(Some(start), start + Duration::from_secs(5), false));
    assert!(capacity_due(Some(start), start + Duration::from_secs(15), false));
}

/// Poll the active folder without keeping an open handle. A slow share has one worker of its own.
pub(crate) unsafe fn refresh_if_changed(h: HWND) { unsafe {
    static LOCAL_BUSY: AtomicBool = AtomicBool::new(false);
    static NETWORK_BUSY: AtomicBool = AtomicBool::new(false);
    // a running copy / move / delete already owns the disks and reloads the list when it posts WM_JOB
    if RENAMING.load(Relaxed) || jobs::busy() || super::loading() { return; }
    let dir = cur_dir();
    if IsIconic(h) != 0 || IsWindowVisible(h) == 0 { return; }
    ask_capacity(h);
    if ui::searching() || no_folder(&dir) || sh::is_portable(&dir) || unc_server(&dir).is_some() { return; }
    let Some(network) = network_path(&dir, ui::known_local_drive) else { return; };
    let now = Instant::now();
    if network && !network_due(LAST_NETWORK_SCAN.get(), now) { return; }
    let zip = in_zip();
    if !network && zip { return; }
    if !network { super::size_watch::refresh(h, &dir); }
    let Some(guard) = ScanGuard::claim(if network { &NETWORK_BUSY } else { &LOCAL_BUSY }) else { return; };
    if network {
        LAST_NETWORK_SCAN.set(Some(now));
    } else if folder_dates::tick(&dir) {
        ABSORB_POLLS.set(0);
        SEEN_CHANGE.set(None);
    }
    let shown = SHOWN.get();
    let view = View { era: wm::LISTING.current(), dir, sort: sorted_by() };
    let (hw, seen) = (h as isize, SEEN_CHANGE.get());
    if !network {
        let foreground = GetForegroundWindow() == h;
        send_local_poll(LocalPoll { _guard: guard, view, foreground, shown, hw, seen });
        return;
    }
    let _ = std::thread::Builder::new().spawn(move || {
        let _guard = guard;
        if !wm::LISTING.is_live(view.era) { return; }
        let Some((now, rows)) = snapshot(true, false, seen, || changed_at(&view.dir), || rows_sorted_complete(&view.dir, view.sort)) else {
            if zip || !gone(&view.dir) { return; }
            std::thread::sleep(Duration::from_secs(1)); // a build can delete its folder only to make it again
            if gone(&view.dir) && wm::LISTING.is_live(view.era) { let _ = wm::ROWS.post(hw, Answer::Gone(view)); }
            return;
        };
        if wm::LISTING.is_live(view.era) {
            let _ = wm::ROWS.post(hw, Answer::Changed(Changed { view, now, rows, network: true, in_place: None }));
        }
    });
}}

/// The folder still holds exactly the names on screen (folded groups included): nothing but our own rename happened.
fn same_names(fresh: &[Row]) -> bool {
    let names: std::collections::HashSet<&str> = fresh.iter().map(|r| r.name.as_str()).collect();
    ST.with_borrow(|st| {
        let mut shown = st.rows.iter().filter(|r| !r.hdr).chain(st.hidden.iter().flatten());
        let mut n = 0;
        shown.all(|r| { n += 1; names.contains(r.name.as_str()) }) && n == names.len()
    })
}

fn sorted_by() -> (usize, bool) { (SORT_COL.load(Relaxed), SORT_ASC.load(Relaxed)) }

/// The rows (by number) and folded rows whose file has another size or time in `fresh` take them; returns the numbers of the
/// former. The order stays: a file being written must not jump about in a list sorted by date.
fn update(st: &mut State, fresh: &[Row]) -> Vec<usize> {
    let fresh: std::collections::HashMap<&str, &Row> = fresh.iter().filter(|r| !r.dir).map(|r| (r.name.as_str(), r)).collect();
    let mut free = Vec::new();
    let mut take = |r: &mut Row| {
        let Some(f) = fresh.get(r.name.as_str()).filter(|f| !r.hdr && !r.dir && (f.size, f.time) != (r.size, r.time)) else { return false };
        (r.size, r.time, r.display_date) = (f.size, f.time, f.display_date);
        if r.thumb >= 0 { free.push(r.thumb); }
        r.thumb = -2; // another picture
        true
    };
    st.hidden.iter_mut().flatten().for_each(|r| _ = take(r));
    let rows = st.rows.iter_mut().enumerate().filter_map(|(i, r)| take(r).then_some(i)).collect();
    pictures::release(free);
    rows
}

unsafe fn take_in_place(h: HWND, fresh: &[Row]) { unsafe {
    let (list, main, rows, biggest) = ST.with_borrow_mut(|st| {
        let rows = update(st, fresh);
        let biggest = rows.iter().map(|&i| st.rows[i].size).max();
        (st.list, st.main_list, rows, biggest)
    });
    let Some(biggest) = biggest else { return };
    for i in rows { put(list, LVM_REDRAWITEMS, i, i as isize); }
    ui::folder_size_fits(main, biggest); // the Size column may need more room
    ui::status_dirty(h);
    details::refresh();
}}

/// Not the moment to change the rows: under a drag, an open menu or a name box.
unsafe fn in_use(list: HWND) -> bool { unsafe {
    !windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture().is_null()
        || IsWindowVisible(FindWindowW(w("#32768").as_ptr(), ptr::null())) != 0
        || put(list, LVM_GETEDITCONTROL, 0, 0) != 0
}}

/// The folder on screen was deleted elsewhere: the nearest one that is left takes its place.
pub(super) unsafe fn leave(h: HWND, view: View) { unsafe {
    let (list, current) = ST.with_borrow(|st| (st.list, view.matches(wm::LISTING.current(), &st.dir, sorted_by())));
    if !current || RENAMING.load(Relaxed) || jobs::busy() || ui::searching() || in_use(list) { return; } // the next tick looks again
    front(h, above(&view.dir), Box::new(|| ()));
}}

pub(super) unsafe fn changed(h: HWND, mut c: Changed) { unsafe {
    // the window went on while the folder was read: the next tick looks again
    let current = ST.with_borrow(|st| c.view.matches(wm::LISTING.current(), &st.dir, sorted_by()));
    if !current || RENAMING.load(Relaxed) || jobs::busy() || ui::searching() { return; }
    if let Some(print) = c.in_place {
        if c.now != SEEN_CHANGE.get() { return; } // A full refresh became due while the answer was in flight.
        SHOWN.set((c.view.era, print));
        return take_in_place(h, &c.rows);
    }
    if !c.network && ABSORB_POLLS.get() > 0 && same_names(&c.rows) { // our own rename's folder time landing late: take it, do not reload
        ABSORB_POLLS.set(ABSORB_POLLS.get() - 1);
        SEEN_CHANGE.set(c.now);
        return;
    }
    if in_use(ST.with_borrow(|st| st.list)) { return; } // the next tick
    fill_known_sizes(&c.view.dir, &mut c.rows); // folder sizes that arrived since
    // A folder's write time can move without changing any visible row (hidden/temp files, metadata noise);
    // skipping reload avoids wiping thumbnails and restarting folder-size walks every 1.5 s.
    if !rows_changed_from(&c.view.dir, &c.rows) {
        if !c.network { SEEN_CHANGE.set(c.now); }
        return;
    }
    // Only enumerate selected items when we actually need to replace the rows.
    let paths = selected().2;
    let focused = ST.with_borrow(|st| {
        let i = put(st.list, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as isize);
        usize::try_from(i).ok().and_then(|i| st.rows.get(i)).filter(|r| !r.hdr).map(|r| r.name.clone())
    });
    let seen = if c.network { SEEN_CHANGE.get() } else { c.now };
    load_rows(h, c.view.dir, seen, c.rows, c.network);
    let (list, again) = ST.with_borrow(|st| (st.list, selection_indices(&st.dir, &st.rows, &paths)));
    for i in again {
        let mut item: LVITEMW = std::mem::zeroed();
        (item.stateMask, item.state) = (LVIS_SELECTED, LVIS_SELECTED);
        put(list, LVM_SETITEMSTATE, i, &item as *const _ as isize);
    }
    // the arrow keys and Shift+click go on from where they were, not from the top
    let at = focused.and_then(|name| ST.with_borrow(|st| st.rows.iter().position(|r| !r.hdr && r.name == name)));
    if let Some(i) = at {
        let mut item: LVITEMW = std::mem::zeroed();
        (item.stateMask, item.state) = (LVIS_FOCUSED, LVIS_FOCUSED);
        put(list, LVM_SETITEMSTATE, i, &item as *const _ as isize);
        put(list, LVM_SETSELECTIONMARK, 0, i as isize);
    }
}}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, size: u64, thumb: i32) -> Row { Row { display_date: None, name: name.into(), dir: false, size, time: size, icon: -1, thumb, hdr: false, grp: -1 } }

    #[test]
    fn a_file_written_in_place_changes_where_it_stands() {
        let cell = sample_state(r"C:\D", &[]);
        let st = &mut *cell.borrow_mut();
        st.rows = vec![row("b", 1, 4), row("a", 1, 5)];
        st.hidden = vec![vec![row("folded", 1, -2)]];
        let fresh = [row("a", 9, -2), row("b", 1, -2), row("folded", 7, -2)];
        assert_ne!(print_of(&[row("a", 1, -2)]), print_of(&fresh[..1]));
        assert_eq!(update(st, &fresh), [1]);
        assert_eq!(st.rows.iter().map(|r| (r.name.as_str(), r.size, r.thumb)).collect::<Vec<_>>(), [("b", 1, 4), ("a", 9, -2)]);
        assert_eq!(st.hidden[0][0].size, 7);
        assert!(update(st, &fresh).is_empty());
    }

    #[test]
    fn idle_poll_matches_the_rows_and_notices_an_in_place_write() {
        let dir = env::temp_dir().join(format!("rx-in-place-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("sub")).unwrap();
        let file = dir.join("nota de prueba.txt");
        fs::write(&file, "first").unwrap();
        let mut rows = Vec::new();
        let first = file_print(&dir, Some(&mut rows)).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].size, 5);
        assert_eq!(file_print(&dir, None), Some(first));
        fs::write(&file, "more words").unwrap();
        assert_ne!(file_print(&dir, None), Some(first));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_is_gone_only_while_its_drive_is_there() {
        let dir = env::temp_dir().join(format!("rx-gone-refresh-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        assert!(!gone(&dir));
        fs::remove_dir(&dir).unwrap();
        assert!(gone(&dir) && gone(&dir.join("inside")));
        let free = ('D'..='Z').rev().map(|d| PathBuf::from(format!(r"{d}:\"))).find(|root| !root.exists());
        if let Some(root) = free { assert!(!gone(&root) && !gone(&root.join("dir"))); }
    }

    #[test]
    fn only_a_quiet_background_listing_skips_file_checks() {
        let start = Instant::now();
        let tick = start + Duration::from_millis(1500);
        let mut checks = FileChecks::default();
        assert!(checks.due(1, false, tick, 0));
        checks.last = Some((1, start, true));
        for ms in [1500, 3000, 4500] {
            assert!(!checks.due(1, false, start + Duration::from_millis(ms), 0));
        }
        assert!(checks.due(1, false, start + Duration::from_secs(6), 0));
        assert!(checks.due(1, true, tick, 0));
        assert!(checks.due(2, false, tick, 9000));
        assert!(!checks.due(1, false, start + Duration::from_secs(6), 100));
        checks.last = Some((1, start, false));
        assert!(checks.due(1, false, tick, 0));
    }

    #[test]
    fn a_folder_slow_to_read_is_looked_at_seldom() {
        let now = Instant::now();
        assert!(look_due(None, now, 9000));
        assert!(look_due(Some(now), now + Duration::from_millis(1500), 15));
        assert!(!look_due(Some(now), now + Duration::from_millis(1500), 30));
    }
}
