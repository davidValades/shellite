//! Windows that go without the movement of Windows for a moment, because ours takes its place. They belong to other programs, so
//! each one carries a mark that says who did it. If that Shellite ends in the middle, whoever comes next undoes it.
use crate::util::{hwnd, id};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::StationsAndDesktops::{EnumDesktopWindows, GetThreadDesktop};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const STILL: PCWSTR = w!("Shellite.Effects.Still.1");
/// It is minimised, but somebody has asked for it and its picture is on the way.
const COMING: PCWSTR = w!("Shellite.Effects.Coming.1");

/// Our own mark: the number of this process, and when it began, which tells it apart from a later one with the same number.
pub(crate) fn me() -> Option<usize> {
    let began = unsafe { crate::wins::started(GetCurrentProcess()) }?;
    Some(value(began, std::process::id()))
}
fn value(began: u64, pid: u32) -> usize {
    (began as u32 as usize) << 32 | pid as usize
}
/// Whether the process that left this mark has ended.
pub(crate) fn gone(by: usize) -> bool {
    unsafe {
        let p = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, by as u32) {
            Ok(p) => windows::core::Owned::new(p),
            // One that runs as administrator may refuse, but it is there.
            Err(e) => return e.code() != E_ACCESSDENIED,
        };
        // It can still be opened after its end while somebody holds on to it, as our supervisor does.
        WaitForSingleObject(*p, 0) == WAIT_OBJECT_0 || crate::wins::started(*p).is_some_and(|began| value(began, by as u32) != by)
    }
}
pub(crate) fn mark(h: isize, what: PCWSTR) -> bool {
    me().is_some_and(|me| unsafe { SetPropW(hwnd(h), what, Some(HANDLE(me as _))) }.is_ok())
}
pub(crate) fn unmark(h: isize, what: PCWSTR) {
    let _ = unsafe { RemovePropW(hwnd(h), what) };
}
/// Whoever left this mark is gone.
pub(crate) fn orphan(h: isize, what: PCWSTR) -> bool {
    let by = unsafe { GetPropW(hwnd(h), what) }.0 as usize;
    by != 0 && gone(by)
}
fn transitions(h: isize, off: bool) -> bool {
    let v = BOOL::from(off);
    unsafe { DwmSetWindowAttribute(hwnd(h), DWMWA_TRANSITIONS_FORCEDISABLED, &v as *const _ as _, size_of::<BOOL>() as u32) }.is_ok()
}

/// Without the movement Windows gives a window that is minimised or comes back. This does not wait for the program. A window that
/// takes no mark keeps its movement: nobody could give it back.
pub fn hold(h: isize) {
    if mark(h, STILL) {
        transitions(h, true);
    }
}
pub fn release(h: isize) {
    transitions(h, false);
    unmark(h, STILL);
}
/// Its picture has set out, or the window itself has come.
pub fn coming(h: isize, on: bool) {
    if on {
        mark(h, COMING);
    } else {
        unmark(h, COMING);
    }
}

