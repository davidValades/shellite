//! File-manager commands shared by the shell, desktop shortcuts and Files.
//! Parsing does no filesystem I/O. Never treat arbitrary executables with the same basename as Windows.
use crate::namespace::address;
use std::path::Path;
use windows::{core::{HSTRING, PWSTR}, Win32::UI::Shell::PathCreateFromUrlW};

#[derive(Debug, PartialEq, Eq)]
pub enum Route { Folder(String), Select(String) }

fn prefix(s: &str, start: &str) -> bool { s.get(..start.len()).is_some_and(|p| p.eq_ignore_ascii_case(start)) }

pub fn location(s: &str) -> bool {
    address(s) && !prefix(s, r"shell:AppsFolder\") && !prefix(s, r"shell:::{4234d49b-0245-4df3-b780-3893943456e1}\")
        && !prefix(s, r"::{4234d49b-0245-4df3-b780-3893943456e1}\")
}

pub fn file_url(s: &str) -> Option<String> {
    if !prefix(s, "file:") || s.contains(['\0', '"']) || s.to_ascii_lowercase().contains("%00") { return None; }
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    unsafe { PathCreateFromUrlW(&HSTRING::from(s), PWSTR(buffer.as_mut_ptr()), &mut len, 0).ok()?; }
    let path = String::from_utf16(&buffer[..len as usize]).ok()?;
    (Path::new(&path).is_absolute() && !path.contains(['\0', '"'])).then_some(path)
}

fn expand_path(s: &str) -> Option<String> {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    if !s.starts_with('%') { return Some(s.to_owned()); }
    let mut buffer = vec![0u16; 32768];
    let len = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(s), Some(&mut buffer)) } as usize;
    if len == 0 || len > buffer.len() { return None; }
    String::from_utf16(&buffer[..len-1]).ok()
}

fn separator(c: char) -> bool { c == ',' || c.is_whitespace() }

/// A switch at the start of `s` and what follows it. Explorer takes commas and spaces between switches.
fn switch(s: &str) -> Option<(&'static str, &str)> {
    ["/e", "/n", "/reuse", "/separate", "/root", "/select"].into_iter().find_map(|flag| {
        let tail = prefix(s, flag).then(|| &s[flag.len()..])?;
        (tail.is_empty() || tail.starts_with(separator)).then(|| (flag, tail.trim_start_matches(separator)))
    })
}

/// The path or address at the start of `s` and the switches after it. Without quotes it may hold commas and spaces, so it
/// only ends at a known switch: a name cannot contain the slash.
fn object(s: &str) -> Option<(&str, &str)> {
    if let Some(quoted) = s.strip_prefix('"') {
        let (name, tail) = quoted.split_once('"')?;
        let tail = tail.trim_start_matches(separator);
        return (tail.is_empty() || switch(tail).is_some()).then_some((name, tail));
    }
    let end = s.char_indices().find(|&(i, c)| separator(c) && switch(&s[i + c.len_utf8()..]).is_some());
    Some(end.map_or((s, ""), |(i, c)| (s[..i].trim_end_matches(separator), &s[i + c.len_utf8()..])))
}

