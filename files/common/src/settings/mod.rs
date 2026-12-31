//! Settings activation is independent of shell ownership and recovery.
mod explorer;

pub use explorer::{
    ensure_explorer_shell, explorer_comes, explorer_lent, explorer_ready, explorer_shell,
    mark_autostart_done, wait_for_explorer,
};

fn activate(uri: &str, launch: impl FnOnce(&str) -> bool) -> bool {
    uri.get(..12).is_some_and(|s| s.eq_ignore_ascii_case("ms-settings:")) && !uri.contains(['"', '\r', '\n', '\0']) && launch(uri)
}

#[cfg(test)]
pub(crate) fn rust_explorer_exe() -> std::path::PathBuf {
    std::path::PathBuf::from(crate::launch::program_files_dir()).join(r"rust-explorer\rust-explorer.exe")
}

#[derive(Debug, PartialEq, Eq)]
enum Own {
    Home,
    Page(&'static str),
}

/// The rust-settings target for an exact `ms-settings:` address (a bare `ms-settings:` is Win+I: the home grid).
/// Only these: any other address keeps going to Windows' own Settings.
fn own_page(uri: &str) -> Option<Own> {
    match uri.trim().to_ascii_lowercase().as_str() {
        "ms-settings:" => Some(Own::Home),
        "ms-settings:display" | "ms-settings:nightlight" => Some(Own::Page("display")),
        "ms-settings:sound" => Some(Own::Page("sound")),
        "ms-settings:personalization" | "ms-settings:colors" | "ms-settings:personalization-colors" | "ms-settings:themes" => Some(Own::Page("personalization")),
        "ms-settings:lockscreen" => Some(Own::Page("lockscreen")),
        "ms-settings:powersleep" | "ms-settings:storagesense" | "ms-settings:batterysaver" => Some(Own::Page("power")),
        "ms-settings:network" | "ms-settings:network-status" | "ms-settings:network-wifi" | "ms-settings:network-wifisettings" | "ms-settings:network-vpn" | "ms-settings:network-proxy" | "ms-settings:network-mobilehotspot" => Some(Own::Page("network")),
        "ms-settings:bluetooth" | "ms-settings:network-airplanemode" => Some(Own::Page("bluetooth")),
        "ms-settings:appsfeatures" => Some(Own::Page("apps")),
        "ms-settings:windowsupdate" => Some(Own::Page("update")),
        "ms-settings:about" => Some(Own::Page("about")),
        "ms-settings:shortcuts" | "ms-settings:keyboardshortcuts" => Some(Own::Page("shortcuts")),
        _ => None,
    }
}

/// rust-settings.exe where the installer puts it: Program Files is writable by administrators only (a user-writable
/// folder would let any program swap the exe that Win+I starts).
pub(crate) fn own_exe() -> Option<std::path::PathBuf> {
    let exe = std::path::PathBuf::from(crate::launch::program_files_dir()).join("rust-settings").join("rust-settings.exe");
    exe.is_file().then_some(exe)
}

/// `%APPDATA%\winrust-settings-native.txt`: when it exists, Win+I and every `ms-settings:` address open Windows' own
/// Settings instead of rust-settings (the bar's "Win+I opens" choice).
fn native_marker() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("winrust-settings-native.txt"))
}

/// True when Windows' own Settings is chosen over rust-settings.
pub fn native() -> bool {
    native_marker().is_some_and(|f| f.exists())
}

pub fn set_native(on: bool) {
    if let Some(f) = native_marker() {
        let _ = if on { std::fs::write(f, "1") } else { std::fs::remove_file(f) };
    }
}

/// The `ms-settings:` address of a rust-settings page: what "Open in Windows Settings" opens for it.
pub fn native_uri(page: &str) -> &'static str {
    match page {
        "display" => "ms-settings:display",
        "sound" => "ms-settings:sound",
        "power" => "ms-settings:powersleep",
        "network" => "ms-settings:network-status",
        "bluetooth" => "ms-settings:bluetooth",
        "apps" => "ms-settings:appsfeatures",
        "update" => "ms-settings:windowsupdate",
        "personalization" => "ms-settings:personalization",
        "lockscreen" => "ms-settings:lockscreen",
        "about" => "ms-settings:about",
        _ => "ms-settings:",
    }
}

/// A second call while the first still waits is harmless.
pub fn open(uri: &str) {
    open_with(uri, !native());
}

