//! Devices that are plugged in and taken out. Windows announces both, and in between this thread sleeps.
use crate::Post;
use smooth_core::usb::{self, Arrival, Disk, Drive, Plugged, Plugs};
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// All that can be taken out now.
    Drives(Vec<Drive>),
    Arrived(Vec<Arrival>),
    /// The id of the device that was to leave, and its name.
    Removed(String, String, Outcome),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It can be unplugged.
    Done,
    /// Something has a file on it open, and it stays.
    Busy,
    /// Windows refused for another reason.
    Failed,
}

pub enum Cmd {
    Remove(Drive),
    Arrived(String),
    Left(String),
    /// A disk or one of its volumes came or went.
    Disks,
}

const USB_DEVICE: GUID = GUID::from_u128(0xa5dcbf10_6530_11d2_901f_00c04fb951ed);
/// One plug makes Windows say several things, within a second or two.
const QUIET: Duration = Duration::from_millis(900);
const PATIENCE: Duration = Duration::from_secs(5);

/// Reports what can be taken out now, and every change.
pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let tell = tx.clone();
    crate::util::thread("usb", move || {
        listen(tell);
        run(&rx, &scan, &plugged, &remove, &*post);
    });
    tx
}

fn run(rx: &Receiver<Cmd>, scan: &dyn Fn() -> Vec<Drive>, plugged: &dyn Fn(String) -> Option<Plugged>, remove: &dyn Fn(&str) -> Outcome, post: &dyn Fn(Event)) {
    let mut plugs = Plugs::default();
    let mut last = scan();
    plugs.arrived(&last, vec![], Instant::now());
    if !last.is_empty() {
        post(Event::Drives(last.clone()));
    }
    while let Ok(first) = rx.recv() {
        let (mut new, mut removed) = (vec![], None);
        let begun = Instant::now();
        let mut next = Some(first);
        loop {
            match next.take() {
                Some(Cmd::Remove(d)) => {
                    // The list may be older than the device.
                    let outcome = if last.contains(&d) { remove(&d.id) } else { Outcome::Failed };
                    removed = Some(Event::Removed(d.id, d.name, outcome));
                    break;
                }
                Some(Cmd::Arrived(id)) => new.push(id),
                Some(Cmd::Left(id)) => {
                    new.retain(|n| *n != id);
                    plugs.left(id, Instant::now());
                }
                Some(Cmd::Disks) | None => {}
            }
            if begun.elapsed() > PATIENCE {
                break;
            }
            match rx.recv_timeout(QUIET) {
                Ok(c) => next = Some(c),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let now = scan();
        let arrived = plugs.arrived(&now, new.into_iter().filter_map(plugged).collect(), Instant::now());
        if now != last {
            last.clone_from(&now);
            post(Event::Drives(now));
        }
        if !arrived.is_empty() {
            post(Event::Arrived(arrived));
        }
        if let Some(e) = removed {
            post(e);
        }
    }
}

/// Windows calls back on a thread of its own, for as long as this program runs.
fn listen(tx: Sender<Cmd>) {
    let to: &'static Sender<Cmd> = Box::leak(Box::new(tx));
    for class in [USB_DEVICE, GUID_DEVINTERFACE_DISK, GUID_DEVINTERFACE_VOLUME] {
        let mut f = CM_NOTIFY_FILTER { cbSize: size_of::<CM_NOTIFY_FILTER>() as u32, FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, ..Default::default() };
        f.u.DeviceInterface = CM_NOTIFY_FILTER_0_0 { ClassGuid: class };
        let mut h = HCMNOTIFICATION::default();
        unsafe { CM_Register_Notification(&f, Some((&raw const *to).cast()), Some(changed), &mut h) };
    }
}
unsafe extern "system" fn changed(_: HCMNOTIFICATION, to: *const c_void, action: CM_NOTIFY_ACTION, data: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
    let to = unsafe { &*to.cast::<Sender<Cmd>>() };
    let came = action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL;
    if came || action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL {
        let device = unsafe { &raw const (*data).u.DeviceInterface };
        let cmd = if unsafe { (*device).ClassGuid } != USB_DEVICE {
            Some(Cmd::Disks)
        } else {
            let link = unsafe { PCWSTR((&raw const (*device).SymbolicLink).cast()).to_string() };
            link.ok().and_then(|l| usb::device_of(&l)).map(if came { Cmd::Arrived } else { Cmd::Left })
        };
        if let Some(c) = cmd {
            let _ = to.send(c);
        }
    }
    ERROR_SUCCESS.0
}

fn node(id: &str) -> Option<u32> {
    let mut n = 0;
    (unsafe { CM_Locate_DevNodeW(&mut n, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS).then_some(n)
}
fn id(node: u32) -> Option<String> {
    let mut b = [0u16; 201];
    (unsafe { CM_Get_Device_IDW(node, &mut b, 0) } == CR_SUCCESS).then(|| crate::util::text(&b))
}
fn property(node: u32, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let (mut kind, mut b, mut n) = (DEVPROPTYPE::default(), [0u8; 1024], 1024u32);
    (unsafe { CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(b.as_mut_ptr()), &mut n, 0) } == CR_SUCCESS).then(|| b[..n as usize].to_vec())
}
fn text(node: u32, key: &DEVPROPKEY) -> Option<String> {
    let b = property(node, key)?;
    let wide: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    Some(crate::util::text(&wide)).filter(|t| !t.trim().is_empty())
}
fn plugged(id: String) -> Option<Plugged> {
    let n = node(&id)?;
    // What the device calls itself says more than what its driver is for.
    let name = [DEVPKEY_Device_FriendlyName, DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_DeviceDesc].iter().find_map(|k| text(n, k))?;
    let storage = text(n, &DEVPKEY_Device_Service).is_some_and(|s| ["USBSTOR", "UASPStor"].iter().any(|d| s.eq_ignore_ascii_case(d)));
    Some(Plugged { id, name: name.trim().into(), storage })
}

/// The device that would leave with this one: the nearest above it that says it can.
fn leaves(mut n: u32) -> Option<u32> {
    for _ in 0..16 {
        let caps = property(n, &DEVPKEY_Device_Capabilities).and_then(|b| b.try_into().ok()).map_or(0, u32::from_le_bytes);
        if caps & CM_DEVCAP_REMOVABLE.0 != 0 && id(n).is_some_and(|i| usb::has_plug(&i)) {
            return Some(n);
        }
        let mut up = 0;
        if unsafe { CM_Get_Parent(&mut up, n, 0) } != CR_SUCCESS {
            return None;
        }
        n = up;
    }
    None
}

/// The number of the disk behind a path. It is opened without any rights, so nothing is held or read. `None` also when
/// it is a slot with no card in it.
fn number(path: &str) -> Option<u32> {
    unsafe {
        let h = Owned::new(CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?);
        let (mut d, mut n) = (STORAGE_DEVICE_NUMBER::default(), 0);
        DeviceIoControl(*h, IOCTL_STORAGE_GET_DEVICE_NUMBER, None, 0, Some((&raw mut d).cast()), size_of_val(&d) as u32, Some(&mut n), None).ok()?;
        DeviceIoControl(*h, IOCTL_STORAGE_CHECK_VERIFY2, None, 0, None, 0, Some(&mut n), None).ok()?;
        Some(d.DeviceNumber)
    }
}

/// Reads only what Windows knows about its devices.
pub fn scan() -> Vec<Drive> {
    let mut disks = vec![];
    for link in links(&GUID_DEVINTERFACE_DISK) {
        let Some(n) = usb::device_of(&link).and_then(|i| node(&i)) else { continue };
        let Some(device) = leaves(n) else { continue };
        let (Some(number), Some(device)) = (number(&link), id(device)) else { continue };
        disks.push(Disk { number, device, name: text(n, &DEVPKEY_Device_FriendlyName).or_else(|| text(n, &DEVPKEY_Device_DeviceDesc)).unwrap_or_else(|| "USB".into()) });
    }
    if disks.is_empty() {
        return vec![];
    }
    let there = unsafe { GetLogicalDrives() };
    // Network drives and optical ones have no disk, and asking could take long.
    let local = |l: &char| matches!(unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) }, 2 | 3);
    let volumes: Vec<_> = (0..26u8).filter(|i| there & 1 << i != 0).map(|i| (b'A' + i) as char).filter(local).filter_map(|l| Some((l, number(&format!(r"\\.\{l}:"))?))).collect();
    let system = std::env::var("SystemDrive").ok().and_then(|s| s.chars().next()).unwrap_or('C').to_ascii_uppercase();
    usb::drives(&disks, &volumes, system)
}
fn links(class: &GUID) -> Vec<String> {
    unsafe {
        let mut n = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut n, class, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS || n == 0 {
            return vec![];
        }
        // One may come in between.
        let mut b = vec![0u16; n as usize + 512];
        if CM_Get_Device_Interface_ListW(class, PCWSTR::null(), &mut b, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return vec![];
        }
        b.split(|c| *c == 0).take_while(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    }
}

/// Ask Windows to let go of the device. It asks every program that has something open there, and one that objects is right.
fn remove(id: &str) -> Outcome {
    let Some(n) = node(id) else { return Outcome::Failed };
    let (mut why, mut who) = (PNP_VETO_TYPE::default(), [0u16; 260]);
    // With room for the answer Windows shows nothing by itself.
    let r = unsafe { CM_Request_Device_EjectW(n, Some(&mut why), Some(&mut who), 0) };
    outcome(r, why)
}
// The names are those of Windows.
#[allow(non_upper_case_globals)]
fn outcome(r: CONFIGRET, why: PNP_VETO_TYPE) -> Outcome {
    match (r, why) {
        // Without a reason it left; an old driver only says so here.
        (CR_SUCCESS, PNP_VetoTypeUnknown | PNP_VetoAlreadyRemoved) => Outcome::Done,
        (CR_REMOVE_VETOED, PNP_VetoAlreadyRemoved) => Outcome::Done,
        (CR_REMOVE_VETOED | CR_SUCCESS, PNP_VetoOutstandingOpen | PNP_VetoPendingClose | PNP_VetoWindowsApp | PNP_VetoWindowsService | PNP_VetoDevice | PNP_VetoDriver | PNP_VetoTypeUnknown) => {
            Outcome::Busy
        }
        _ => Outcome::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn a_veto_is_never_success() {
        assert_eq!(outcome(CR_SUCCESS, PNP_VetoTypeUnknown), Outcome::Done);
        assert_eq!(outcome(CR_REMOVE_VETOED, PNP_VetoAlreadyRemoved), Outcome::Done);
        assert_eq!(outcome(CR_REMOVE_VETOED, PNP_VetoOutstandingOpen), Outcome::Busy);
        assert_eq!(outcome(CR_REMOVE_VETOED, PNP_VetoTypeUnknown), Outcome::Busy);
        assert_eq!(outcome(CR_SUCCESS, PNP_VetoOutstandingOpen), Outcome::Busy);
        assert_eq!(outcome(CR_REMOVE_VETOED, PNP_VetoInsufficientRights), Outcome::Failed);
        assert_eq!(outcome(CR_NO_SUCH_DEVNODE, PNP_VetoTypeUnknown), Outcome::Failed);
    }

    /// Nothing here touches a device: what Windows would answer is made up.
    #[test]
    fn from_the_plug_to_the_removal() {
        let stick = Drive { id: r"USB\VID_1\A".into(), name: "Stick".into(), letters: vec!['E'] };
        let there = Cell::new(false);
        let (scans, busy, asked, told) = (Cell::new(0), Cell::new(true), RefCell::new(vec![]), RefCell::new(vec![]));
        let (tx, rx) = channel();
        let scan = || {
            scans.set(scans.get() + 1);
            if there.get() {
                vec![stick.clone()]
            } else {
                vec![]
            }
        };
        let plugged = |id: String| Some(Plugged { storage: id == stick.id, name: "Mouse".into(), id });
        let remove = |id: &str| {
            asked.borrow_mut().push(id.to_string());
            if busy.get() {
                return Outcome::Busy;
            }
            there.set(false);
            Outcome::Done
        };
        // What comes next depends on what was told, as with somebody at the screen.
        let next = RefCell::new(Some(tx));
        let post = |e: Event| {
            let mut told = told.borrow_mut();
            told.push(e.clone());
            let mut to = next.borrow_mut();
            match e {
                Event::Arrived(_) => drop(to.as_ref().unwrap().send(Cmd::Remove(stick.clone()))),
                Event::Removed(.., Outcome::Busy) => {
                    busy.set(false);
                    let _ = to.as_ref().unwrap().send(Cmd::Remove(stick.clone()));
                }
                Event::Removed(.., Outcome::Done) => drop(to.as_ref().unwrap().send(Cmd::Remove(stick.clone()))),
                Event::Removed(.., Outcome::Failed) => *to = None,
                Event::Drives(_) => {}
            }
        };
        for c in [Cmd::Arrived(stick.id.clone()), Cmd::Disks, Cmd::Arrived(r"USB\VID_2\M".into()), Cmd::Disks] {
            next.borrow().as_ref().unwrap().send(c).unwrap();
        }
        // It is plugged in after the first look.
        let first = Cell::new(true);
        let scan = || {
            if first.replace(false) {
                scan()
            } else {
                if asked.borrow().is_empty() {
                    there.set(true)
                };
                scan()
            }
        };
        run(&rx, &scan, &plugged, &remove, &post);
        let removed = |o| Event::Removed(stick.id.clone(), "Stick".into(), o);
        let arrived = vec![Arrival { name: "Stick".into(), places: "E:".into(), drive: true }, Arrival { name: "Mouse".into(), places: String::new(), drive: false }];
        assert_eq!(*told.borrow(), [Event::Drives(vec![stick.clone()]), Event::Arrived(arrived), removed(Outcome::Busy), Event::Drives(vec![]), removed(Outcome::Done), removed(Outcome::Failed)]);
        assert_eq!(asked.borrow().len(), 2, "one that is gone is not asked again");
        assert_eq!(scans.get(), 5, "one look at the start and one for each burst");
    }
}
