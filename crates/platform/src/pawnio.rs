// SPDX-License-Identifier: MPL-2.0
// Adapted from MiniMonitor and LibreHardwareMonitor. See ../pawnio/README.md.
//! CPU reader for the shared service and the development session helper.
//! The session helper accepts only
//! a sample pulse or shutdown; module, operation and register are fixed here.
use crate::util;
use std::fs::{File, OpenOptions};
use std::io::{self, Error, Result};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use windows::{
    core::{w, Owned, HSTRING},
    Win32::{
        Foundation::*,
        System::{Memory::*, Registry::HKEY_LOCAL_MACHINE, Threading::*, IO::DeviceIoControl},
    },
};

pub fn installed() -> bool {
    util::reg_u32(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\PawnIO", "Type") == Some(1)
}
pub fn install() -> Result<()> {
    if installed() {
        return Ok(());
    }
    let winget = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or_else(|| Error::other("LOCALAPPDATA"))?).join(r"Microsoft\WindowsApps\winget.exe");
    let status = std::process::Command::new(winget)
        .args(["install", "--id", "namazso.PawnIO", "--exact", "--source", "winget", "--interactive", "--disable-interactivity"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()?;
    if status.success() && installed() {
        Ok(())
    } else {
        Err(Error::other(format!("WinGet · namazso.PawnIO · {status}")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Chip {
    Ryzen,
    Intel,
}
#[cfg(target_arch = "x86_64")]
fn chip() -> Option<Chip> {
    use std::arch::x86_64::__cpuid;
    #[allow(unused_unsafe)]
    unsafe {
        let id = __cpuid(0);
        let vendor = [id.ebx.to_le_bytes(), id.edx.to_le_bytes(), id.ecx.to_le_bytes()].concat();
        let eax = __cpuid(1).eax;
        let family = (eax >> 8) & 15;
        match vendor.as_slice() {
            b"AuthenticAMD" if family == 15 && (23..=26).contains(&(family + ((eax >> 20) & 255))) => Some(Chip::Ryzen),
            b"GenuineIntel" if id.eax >= 6 && __cpuid(6).eax & (1 << 6) != 0 => Some(Chip::Intel),
            _ => None,
        }
    }
}
#[cfg(not(target_arch = "x86_64"))]
fn chip() -> Option<Chip> {
    None
}
pub fn supported() -> bool {
    chip().is_some()
}

pub(crate) struct Reader {
    file: File,
    chip: Chip,
    lock: Owned<HANDLE>,
}
impl Reader {
    pub(crate) fn open() -> Result<Self> {
        let chip = chip().ok_or_else(|| Error::from(io::ErrorKind::Unsupported))?;
        let blob: &[u8] = match chip {
            Chip::Ryzen => include_bytes!("../pawnio/AMDFamily17.bin"),
            Chip::Intel => include_bytes!("../pawnio/IntelMSR.bin"),
        };
        let file = OpenOptions::new().read(true).write(true).open(r"\\?\GLOBALROOT\Device\PawnIO")?;
        let mut bytes = 0;
        unsafe {
            DeviceIoControl(HANDLE(file.as_raw_handle()), 41394 << 16 | 0x821 << 2, Some(blob.as_ptr().cast()), blob.len() as u32, None, 0, Some(&mut bytes), None)?;
            let name = match chip {
                Chip::Ryzen => w!("Global\\Access_PCI"),
                Chip::Intel => w!("Global\\Access_MSR"),
            };
            let lock = Owned::new(OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE, false, name).or_else(|_| CreateMutexW(None, false, name))?);
            Ok(Self { file, chip, lock })
        }
    }
    fn read(&self, register: u32) -> Result<u32> {
        let name: &[u8] = match self.chip {
            Chip::Ryzen => b"ioctl_read_smn",
            Chip::Intel => b"ioctl_read_msr",
        };
        let mut data = [0u8; 40];
        data[..name.len()].copy_from_slice(name);
        data[32..].copy_from_slice(&u64::from(register).to_le_bytes());
        let mut value = 0u64;
        let mut bytes = 0;
        unsafe { DeviceIoControl(HANDLE(self.file.as_raw_handle()), 41394 << 16 | 0x841 << 2, Some(data.as_ptr().cast()), 40, Some((&raw mut value).cast()), 8, Some(&mut bytes), None)? };
        if bytes != 8 {
            return Err(Error::from(io::ErrorKind::InvalidData));
        }
        Ok(value as u32)
    }
    pub(crate) fn temperature(&self) -> Result<f32> {
        unsafe {
            if !matches!(WaitForSingleObject(*self.lock, 500), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                return Err(Error::from(io::ErrorKind::TimedOut));
            }
        }
        let value = match self.chip {
            Chip::Ryzen => self.read(0x59800).map(ryzen),
            Chip::Intel => self.read(0x1a2).and_then(|target| self.read(0x1b1).map(|status| intel(target, status))),
        };
        unsafe { ReleaseMutex(*self.lock)? }
        value?.ok_or_else(|| Error::from(io::ErrorKind::InvalidData))
    }
}
fn ryzen(raw: u32) -> Option<f32> {
    let shift = if raw & 0x80000 != 0 || raw & 0x30000 == 0x30000 { 49. } else { 0. };
    let t = (raw >> 21) as f32 / 8. - shift;
    (t > 0. && t < 150.).then_some(t)
}
fn intel(target: u32, status: u32) -> Option<f32> {
    let limit = ((target >> 16) & 255) as i32;
    let t = limit - ((status >> 16) & 127) as i32;
    (status & (1 << 31) != 0 && (60..=125).contains(&limit) && t > 0).then_some(t as f32)
}

// One shared 32-bit reading in millidegrees. Named objects are session local.
// The client creates them before the UAC prompt; the reader only opens them.
pub struct Client {
    _map: Owned<HANDLE>,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    ask: Owned<HANDLE>,
    reply: Owned<HANDLE>,
    stop: Owned<HANDLE>,
}
impl Client {
    fn connect(pid: u32, key: u128, create: bool) -> Result<Self> {
        let name = |suffix: &str| HSTRING::from(format!("Local\\ShelliteThermal-{pid}-{key:032x}-{suffix}"));
        unsafe {
            let event = |suffix: &str| -> Result<Owned<HANDLE>> {
                let n = name(suffix);
                Ok(Owned::new(if create { CreateEventW(None, false, false, &n)? } else { OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE, false, &n)? }))
            };
            let (ask, reply, stop) = (event("ask")?, event("reply")?, event("stop")?);
            let n = name("data");
            let map = Owned::new(if create { CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 4, &n)? } else { OpenFileMappingW(FILE_MAP_WRITE.0, false, &n)? });
            let view = MapViewOfFile(*map, FILE_MAP_WRITE, 0, 0, 4);
            if view.Value.is_null() {
                return Err(Error::last_os_error());
            }
            Ok(Self { _map: map, view, ask, reply, stop })
        }
    }
    fn value(&self) -> &AtomicI32 {
        unsafe { &*self.view.Value.cast::<AtomicI32>() }
    }
    pub fn start() -> Result<Self> {
        if !supported() || !installed() {
            return Err(Error::from(io::ErrorKind::Unsupported));
        }
        let pid = std::process::id();
        let key = windows::core::GUID::new()?.to_u128();
        let client = Self::connect(pid, key, true)?;
        let path = std::env::current_exe()?;
        if !util::run(&path.to_string_lossy(), &format!("--cpu-temperature {pid} {key}"), true) {
            return Err(Error::other("PawnIO · UAC"));
        }
        Ok(client)
    }
    pub fn sample(&self) -> Result<f32> {
        unsafe {
            SetEvent(*self.ask)?;
            if WaitForSingleObject(*self.reply, 4000) != WAIT_OBJECT_0 {
                return Err(Error::from(io::ErrorKind::TimedOut));
            }
        }
        let t = self.value().load(SeqCst);
        if t < 0 {
            return Err(Error::from_raw_os_error(t.saturating_neg()));
        }
        if !(1..150000).contains(&t) {
            return Err(Error::from(io::ErrorKind::InvalidData));
        }
        Ok(t as f32 / 1000.)
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(*self.stop);
            let _ = UnmapViewOfFile(self.view);
        }
    }
}
pub fn serve(pid: u32, key: u128) -> Result<()> {
    let parent = unsafe { Owned::new(OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?) };
    let ipc = Client::connect(pid, key, false)?;
    let reader = Reader::open();
    loop {
        let wait = unsafe { WaitForMultipleObjects(&[*parent, *ipc.stop, *ipc.ask], false, INFINITE) };
        if wait.0 != WAIT_OBJECT_0.0 + 2 {
            break;
        }
        let result = match &reader {
            Ok(r) => r.temperature(),
            Err(e) => Err(Error::from_raw_os_error(e.raw_os_error().unwrap_or(1))),
        };
        ipc.value().store(
            match &result {
                Ok(t) => (*t * 1000.) as i32,
                Err(e) => -e.raw_os_error().unwrap_or(1).max(1),
            },
            SeqCst,
        );
        unsafe { SetEvent(*ipc.reply)? }
        if result.is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_and_shifted_temperatures() {
        assert_eq!(ryzen(400 << 21), Some(50.));
        assert_eq!(ryzen(792 << 21 | 0x80000), Some(50.));
        assert_eq!(ryzen(792 << 21 | 0x30000), Some(50.));
        assert_eq!(ryzen(u32::MAX), None);
        assert_eq!(ryzen(0), None);
        assert_eq!(intel(100 << 16, 1 << 31 | 34 << 16), Some(66.));
        assert_eq!(intel(0, 1 << 31), None);
        assert_eq!(intel(100 << 16, 34 << 16), None);
    }
    #[test]
    fn sample_round_trip_and_stop_without_driver() {
        let pid = std::process::id();
        let key = windows::core::GUID::new().unwrap().to_u128();
        let c = Client::connect(pid, key, true).unwrap();
        let worker = std::thread::spawn(move || {
            let peer = Client::connect(pid, key, false).unwrap();
            unsafe {
                assert_eq!(WaitForSingleObject(*peer.ask, 2000), WAIT_OBJECT_0);
                peer.value().store(61375, SeqCst);
                SetEvent(*peer.reply).unwrap();
                assert_eq!(WaitForSingleObject(*peer.stop, 2000), WAIT_OBJECT_0)
            }
        });
        assert_eq!(c.sample().unwrap(), 61.375);
        drop(c);
        worker.join().unwrap();
    }
}
