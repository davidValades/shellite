//! Safe URL validation and de-elevated launch through the user's default handler.

/// Maximum URL length accepted by [`url`] and captive portal detection.
pub(crate) const MAX_URL_LEN: usize = 2048;

/// Validates an `http://` or `https://` URL: non-empty host, length cap, and no control characters,
/// whitespace, or shell/HTML delimiters (`"`, `<`, `>`, `\`).
pub fn is_safe_http_url(target: &str) -> bool {
    let t = target.trim();
    if t.is_empty() || t.len() > MAX_URL_LEN {
        return false;
    }
    let rest = if t.len() > 8 && t.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")) {
        &t[8..]
    } else if t.len() > 7 && t.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://")) {
        &t[7..]
    } else {
        return false;
    };
    if t.bytes().any(|b| b <= 0x20 || b == 0x7F || matches!(b, b'"' | b'<' | b'>' | b'\\')) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if host.is_empty() {
        return false;
    }
    if let Some(after) = host.strip_prefix('[') {
        after.split_once(']').is_some_and(|(addr, _)| !addr.is_empty())
    } else {
        !host.split(':').next().unwrap_or("").is_empty()
    }
}

/// Accepts `http://`, `https://` (via [`is_safe_http_url`]), and non-empty `mailto:` targets.
pub(super) fn is_allowed_url(target: &str) -> bool {
    let t = target.trim();
    if is_safe_http_url(t) {
        return true;
    }
    t.len() > 7
        && t.len() <= MAX_URL_LEN
        && t.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("mailto:"))
        && !t.bytes().any(|b| b < 0x20 || b == 0x7F || matches!(b, b'"' | b'<' | b'>' | b'\\'))
}

/// Shellite Files can act as its own session-user helper, even when called from an elevated process.
pub(super) fn allowed(uri: &str) -> bool {
    is_allowed_url(uri) || (uri.get(..12).is_some_and(|s| s.eq_ignore_ascii_case("ms-settings:")) && !uri.contains(['"', '\r', '\n', '\0']))
}

/// Accepts absolute local/UNC paths and `shell:AppsFolder\<id>` entries; rejects quotes, NUL, and line breaks.
pub(super) fn allowed_session_path(raw: &str) -> bool {
    if raw.trim().is_empty() || raw.contains(['"', '\0', '\r', '\n']) {
        return false;
    }
    if let Some(after) = raw.get(..17).filter(|p| p.eq_ignore_ascii_case(r"shell:AppsFolder\")).map(|_| &raw[17..]) {
        return !after.trim().is_empty();
    }
    std::path::Path::new(raw).is_absolute()
}

fn dispatch_path(
    path: &str,
    elevated: bool,
    helper_exe: Option<&std::path::Path>,
    open: impl FnOnce(&str) -> bool,
    start_as_user: impl FnOnce(&std::path::Path, &str) -> bool,
) -> bool {
    if !allowed_session_path(path) {
        return false;
    }
    if elevated {
        let Some(exe) = helper_exe else { return false };
        start_as_user(exe, path)
    } else {
        open(path)
    }
}

/// Opens a document, shortcut, installer, script, or `shell:AppsFolder\...` via the user's normal session token.
/// Never falls back to `runas /trustlevel` or elevated `ShellExecuteW` if no session token can be borrowed.
pub(crate) fn interactive_path(path: &str) -> bool {
    let helper = crate::reveal_handler(std::env::current_exe().ok(), crate::file_manager);
    dispatch_path(path, super::elevated(), helper.as_deref(), deliver_path, |exe, target| {
        let cmdline = super::paths::args_cmdline(exe, &["--open-path", target]);
        super::session::as_session_user(&cmdline, super::exe_dir(exe).as_deref())
    })
}

/// Runs in an unelevated Files process invoked with `--open-path <single-arg>`.
pub fn deliver_path(path: &str) -> bool {
    if !allowed_session_path(path) || super::elevated() {
        return false;
    }
    let target = std::path::Path::new(path);
    if target.is_dir() {
        // A network folder arrives here unasked, so nobody waits for its server. This process is Files: open it here
        // instead of asking Windows, whose own handler for folders is explorer.exe.
        return std::env::current_exe().is_ok_and(|me| super::executable_args(&me, &[path]));
    }
    shell_open(path, target.parent().filter(|p| p.is_dir()))
}

/// Opens `file` with the user's own handler. This process ends right after, so Windows has to finish first (NOASYNC).
fn shell_open(file: &str, dir: Option<&std::path::Path>) -> bool {
    use windows_sys::Win32::{System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED}, UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL}};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (file, dir) = (wide(file), dir.map(|d| wide(&d.to_string_lossy())));
    unsafe {
        let initialized = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOASYNC;
        info.lpFile = file.as_ptr();
        info.lpDirectory = dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
        info.nShow = SW_SHOWNORMAL;
        let result = ShellExecuteExW(&mut info) != 0;
        if initialized { CoUninitialize(); }
        result
    }
}

fn dispatch(uri: &str, elevated: bool, open: impl FnOnce(&str) -> bool, helper: impl FnOnce(&str) -> bool) -> bool {
    if !allowed(uri) { return false; }
    if elevated { helper(uri) } else { open(uri) }
}