pub fn command(program: &str, args: &str) -> Option<Route> {
    let exe = program.trim().trim_matches('"');
    let name = exe.rsplit(['\\','/']).next()?;
    let explorer = name.eq_ignore_ascii_case("explorer") || name.eq_ignore_ascii_case("explorer.exe");
    let control = name.eq_ignore_ascii_case("control") || name.eq_ignore_ascii_case("control.exe");
    if !explorer && !control { return None; }
    if name != exe {
        let dir = exe[..exe.len()-name.len()-1].replace('/', "\\");
        let windows = std::env::var("SystemRoot").ok()?;
        // The 32-bit Explorer sits in SysWOW64, the normal one in the Windows folder itself.
        let (parent, part) = dir.rsplit_once('\\').unwrap_or((&dir, ""));
        let root = if control { part.eq_ignore_ascii_case("System32").then_some(parent)? } else if part.eq_ignore_ascii_case("SysWOW64") { parent } else { &dir };
        if ![&windows, "%windir%", "%SystemRoot%"].iter().any(|d| root.eq_ignore_ascii_case(d)) { return None; }
    }
    let mut rest = args.trim();
    if control { return rest.is_empty().then(|| Route::Folder("shell:ControlPanelFolder".into())); }
    let (mut select, mut root) = (false, false);
    let mut target: Option<(&str, bool)> = None; // what to open, and whether it is only the /root of a selection to come
    while !rest.is_empty() {
        if let Some((flag, tail)) = switch(rest) {
            select |= flag == "/select";
            root = flag == "/root";
            rest = tail;
            continue;
        }
        let (object, tail) = object(rest)?;
        // Only a selection replaces the root before it. Two objects otherwise mean something we do not know.
        if target.is_some_and(|(_, root)| !root || !select) { return None; }
        target = Some((object, root && !select));
        rest = tail;
    }
    let Some((rest, only_root)) = target else { return (!select).then(|| Route::Folder("shell:MyComputerFolder".into())) };
    if select && only_root { return None; }
    if rest.contains(['"', '\0']) { return None; }
    let path = match file_url(rest) { Some(path) => path, None => expand_path(rest)? };
    if path.contains(['"', '\0']) { return None; }
    if !Path::new(&path).is_absolute() && !location(&path) { return None; }
    Some(if select { Route::Select(path) } else { Route::Folder(path) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explorer_shortcuts_preserve_selection_and_names() {
        for exe in ["explorer", "Explorer.Exe", r"%windir%\explorer.exe", r"%SystemRoot%\EXPLORER.exe"] {
            assert_eq!(command(exe, r#"/n,/e,/SELECT, "C:\Fotos, José\日本.txt""#), Some(Route::Select(r"C:\Fotos, José\日本.txt".into())));
            assert_eq!(command(exe, r#"/root,"\\server\share\a,b""#), Some(Route::Folder(r"\\server\share\a,b".into())));
            assert_eq!(command(exe, r#"/select "C:\Fotos, José\日本.txt""#), Some(Route::Select(r"C:\Fotos, José\日本.txt".into())));
            assert_eq!(command(exe, "/e,shell:ControlPanelFolder"), Some(Route::Folder("shell:ControlPanelFolder".into())));
            assert_eq!(command(exe, ""), Some(Route::Folder("shell:MyComputerFolder".into())));
        }
        assert_eq!(command(r"%windir%\System32\control.exe",""), Some(Route::Folder("shell:ControlPanelFolder".into())));
    }
    #[test]
    fn switches_may_be_separated_by_spaces() {
        for args in [r#"/e /select,"C:\a\b.txt""#, r"/e /select C:\a\b.txt", r"/n, /e /select, C:\a\b.txt", r"/select,C:\a\b.txt,/e"] {
            assert_eq!(command("explorer.exe", args), Some(Route::Select(r"C:\a\b.txt".into())), "{args}");
        }
        for args in [r"/e C:\a", r"/n /e C:\a", r#"/n /e,"C:\a""#, r"C:\a /e", r"/root C:\a"] {
            assert_eq!(command("explorer.exe", args), Some(Route::Folder(r"C:\a".into())), "{args}");
        }
        for args in ["/e", "/n /e", "/n,/e,"] {
            assert_eq!(command("explorer.exe", args), Some(Route::Folder("shell:MyComputerFolder".into())), "{args}");
        }
    }
    #[test]
    fn a_selection_wins_over_the_root_before_it() {
        for args in [r"/root,C:\a,/select,C:\a\b.txt", r#"/e,/root,"C:\a",/select,"C:\a\b.txt""#, r"/root,C:\a, b /select,C:\a\b.txt"] {
            assert_eq!(command("explorer.exe", args), Some(Route::Select(r"C:\a\b.txt".into())), "{args}");
        }
        assert_eq!(command("explorer.exe", r"/root,C:\Fotos, José,/e"), Some(Route::Folder(r"C:\Fotos, José".into())));
    }
    #[test]
    fn commas_and_quoted_switches_stay_in_the_name() {
        for name in [r"C:\Fotos, José", r"C:\a, b\c,d", r"C:\a,/selected", r"C:\a /exact"] {
            assert_eq!(command("explorer.exe", name), Some(Route::Folder(name.into())));
        }
        assert_eq!(command("explorer.exe", r#""C:\a,/select,b""#), Some(Route::Folder(r"C:\a,/select,b".into())));
        assert_eq!(command("explorer.exe", r#"/select,"C:\a /select b""#), Some(Route::Select(r"C:\a /select b".into())));
    }
    #[test]
    fn unclear_combinations_stay_with_windows() {
        for args in [r"/root,C:\a,/select,", r"C:\a,/e,C:\b", r#""C:\a"b"#, r#""C:\a","C:\b""#, r#"C:\"a,/select,C:\b"#, r"/e /factory,{abc}", r"/eC:\a", r#""C:\a"#] {
            assert_eq!(command("explorer.exe", args), None, "{args}");
        }
    }
    #[test]
    fn the_32_bit_explorer_is_windows_too() {
        let windows = std::env::var("SystemRoot").unwrap();
        for exe in [format!(r"{windows}\SysWOW64\explorer.exe"), r"%windir%\syswow64\explorer.exe".into()] {
            assert_eq!(command(&exe, r"/e C:\a"), Some(Route::Folder(r"C:\a".into())), "{exe}");
        }
        for exe in [r"D:\SysWOW64\explorer.exe".into(), format!(r"{windows}\Temp\explorer.exe"), format!(r"{windows}\SysWOW64\Temp\explorer.exe")] {
            assert_eq!(command(&exe, ""), None, "{exe}");
        }
    }
    #[test]
    fn a_search_is_a_place_of_its_own() {
        for link in ["search-ms:query=a b&crumb=location:C%3A%5CFotos%2C%20Jos%C3%A9", "SEARCH:query=x"] {
            assert!(location(link));
            assert_eq!(command("explorer.exe", link), Some(Route::Folder(link.into())));
        }
        assert!(!location("research:x") && !location("search") && !location("https://search-ms:1"));
    }
    #[test]
    fn preserve_application_activation_and_other_commands() {
        for args in ["/factory,{abc} -Embedding", "/select,", "ms-settings:", "https://example.com", r"shell:AppsFolder\Vendor!App", r#""C:\a" "D:\b""#, "--desktop"] {
            assert_eq!(command("explorer.exe",args), None, "{args}");
        }
        for exe in [r"D:\tools\explorer.exe", r"\\server\control.exe", "myexplorer.exe"] { assert_eq!(command(exe,""),None); }
        assert_eq!(command("control.exe", "mmsys.cpl"), None);
    }
    #[test]
    fn local_file_urls_decode_once() {
        assert_eq!(file_url("FILE:///C:/One%20Two/a%2520b").as_deref(),Some(r"C:\One Two\a%20b"));
        assert_eq!(file_url("file:///C:/a%00b"),None);
        assert_eq!(file_url("https://example.com"),None);
    }
}
