//! Dark or light, and whether things let through what is behind them, for Windows and its apps.
//!
//! Microsoft documents how to ask for it (`UISettings`), not how to set it. The settings of Windows write three numbers
//! and tell everybody, and so does this. A number of another kind, or one that is neither 0 nor 1, is a format we do
//! not know: then nothing is offered and nothing written.
//!
//! The accent colour is only read. It is spread over at least six values, one of them with eight shades that Windows
//! works out by a rule nobody has written down, and some programs take one value and some another.
use crate::util::{reg_bytes, reg_set_u32, reg_u32};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// What belongs to Windows itself: Start, its bar and its panels.
    pub windows_dark: bool,
    pub apps_dark: bool,
    pub transparent: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    WindowsDark(bool),
    AppsDark(bool),
    Transparent(bool),
}
impl Change {
    fn value(self) -> (&'static str, u32) {
        match self {
            Change::WindowsDark(dark) => ("SystemUsesLightTheme", !dark as u32),
            Change::AppsDark(dark) => ("AppsUseLightTheme", !dark as u32),
            Change::Transparent(on) => ("EnableTransparency", on as u32),
        }
    }
}
/// Missing is what a new Windows has: light and transparent.
fn one(root: HKEY, name: &str) -> Option<bool> {
    match (reg_u32(root, KEY, name), reg_bytes(root, KEY, name)) {
        (Some(v), _) if v <= 1 => Some(v == 1),
        (None, None) => Some(true),
        _ => None,
    }
}
fn read_from(root: HKEY) -> Option<Theme> {
    let [windows, apps, transparent] = [Change::WindowsDark(true), Change::AppsDark(true), Change::Transparent(true)].map(|c| one(root, c.value().0));
    Some(Theme { windows_dark: !windows?, apps_dark: !apps?, transparent: transparent? })
}
fn write_to(root: HKEY, c: Change) -> bool {
    let (name, v) = c.value();
    read_from(root).is_some() && reg_set_u32(root, KEY, name, v).is_ok() && reg_u32(root, KEY, name) == Some(v)
}
/// Nothing if this Windows keeps it in a way we do not know.
pub fn now() -> Option<Theme> {
    read_from(HKEY_CURRENT_USER)
}
/// Not on the thread of the interface: every window is told, and some answer slowly.
pub fn set(c: Change) -> bool {
    if cfg!(test) || crate::desktop::testing() || !write_to(HKEY_CURRENT_USER, c) {
        return false;
    }
    // The text has to cross to other programs, which only works for messages that are waited for.
    unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").as_ptr() as _), SMTO_ABORTIFHUNG, 200, None) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::reg_set_text;
    use windows::core::HSTRING;

    /// In a registry of its own, in a file. That of the user is never opened for writing.
    #[test]
    fn dark_and_light_are_one_number_each() {
        let file = std::env::temp_dir().join(format!("shellite-theme-{}.hiv", std::process::id()));
        let mut root = HKEY::default();
        unsafe { RegLoadAppKeyW(&HSTRING::from(file.as_os_str()), &mut root, KEY_ALL_ACCESS.0, REG_PROCESS_APPKEY, None) }.ok().unwrap();
        // A Windows nobody has changed.
        let mut want = Theme { windows_dark: false, apps_dark: false, transparent: true };
        assert_eq!(read_from(root), Some(want));
        reg_set_u32(root, KEY, "ColorPrevalence", 1).unwrap();
        for c in [Change::AppsDark(true), Change::WindowsDark(true), Change::Transparent(false), Change::AppsDark(false)] {
            assert!(write_to(root, c));
            match c {
                Change::WindowsDark(v) => want.windows_dark = v,
                Change::AppsDark(v) => want.apps_dark = v,
                Change::Transparent(v) => want.transparent = v,
            }
            assert_eq!(read_from(root), Some(want), "{c:?}");
        }
        assert_eq!(reg_u32(root, KEY, "ColorPrevalence"), Some(1));
        // Kept in another way one day.
        reg_set_u32(root, KEY, "AppsUseLightTheme", 2).unwrap();
        assert!(read_from(root).is_none() && !write_to(root, Change::AppsDark(true)) && !write_to(root, Change::Transparent(true)));
        assert_eq!((reg_u32(root, KEY, "AppsUseLightTheme"), reg_u32(root, KEY, "EnableTransparency")), (Some(2), Some(0)));
        reg_set_text(root, KEY, "AppsUseLightTheme", "dark").unwrap();
        assert!(read_from(root).is_none() && !write_to(root, Change::WindowsDark(false)));
        unsafe { RegCloseKey(root).ok().unwrap() };
        for end in ["", ".LOG1", ".LOG2"] {
            let _ = std::fs::remove_file(format!("{}{end}", file.display()));
        }
    }
    /// Only reads.
    #[test]
    fn this_computer_answers_and_is_never_changed() {
        let t = now().expect("this Windows keeps it the way we know");
        assert!(!set(Change::AppsDark(!t.apps_dark)) && now() == Some(t));
    }
}
