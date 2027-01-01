//! Connection, Wi-Fi networks, Bluetooth.
use crate::Post;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Devices::Bluetooth::*;
use windows::Devices::Enumeration::*;
use windows::Devices::Radios::*;
use windows::Networking::Connectivity::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS};
use windows::Win32::System::Com::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Wifi {
    pub ssid: String,
    /// 0–100.
    pub signal: u32,
    pub secure: bool,
    pub known: bool,
    pub connected: bool,
    /// What Windows calls it; not always the name of the network.
    pub profile: String,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Bluetooth {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    /// What Windows calls it: one name for each way to reach it.
    pub ids: Vec<String>,
    /// Shared by everything that is part of the same device.
    pub container: Option<GUID>,
    /// It can be connected and disconnected from here.
    pub sound: bool,
}
/// A network this computer has joined for the first time.
#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    pub name: String,
    /// Windows hides this computer from the others there.
    pub public: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Net {
    pub online: bool,
    /// Name of the connection; the network's name on Wi-Fi.
    pub name: String,
    pub wireless: bool,
    /// 0–4.
    pub bars: u8,
    /// `None`: this computer has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub networks: Vec<Wifi>,
    pub scanning: bool,
    /// Windows wants the location permission before it lists networks.
    pub blocked: bool,
    /// The network that could not be joined last time.
    pub failed: Option<String>,
    pub devices: Vec<Bluetooth>,
    /// The last new network. Only without Explorer, which has its own way to tell.
    pub joined: Option<Joined>,
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    /// Look around for Wi-Fi networks.
    Scan,
    Scanned(Instant),
    /// List paired Bluetooth devices.
    Devices,
    WifiPower(bool),
    BluetoothPower(bool),
    Connect(String, Option<String>),
    /// See whether joining this network has worked; so many looks are left, and whether to forget on failure.
    Check(String, u8, bool),
    Disconnect,
}

fn radio(kind: RadioKind) -> Option<Radio> {
    Radio::GetRadiosAsync().ok()?.join().ok()?.into_iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}
fn power(kind: RadioKind, on: bool) {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    if let Some(r) = radio(kind) {
        let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|a| a.join());
    }
}

fn status(n: &mut Net) {
    (n.online, n.name, n.wireless, n.bars) = (false, String::new(), false, 0);
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return };
    n.online = p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    n.wireless = p.IsWlanConnectionProfile().unwrap_or(false);
    n.name = p.ProfileName().map(|s| s.to_string()).unwrap_or_default();
    n.bars = p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(4).min(4);
}

/// The number of the network that leads to the internet.
fn network_id() -> Option<GUID> {
    NetworkInformation::GetInternetConnectionProfile().ok()?.NetworkAdapter().ok()?.NetworkItem().ok()?.NetworkId().ok()
}
/// What Windows knows about a network: when it was created and joined last, and whether it is a public one.
fn about(id: GUID) -> Result<((u64, u64), bool)> {
    unsafe {
        let all: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
        let n = all.GetNetwork(id)?;
        let mut t = [0u32; 4];
        let [a, b, c, d] = &mut t;
        n.GetTimeCreatedAndConnected(a, b, c, d)?;
        let whole = |low: u32, high: u32| u64::from(high) << 32 | u64::from(low);
        Ok(((whole(t[0], t[1]), whole(t[2], t[3])), n.GetCategory()? == NLM_NETWORK_CATEGORY_PUBLIC))
    }
}

/// A connection as the network itself sees it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Adapter {
    pub name: String,
    /// The device behind it.
    pub device: String,
    /// Bits per second, or 0 when it is not known.
    pub speed: u64,
    pub addresses: Vec<IpAddr>,
    pub gateways: Vec<IpAddr>,
    pub dns: Vec<IpAddr>,
    pub mac: String,
}
/// A Wi-Fi network Windows remembers.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Saved {
    pub name: String,
    /// It comes from an organisation and cannot be removed.
    pub fixed: bool,
}

