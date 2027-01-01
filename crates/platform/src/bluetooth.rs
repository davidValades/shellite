//! Finding, pairing, connecting and removing Bluetooth devices. `net` has the radio and the list of paired ones.
use crate::util::{take, thread};
use crate::Post;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToGUID;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, STGM_READ};

/// Looking for devices costs battery on both sides, so it ends by itself.
const LOOK: Duration = Duration::from_secs(60);
/// How long the user has to compare or type a number.
const ANSWER: Duration = Duration::from_secs(45);

/// A device nearby that is not paired yet.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Found {
    pub id: String,
    pub name: String,
    /// Bluetooth Low Energy.
    pub low: bool,
}
/// Each device once. Many can be reached in two ways under the same name; sound only comes over the classic one.
fn merged(all: impl IntoIterator<Item = Found>) -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    for f in all.into_iter().filter(|f| !f.name.trim().is_empty()) {
        match out.iter_mut().find(|o| o.name == f.name && o.low != f.low) {
            Some(o) if o.low => *o = f,
            Some(_) => {}
            None => out.push(f),
        }
    }
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

enum Seen {
    New(DeviceInformation, bool),
    Changed(DeviceInformationUpdate),
    Gone(HSTRING),
    Stop,
}
/// A search for new devices. It ends when this is dropped.
pub struct Search(Sender<Seen>);
impl Drop for Search {
    fn drop(&mut self) {
        let _ = self.0.send(Seen::Stop);
    }
}
impl Search {
    /// Reports the devices so far, and whether the search goes on.
    pub fn start(post: Post<(Vec<Found>, bool)>) -> Search {
        let (tx, rx) = channel();
        let own = tx.clone();
        thread("find bluetooth", move || {
            let classic = BluetoothDevice::GetDeviceSelectorFromPairingState(false).and_then(|s| watcher(&s, false, &own));
            let low = BluetoothLEDevice::GetDeviceSelectorFromPairingState(false).and_then(|s| watcher(&s, true, &own));
            let watchers: Vec<DeviceWatcher> = [classic, low].into_iter().flatten().collect();
            drop(own);
            if !watchers.is_empty() {
                collect(&rx, &post);
            }
            for w in &watchers {
                let _ = w.Stop();
            }
        });
        Search(tx)
    }
}
fn watcher(selector: &HSTRING, low: bool, tx: &Sender<Seen>) -> Result<DeviceWatcher> {
    let none: windows_collections::IIterable<HSTRING> = Vec::<HSTRING>::new().into();
    let w = DeviceInformation::CreateWatcherAqsFilterAndAdditionalProperties(selector, &none)?;
    let t = tx.clone();
    w.Added(&TypedEventHandler::new(move |_, d: Ref<DeviceInformation>| {
        let _ = t.send(Seen::New(d.ok()?.clone(), low));
        Ok(())
    }))?;
    let t = tx.clone();
    w.Updated(&TypedEventHandler::new(move |_, d: Ref<DeviceInformationUpdate>| {
        let _ = t.send(Seen::Changed(d.ok()?.clone()));
        Ok(())
    }))?;
    let t = tx.clone();
    w.Removed(&TypedEventHandler::new(move |_, d: Ref<DeviceInformationUpdate>| {
        let _ = t.send(Seen::Gone(d.ok()?.Id()?));
        Ok(())
    }))?;
    w.Start()?;
    Ok(w)
}
fn collect(rx: &Receiver<Seen>, post: &Post<(Vec<Found>, bool)>) {
    let end = Instant::now() + LOOK;
    let mut all: Vec<(DeviceInformation, bool)> = vec![];
    let mut last = vec![];
    while let Ok(s) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        match s {
            Seen::New(d, low) => all.push((d, low)),
            // A name may come after the device.
            Seen::Changed(u) => {
                let id = u.Id().unwrap_or_default();
                if let Some((d, _)) = all.iter().find(|(d, _)| d.Id().is_ok_and(|i| i == id)) {
                    let _ = d.Update(&u);
                }
            }
            Seen::Gone(id) => all.retain(|(d, _)| d.Id().is_ok_and(|i| i != id)),
            Seen::Stop => return,
        }
        let now = merged(all.iter().filter_map(|(d, low)| Some(Found { id: d.Id().ok()?.to_string(), name: d.Name().ok()?.to_string(), low: *low })));
        if now != last {
            last.clone_from(&now);
            post((now, true));
        }
    }
    post((last, false));
}

