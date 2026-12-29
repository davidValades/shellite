//! Machine-wide setup. Only the two fixed actions below can run elevated.
//! Embed a separate reader at build time. Never start a service from a
//! user's profile or take a path, URL, command or module from the caller.
use crate::{
    pawnio,
    thermal_service::{installed, NAME},
    util, web,
};
use std::{
    fs,
    io::{Error, Result, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use windows::{
    core::{w, Owned, HSTRING, PCWSTR},
    Win32::{
        Foundation::*,
        Storage::FileSystem::{DELETE, FILE_ATTRIBUTE_REPARSE_POINT},
        System::{Services::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
};

const FILE: &str = "shellite-temperature.exe";
const DRIVER_URL: &str = "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe";
const DRIVER_HASH: &str = "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032";
const SETUP: PCWSTR = w!("--install-temperature");
const REMOVE: PCWSTR = w!("--remove-temperature");

/// Called only on an explicit settings or uninstall action.
pub fn request(remove: bool) -> Result<()> {
    let path = HSTRING::from(std::env::current_exe()?.as_os_str());
    unsafe {
        let mut params = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(path.as_ptr()),
            lpParameters: if remove { REMOVE } else { SETUP },
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut params)?;
        let process = Owned::new(params.hProcess);
        if WaitForSingleObject(*process, INFINITE) != WAIT_OBJECT_0 {
            return Err(Error::last_os_error());
        }
        let mut code = 0;
        GetExitCodeProcess(*process, &mut code)?;
        if code != 0 {
            return Err(Error::from_raw_os_error(code as i32));
        }
    }
    Ok(())
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = fs::File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

fn driver_image() -> Result<Vec<u8>> {
    let data = web::fetch(DRIVER_URL, 16 << 20, |_| {})?;
    if util::sha256(&data) != DRIVER_HASH {
        return Err(Error::from_raw_os_error(ERROR_CRC.0 as i32));
    }
    Ok(data)
}
fn driver(dir: &Path) -> Result<()> {
    if pawnio::installed() {
        return Ok(());
    }
    let data = driver_image()?;
    let setup = dir.join("PawnIO_setup.exe");
    write_new(&setup, &data)?;
    let result = std::process::Command::new(&setup).current_dir(dir).status();
    let _ = fs::remove_file(setup);
    if !result?.success() || !pawnio::installed() {
        return Err(Error::from_raw_os_error(ERROR_INSTALL_FAILURE.0 as i32));
    }
    Ok(())
}

fn status(h: SC_HANDLE) -> Result<SERVICE_STATUS_CURRENT_STATE> {
    let mut st = SERVICE_STATUS::default();
    unsafe { QueryServiceStatus(h, &mut st)? };
    Ok(st.dwCurrentState)
}
fn wait(h: SC_HANDLE, want: SERVICE_STATUS_CURRENT_STATE) -> Result<()> {
    for _ in 0..100 {
        let state = status(h)?;
        if state == want {
            return Ok(());
        }
        if state == SERVICE_STOPPED {
            return Err(Error::from_raw_os_error(ERROR_SERVICE_NOT_ACTIVE.0 as i32));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(Error::from_raw_os_error(ERROR_TIMEOUT.0 as i32))
}
fn home() -> Result<PathBuf> {
    let root = crate::apps::known_dir(&FOLDERID_ProgramFiles).ok_or_else(|| Error::from(std::io::ErrorKind::NotFound))?;
    Ok(root.join("Shellite Temperature"))
}
fn register(dir: &Path, bytes: &[u8]) -> Result<()> {
    let image = dir.join(FILE);
    write_new(&image, bytes)?;
    driver(dir)?;
    let path = HSTRING::from(format!("\"{}\"", image.display()));
    unsafe {
        let scm = Owned::new(OpenSCManagerW(None, None, SC_MANAGER_CREATE_SERVICE)?);
        // Explicit double NUL for the required driver service (MULTI_SZ).
        let service = Owned::new(CreateServiceW(
            *scm,
            NAME,
            w!("Shellite CPU Temperature"),
            SERVICE_QUERY_STATUS | SERVICE_START | SERVICE_STOP | DELETE.0,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            &path,
            None,
            None,
            w!("PawnIO\0"),
            None,
            None,
        )?);
        let result = StartServiceW(*service, None).map_err(Error::from).and_then(|_| wait(*service, SERVICE_RUNNING));
        if result.is_err() {
            let _ = ControlService(*service, SERVICE_CONTROL_STOP, &mut SERVICE_STATUS::default());
            DeleteService(*service)?;
        }
        result
    }
}

fn cleanup(dir: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    if fs::symlink_metadata(dir)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(Error::from(std::io::ErrorKind::PermissionDenied));
    }
    for name in [FILE, "PawnIO_setup.exe"] {
        if let Err(e) = fs::remove_file(dir.join(name)) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e);
            }
        }
    }
    fs::remove_dir(dir)
}
pub fn install(bytes: &[u8]) -> Result<()> {
    if !pawnio::supported() || bytes.is_empty() {
        return Err(Error::from_raw_os_error(ERROR_NOT_SUPPORTED.0 as i32));
    }
    if installed() {
        return Err(Error::from_raw_os_error(ERROR_SERVICE_EXISTS.0 as i32));
    }
    let dir = home()?;
    // Never reuse a pre-existing, potentially redirected directory.
    fs::create_dir(&dir)?;
    let result = register(&dir, bytes);
    if result.is_err() {
        let _ = cleanup(&dir);
    }
    result
}
pub fn remove() -> Result<()> {
    let dir = home()?;
    unsafe {
        let scm = Owned::new(OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?);
        let h = Owned::new(OpenServiceW(*scm, NAME, SERVICE_QUERY_STATUS | SERVICE_STOP | DELETE.0)?);
        if status(*h)? != SERVICE_STOPPED {
            ControlService(*h, SERVICE_CONTROL_STOP, &mut SERVICE_STATUS::default())?;
            wait(*h, SERVICE_STOPPED)?;
        }
        DeleteService(*h)?;
    }
    for _ in 0..30 {
        match cleanup(&dir) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e),
        }
    }
    Err(Error::from(std::io::ErrorKind::PermissionDenied))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "fetches the pinned official installer into memory without running it"]
    fn check_pinned_driver_download() {
        let data = driver_image().unwrap();
        assert!(data.starts_with(b"MZ"));
    }
    #[test]
    fn cleanup_is_limited_to_our_files() {
        let root = std::env::temp_dir().join(format!("Shellite-reader-test-{}", windows::core::GUID::new().unwrap().to_u128()));
        fs::create_dir(&root).unwrap();
        let image = root.join(FILE);
        write_new(&image, b"initial").unwrap();
        assert!(write_new(&image, b"replacement").is_err());
        assert_eq!(fs::read(&image).unwrap(), b"initial");
        let other = root.join("other.txt");
        write_new(&other, b"keep").unwrap();
        assert!(cleanup(&root).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        assert!(!image.exists());
        fs::remove_file(other).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