unsafe fn ip(a: &SOCKET_ADDRESS) -> Option<IpAddr> {
    unsafe {
        let s = a.lpSockaddr.as_ref()?;
        match s.sa_family {
            AF_INET if a.iSockaddrLength as usize >= size_of::<SOCKADDR_IN>() => Some(Ipv4Addr::from((*a.lpSockaddr.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr.to_ne_bytes()).into()),
            AF_INET6 if a.iSockaddrLength as usize >= size_of::<SOCKADDR_IN6>() => Some(Ipv6Addr::from((*a.lpSockaddr.cast::<SOCKADDR_IN6>()).sin6_addr.u.Byte).into()),
            _ => None,
        }
    }
}
/// Goes along one of the lists that Windows links together.
unsafe fn chain<T>(mut at: *const T, next: impl Fn(&T) -> *const T, address: impl Fn(&T) -> SOCKET_ADDRESS) -> Vec<IpAddr> {
    let mut out = vec![];
    while let Some(x) = unsafe { at.as_ref() } {
        out.extend(unsafe { ip(&address(x)) });
        at = next(x);
    }
    out
}
/// The connections in use, those that lead out first.
pub fn adapters() -> Vec<Adapter> {
    let mut size = 16 << 10;
    let mut room: Vec<u64> = vec![];
    for _ in 0..3 {
        room.resize((size as usize).div_ceil(8), 0);
        let first = room.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let r = unsafe { GetAdaptersAddresses(AF_UNSPEC.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST, None, Some(first), &mut size) };
        match WIN32_ERROR(r) {
            ERROR_SUCCESS => return unsafe { in_use(first) },
            // It has grown in the meantime.
            ERROR_BUFFER_OVERFLOW => {}
            _ => break,
        }
    }
    vec![]
}
unsafe fn in_use(mut at: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Adapter> {
    let mut out = vec![];
    while let Some(a) = unsafe { at.as_ref() } {
        at = a.Next;
        if a.OperStatus != IfOperStatusUp || a.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }
        unsafe {
            let x = Adapter {
                name: a.FriendlyName.to_string().unwrap_or_default(),
                device: a.Description.to_string().unwrap_or_default(),
                speed: if a.TransmitLinkSpeed == u64::MAX { 0 } else { a.TransmitLinkSpeed },
                addresses: chain(a.FirstUnicastAddress, |x| x.Next, |x| x.Address),
                gateways: chain(a.FirstGatewayAddress, |x| x.Next, |x| x.Address),
                dns: chain(a.FirstDnsServerAddress, |x| x.Next, |x| x.Address),
                mac: a.PhysicalAddress[..(a.PhysicalAddressLength as usize).min(8)].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join("-"),
            };
            if x.addresses.iter().any(IpAddr::is_ipv4) {
                out.push(x);
            }
        }
    }
    out.sort_by_key(|a| a.gateways.is_empty());
    out
}
/// The networks Windows joins by itself.
pub fn saved() -> Vec<Saved> {
    let Some(w) = Wlan::open() else { return vec![] };
    unsafe {
        let mut l = std::ptr::null_mut();
        if WlanGetProfileList(w.handle, &w.interface, None, &mut l) != 0 || l.is_null() {
            return vec![];
        }
        let list = std::slice::from_raw_parts((*l).ProfileInfo.as_ptr(), (*l).dwNumberOfItems as usize);
        let out = list.iter().map(|p| Saved { name: crate::util::text(&p.strProfileName), fixed: p.dwFlags & WLAN_PROFILE_GROUP_POLICY != 0 }).collect();
        WlanFreeMemory(l as _);
        out
    }
}
/// `false` when Windows did not allow it: some networks belong to all users.
pub fn forget(profile: &str) -> bool {
    Wlan::open().is_some_and(|w| w.forget(profile))
}

struct Entry {
    wifi: Wifi,
    auth: DOT11_AUTH_ALGORITHM,
    cipher: DOT11_CIPHER_ALGORITHM,
}
struct Wlan {
    handle: HANDLE,
    interface: GUID,
}
impl Wlan {
    fn open() -> Option<Wlan> {
        unsafe {
            let (mut v, mut h) = (0, HANDLE::default());
            if WlanOpenHandle(2, None, &mut v, &mut h) != 0 {
                return None;
            }
            let mut l = std::ptr::null_mut();
            let mut w = Wlan { handle: h, interface: GUID::zeroed() };
            if WlanEnumInterfaces(h, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let ifaces = std::slice::from_raw_parts((*l).InterfaceInfo.as_ptr(), (*l).dwNumberOfItems as usize);
            let picked = ifaces
                .iter()
                .find(|i| i.isState == wlan_interface_state_connected)
                .or_else(|| ifaces.iter().find(|i| i.isState != wlan_interface_state_not_ready))
                .or_else(|| ifaces.first())
                .map(|i| i.InterfaceGuid);
            WlanFreeMemory(l as _);
            picked.map(|interface| {
                w.interface = interface;
                w
            })
        }
    }
    fn entries(&self) -> std::result::Result<Vec<Entry>, u32> {
        unsafe {
            let mut l = std::ptr::null_mut();
            let r = WlanGetAvailableNetworkList(self.handle, &self.interface, 0, None, &mut l);
            if r != 0 || l.is_null() {
                return Err(r);
            }
            let mut out: Vec<Entry> = vec![];
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).into_owned();
                if ssid.is_empty() {
                    continue;
                }
                let w = Wifi {
                    ssid,
                    signal: n.wlanSignalQuality,
                    secure: n.bSecurityEnabled.as_bool(),
                    known: n.dwFlags & 2 != 0,
                    connected: n.dwFlags & 1 != 0,
                    profile: crate::util::text(&n.strProfileName),
                };
                match out.iter_mut().find(|o| o.wifi.ssid == w.ssid) {
                    Some(o) => {
                        if (!o.wifi.secure && w.secure) || (w.secure == o.wifi.secure && w.signal > o.wifi.signal) {
                            o.auth = n.dot11DefaultAuthAlgorithm;
                            o.cipher = n.dot11DefaultCipherAlgorithm;
                        }
                        o.wifi.signal = o.wifi.signal.max(w.signal);
                        o.wifi.known |= w.known;
                        // Two different ones can have the same name. Better to ask for a password in vain.
                        o.wifi.secure |= w.secure;
                        if o.wifi.profile.is_empty() {
                            o.wifi.profile = w.profile;
                        }
                        o.wifi.connected |= w.connected;
                    }
                    None => out.push(Entry { wifi: w, auth: n.dot11DefaultAuthAlgorithm, cipher: n.dot11DefaultCipherAlgorithm }),
                }
            }
            WlanFreeMemory(l as _);
            out.sort_by_key(|e| (!e.wifi.connected, !e.wifi.known, std::cmp::Reverse(e.wifi.signal)));
            Ok(out)
        }
    }
    fn read(&self, net: &mut Net) {
        match self.list() {
            Ok(l) => (net.networks, net.blocked) = (l, false),
            Err(e) => net.blocked = e == ERROR_ACCESS_DENIED.0,
        }
    }
    fn list(&self) -> std::result::Result<Vec<Wifi>, u32> {
        self.entries().map(|v| v.into_iter().map(|e| e.wifi).collect())
    }
    /// `Some(forget_on_fail)` when a connection attempt started.
    fn connect(&self, ssid: &str, password: Option<&str>) -> Option<bool> {
        let entries = self.entries().unwrap_or_default();
        // Gone since the list was shown.
        let e = entries.iter().find(|e| e.wifi.ssid == ssid)?;
        let save = |xml: String, replace: bool| unsafe {
            let mut why = 0;
            WlanSetProfile(self.handle, &self.interface, 0, &HSTRING::from(xml), None, replace, None, &mut why) == 0
        };
        let (name, forget_on_fail) = match password {
            Some(p) => {
                let xml = profile_for(ssid, p, e.auth, e.cipher)?;
                if !save(xml, true) {
                    return None;
                }
                (ssid, !e.wifi.known)
            }
            None if e.wifi.known => (e.wifi.profile.as_str(), false),
            None if !e.wifi.secure => {
                let xml = profile_for(ssid, "", e.auth, e.cipher)?;
                if !save(xml, false) {
                    return None;
                }
                (ssid, false)
            }
            None => return None,
        };
        let name = HSTRING::from(name);
        let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(name.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
        if unsafe { WlanConnect(self.handle, &self.interface, &c, None) } != 0 {
            if forget_on_fail {
                self.forget(ssid);
            }
            return None;
        }
        Some(forget_on_fail)
    }
    fn forget(&self, profile: &str) -> bool {
        unsafe { WlanDeleteProfile(self.handle, &self.interface, &HSTRING::from(profile), None) == 0 }
    }
}
impl Drop for Wlan {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.handle, None);
        }
    }
}