/// What the user has to do while a device is being paired.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Type this number on the device.
    Show(String),
    /// Say whether the device shows this number too.
    Match(String),
    /// Type the number the device shows or comes with.
    Enter,
    Done(bool),
}
/// The answer to `Match` and `Enter`. Dropping the sender refuses.
pub type Reply = Sender<Option<String>>;

/// What to tell Windows when it asks: `None` refuses, a text is the number.
fn answer(kind: DevicePairingKinds, pin: String, tell: impl Fn(Step), reply: &Receiver<Option<String>>) -> Option<String> {
    match kind {
        DevicePairingKinds::ConfirmOnly => Some(String::new()),
        DevicePairingKinds::DisplayPin => {
            tell(Step::Show(pin));
            Some(String::new())
        }
        DevicePairingKinds::ConfirmPinMatch => {
            tell(Step::Match(pin));
            reply.recv_timeout(ANSWER).ok()?.map(|_| String::new())
        }
        DevicePairingKinds::ProvidePin => {
            tell(Step::Enter);
            reply.recv_timeout(ANSWER).ok()?.filter(|p| !p.is_empty())
        }
        _ => None,
    }
}
fn device(id: &str) -> Result<DeviceInformation> {
    let none: windows_collections::IIterable<HSTRING> = Vec::<HSTRING>::new().into();
    DeviceInformation::CreateFromIdAsyncWithKindAndAdditionalProperties(&id.into(), &none, DeviceInformationKind::AssociationEndpoint)?.join()
}
/// Pair with a device that `Search` found. The user has chosen it, so only numbers need another answer.
pub fn pair(id: String, post: Post<Step>) -> Reply {
    let (tx, rx) = channel();
    thread("pair bluetooth", move || {
        let run = || -> Result<bool> {
            let custom = device(&id)?.Pairing()?.Custom()?;
            let (rx, tell) = (Mutex::new(rx), post.clone());
            let token = custom.PairingRequested(&TypedEventHandler::new(move |_, a: Ref<DevicePairingRequestedEventArgs>| {
                let a = a.ok()?;
                // Windows gives up on its own when nobody accepts.
                match answer(a.PairingKind()?, a.Pin()?.to_string(), |s| tell(s), &rx.lock().unwrap()) {
                    Some(pin) if pin.is_empty() => a.Accept(),
                    Some(pin) => a.AcceptWithPin(&pin.into()),
                    None => Ok(()),
                }
            }))?;
            let kinds = DevicePairingKinds::ConfirmOnly | DevicePairingKinds::DisplayPin | DevicePairingKinds::ProvidePin | DevicePairingKinds::ConfirmPinMatch;
            let done = custom.PairAsync(kinds)?.join()?.Status()?;
            custom.RemovePairingRequested(token)?;
            Ok(matches!(done, DevicePairingResultStatus::Paired | DevicePairingResultStatus::AlreadyPaired))
        };
        post(Step::Done(run().unwrap_or(false)));
    });
    tx
}
/// Remove a device, in all the ways it is known.
pub fn unpair(ids: &[String]) -> bool {
    let one = |id: &String| -> Result<bool> {
        let s = device(id)?.Pairing()?.UnpairAsync()?.join()?.Status()?;
        Ok(matches!(s, DeviceUnpairingResultStatus::Unpaired | DeviceUnpairingResultStatus::AlreadyUnpaired))
    };
    // Every one of them, also after one that failed.
    let done: Vec<bool> = ids.iter().map(|i| one(i).unwrap_or(false)).collect();
    !done.is_empty() && !done.contains(&false)
}