/// Windows' own Settings at `uri`, whatever the "Win+I opens" choice is.
pub fn open_native(uri: &str) {
    open_with(uri, false);
}

/// Dispatches an `ms-settings:` URI to `rust-settings.exe` via `launch` (passing no args for home, or `[page]`).
fn open_own_with(
    uri: &str,
    own: bool,
    exe: impl FnOnce() -> Option<std::path::PathBuf>,
    launch: impl FnOnce(&std::path::Path, &[&str]) -> bool,
) -> bool {
    let (true, Some(target)) = (own, own_page(uri)) else {
        return false;
    };
    let Some(exe) = exe() else {
        return false;
    };
    match target {
        Own::Home => launch(&exe, &[]),
        Own::Page(page) => launch(&exe, &[page]),
    }
}

fn open_with(uri: &str, own: bool) {
    // with the desktop user's normal token: topbar runs elevated, and an elevated rust-settings would skip UAC on
    // security changes, leak elevation to its children, and break drag-and-drop via UIPI (#2822)
    if open_own_with(uri, own, own_exe, crate::launch::executable_args) {
        return;
    }
    let uri = uri.to_owned();
    let _ = std::thread::Builder::new().spawn(move || open_and_wait(&uri));
}

/// Used by --settings and the desktop menu. A failed activation leaves the session untouched.
pub fn open_and_wait(uri: &str) {
    activate(uri, crate::launch::interactive_uri);
}

