//! A window made ahead of time. Most of what a start costs is the same for every folder: the libraries, the fonts, the lists and
//! the panes. A process started with `--ahead` does all of that, keeps its window hidden and waits. The next start only tells it
//! what to show, and it starts another one for the time after that.
//!
//! The one that is told belongs to the session of whoever began the chain: without a first `--ahead` nothing here does anything.
//! Whoever began it holds a named event for as long as it wants the chain. The one that waits can be ended from outside, by an
//! installer for example. The next start sees the event and nobody waiting, shows its folder itself and makes the one after that.
use super::*;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;

/// The command line that begins the chain.
pub(super) const FLAG: &str = "--ahead";
const CLASS: &str = "ShelliteFilesAhead";
const TOLD: usize = 0x5348_4C41;
/// The same name is in `crates/platform/src/folders.rs`.
const BEGUN: &str = "Local\\ShelliteFilesBegun";
/// How long a new window has the computer for itself before the next one is made.
const PAUSE: std::time::Duration = std::time::Duration::from_millis(1500);

thread_local! { static LINE: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) }; }
static OWED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static AHEAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn wanted() -> bool {
    let yes = winrust_common::launch::args().nth(1).as_deref() == Some(FLAG);
    AHEAD.store(yes, Relaxed);
    yes
}
pub(super) fn running() -> bool { AHEAD.load(Relaxed) }

/// Which program this is. An update puts another file in its place while the one that waits goes on being the old program.
fn stamp(exe: &Path) -> String {
    fs::metadata(exe).map_or_else(|_| "?".into(), |m| format!("{:x}-{:x}", m.last_write_time(), m.len()))
}
fn own_stamp() -> String { stamp(&env::current_exe().unwrap_or_default()) }

/// Somebody wants the chain, whether one waits now or not.
fn begun(name: &str) -> bool {
    use windows_sys::Win32::System::Threading::{OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};
    unsafe {
        let h = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, w(name).as_ptr());
        if h.is_null() { return false; }
        CloseHandle(h);
        true
    }
}
/// The one that waits and the program it is, from its name.
fn waiting() -> Option<(HWND, String)> {
    unsafe {
        let h = FindWindowW(w(CLASS).as_ptr(), ptr::null());
        if h.is_null() { return None; }
        let mut name = [0u16; 64];
        let n = GetWindowTextW(h, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        Some((h, String::from_utf16_lossy(&name[..n])))
    }
}

/// Let the one that waits show what this start was for.
pub(super) fn tell() -> bool {
    let mut line: Vec<String> = winrust_common::launch::args().collect();
    // A name without a folder means the folder this process was started in, which the other one does not know.
    line.push(env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default());
    let text = w(&line.join("\u{1}"));
    unsafe {
        let Some((h, name)) = waiting() else {
            if begun(BEGUN) { owe(); }
            return false;
        };
        // Its window is named after its program. One from before an update has to go; this start shows the folder itself.
        if name != own_stamp() {
            PostMessageW(h, WM_CLOSE, 0, 0);
            owe();
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        AllowSetForegroundWindow(pid);
        let c = COPYDATASTRUCT { dwData: TOLD, cbData: (text.len() * 2) as u32, lpData: text.as_ptr() as *mut _ };
        let mut r = 0usize;
        SendMessageTimeoutW(h, WM_COPYDATA, 0, &c as *const _ as isize, SMTO_ABORTIFHUNG, 500, &mut r) != 0 && r == 1
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_COPYDATA {
            let c = &*(lp as *const COPYDATASTRUCT);
            if c.dwData != TOLD || c.lpData.is_null() || LINE.with_borrow(Option::is_some) { return 0; }
            let t: Vec<u16> = std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize).as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
            LINE.set(Some(String::from_utf16_lossy(&t).trim_end_matches('\0').split('\u{1}').map(str::to_string).collect()));
            return 1;
        }
        DefWindowProcW(h, m, wp, lp)
    }
}

/// Called when the window is complete but for its folder. Returns when there is one to show; the process ends if there never is.
pub(super) fn wait() {
    unsafe {
        let (cls, inst) = (w(CLASS), GetModuleHandleW(ptr::null()));
        // Only one waits. The others were started by two windows at the same moment.
        if !FindWindowW(cls.as_ptr(), ptr::null()).is_null() { std::process::exit(0); }
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: cls.as_ptr(), ..std::mem::zeroed() });
        let h = CreateWindowExW(WS_EX_TOOLWINDOW, cls.as_ptr(), w(&own_stamp()).as_ptr(), WS_POPUP, 0, 0, 0, 0, 0 as _, 0 as _, inst, ptr::null());
        if h.is_null() { std::process::exit(1); }
        let mut msg: MSG = std::mem::zeroed();
        // What is sent arrives while this looks for messages, so look at the line after each of them and also without any.
        let line = loop {
            if let Some(l) = LINE.take() { break l; }
            if MsgWaitForMultipleObjects(0, ptr::null(), 0, u32::MAX, QS_ALLINPUT) == u32::MAX { std::process::exit(1); }
            while PeekMessageW(&mut msg, 0 as _, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT || msg.message == WM_CLOSE && msg.hwnd == h { std::process::exit(0); }
                DispatchMessageW(&msg);
            }
        };
        DestroyWindow(h);
        let mut line = line;
        if let Some(d) = line.pop().filter(|d| !d.is_empty()) { let _ = env::set_current_dir(d); }
        winrust_common::launch::give_args(line);
        AHEAD.store(false, Relaxed);
        owe();
    }
}
fn owe() {
    OWED.store(true, Relaxed);
    std::thread::spawn(|| {
        std::thread::sleep(PAUSE);
        next();
    });
}
/// The one for the next time. Also called when this window closes, which may be before the pause is over.
pub(super) fn next() {
    if !OWED.swap(false, Relaxed) || waiting().is_some_and(|(_, name)| name == own_stamp()) { return; }
    if let Ok(exe) = env::current_exe() { let _ = std::process::Command::new(exe).arg(FLAG).spawn(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chain_is_wanted_for_as_long_as_somebody_holds_it() {
        use windows_sys::Win32::System::Threading::CreateEventW;
        let name = format!("Local\\ShelliteFilesBegunTest{}", std::process::id());
        assert!(!begun(&name));
        let h = unsafe { CreateEventW(ptr::null(), 1, 0, w(&name).as_ptr()) };
        assert!(begun(&name));
        assert!(begun(&name)); // looking does not hold it
        unsafe { CloseHandle(h) };
        assert!(!begun(&name));
    }

    #[test]
    fn another_program_in_the_same_place_is_told_apart() {
        let exe = env::temp_dir().join(format!("shellite-stamp-{}.exe", std::process::id()));
        fs::write(&exe, "one").unwrap();
        let (one, again) = (stamp(&exe), stamp(&exe));
        fs::write(&exe, "another").unwrap();
        let other = stamp(&exe);
        fs::remove_file(&exe).unwrap();
        assert_eq!(one, again);
        assert_ne!(one, other);
        assert_ne!(stamp(&exe), other); // gone
    }
}