/// The sound devices of Windows with the device each one belongs to, also those that are away.
fn endpoints() -> Result<Vec<(IMMDevice, GUID)>> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let all = e.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
        let key = PROPERTYKEY { fmtid: DEVPKEY_Device_ContainerId.fmtid, pid: DEVPKEY_Device_ContainerId.pid };
        let mut out = vec![];
        for i in 0..all.GetCount()? {
            let d = all.Item(i)?;
            let id = d.OpenPropertyStore(STGM_READ).and_then(|p| p.GetValue(&key)).and_then(|v| PropVariantToGUID(&v));
            if let Ok(id) = id {
                out.push((d, id));
            }
        }
        Ok(out)
    }
}
/// The devices that carry sound. Only those can be connected and disconnected through an interface Windows documents.
pub fn with_sound() -> Vec<GUID> {
    endpoints().unwrap_or_default().into_iter().map(|e| e.1).collect()
}
/// Ask the sound driver of a device to connect it or let go of it. `true` means it is trying.
pub fn connect(container: GUID, on: bool) -> bool {
    let one = |d: &IMMDevice| -> Result<()> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let filter = take(d.Activate::<IDeviceTopology>(CLSCTX_ALL, None)?.GetConnector(0)?.GetDeviceIdConnectedTo()?);
            let control: IKsControl = e.GetDevice(&HSTRING::from(filter))?.Activate(CLSCTX_ALL, None)?;
            let id = if on { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
            let mut p = KSIDENTIFIER::default();
            p.Anonymous.Anonymous = KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: id.0 as u32, Flags: KSPROPERTY_TYPE_GET };
            let mut n = 0;
            control.KsProperty(&p, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut n)
        }
    };
    // Music and calls are devices of their own. One of them is enough to call it a success.
    let done: Vec<bool> = endpoints().unwrap_or_default().iter().filter(|e| e.1 == container).map(|e| one(&e.0).is_ok()).collect();
    done.contains(&true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_device_is_listed_once_and_by_the_way_that_carries_sound() {
        let f = |id: &str, name: &str, low| Found { id: id.into(), name: name.into(), low };
        let v = merged([f("1", "Headphones", true), f("2", "", true), f("3", "Headphones", false), f("4", "a mouse", true), f("5", "Mouse", true), f("6", "Mouse", true)]);
        // Two of the same make are two devices.
        assert_eq!(v.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["4", "3", "5", "6"]);
    }
    #[test]
    fn nothing_is_paired_without_the_answer_it_needs() {
        let run = |kind, reply: Option<Option<&str>>| {
            let (tx, rx) = channel();
            if let Some(r) = reply {
                tx.send(r.map(String::from)).unwrap();
            }
            drop(tx);
            let told = RefCell::new(vec![]);
            let a = answer(kind, "123456".into(), |s| told.borrow_mut().push(s), &rx);
            (a, told.into_inner())
        };
        let yes = Some(String::new());
        assert_eq!(run(DevicePairingKinds::ConfirmOnly, None), (yes.clone(), vec![]));
        assert_eq!(run(DevicePairingKinds::DisplayPin, None), (yes.clone(), vec![Step::Show("123456".into())]));
        let same = vec![Step::Match("123456".into())];
        assert_eq!(run(DevicePairingKinds::ConfirmPinMatch, Some(Some(""))), (yes, same.clone()));
        assert_eq!(run(DevicePairingKinds::ConfirmPinMatch, Some(None)), (None, same.clone()));
        // The page was closed.
        assert_eq!(run(DevicePairingKinds::ConfirmPinMatch, None), (None, same));
        assert_eq!(run(DevicePairingKinds::ProvidePin, Some(Some("0000"))), (Some("0000".into()), vec![Step::Enter]));
        assert_eq!(run(DevicePairingKinds::ProvidePin, Some(Some(""))), (None, vec![Step::Enter]));
        assert_eq!(run(DevicePairingKinds::ProvidePasswordCredential, Some(Some("x"))), (None, vec![]));
    }
}