pub(crate) fn interactive_uri(uri: &str) -> bool {
    dispatch(uri, super::elevated(), deliver_uri, |target| {
        crate::reveal_handler(std::env::current_exe().ok(), crate::file_manager)
            .is_some_and(|exe| super::executable_args(&exe, &["--open-uri", target]))
    })
}

pub fn deliver_uri(uri: &str) -> bool {
    allowed(uri) && !super::elevated() && shell_open(uri, None)
}

pub fn url(target: &str) -> bool {
    let t = target.trim();
    is_allowed_url(t) && interactive_uri(t)
}

#[test]
fn session_path_validates_and_never_elevates_or_uses_explorer() {
    use std::cell::RefCell;
    let helper = std::path::Path::new(r"D:\Tools\shellite-files.exe");
    for valid in [
        r"C:\Users\me\Desktop\App.lnk",
        r"C:\Scripts\setup.ps1",
        r"C:\Installers\setup.msi",
        r"C:\Users\me\README",
        r"\\server\share\doc.pdf",
        r"shell:AppsFolder\Vendor.Package!App",
    ] {
        let calls = RefCell::new(Vec::new());
        // Elevated with helper: uses session-user helper only, even on failure.
        assert!(!dispatch_path(valid, true, Some(helper), |_| { calls.borrow_mut().push("open"); true }, |exe, p| {
            assert_eq!(exe, helper);
            assert_eq!(p, valid);
            calls.borrow_mut().push("as_user");
            false
        }));
        assert_eq!(*calls.borrow(), ["as_user"]);
        // Elevated without helper: fails without opening elevated.
        assert!(!dispatch_path(valid, true, None, |_| panic!("elevated open"), |_, _| panic!("missing helper")));
        // Unelevated: calls local open directly.
        let calls = RefCell::new(Vec::new());
        assert!(dispatch_path(valid, false, Some(helper), |p| {
            assert_eq!(p, valid);
            calls.borrow_mut().push("open");
            true
        }, |_, _| panic!("unexpected helper")));
        assert_eq!(*calls.borrow(), ["open"]);
    }
    for invalid in [
        "",
        "   ",
        "regedit",
        r"relative\doc.txt",
        r"\rooted-no-drive.txt",
        r"shell:AppsFolder\",
        r"shell:AppsFolder\   ",
        "shell:ControlPanelFolder",
        r#"C:\bad"quote.txt"#,
        "C:\\bad\0nul.txt",
        "C:\\bad\r\nline.txt",
    ] {
        assert!(!allowed_session_path(invalid), "should reject {invalid:?}");
        assert!(!dispatch_path(invalid, true, Some(helper), |_| panic!("unexpected open"), |_, _| panic!("unexpected helper")));
        assert!(!dispatch_path(invalid, false, Some(helper), |_| panic!("unexpected open"), |_, _| panic!("unexpected helper")));
    }
}

#[test]
fn shell_activation_never_retries_with_explorer_or_an_elevated_token() {
    use std::cell::RefCell;
    for elevated in [false,true] {
        let calls = RefCell::new(Vec::new());
        assert!(!dispatch("ms-settings:display", elevated,
            |_| { calls.borrow_mut().push("protocol"); false },
            |_| { calls.borrow_mut().push("session user"); false }));
        assert_eq!(*calls.borrow(), [if elevated { "session user" } else { "protocol" }]);
    }
    for raw in ["shell:AppsFolder", "cmd.exe", "file:///C:/Windows", "ms-settings:\rtest", "--desktop"] {
        assert!(!dispatch(raw, false, |_| panic!("unexpected protocol"), |_| panic!("unexpected helper")));
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_URL_LEN, is_allowed_url, is_safe_http_url};

    #[test]
    fn http_url_validation_rejects_bad_schemes_chars_and_lengths() {
        assert!(is_safe_http_url("http://example.com"));
        assert!(is_safe_http_url("https://portal.uni.edu:8443/login?next=http://www.msftconnecttest.com/connecttest.txt"));
        assert!(is_safe_http_url("HTTPS://[::1]:8080/auth"));
        assert!(is_safe_http_url("  http://192.168.1.1/  "));
        assert!(!is_safe_http_url(""));
        assert!(!is_safe_http_url("https://"));
        assert!(!is_safe_http_url("http:///path"));
        assert!(!is_safe_http_url("http://user@/path"));
        assert!(!is_safe_http_url("http://[]/path"));
        assert!(!is_safe_http_url("file:///C:/Windows/System32/cmd.exe"));
        assert!(!is_safe_http_url("javascript:alert(1)"));
        assert!(!is_safe_http_url("http://example.com/a\"b"));
        assert!(!is_safe_http_url("http://example.com/a<b>c"));
        assert!(!is_safe_http_url("http://example.com/a\\b"));
        assert!(!is_safe_http_url("http://example.com/a b"));
        assert!(!is_safe_http_url("http://example.com/\r\nX: 1"));
        assert!(!is_safe_http_url(&format!("http://example.com/{}", "a".repeat(MAX_URL_LEN))));
    }

    #[test]
    fn allowed_url_keeps_mailto_and_rejects_non_ascii_scheme() {
        assert!(is_allowed_url("mailto:support@example.com"));
        assert!(!is_allowed_url("mailto:"));
        assert!(!is_allowed_url("https\u{e9}x"));
        assert!(!is_allowed_url("cmd.exe"));
    }
}
