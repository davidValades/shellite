//! Optional, machine-wide read-only CPU thermometer. The only client input is
//! a pulse. No addresses, commands, executable paths or driver handles cross IPC.
use crate::pawnio;
use std::{
    io::{Error, Result},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use windows::{
    core::{w, Owned, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::*,
        Security::{Authorization::*, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES},
        System::{Memory::*, Services::*, SystemInformation::GetTickCount64, Threading::*},
    },
};

pub const NAME: PCWSTR = w!("ShelliteTemperature");
const PREFIX: &str = r"Global\Shellite.Temperature.v1";
pub fn installed() -> bool {
    crate::util::reg_u32(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\ShelliteTemperature", "Type") == Some(SERVICE_WIN32_OWN_PROCESS.0)
}

struct Descriptor(PSECURITY_DESCRIPTOR);
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0 .0)));
        }
    }
}
impl Descriptor {
    fn new(sddl: PCWSTR) -> Result<Self> {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, SDDL_REVISION_1, &mut sd, None)?;
        }
        Ok(Self(sd))
    }
    fn attrs(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: self.0 .0, ..Default::default() }
    }
}

struct Channel {
    _mapping: Owned<HANDLE>,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    ask: Owned<HANDLE>,
    reply: Owned<HANDLE>,
}
impl Drop for Channel {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.view);
        }
    }
}
fn fresh(h: HANDLE) -> Result<Owned<HANDLE>> {
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let h = unsafe { Owned::new(h) };
    if exists {
        return Err(Error::from_raw_os_error(ERROR_ALREADY_EXISTS.0 as i32));
    }
    Ok(h)
}
impl Channel {
    fn open(prefix: &str, server: bool) -> Result<Self> {
        let name = |suffix: &str| HSTRING::from(format!("{prefix}.{suffix}"));
        unsafe {
            let (map, ask, reply, access) = if server {
                // Interactive logons can read the sample, signal a request, and wait
                // for the reply. Never reuse objects created by another process.
                let read = Descriptor::new(w!("D:P(A;;GA;;;SY)(A;;0x4;;;IU)"))?;
                let signal = Descriptor::new(w!("D:P(A;;GA;;;SY)(A;;0x2;;;IU)"))?;
                let wait = Descriptor::new(w!("D:P(A;;GA;;;SY)(A;;0x100000;;;IU)"))?;
                let map = fresh(CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&read.attrs()), PAGE_READWRITE, 0, 8, &name("data"))?)?;
                let ask = fresh(CreateEventW(Some(&signal.attrs()), false, false, &name("request"))?)?;
                let reply = fresh(CreateEventW(Some(&wait.attrs()), false, false, &name("reply"))?)?;
                (map, ask, reply, FILE_MAP_WRITE)
            } else {
                let map = Owned::new(OpenFileMappingW(FILE_MAP_READ.0, false, &name("data"))?);
                let ask = Owned::new(OpenEventW(EVENT_MODIFY_STATE, false, &name("request"))?);
                let reply = Owned::new(OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &name("reply"))?);
                (map, ask, reply, FILE_MAP_READ)
            };
            let view = MapViewOfFile(*map, access, 0, 0, 8);
            if view.Value.is_null() {
                return Err(Error::last_os_error());
            }
            Ok(Self { _mapping: map, view, ask, reply })
        }
    }
    fn word(&self) -> &AtomicU64 {
        unsafe { &*self.view.Value.cast::<AtomicU64>() }
    }
    fn publish(&self, t: Option<f32>) -> Result<()> {
        let raw = t.map_or(0, |t| (t * 1000.) as u32);
        let at = unsafe { GetTickCount64() } as u32;
        self.word().store(((at as u64) << 32) | raw as u64, Ordering::Release);
        unsafe { SetEvent(*self.reply)? }
        Ok(())
    }
    fn request(&self) -> Option<f32> {
        let latest = || decode(self.word().load(Ordering::Acquire), unsafe { GetTickCount64() } as u32);
        if let Some(t) = latest() {
            return Some(t);
        }
        unsafe {
            SetEvent(*self.ask).ok()?;
            // A previous response may have been left signalled by another session.
            let started = Instant::now();
            loop {
                let left = Duration::from_millis(1200).saturating_sub(started.elapsed());
                if left.is_zero() {
                    return None;
                }
                // The auto-reset event wakes one waiter. Other simultaneous
                // clients can still use the same sample before it expires.
                let result = WaitForSingleObject(*self.reply, left.as_millis().clamp(1, 100) as u32);
                let value = latest();
                if value.is_some() || result == WAIT_FAILED {
                    return value;
                }
            }
        }
    }
}
fn decode(word: u64, now: u32) -> Option<f32> {
    let raw = word as u32;
    (now.wrapping_sub((word >> 32) as u32) <= 750 && (1..150000).contains(&raw)).then_some(raw as f32 / 1000.)
}
pub fn sample() -> Option<f32> {
    Channel::open(PREFIX, false).ok()?.request()
}