/// Windows Settings > Default apps > this app: where the user picks the app as the default for its file types.
/// The registered name under HKLM\SOFTWARE\RegisteredApplications is escaped for the query string.
pub fn default_apps_uri(app: &str) -> String {
    let mut s = String::from("ms-settings:defaultapps?registeredAppMachine=");
    for b in app.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::{Own, explorer::should_wait_for_explorer, open_own_with, own_page};
    use std::path::{Path, PathBuf};

    #[test]
    fn settings_only_asks_for_protocol_activation_even_on_failure() {
        for success in [true, false] {
            let mut effects = vec![];
            let uri = "ms-settings:display";
            assert_eq!(super::activate(uri, |target| { effects.push(target.to_owned()); success }), success);
            assert_eq!(effects, [uri]);
        }
        for uri in ["explorer.exe", "file:///C:/test", "--restore", "ms-settings:\n--desktop"] {
            assert!(!super::activate(uri, |_| panic!("unexpected launch")));
        }
    }

    #[test]
    fn default_apps_page_escapes_the_registered_name() {
        assert_eq!(super::default_apps_uri("WinRust Notepad"), "ms-settings:defaultapps?registeredAppMachine=WinRust%20Notepad");
        assert_eq!(super::default_apps_uri("WinRust-1.0_x~"), "ms-settings:defaultapps?registeredAppMachine=WinRust-1.0_x~");
        assert_eq!(super::default_apps_uri("Блокнот"), "ms-settings:defaultapps?registeredAppMachine=%D0%91%D0%BB%D0%BE%D0%BA%D0%BD%D0%BE%D1%82");
        assert_eq!(super::default_apps_uri("A&B=C"), "ms-settings:defaultapps?registeredAppMachine=A%26B%3DC");
    }

    #[test]
    fn wait_for_explorer_honors_native_desktop_override() {
        // Explorer is already up -> never wait.
        assert!(!should_wait_for_explorer(true, false, false, true));
        assert!(!should_wait_for_explorer(true, true, true, true));
        // Explorer is not the configured Winlogon shell -> never wait.
        assert!(!should_wait_for_explorer(false, false, false, false));
        assert!(!should_wait_for_explorer(false, true, true, false));
        // Explorer stays the shell (ReplaceExplorer off) -> wait.
        assert!(should_wait_for_explorer(false, false, false, true));
        assert!(should_wait_for_explorer(false, false, true, true));
        // Explorer is being replaced (ReplaceExplorer on, NativeDesktop off) -> do not wait.
        assert!(!should_wait_for_explorer(false, true, false, true));
        // NativeDesktop = 1 overrides ReplaceExplorer = 1 -> must wait so topbar/rs-shell do not race Explorer.
        assert!(should_wait_for_explorer(false, true, true, true));
    }

    #[test]
    fn lent_marker_lives_as_long_as_its_handle() {
        use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::CreateMutexW};
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, super::explorer::w(super::explorer::LENT).as_ptr()) };
        assert!(!h.is_null());
        assert!(super::explorer_lent());
        unsafe { CloseHandle(h) };
        assert!(!super::explorer_lent(), "gone with the last handle (no Settings page is open during the test)");
    }

    #[test]
    fn only_exact_addresses_go_to_rust_settings() {
        assert_eq!(own_page("ms-settings:"), Some(Own::Home));
        assert_eq!(own_page("  MS-Settings: "), Some(Own::Home));
        assert_eq!(own_page("ms-settings:display"), Some(Own::Page("display")));
        assert_eq!(own_page("MS-Settings:Sound"), Some(Own::Page("sound")));
        assert_eq!(own_page("ms-settings:themes"), Some(Own::Page("personalization")));
        assert_eq!(own_page("ms-settings:powersleep"), Some(Own::Page("power")));
        assert_eq!(own_page("ms-settings:network"), Some(Own::Page("network"))); // the Win+X menu, the bar's network icon
        assert_eq!(own_page("ms-settings:network-status"), Some(Own::Page("network")));
        assert_eq!(own_page("ms-settings:personalization-background"), None);
        assert_eq!(own_page("ms-settings:lockscreen"), Some(Own::Page("lockscreen")));
        assert_eq!(own_page("MS-Settings:LockScreen"), Some(Own::Page("lockscreen")));
        assert_eq!(own_page("ms-settings:network-wifi"), Some(Own::Page("network")));
        assert_eq!(own_page("ms-settings:bluetooth"), Some(Own::Page("bluetooth")));
        assert_eq!(own_page("ms-settings:network-mobilehotspot"), Some(Own::Page("network")));
        assert_eq!(own_page("ms-settings:windowsupdate"), Some(Own::Page("update")));
        assert_eq!(own_page("ms-settings:shortcuts"), Some(Own::Page("shortcuts")));
        assert_eq!(own_page("ms-settings:easeofaccess"), None);
        assert_eq!(own_page("ms-settings:sound; calc"), None);
    }

    #[test]
    fn every_own_page_has_a_windows_address_that_comes_back_to_it() {
        for page in ["display", "sound", "power", "network", "bluetooth", "apps", "update", "personalization", "lockscreen", "about"] {
            assert_eq!(own_page(super::native_uri(page)), Some(Own::Page(page)), "{page}");
        }
        assert_eq!(super::native_uri("nope"), "ms-settings:");
    }

    #[test]
    fn open_own_with_passes_expected_exe_and_args() {
        let fake = PathBuf::from(r"C:\Program Files\rust-settings\rust-settings.exe");
        let mut seen: Option<(PathBuf, Vec<String>)> = None;
        let ok = open_own_with("ms-settings:", true, || Some(fake.clone()), |exe: &Path, args: &[&str]| {
            seen = Some((exe.to_path_buf(), args.iter().map(|s| (*s).to_string()).collect()));
            true
        });
        assert!(ok);
        assert_eq!(seen, Some((fake.clone(), Vec::new())));

        seen = None;
        let ok = open_own_with("MS-Settings:Network-Wifi", true, || Some(fake.clone()), |exe: &Path, args: &[&str]| {
            seen = Some((exe.to_path_buf(), args.iter().map(|s| (*s).to_string()).collect()));
            true
        });
        assert!(ok);
        assert_eq!(seen, Some((fake.clone(), vec!["network".to_string()])));

        // launch failure propagates so open_with can fall back to Windows Settings
        let ok = open_own_with("ms-settings:display", true, || Some(fake.clone()), |exe: &Path, args: &[&str]| {
            assert_eq!(exe, fake.as_path());
            assert_eq!(args, &["display"]);
            false
        });
        assert!(!ok);
    }

    #[test]
    fn open_own_with_skips_launch_when_disabled_unmapped_or_missing() {
        let never_exe = || -> Option<PathBuf> { panic!("exe lookup should be skipped") };
        let never_launch = |_: &Path, _: &[&str]| -> bool { panic!("launch should be skipped") };
        assert!(!open_own_with("ms-settings:", false, never_exe, never_launch));
        assert!(!open_own_with("ms-settings:easeofaccess", true, never_exe, never_launch));
        assert!(!open_own_with("ms-settings:sound", true, || None, never_launch));
    }
}
