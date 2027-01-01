//! Pins in jump lists. Windows does the writing, through the class its own taskbar uses. It is not documented; its id changes
//! whenever Microsoft changes it, so where this one is missing there is nothing to pin with, and no way to do harm.
use smooth_core::jumps::{file_name, Entry};
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::System::Com::*;

const AUTOMATIC: GUID = GUID::from_u128(0xf0ae1542_f497_484b_a175_a20db09144ba);
const PIN: i32 = -1;
const UNPIN: i32 = -2;

#[interface("E9C5EF8D-FD41-4F72-BA87-EB03BAD5817C")]
unsafe trait IAutomaticDestinationList: IUnknown {
    fn Initialize(&self, id: PCWSTR, link: PCWSTR, other: PCWSTR) -> HRESULT;
    fn HasList(&self, has: *mut BOOL) -> HRESULT;
    fn GetList(&self, kind: i32, most: u32, flags: u32, iid: *const GUID, out: *mut *mut core::ffi::c_void) -> HRESULT;
    fn AddUsagePoint(&self, item: *mut core::ffi::c_void) -> HRESULT;
    fn PinItem(&self, item: *mut core::ffi::c_void, at: i32) -> HRESULT;
}

fn list() -> Result<IAutomaticDestinationList> {
    unsafe { CoCreateInstance(&AUTOMATIC, None, CLSCTX_INPROC_SERVER) }
}
/// Whether this Windows can do it.
pub fn possible() -> bool {
    list().is_ok()
}

fn fail(why: &str) -> Error {
    Error::new(windows::Win32::Foundation::E_FAIL, why)
}
fn entries(file: &[u8]) -> Option<Vec<Entry>> {
    super::entries(file).ok()
}
/// Pin something to the list of a program, or take it off. `dir`: where Windows keeps the lists.
pub fn pin(dir: &Path, id: &str, item: &IUnknown, on: bool) -> Result<()> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let path = dir.join("AutomaticDestinations").join(format!("{}.automaticDestinations-ms", file_name(id)));
    let before = match std::fs::read(&path) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    // What we do not understand is not touched, not even by Windows.
    if before.as_deref().is_some_and(|b| entries(b).is_none()) {
        return Err(fail("unknown list"));
    }
    let l = list()?;
    let done = unsafe {
        l.Initialize(PCWSTR(HSTRING::from(id).as_ptr()), PCWSTR::null(), PCWSTR::null()).ok()?;
        l.PinItem(item.as_raw(), if on { PIN } else { UNPIN }).ok()
    };
    drop(l);
    before.map_or(Ok(()), |b| guard(&path, &b))?;
    done
}
/// Puts a list back that was lost or damaged.
fn guard(path: &Path, before: &[u8]) -> Result<()> {
    let was = entries(before).unwrap_or_default();
    for _ in 0..10 {
        match std::fs::read(path) {
            Ok(b) if entries(&b).is_some_and(|now| kept(&was, &now)) => return Ok(()),
            // Someone else has it open. That says nothing against the list.
            Err(e) if e.kind() != ErrorKind::NotFound => return Ok(()),
            _ => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
    smooth_core::store::write_atomic(path, before)?;
    Err(fail("the list was damaged and has been put back"))
}
/// Nothing but the one entry may be gone, and no other pin may be lost.
fn kept(was: &[Entry], now: &[Entry]) -> bool {
    let pins = |v: &[Entry]| v.iter().filter(|e| e.pin.is_some()).count();
    now.len() + 1 >= was.len() && pins(now) + 1 >= pins(was)
}

/// How many entries Windows itself finds in the list of a program: pinned and recent.
#[cfg(test)]
pub fn seen(id: &str) -> Result<(bool, [u32; 2])> {
    unsafe {
        let l = list()?;
        l.Initialize(PCWSTR(HSTRING::from(id).as_ptr()), PCWSTR::null(), PCWSTR::null()).ok()?;
        let mut has = BOOL(0);
        l.HasList(&mut has).ok()?;
        let count = |kind| -> Result<u32> {
            let mut out = std::ptr::null_mut();
            l.GetList(kind, 50, 0, &windows::Win32::UI::Shell::Common::IObjectCollection::IID, &mut out).ok()?;
            windows::Win32::UI::Shell::Common::IObjectCollection::from_raw(out).GetCount()
        };
        Ok((has.as_bool(), [count(0)?, count(1)?]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_list_is_put_back() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let dir = std::env::temp_dir().join(format!("shellite-jumps-guard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("list");
        super::super::tests::automatic(&path, &[(r"C:\a.txt", -1, 1), (r"C:\b.txt", 0, 2), (r"C:\c.txt", 1, 3)]);
        let before = std::fs::read(&path).unwrap();
        guard(&path, &before).unwrap();
        for bad in [Some(&b"rubbish"[..]), Some(&[]), None] {
            match bad {
                Some(b) => std::fs::write(&path, b).unwrap(),
                None => std::fs::remove_file(&path).unwrap(),
            }
            assert!(guard(&path, &before).is_err());
            assert!(std::fs::read(&path).unwrap() == before);
        }
        // A list that lost more than the one entry is no better.
        super::super::tests::automatic(&path, &[(r"C:\a.txt", -1, 1)]);
        assert!(guard(&path, &before).is_err());
        assert!(std::fs::read(&path).unwrap() == before);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
