//! The time zone of the computer. Everybody may change that; the clock itself takes an administrator.
use crate::util;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Time::*;
use windows::Win32::UI::WindowsAndMessaging::{SendNotifyMessageW, HWND_BROADCAST, WM_SETTINGCHANGE};

/// Windows describes its zones there, as the documentation of `TIME_ZONE_INFORMATION` says.
const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    /// What Windows calls it in every language.
    pub key: String,
    /// `(UTC+01:00) Brussels, Copenhagen, Madrid, Paris`, in the language of Windows.
    pub name: String,
    /// Minutes east of UTC.
    east: i32,
    /// Whether its clocks change in summer.
    pub summer: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zones {
    /// From west to east.
    pub all: Vec<Zone>,
    pub now: String,
    /// Whether the clock follows summer time.
    pub follows: bool,
}
impl Zones {
    pub fn current(&self) -> Option<&Zone> {
        self.all.iter().find(|z| z.key == self.now)
    }
}

fn known() -> Vec<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut out = vec![];
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    while out.len() < 1000 && unsafe { EnumDynamicTimeZoneInformation(out.len() as u32, &mut z) } == ERROR_SUCCESS.0 {
        out.push(z);
    }
    out
}
fn now() -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    (unsafe { GetDynamicTimeZoneInformation(&mut z) } != u32::MAX).then_some(z)
}
fn name(z: &DYNAMIC_TIME_ZONE_INFORMATION, key: &str) -> String {
    let path = format!(r"{KEY}\{key}");
    let translated = || unsafe {
        let mut k = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(&path), None, KEY_READ, &mut k).ok().ok()?;
        let k = Owned::new(k);
        let mut b = [0u16; 256];
        RegLoadMUIStringW(*k, w!("MUI_Display"), Some(PWSTR(b.as_mut_ptr())), size_of_val(&b) as u32, None, 0, PCWSTR::null()).ok().ok()?;
        Some(util::text(&b))
    };
    let read = translated().or_else(|| util::reg_text(HKEY_LOCAL_MACHINE, &path, "Display"));
    read.filter(|s| !s.is_empty()).unwrap_or_else(|| util::text(&z.StandardName))
}
/// Not on the thread of the interface.
pub fn read() -> Zones {
    let mut all: Vec<Zone> = known()
        .iter()
        .map(|z| {
            let key = util::text(&z.TimeZoneKeyName);
            Zone { name: name(z, &key), key, east: -z.Bias, summer: z.DaylightDate.wMonth != 0 }
        })
        .collect();
    all.sort_by(|a, b| (a.east, &a.name).cmp(&(b.east, &b.name)));
    let now = now().unwrap_or_default();
    Zones { all, now: util::text(&now.TimeZoneKeyName), follows: !now.DynamicDaylightTimeDisabled }
}
/// What to hand to Windows for a zone, with the rules Windows itself has for it.
fn wanted(all: &[DYNAMIC_TIME_ZONE_INFORMATION], key: &str, follows: bool) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut z = *all.iter().find(|z| util::text(&z.TimeZoneKeyName) == key)?;
    // A zone without summer time has nothing to switch off.
    z.DynamicDaylightTimeDisabled = !follows && z.DaylightDate.wMonth != 0;
    Some(z)
}
pub fn set(key: &str, follows: bool) -> bool {
    let Some(z) = wanted(&known(), key, follows) else { return false };
    let done = util::session::allow(windows::Win32::Security::SE_TIME_ZONE_NAME).is_ok() && unsafe { SetDynamicTimeZoneInformation(&z) }.is_ok();
    if done {
        // So that other programs look at the clock again.
        let _ = unsafe { SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(0)) };
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Only reads.
    #[test]
    fn the_zones_of_windows_have_names_and_the_current_one_is_among_them() {
        let z = read();
        assert!(z.all.len() > 50 && z.all.iter().all(|z| !z.key.is_empty() && !z.name.is_empty() && !z.name.starts_with('@')), "{z:?}");
        assert!(z.all.windows(2).all(|w| w[0].east <= w[1].east));
        assert!(z.now.is_empty() || z.current().is_some(), "{}", z.now);
    }
    #[test]
    fn a_zone_keeps_the_rules_windows_has_for_it() {
        let all = known();
        let paris = wanted(&all, "Romance Standard Time", true).unwrap();
        assert!(paris.Bias == -60 && paris.DaylightDate.wMonth == 3 && !paris.DynamicDaylightTimeDisabled);
        assert!(wanted(&all, "Romance Standard Time", false).unwrap().DynamicDaylightTimeDisabled);
        assert!(!wanted(&all, "UTC", false).unwrap().DynamicDaylightTimeDisabled);
        assert!(wanted(&all, "Nowhere", true).is_none());
    }
}