/// Undo what a Shellite that is gone has left on the windows of this desktop. Those of one that still runs are left alone.
pub fn recover(reason: &'static str) {
    unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
        let h = id(h);
        if orphan(h, STILL) || orphan(h, COMING) {
            unsafe { &mut *(data.0 as *mut Vec<isize>) }.push(h);
        }
        true.into()
    }
    let mut left: Vec<isize> = vec![];
    unsafe {
        if let Ok(d) = GetThreadDesktop(GetCurrentThreadId()) {
            let _ = EnumDesktopWindows(Some(d), Some(collect), LPARAM(&mut left as *mut _ as isize));
        }
    }
    if left.is_empty() {
        return;
    }
    for h in left {
        if orphan(h, STILL) {
            release(h);
        }
        if orphan(h, COMING) {
            coming(h, false);
            if crate::wins::minimized(h) {
                // Without the keyboard: by now somebody may be busy with something else.
                let _ = unsafe { ShowWindowAsync(hwnd(h), SW_SHOWNOACTIVATE) };
            }
        }
    }
    crate::recovery::record(reason, "effects-undone", None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::System::StationsAndDesktops::*;

    const WINDOWS: &str = "windows=";

    #[test]
    fn a_later_process_with_the_same_number_is_somebody_else() {
        let me = me().unwrap();
        assert!(!gone(me));
        assert!(gone(me ^ 1 << 40));
    }

    /// Only does something when the test below starts it: a Shellite that dies while windows are on their way.
    #[test]
    fn dies_in_the_middle() {
        let Some(list) = std::env::args().find_map(|a| a.strip_prefix(WINDOWS).map(String::from)) else { return };
        let windows: Vec<isize> = list.split(',').map(|h| h.parse().unwrap()).collect();
        // On its way back, on its way to the bar, and one that is done.
        hold(windows[0]);
        coming(windows[0], true);
        hold(windows[1]);
        hold(windows[2]);
        coming(windows[2], true);
        release(windows[2]);
        coming(windows[2], false);
        unsafe {
            let _ = TerminateProcess(GetCurrentProcess(), 77);
        }
    }

    #[test]
    fn what_a_dead_shellite_left_is_undone_on_a_private_desktop() {
        std::thread::spawn(|| unsafe {
            let name = format!("ShelliteStill-{}", std::process::id());
            let desk = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let make = || {
                let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("still"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 500, 400, None, None, None, None).unwrap();
                let _ = ShowWindow(h, SW_MINIMIZE);
                id(h)
            };
            let pump = || {
                let since = Instant::now();
                let mut m = MSG::default();
                while since.elapsed() < Duration::from_millis(100) {
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&m);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            let has = |h: isize, what| !GetPropW(hwnd(h), what).0.is_null();
            let [back, away, done, running, foreign] = [(); 5].map(|_| make());
            // The desktop of the child is the one of the windows, never the real one.
            let list = [back, away, done].map(|h| h.to_string()).join(",");
            let line = format!("\"{}\" still::tests::dies_in_the_middle {WINDOWS}{list} --exact --test-threads 1", std::env::current_exe().unwrap().display());
            let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
            let mut to: Vec<u16> = format!("WinSta0\\{name}").encode_utf16().chain([0]).collect();
            let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(to.as_mut_ptr()), ..Default::default() };
            let mut pi = PROCESS_INFORMATION::default();
            CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &si, &mut pi).unwrap();
            assert_eq!(WaitForSingleObject(pi.hProcess, 20_000), WAIT_OBJECT_0);
            let mut code = 0;
            GetExitCodeProcess(pi.hProcess, &mut code).unwrap();
            assert_eq!(code, 77);
            assert!(has(back, STILL) && has(back, COMING) && has(away, STILL) && !has(away, COMING), "it left them like this");
            assert!(!has(done, STILL) && !has(done, COMING));
            // One that still runs has windows on their way as well.
            hold(running);
            coming(running, true);

            // Its process is not forgotten yet, just as when the supervisor waits for it.
            recover("test");
            pump();
            assert!(!has(back, STILL) && !has(back, COMING) && !has(away, STILL));
            assert!(!IsIconic(hwnd(back)).as_bool(), "somebody asked for it");
            for h in [away, done, foreign, running] {
                assert!(IsIconic(hwnd(h)).as_bool(), "they are in the bar because somebody wants them there");
            }
            assert!(has(running, STILL) && has(running, COMING), "its own Shellite looks after it");
            recover("test");
            release(running);
            coming(running, false);
            assert!(!has(running, STILL) && !has(running, COMING));

            for h in [back, away, done, running, foreign] {
                DestroyWindow(hwnd(h)).unwrap();
            }
            let _ = (CloseHandle(pi.hProcess), CloseHandle(pi.hThread), CloseDesktop(desk));
        })
        .join()
        .unwrap();
    }
}