// WlanScan returns before Windows has a new list. Keep the handle until the
// answer, without holding up requests to join a network or switch Wi-Fi off.
struct Scan {
    // Dropped first: WlanCloseHandle waits for callbacks using `notice`.
    wlan: Wlan,
    notice: Arc<Notice>,
}
struct Notice {
    interface: GUID,
    until: Instant,
    tx: Sender<Cmd>,
}
unsafe extern "system" fn scanned(data: *mut L2_NOTIFICATION_DATA, context: *mut std::ffi::c_void) {
    let (Some(d), Some(n)) = (unsafe { data.as_ref() }, unsafe { context.cast::<Notice>().as_ref() }) else { return };
    if d.NotificationSource != WLAN_NOTIFICATION_SOURCE_ACM || d.InterfaceGuid != n.interface {
        return;
    }
    let code = WLAN_NOTIFICATION_ACM(d.NotificationCode as i32);
    if code == wlan_notification_acm_scan_complete || code == wlan_notification_acm_scan_fail {
        let _ = n.tx.send(Cmd::Scanned(n.until));
    }
}
impl Scan {
    fn start(wlan: Wlan, tx: Sender<Cmd>) -> Option<Self> {
        let notice = Arc::new(Notice { interface: wlan.interface, until: Instant::now() + Duration::from_secs(4), tx });
        let scan = Self { wlan, notice };
        let w = &scan.wlan;
        unsafe {
            // If notifications are unavailable the deadline still gives us one fresh read.
            WlanRegisterNotification(w.handle, WLAN_NOTIFICATION_SOURCE_ACM, false, Some(scanned), Some(Arc::as_ptr(&scan.notice).cast()), None, None);
            (WlanScan(w.handle, &w.interface, None, None, None) == 0).then_some(scan)
        }
    }
    fn next(rx: &Receiver<Cmd>, until: Option<Instant>) -> Option<Cmd> {
        let Some(until) = until else { return rx.recv().ok() };
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => Some(Cmd::Scanned(until)),
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }
}

