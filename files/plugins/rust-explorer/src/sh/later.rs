//! Pictures Windows makes later. The first request for one in a cloud folder (OneDrive) is answered with "still being made", also for
//! a file that is on the disk; the shell tells when it is there. Until then, or without that message, the row has its type's icon.

use std::{path::{Path, PathBuf}, sync::Mutex};
use windows::{core::*, Win32::{Foundation::*, Graphics::Gdi::HBITMAP, System::Com::CoTaskMemFree, UI::Shell::{Common::ITEMIDLIST, *}}};
use super::fileop::wide;

/// WTS_E_EXTRACTIONPENDING
const STILL_MADE: HRESULT = HRESULT(0x8004_B205_u32 as i32);

/// The folders listened to for the listing `era`, with the shell's number for each.
struct Heard { era: u32, dirs: Vec<(PathBuf, u32)> }
static HEARD: Mutex<Heard> = Mutex::new(Heard { era: 0, dirs: Vec::new() });

/// Reads the picture of `path`, a row of listing `era`; its type's icon when there is none, or none yet. Without
/// THUMBNAILONLY the shell gives that icon for a picture it is still making and does not say so.
pub(super) unsafe fn make(f: &IShellItemImageFactory, t: i32, main: isize, era: u32, path: &Path) -> Option<HBITMAP> {
    let size = SIZE { cx: t, cy: t };
    unsafe {
        f.GetImage(size, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY).or_else(|e| {
            if e.code() == STILL_MADE { listen(main, era, path); }
            f.GetImage(size, SIIGBF_RESIZETOFIT)
        }).ok()
    }
}

/// `main` gets WM_PICTURE when a picture in the folder of `path` is there. Only folders with such pictures are listened to.
/// One program passes these on for the whole desktop: Explorer, or ShellAppRuntime.exe under Shellite. It forgets everyone when it
/// starts again, so each listing registers anew. The old number goes first, for the new one can be the same.
fn listen(main: isize, era: u32, path: &Path) {
    let Some(dir) = path.parent() else { return };
    let mut heard = HEARD.lock().unwrap_or_else(|e| e.into_inner());
    if heard.era != era {
        heard.era = era;
        for (_, id) in heard.dirs.drain(..) { let _ = unsafe { SHChangeNotifyDeregister(id) }; }
    }
    if heard.dirs.iter().any(|(d, _)| d == dir) { return; }
    let mut pidl = std::ptr::null_mut();
    unsafe {
        if SHParseDisplayName(PCWSTR(wide(&dir.to_path_buf()).as_ptr()), None, &mut pidl, 0, None).is_err() { return; }
        let entry = SHChangeNotifyEntry { pidl, fRecursive: false.into() };
        let id = SHChangeNotifyRegister(HWND(main as _), SHCNRF_ShellLevel | SHCNRF_NewDelivery, SHCNE_UPDATEITEM.0 as i32, crate::wm::WM_PICTURE, 1, &entry);
        CoTaskMemFree(Some(pidl as _));
        if id != 0 { heard.dirs.push((dir.to_path_buf(), id)); }
    }
}

/// Between processes shared memory goes by the number of an atom, and inside of one by its address. The shell takes any
/// other number for an address too and reads there, whoever sent it. Is this really a block of this process?
fn own_block(at: usize) -> bool {
    use windows::Win32::System::{Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess};
    let (mut head, me) = ([0u32; 4], std::process::id()); // not documented, read off one: size, mark, owner, owner
    let read = unsafe { ReadProcessMemory(GetCurrentProcess(), at as _, head.as_mut_ptr().cast(), size_of_val(&head), None) };
    read.is_ok() && head[1..] == [0xBAFF_1AFF, me, me]
}

/// The file a WM_PICTURE is about.
pub unsafe fn picture_path(wp: usize, lp: isize) -> Option<PathBuf> {
    if lp == 0 || !(0xC000..=0xFFFF).contains(&wp) && !own_block(wp) { return None; }
    unsafe {
        let mut items: *mut *mut ITEMIDLIST = std::ptr::null_mut();
        let lock = SHChangeNotification_Lock(HANDLE(wp as _), lp as u32, Some(&mut items), None);
        if lock.is_invalid() { return None; }
        let name = if items.is_null() { None } else { SHGetNameFromIDList(*items, SIGDN_FILESYSPATH).ok() };
        let _ = SHChangeNotification_Unlock(HANDLE(lock.0));
        let name = name?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as _));
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    static SAID: Mutex<Vec<Option<PathBuf>>> = Mutex::new(Vec::new());

    /// The shell sends the message rather than posting it, so only a window procedure sees it.
    unsafe extern "system" fn hears(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if m == crate::wm::WM_PICTURE { SAID.lock().unwrap().push(unsafe { picture_path(wp.0, lp.0) }); }
        unsafe { DefWindowProcW(h, m, wp, lp) }
    }

    #[test]
    fn a_message_of_the_shell_names_the_file_and_nonsense_none() {
        let stack = [7u32; 8];
        for wp in [0, 1, 0x1234, 0xBFFF, 0xC000, 0xFFFF, 0x1_0000, 0x7FFF_FFFF, usize::MAX, stack.as_ptr() as usize] {
            for lp in [0, 4, std::process::id() as isize, -1] { assert_eq!(unsafe { picture_path(wp, lp) }, None, "{wp:#x} {lp}"); }
        }
        let dir = std::env::temp_dir().join(format!("shellite-later-{}", std::process::id()));
        let file = dir.join("picture.txt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, "x").unwrap();
        let mut told = Vec::new();
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(hears), lpszClassName: w!("ShelliteLaterTest"), ..Default::default() };
            RegisterClassW(&class);
            let h = CreateWindowExW(Default::default(), class.lpszClassName, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
            // The second listing of the same folder listens anew and still hears.
            for era in [u32::MAX - 1, u32::MAX] {
                let (main, asked) = (h.0 as isize, file.clone());
                std::thread::spawn(move || listen(main, era, &asked)).join().unwrap(); // from a worker, as the pictures are read
                let ours = HEARD.lock().unwrap().dirs.iter().filter(|(d, _)| *d == dir).count();
                SAID.lock().unwrap().clear();
                SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSH, Some(wide(&file).as_ptr() as _), None);
                let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while ours > 0 && SAID.lock().unwrap().is_empty() && std::time::Instant::now() < until {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, Some(h), 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                told.push((ours, SAID.lock().unwrap().first().cloned()));
            }
            for (_, id) in HEARD.lock().unwrap().dirs.drain(..) { let _ = SHChangeNotifyDeregister(id); }
            let _ = DestroyWindow(h);
        }
        std::fs::remove_dir_all(&dir).unwrap();
        // Without a desktop of a user (a service) the shell registers nobody.
        // The machines of GitHub let us register, but have no Explorer that would pass anything on.
        if std::env::var_os("GITHUB_ACTIONS").is_some() && told.iter().all(|(_, said)| said.is_none()) { return; }
        for (ours, said) in told { if ours > 0 { assert_eq!((ours, said), (1, Some(Some(file.clone())))); } }
    }
}