unsafe extern "system" fn control(code: u32, _: u32, _: *mut std::ffi::c_void, ctx: *mut std::ffi::c_void) -> u32 {
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            let _ = unsafe { SetEvent(HANDLE(ctx)) };
            0
        }
        SERVICE_CONTROL_INTERROGATE => 0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}
fn report(h: SERVICE_STATUS_HANDLE, state: SERVICE_STATUS_CURRENT_STATE, error: u32) -> Result<()> {
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 },
        dwWin32ExitCode: error,
        dwWaitHint: if state == SERVICE_START_PENDING { 10000 } else { 0 },
        ..Default::default()
    };
    unsafe { SetServiceStatus(h, &status)? }
    Ok(())
}
fn listen(h: SERVICE_STATUS_HANDLE, stop: HANDLE) -> Result<()> {
    report(h, SERVICE_START_PENDING, 0)?;
    let channel = Channel::open(PREFIX, true)?;
    let reader = pawnio::Reader::open()?;
    reader.temperature()?;
    report(h, SERVICE_RUNNING, 0)?;
    let mut last = Instant::now();
    loop {
        let wake = unsafe { WaitForMultipleObjects(&[stop, *channel.ask], false, INFINITE) };
        if wake == WAIT_OBJECT_0 {
            return Ok(());
        }
        if wake.0 != WAIT_OBJECT_0.0 + 1 {
            return Err(Error::last_os_error());
        }
        // Coalesce simultaneous requests from multiple signed-in users.
        let delay = Duration::from_millis(500).saturating_sub(last.elapsed());
        if !delay.is_zero() && unsafe { WaitForSingleObject(stop, delay.as_millis() as u32) } == WAIT_OBJECT_0 {
            return Ok(());
        }
        channel.publish(reader.temperature().ok())?;
        last = Instant::now();
    }
}
unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    unsafe {
        let Ok(stop) = CreateEventW(None, true, false, None) else { return };
        let stop = Owned::new(stop);
        let Ok(h) = RegisterServiceCtrlHandlerExW(NAME, Some(control), Some(stop.0)) else { return };
        let result = listen(h, *stop);
        let code = result.err().map_or(0, |e| e.raw_os_error().unwrap_or(1) as u32);
        let _ = report(h, SERVICE_STOPPED, code);
    }
}
pub fn dispatch() -> Result<()> {
    let table = [SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(NAME.0.cast_mut()), lpServiceProc: Some(service_main) }, SERVICE_TABLE_ENTRYW::default()];
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr())? }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_or_expired_samples_are_hidden() {
        assert_eq!(decode(0, 0), None);
        assert_eq!(decode(64125, 750), Some(64.125));
        assert_eq!(decode(64125, 751), None);
        assert_eq!(decode(150000, 0), None);
        assert_eq!(decode((u64::from(u32::MAX) << 32) | 52000, 123), Some(52.));
    }
    #[test]
    fn local_reader_has_no_write_access_and_server_rejects_collisions() {
        let prefix = format!("Local\\ShelliteThermalTest-{}", std::process::id());
        let server = Channel::open(&prefix, true).unwrap();
        assert!(Channel::open(&prefix, true).is_err());
        // Session zero runs services, without the interactive SID needed by the client.
        let mut session = 0;
        unsafe { windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(std::process::id(), &mut session).unwrap() };
        if session == 0 {
            return;
        }
        let name = HSTRING::from(format!("{prefix}.data"));
        let write = unsafe { OpenFileMappingW(FILE_MAP_WRITE.0, false, &name) };
        if let Ok(h) = write {
            unsafe {
                let _ = CloseHandle(h);
            }
            panic!("unexpected write access")
        }
        let clients = [0, 1].map(|_| {
            let prefix = prefix.clone();
            let client = std::thread::spawn(move || Channel::open(&prefix, false).unwrap().request());
            assert_eq!(unsafe { WaitForSingleObject(*server.ask, 2000) }, WAIT_OBJECT_0);
            client
        });
        server.publish(Some(53.5)).unwrap();
        for client in clients {
            assert_eq!(client.join().unwrap(), Some(53.5));
        }
    }
}
