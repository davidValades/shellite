//! Who puts windows to the edges where Shellite is the desktop: Shellite, Windows, or nobody.
//!
//! Only the docking of a window that is moved (`SPI_SETDOCKMOVING`) goes off for Windows, and for this session only. The switch above
//! it stays as it is: without that one a maximised window would no longer come loose when it is dragged by its title.
//!
//! The supervisor holds the other end of a manual-reset event. A signalled event means "this child may have turned docking off".
//! A note on disk says the same, for when the supervisor is ended together with the child.
//! What the user wants is read from the profile, which changes only where the user turns a switch. The live value may be our own doing.
use smooth_core::config::Snapping;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;
use windows::core::{Owned, BOOL, HSTRING};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const EVENT: &str = "SHELLITE_ARRANGING_EVENT";

/// A switch of Windows: what sets it, what reads it, and its name in the profile.
#[derive(Clone, Copy)]
struct Switch(SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_ACTION, &'static str);
/// A window is put to an edge when it is moved there.
const DOCK: Switch = Switch(SPI_SETDOCKMOVING, SPI_GETDOCKMOVING, "DockMoving");
/// All of it, also that a maximised window comes loose.
const ALL: Switch = Switch(SPI_SETWINARRANGING, SPI_GETWINARRANGING, "WindowArrangementActive");
impl Switch {
    /// What the user has chosen, whoever has changed the session since.
    fn profile(self) -> bool {
        crate::util::reg_text(HKEY_CURRENT_USER, r"Control Panel\Desktop", self.2).is_none_or(|v| v.trim() != "0")
    }
    fn live(self) -> Option<bool> {
        let mut on = BOOL::default();
        unsafe { SystemParametersInfoW(self.1, 0, Some(&mut on as *mut _ as _), Default::default()) }.ok()?;
        Some(on.as_bool())
    }
    /// `save`: into the profile as well, because the user has asked for it.
    fn set(self, on: bool, save: bool) -> bool {
        if cfg!(test) || crate::desktop::testing() {
            return false;
        }
        let how = if save { SPIF_UPDATEINIFILE | SPIF_SENDCHANGE } else { Default::default() };
        // Microsoft writes of the second argument, as the settings do in `params.rs`. The first is ignored.
        unsafe { SystemParametersInfoW(self.0, u32::from(on), Some(usize::from(on) as *mut _), how).is_ok() }
    }
}

pub struct Undo(Owned<HANDLE>);

#[derive(Clone, Copy)]
struct Held {
    event: isize,
    by: Snapping,
}
/// While Shellite is the desktop and there is a way back.
static HELD: Mutex<Option<Held>> = Mutex::new(None);

/// Who does it now. `None`: Shellite has no say here, so it is as Windows has it.
pub fn by() -> Option<Snapping> {
    HELD.lock().unwrap().map(|h| h.by)
}
/// Without a choice: ours, unless the user does not want windows to be snapped at all.
fn first(choice: Option<Snapping>, all: bool) -> Snapping {
    choice.unwrap_or(if all { Snapping::Shellite } else { Snapping::Off })
}
/// The user chooses. Not for the thread of the interface.
pub fn choose(by: Snapping) -> bool {
    // Windows does nothing at the edges without the switch above it. All windows hear of that, so nobody may wait for the lock.
    if self::by().is_none() || by == Snapping::Windows && (!ALL.profile() || ALL.live() == Some(false)) && !ALL.set(true, true) {
        return false;
    }
    let mut held = HELD.lock().unwrap();
    let Some(h) = held.as_mut() else { return false };
    let event = HANDLE(h.event as _);
    if !session(by, DOCK.profile(), |on| arm(event, on), |on| DOCK.set(on, false)) {
        return false;
    }
    h.by = by;
    crate::tiles::ACTIVE.store(by == Snapping::Shellite, Relaxed);
    true
}
/// Docking of Windows in this session. `wanted`: in the profile. What the user has turned off is never turned on, and there is
/// nothing to give back then. The way back comes first.
fn session(by: Snapping, wanted: bool, arm: impl Fn(bool) -> bool, change: impl Fn(bool) -> bool) -> bool {
    match by {
        _ if !wanted => true,
        Snapping::Windows => change(true) && arm(false),
        _ => arm(true) && change(false),
    }
}
fn arm(event: HANDLE, on: bool) -> bool {
    if on {
        return leave_note() && unsafe { SetEvent(event) }.is_ok();
    }
    let done = unsafe { ResetEvent(event) }.is_ok();
    let _ = std::fs::remove_file(note());
    done
}

/// Whether a window that comes near an edge is to go there. Ours goes by the switch of Windows, as the user has left it.
pub fn edges() -> bool {
    DOCK.profile()
}
/// What the settings show for that switch. `None`: ask Windows, which has it on or off itself then.
pub(crate) fn wish() -> Option<bool> {
    by().filter(|b| *b != Snapping::Windows).map(|_| DOCK.profile())
}
/// The same switch, turned by the user: into the profile, while Windows goes on without it in this session.
pub(crate) fn wish_for(on: bool) -> bool {
    let held = *HELD.lock().unwrap();
    let Some(h) = held.filter(|h| h.by != Snapping::Windows) else { return false };
    let event = HANDLE(h.event as _);
    on == DOCK.profile() || turn(on, |on| arm(event, on), |on, save| DOCK.set(on, save))
}
/// `change`: to what, and whether it goes into the profile.
fn turn(on: bool, arm: impl Fn(bool) -> bool, change: impl Fn(bool, bool) -> bool) -> bool {
    if !on {
        // It is off already, for this session. Nobody is to turn it on again.
        return change(false, true) && arm(false);
    }
    // Into the profile it goes only together with the session, so take it out of that again.
    arm(true) && change(true, true) && change(false, false)
}

fn note() -> PathBuf {
    crate::util::data_dir().join("arranging.txt")
}
/// Who is about to turn it off.
fn leave_note() -> bool {
    crate::still::me().is_some_and(|me| std::fs::write(note(), me.to_string()).is_ok())
}
/// Turn docking on again if a Shellite that is gone has left it off. Before Explorer takes over, at the next start and before
/// Shellite is removed. What somebody else turned off, and what the user does not want, stays off.
pub fn recover(reason: &'static str) {
    if cfg!(test) || crate::desktop::testing() {
        return;
    }
    if let Some(back) = late(&note(), crate::still::gone, || DOCK.profile(), || DOCK.live(), |on| DOCK.set(on, false)) {
        crate::recovery::record(reason, if back { "snapping-restored" } else { "snapping-pending" }, None);
    }
}
/// `None`: there was nothing to do. The note stays until it is done.
fn late(note: &Path, gone: impl Fn(usize) -> bool, profile: impl Fn() -> bool, live: impl Fn() -> Option<bool>, change: impl Fn(bool) -> bool) -> Option<bool> {
    let by = std::fs::read_to_string(note).ok()?.trim().parse::<usize>().ok()?;
    if by as u32 == 0 || !gone(by) {
        return None;
    }
    // The note covers DockMoving only. A difference between the profile and session alone proves nothing.
    let back = match live() {
        None => return Some(false),
        Some(false) if profile() => Some(change(true)),
        _ => None,
    };
    if back != Some(false) {
        let _ = std::fs::remove_file(note);
    }
    back
}

impl Undo {
    /// One event per child. A failed launch cannot leave a permanent change.
    pub fn prepare(cmd: &mut Command) -> Option<Self> {
        cmd.env_remove(EVENT);
        if cfg!(test) || crate::desktop::testing() {
            return None;
        }
        let name = format!(r"Local\ShelliteArranging-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos());
        let h = unsafe { Owned::new(CreateEventW(None, true, false, &HSTRING::from(&name)).ok()?) };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return None;
        }
        cmd.env(EVENT, name);
        Some(Self(h))
    }

    /// Only in the supervised desktop process. Without a way back we leave Windows alone.
    pub fn take(choice: Option<Snapping>) -> Option<Self> {
        if cfg!(test) || crate::desktop::testing() || !crate::desktop::alone() {
            return None;
        }
        let name = HSTRING::from(std::env::var(EVENT).ok()?);
        let undo = Self(unsafe { Owned::new(OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE, false, &name).ok()?) });
        let by = first(choice, ALL.profile());
        if !session(by, DOCK.profile(), |on| arm(*undo.0, on), |on| DOCK.set(on, false)) {
            return None;
        }
        *HELD.lock().unwrap() = Some(Held { event: undo.0 .0 as isize, by });
        crate::tiles::ACTIVE.store(by == Snapping::Shellite, Relaxed);
        Some(undo)
    }
}

