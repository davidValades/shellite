//! Hide only windows we can mark and recover. The mark belongs to the window,
//! not its handle, so even reuse in the same process cannot fool recovery.
use crate::util::{data_dir, hwnd, id};
use crate::wins;
use smooth_core::desktops::{Command, Desktops};
use smooth_core::store;
use std::path::PathBuf;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::StationsAndDesktops::{EnumDesktopWindows, GetThreadDesktop};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

const MARK: PCWSTR = w!("Shellite.VirtualDesktops.Hidden.1");
type Window = (isize, u32);

fn journal() -> PathBuf {
    let mut session = 0;
    let _ = unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    data_dir().join(format!("hidden-windows-{session}.json"))
}

fn marked((h, pid): Window) -> bool {
    pid != 0 && wins::pid(hwnd(h)) == pid && unsafe { GetPropW(hwnd(h), MARK).0 as usize == pid as usize }
}

fn visible(h: isize) -> bool {
    unsafe { IsWindowVisible(hwnd(h)).as_bool() }
}

/// Keep placement, including the minimized/maximized bits. Never queue a hide:
/// otherwise it might execute after the watchdog has already restored the window.
fn set(h: isize, flags: SET_WINDOW_POS_FLAGS) {
    let keep = SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING;
    let _ = unsafe { SetWindowPos(hwnd(h), None, 0, 0, 0, 0, keep | flags) };
}

/// True while recovery is still needed. If an app has resurfaced on its own,
/// release the mark without changing its visibility.
fn pending(window @ (h, _): Window) -> bool {
    if !marked(window) {
        return false;
    }
    if !visible(h) {
        return true;
    }
    let _ = unsafe { RemovePropW(hwnd(h), MARK) };
    false
}

fn hide(window @ (h, pid): Window) -> bool {
    if pid == 0 || wins::pid(hwnd(h)) != pid || !visible(h) || wins::hung(h) {
        return false;
    }
    if unsafe { SetPropW(hwnd(h), MARK, Some(HANDLE(pid as usize as _))) }.is_err() || !marked(window) {
        return false;
    }
    close_menu(h);
    set(h, SWP_HIDEWINDOW);
    pending(window)
}

/// A menu that is open does not go away with its window, and would stay in front of the next desktop.
fn close_menu(h: isize) {
    let mut now = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe {
        let open = GetGUIThreadInfo(GetWindowThreadProcessId(hwnd(h), None), &mut now).is_ok() && now.flags.contains(GUI_INMENUMODE);
        if open && id(GetAncestor(now.hwndMenuOwner, GA_ROOT)) == h {
            let _ = PostMessageW(Some(now.hwndMenuOwner), WM_CANCELMODE, WPARAM(0), LPARAM(0));
        }
    }
}

fn restore(window @ (h, _): Window) -> bool {
    if !pending(window) {
        return false;
    }
    if !wins::hung(h) {
        set(h, SWP_SHOWWINDOW);
    }
    if pending(window) {
        // A blocked owner may resume after we have gone away.
        set(h, SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS);
        return true;
    }
    false
}

/// Startup and the existing supervisor both run this, including handoff to
/// Explorer. If the file was lost, look for surviving marks on this desktop.
pub fn recover() {
    unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
        let pid = unsafe { GetPropW(h, MARK) }.0 as usize;
        if pid != 0 {
            unsafe { &mut *(data.0 as *mut Vec<Window>) }.push((id(h), pid as u32));
        }
        true.into()
    }
    let path = journal();
    let mut windows: Vec<Window> = store::load(&path);
    if windows.is_empty() {
        unsafe {
            if let Ok(d) = GetThreadDesktop(GetCurrentThreadId()) {
                let _ = EnumDesktopWindows(Some(d), Some(collect), LPARAM(&mut windows as *mut _ as isize));
            }
        }
    }
    if windows.is_empty() {
        return;
    }
    windows.retain(|&w| restore(w));
    if windows.is_empty() {
        let _ = std::fs::remove_file(path);
    }
}

/// The processes with windows on the desktops that are not shown.
pub fn elsewhere() -> std::collections::HashSet<u32> {
    unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
        let pid = unsafe { GetPropW(h, MARK) }.0 as usize as u32;
        if pid != 0 && pending((id(h), pid)) {
            unsafe { &mut *(data.0 as *mut std::collections::HashSet<u32>) }.insert(pid);
        }
        true.into()
    }
    let mut all = std::collections::HashSet::new();
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize)) };
    all
}

/// The taskbar leaves out the dialogs of a window, but they come and go with it.
fn with_dialogs(windows: &[isize]) -> Vec<isize> {
    unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) } {
            unsafe { &mut *(data.0 as *mut Vec<isize>) }.push(id(h));
        }
        true.into()
    }
    let mut all = windows.to_vec();
    let mut owned: Vec<isize> = vec![];
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut owned as *mut _ as isize)) };
    for h in owned {
        // A dialog may have one of its own.
        let mut above = std::iter::successors(Some(h), |&h| unsafe { GetWindow(hwnd(h), GW_OWNER) }.ok().filter(|o| !o.is_invalid()).map(id));
        if !windows.contains(&h) && above.any(|o| windows.contains(&o)) {
            all.push(h);
        }
    }
    all
}

#[derive(Default)]
pub struct Workspaces {
    desktops: Desktops,
    hidden: Vec<Window>,
}

impl Workspaces {
    /// Take a fresh task list for each command, even when the previous change's
    /// window events are still in the queue. No idle polling or cached app PIDs.
    pub fn change(&mut self, command: Command, visible: &[isize]) -> std::io::Result<()> {
        let visible = &with_dialogs(visible);
        self.hidden.retain(|&w| pending(w));
        let hidden: Vec<_> = self.hidden.iter().map(|w| w.0).collect();
        let changes = self.desktops.apply(command, visible, &hidden);
        if !changes.hide.is_empty() {
            // Write-ahead union: at every instant, even halfway through a
            // switch, every window we might have hidden is in the file.
            let candidates = changes.hide.iter().map(|&h| (h, wins::pid(hwnd(h))));
            let all: Vec<_> = self.hidden.iter().copied().chain(candidates).collect();
            if let Err(error) = store::save(&journal(), &all) {
                // Disk full must not prevent the user reaching earlier desktops.
                self.hidden.retain(|&w| restore(w));
                self.desktops = Desktops::default();
                return Err(error);
            }
            self.hidden.extend(all.into_iter().skip(hidden.len()).filter(|&w| hide(w)));
        }
        self.hidden.retain(|&w| !changes.show.contains(&w.0) || restore(w));
        if self.hidden.is_empty() && (!hidden.is_empty() || !changes.hide.is_empty()) {
            let _ = std::fs::remove_file(journal());
        }
        Ok(())
    }
}

impl Drop for Workspaces {
    fn drop(&mut self) {
        if !self.hidden.is_empty() {
            recover();
        }
    }
}