fn profile_for(ssid: &str, password: &str, auth: DOT11_AUTH_ALGORITHM, cipher: DOT11_CIPHER_ALGORITHM) -> Option<String> {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let enc = if cipher == DOT11_CIPHER_ALGO_TKIP { "TKIP" } else { "AES" };
    let (auth_name, enc_name, mode, has_key) = match auth {
        DOT11_AUTH_ALGO_80211_OPEN => ("open", "none", "manual", false),
        DOT11_AUTH_ALGO_WPA3_SAE => ("WPA3SAE", "AES", "auto", true),
        DOT11_AUTH_ALGO_RSNA_PSK => ("WPA2PSK", enc, "auto", true),
        DOT11_AUTH_ALGO_WPA_PSK => ("WPAPSK", enc, "auto", true),
        _ => return None,
    };
    if has_key && password.is_empty() {
        return None;
    }
    let key = if has_key { format!("<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(password)) } else { String::new() };
    // Anybody can put up an open network with the same name, so those are never joined unasked.
    let s = esc(ssid);
    Some(format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{s}</name><SSIDConfig><SSID><name>{s}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>{mode}</connectionMode><MSM><security><authEncryption><authentication>{auth_name}</authentication><encryption>{enc_name}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"))
}

fn paired() -> Vec<Bluetooth> {
    const CONNECTED: &HSTRING = h!("System.Devices.Aep.IsConnected");
    const CONTAINER: &HSTRING = h!("System.Devices.Aep.ContainerId");
    const BATTERY: &HSTRING = h!("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2");
    let ask = |selector: Result<HSTRING>| -> Result<Vec<Bluetooth>> {
        let props: windows_collections::IIterable<HSTRING> = vec![CONNECTED.clone(), CONTAINER.clone()].into();
        let all = DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector?, &props)?.join()?;
        Ok(all
            .into_iter()
            .filter_map(|d| {
                let on = d.Properties().ok()?.Lookup(CONNECTED).ok().and_then(|v| v.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
                let container = d.Properties().ok()?.Lookup(CONTAINER).ok().and_then(|v| v.cast::<windows::Foundation::IReference<GUID>>().ok()?.Value().ok());
                Some(Bluetooth { name: d.Name().ok()?.to_string(), connected: on, ids: vec![d.Id().ok()?.to_string()], container, ..Default::default() })
            })
            .collect())
    };
    let mut out = ask(BluetoothDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default();
    for d in ask(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)).unwrap_or_default() {
        match out.iter_mut().find(|o| o.name == d.name) {
            Some(o) => {
                o.connected |= d.connected;
                o.ids.extend(d.ids);
                o.container = o.container.or(d.container);
            }
            None => out.push(d),
        }
    }
    if out.iter().any(|d| d.container.is_some()) {
        let sound = crate::bluetooth::with_sound();
        out.iter_mut().for_each(|d| d.sound = d.container.is_some_and(|c| sound.contains(&c)));
    }
    // Battery levels hang on a driver-level device with a similar name.
    if out.iter().any(|d| d.connected) {
        let levels = || -> Result<Vec<(String, u8)>> {
            let props: windows_collections::IIterable<HSTRING> = vec![BATTERY.clone()].into();
            let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(h!("System.Devices.DeviceInstanceId:~<\"BTH\""), &props, DeviceInformationKind::Device)?.join()?;
            Ok(all
                .into_iter()
                .filter_map(|d| {
                    let v = d.Properties().ok()?.Lookup(BATTERY).ok()?.cast::<windows::Foundation::IReference<u8>>().ok()?.Value().ok()?;
                    Some((d.Name().ok()?.to_string(), v))
                })
                .collect())
        };
        for (name, v) in levels().unwrap_or_default() {
            if let Some(d) = out.iter_mut().find(|d| d.connected && name.starts_with(&d.name)) {
                d.battery = Some(v.min(100));
            }
        }
    }
    out.retain(|d| !d.name.is_empty());
    out.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    out
}

pub fn start(post: Post<Net>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("network", move || {
        let send = own.clone();
        let _ = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            let _ = send.send(Cmd::Refresh);
            Ok(())
        }));
        for kind in [RadioKind::WiFi, RadioKind::Bluetooth] {
            if let Some(r) = radio(kind) {
                let send = own.clone();
                let _ = r.StateChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Refresh);
                    Ok(())
                }));
                // Keep it: the event dies with the object.
                std::mem::forget(r);
            }
        }
        let mut net = Net::default();
        let mut networks = smooth_core::networks::Networks::default();
        let mut pending: Option<Scan> = None;
        let mut last = None;
        let mut cmd = Cmd::Refresh;
        loop {
            let scan = matches!(cmd, Cmd::Scan);
            let devices = matches!(cmd, Cmd::Devices);
            match cmd {
                Cmd::Scanned(until) => {
                    // An answer can arrive just after its timeout, even during another scan.
                    if let Some(done) = pending.take_if(|s| s.notice.until == until) {
                        done.wlan.read(&mut net);
                    }
                }
                Cmd::WifiPower(on) => power(RadioKind::WiFi, on),
                Cmd::BluetoothPower(on) => power(RadioKind::Bluetooth, on),
                Cmd::Connect(ssid, pw) => {
                    net.failed = None;
                    match Wlan::open().and_then(|w| w.connect(&ssid, pw.as_deref())) {
                        Some(forget_on_fail) => later(&own, 1500, Cmd::Check(ssid, 10, forget_on_fail)),
                        None => net.failed = Some(ssid),
                    }
                    later(&own, 2500, Cmd::Scan);
                }
                Cmd::Check(ssid, left, forget_on_fail) => {
                    if let Some(w) = Wlan::open() {
                        let on = w.list().is_ok_and(|l| l.iter().any(|w| w.ssid == ssid && w.connected));
                        if on {
                            later(&own, 0, Cmd::Scan);
                        } else if left > 0 {
                            later(&own, 1500, Cmd::Check(ssid, left - 1, forget_on_fail));
                        } else {
                            // A wrong password must not stay, or nobody would be asked for the right one.
                            if forget_on_fail {
                                w.forget(&ssid);
                            }
                            net.failed = Some(ssid);
                            later(&own, 0, Cmd::Scan);
                        }
                    }
                }
                Cmd::Disconnect => unsafe {
                    if let Some(w) = Wlan::open() {
                        WlanDisconnect(w.handle, &w.interface, None);
                    }
                },
                _ => {}
            }
            status(&mut net);
            // Before it leads anywhere it may still go by another name.
            if net.online || last.is_none() {
                let (id, mut public) = (network_id(), true);
                let new = networks.is_new(id.map(|i| i.to_u128()), || {
                    let (dates, hidden) = about(id.filter(|_| crate::desktop::alone())?).ok()?;
                    public = hidden;
                    Some(dates)
                });
                if new {
                    net.joined = Some(Joined { name: net.name.clone(), public });
                }
            }
            let on = |k| radio(k).map(|r| r.State().is_ok_and(|s| s == RadioState::On));
            (net.wifi, net.bluetooth) = (on(RadioKind::WiFi), on(RadioKind::Bluetooth));
            if net.wifi != Some(true) {
                pending = None;
            } else if scan && pending.is_none() {
                if let Some(w) = Wlan::open() {
                    w.read(&mut net);
                    if !net.blocked {
                        pending = Scan::start(w, own.clone());
                    }
                }
            }
            net.scanning = pending.is_some();
            if devices {
                net.devices = if net.bluetooth == Some(true) { paired() } else { vec![] };
            }
            if last.as_ref() != Some(&net) {
                last = Some(net.clone());
                post(net.clone());
            }
            let Some(c) = Scan::next(&rx, pending.as_ref().map(|s| s.notice.until)) else { break };
            cmd = c;
        }
    });
    tx
}
fn later(tx: &Sender<Cmd>, ms: u64, c: Cmd) {
    let tx = tx.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        let _ = tx.send(c);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_again_only_when_our_adapter_finishes_scanning() {
        let (tx, rx) = channel();
        let n = Notice { interface: GUID::from_u128(1), until: Instant::now(), tx };
        let notify = |interface, code: WLAN_NOTIFICATION_ACM| {
            let mut data = L2_NOTIFICATION_DATA { NotificationSource: WLAN_NOTIFICATION_SOURCE_ACM, NotificationCode: code.0 as u32, InterfaceGuid: interface, ..Default::default() };
            unsafe { scanned(&mut data, std::ptr::from_ref(&n).cast_mut().cast()) };
        };
        notify(GUID::from_u128(2), wlan_notification_acm_scan_complete);
        notify(n.interface, wlan_notification_acm_connection_complete);
        assert!(rx.try_recv().is_err());
        for code in [wlan_notification_acm_scan_complete, wlan_notification_acm_scan_fail] {
            notify(n.interface, code);
            assert!(matches!(rx.try_recv(), Ok(Cmd::Scanned(t)) if t == n.until));
        }
    }

    #[test]
    fn a_missing_notification_leaves_other_requests_free_and_still_updates_the_list() {
        let (tx, rx) = channel();
        tx.send(Cmd::Disconnect).unwrap();
        assert!(matches!(Scan::next(&rx, Some(Instant::now() + Duration::from_secs(4))), Some(Cmd::Disconnect)));
        let until = Instant::now();
        assert!(matches!(Scan::next(&rx, Some(until)), Some(Cmd::Scanned(t)) if t == until));
    }
    /// Only reads, and says nothing about which networks these are.
    #[test]
    #[ignore = "needs a network"]
    fn windows_knows_the_dates_of_this_network() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() };
        let ((created, joined), public) = about(network_id().expect("a network")).unwrap();
        println!("known for {} s before it was joined last, public: {public}", (joined.saturating_sub(created)) / 10_000_000);
        assert!(created > 0 && joined >= created);
    }
    #[test]
    fn adapters_are_read_from_what_windows_links_together() {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let mut v4 = SOCKADDR_IN { sin_family: AF_INET, ..Default::default() };
        v4.sin_addr.S_un.S_addr = u32::from_ne_bytes([192, 168, 1, 20]);
        let mut v6 = SOCKADDR_IN6 { sin6_family: AF_INET6, ..Default::default() };
        v6.sin6_addr.u.Byte = Ipv6Addr::LOCALHOST.octets();
        let at4 = SOCKET_ADDRESS { lpSockaddr: (&raw mut v4).cast(), iSockaddrLength: size_of::<SOCKADDR_IN>() as i32 };
        let at6 = SOCKET_ADDRESS { lpSockaddr: (&raw mut v6).cast(), iSockaddrLength: size_of::<SOCKADDR_IN6>() as i32 };
        // One that says it is shorter than it has to be is left out.
        let mut bad = IP_ADAPTER_UNICAST_ADDRESS_LH { Address: SOCKET_ADDRESS { iSockaddrLength: 2, ..at4 }, ..Default::default() };
        let mut two = IP_ADAPTER_UNICAST_ADDRESS_LH { Address: at6, Next: &mut bad, ..Default::default() };
        let mut one = IP_ADAPTER_UNICAST_ADDRESS_LH { Address: at4, Next: &mut two, ..Default::default() };
        let mut gate = IP_ADAPTER_GATEWAY_ADDRESS_LH { Address: at4, ..Default::default() };
        let (mut name, mut device) = (wide("Ethernet"), wide("Test adapter"));
        let (name, device) = (PWSTR(name.as_mut_ptr()), PWSTR(device.as_mut_ptr()));
        let mut base =
            || IP_ADAPTER_ADDRESSES_LH { FriendlyName: name, Description: device, FirstUnicastAddress: &mut one, OperStatus: IfOperStatusUp, TransmitLinkSpeed: u64::MAX, ..Default::default() };
        let mut last = IP_ADAPTER_ADDRESSES_LH { FirstGatewayAddress: &mut gate, TransmitLinkSpeed: 1_000_000_000, PhysicalAddress: [1, 0xAB, 3, 4, 5, 6, 0, 0], PhysicalAddressLength: 6, ..base() };
        let mut off = IP_ADAPTER_ADDRESSES_LH { OperStatus: Default::default(), Next: &mut last, ..base() };
        let first = IP_ADAPTER_ADDRESSES_LH { Next: &mut off, ..base() };
        let v = unsafe { in_use(&first) };
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].name.as_str(), v[0].device.as_str(), v[0].speed, v[0].mac.as_str()), ("Ethernet", "Test adapter", 1_000_000_000, "01-AB-03-04-05-06"));
        assert_eq!(v[0].addresses, [IpAddr::from([192, 168, 1, 20]), Ipv6Addr::LOCALHOST.into()]);
        assert_eq!((v[0].gateways.len(), v[1].gateways.len(), v[1].speed), (1, 0, 0));
    }
    #[test]
    fn open_profile() {
        let p = profile_for("open", "", DOT11_AUTH_ALGO_80211_OPEN, DOT11_CIPHER_ALGO_NONE).unwrap();
        assert!(
            p.contains("<authentication>open</authentication>") && p.contains("<encryption>none</encryption>") && p.contains("<connectionMode>manual</connectionMode>") && !p.contains("sharedKey")
        );
    }
    #[test]
    fn wpa2_and_wpa_profiles() {
        let wpa2_aes = profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(
            wpa2_aes.contains("<authentication>WPA2PSK</authentication>")
                && wpa2_aes.contains("<encryption>AES</encryption>")
                && wpa2_aes.contains("<connectionMode>auto</connectionMode>")
                && wpa2_aes.contains("<keyMaterial>secret</keyMaterial>")
        );
        let wpa2_tkip = profile_for("home", "secret", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_TKIP).unwrap();
        assert!(wpa2_tkip.contains("<authentication>WPA2PSK</authentication>") && wpa2_tkip.contains("<encryption>TKIP</encryption>"));
        let wpa_aes = profile_for("old", "secret", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(wpa_aes.contains("<authentication>WPAPSK</authentication>") && wpa_aes.contains("<encryption>AES</encryption>"));
        let wpa_tkip = profile_for("old", "secret", DOT11_AUTH_ALGO_WPA_PSK, DOT11_CIPHER_ALGO_TKIP).unwrap();
        assert!(wpa_tkip.contains("<authentication>WPAPSK</authentication>") && wpa_tkip.contains("<encryption>TKIP</encryption>"));
    }
    #[test]
    fn wpa3_sae_profile() {
        let p = profile_for("modern", "secret", DOT11_AUTH_ALGO_WPA3_SAE, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(
            p.contains("<authentication>WPA3SAE</authentication>") && p.contains("<encryption>AES</encryption>") && p.contains("<connectionMode>auto</connectionMode>") && p.contains("<sharedKey>")
        );
    }
    #[test]
    fn names_cannot_break_the_profile() {
        let p = profile_for("a<b>&\"c", "p&<w\">", DOT11_AUTH_ALGO_RSNA_PSK, DOT11_CIPHER_ALGO_CCMP).unwrap();
        assert!(p.contains("<name>a&lt;b&gt;&amp;&quot;c</name>") && p.contains("<keyMaterial>p&amp;&lt;w&quot;&gt;</keyMaterial>"));
    }
    #[test]
    fn enterprise_and_empty_password_rejected() {
        for auth in [DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA3, DOT11_AUTH_ALGO_WPA3_ENT, DOT11_AUTH_ALGO_WPA3_ENT_192] {
            assert!(profile_for("corp", "secret", auth, DOT11_CIPHER_ALGO_CCMP).is_none());
        }
        for auth in [DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_WPA3_SAE] {
            assert!(profile_for("home", "", auth, DOT11_CIPHER_ALGO_CCMP).is_none());
        }
    }
}