/// Only what the event says was changed.
fn restore(event: HANDLE, wanted: impl FnOnce() -> bool, change: impl FnOnce(bool) -> bool) {
    unsafe {
        // The user may have turned docking off just before the child died, before it could reset the event.
        if WaitForSingleObject(event, 0) == WAIT_OBJECT_0 && (!wanted() || change(true)) {
            let _ = ResetEvent(event);
        }
    }
}

impl Drop for Undo {
    fn drop(&mut self) {
        // The child normally clears it. If the child died, the supervisor finds it still set.
        let mut held = HELD.lock().unwrap();
        let child = held.is_some_and(|h| h.event == self.0 .0 as isize);
        if child {
            *held = None;
            crate::tiles::ACTIVE.store(false, Relaxed);
        }
        restore(*self.0, || DOCK.profile(), |on| DOCK.set(on, false));
        if child && unsafe { WaitForSingleObject(*self.0, 0) } != WAIT_OBJECT_0 {
            let _ = std::fs::remove_file(note());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use Snapping::*;

    #[test]
    fn only_a_change_the_child_left_behind_is_undone() {
        let signal = unsafe { Owned::new(CreateEventW(None, true, false, None).unwrap()) };
        let on = Cell::new(true);
        let change = |value| {
            on.set(value);
            true
        };
        assert!(session(Shellite, true, |_| unsafe { SetEvent(*signal).is_ok() }, change));
        assert!(!on.get());
        // A crash skips normal cleanup. A failed cleanup likewise leaves the signal set.
        restore(*signal, || true, |_| false);
        restore(*signal, || true, change);
        assert!(on.get());
        restore(*signal, || panic!("already restored"), change);
    }
    #[test]
    fn a_crash_after_saving_off_does_not_turn_docking_on() {
        let signal = unsafe { Owned::new(CreateEventW(None, true, true, None).unwrap()) };
        restore(*signal, || false, |_| panic!("the user just turned it off"));
        restore(*signal, || panic!("the supervisor must leave it off too"), |_| false);
    }
    #[test]
    fn one_of_them_or_nobody_and_never_both() {
        // The second time the session is still as an earlier Shellite left it.
        for before in [true, false] {
            let (docks, armed) = (Cell::new(before), Cell::new(false));
            let arm = |on| {
                armed.set(on);
                true
            };
            let change = |on| {
                assert!(on || armed.get(), "the way back comes first");
                docks.set(on);
                true
            };
            for (by, windows) in [(Shellite, false), (Windows, true), (Off, false), (Windows, true), (Shellite, false)] {
                assert!(session(by, true, arm, change));
                assert_eq!((docks.get(), armed.get()), (windows, !windows), "{by:?}");
            }
        }
        // Turned off by the user: that is not ours to change, nor to give back.
        for by in [Shellite, Windows, Off] {
            assert!(session(by, false, |_| panic!(), |_| panic!()));
        }
        assert!(!session(Shellite, true, |_| false, |_| panic!()), "no way back, no change");
        assert!(!session(Shellite, true, |_| true, |_| false));
    }
    #[test]
    fn without_a_choice_it_goes_by_the_switch_of_windows() {
        assert_eq!((first(None, true), first(None, false)), (Shellite, Off));
        assert_eq!((first(Some(Shellite), false), first(Some(Windows), true)), (Shellite, Windows));
        // No Shellite is in charge here, so the settings ask Windows.
        assert!(by().is_none() && wish().is_none() && !choose(Shellite) && !wish_for(true));
    }
    #[test]
    fn the_switch_for_the_edges_never_wakes_windows_while_ours_is_in_charge() {
        // The profile, the session, and whether somebody will turn the session on again.
        let (profile, session, armed) = (Cell::new(true), Cell::new(false), Cell::new(true));
        let arm = |on| {
            armed.set(on);
            true
        };
        let change = |on: bool, save: bool| {
            assert!(!on || armed.get(), "the way back comes first");
            session.set(on);
            if save {
                profile.set(on);
            }
            true
        };
        assert!(turn(false, arm, change));
        assert_eq!((profile.get(), session.get(), armed.get()), (false, false, false), "it stays off afterwards too");
        assert!(turn(true, arm, change));
        assert_eq!((profile.get(), session.get(), armed.get()), (true, false, true), "ours now, that of Windows afterwards");
        assert!(!turn(true, |_| false, |_, _| panic!()));
    }
    #[test]
    fn after_both_processes_are_gone_the_choice_of_the_user_comes_back() {
        let note = std::env::temp_dir().join(format!("shellite-arranging-{}.txt", std::process::id()));
        // What the user wants, and what the session does.
        let run = |by: &str, gone: bool, wants: bool, session: &Cell<bool>, works: bool| {
            std::fs::write(&note, by).unwrap();
            let change = |on: bool| {
                assert!(on, "it is only ever given back");
                if works {
                    session.set(on);
                }
                works
            };
            let said = late(&note, |_| gone, || wants, || Some(session.get()), change);
            (said, session.get(), note.exists())
        };
        assert_eq!(run("7", false, true, &Cell::new(false), true), (None, false, true), "that Shellite still runs");
        assert_eq!(run("7", true, true, &Cell::new(false), true), (Some(true), true, false));
        assert_eq!(run("7", true, true, &Cell::new(false), false), (Some(false), false, true), "tried again the next time");
        assert_eq!(run("7", true, false, &Cell::new(false), true), (None, false, false), "the user wants it off");
        assert_eq!(run("7", true, true, &Cell::new(true), true), (None, true, false), "signed in again since");
        std::fs::remove_file(&note).ok();
        // Without a note it was somebody else.
        assert_eq!(late(&note, |_| panic!(), || panic!(), || panic!(), |_| panic!()), None);
    }
    #[test]
    fn a_session_change_without_an_owner_is_not_ours() {
        let note = std::env::temp_dir().join(format!("shellite-unowned-{}.txt", std::process::id()));
        let check = || late(&note, |_| panic!("no owner"), || true, || Some(false), |_| panic!("another program's change"));
        let _ = std::fs::remove_file(&note);
        assert_eq!(check(), None);
        for invalid in ["", "0", "broken", "4294967296"] {
            std::fs::write(&note, invalid).unwrap();
            assert_eq!(check(), None);
        }
        std::fs::remove_file(note).unwrap();
    }
    #[test]
    fn a_failed_docking_query_preserves_the_note_for_a_retry() {
        let note = std::env::temp_dir().join(format!("shellite-retry-{}.txt", std::process::id()));
        std::fs::write(&note, "7").unwrap();
        let gone = |by| by == 7;
        assert_eq!(late(&note, gone, || true, || None, |_| panic!("unknown session")), Some(false));
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "7");
        assert_eq!(late(&note, gone, || true, || Some(false), |on| on), Some(true));
        assert!(!note.exists());
    }
    /// Only reads, and what would change something is refused.
    #[test]
    fn the_names_in_the_profile_are_those_of_windows() {
        for s in [DOCK, ALL] {
            assert!(!s.set(true, false) && !s.set(false, true));
            let _ = (s.live(), s.profile());
        }
        assert_eq!((DOCK.0 .0, DOCK.1 .0, ALL.0 .0, ALL.1 .0), (0x91, 0x90, 0x83, 0x82));
    }
}
