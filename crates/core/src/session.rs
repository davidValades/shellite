//! What has to be decided when Smooth is the shell itself and Explorer is not running.
use crate::Rect;

/// What the one who watches does once the shell has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Again,
    /// Better the desktop of Windows than none.
    Explorer,
}

const PATIENCE: usize = 3;
const WINDOW_MS: u64 = 60_000;

/// Remembers how often the shell has failed lately.
#[derive(Default)]
pub struct Rescue {
    failures: Vec<u64>,
}
impl Rescue {
    /// The shell ended at `now` (milliseconds of any clock). Ended on purpose means that somebody wants Windows back.
    pub fn ended(&mut self, code: u32, now: u64) -> Next {
        if code == 0 {
            return Next::Explorer;
        }
        self.failures.retain(|t| now.saturating_sub(*t) < WINDOW_MS);
        self.failures.push(now);
        if self.failures.len() >= PATIENCE {
            Next::Explorer
        } else {
            Next::Again
        }
    }
}

/// What Task Manager keeps about a startup entry. Without anything there it is on.
pub fn approved(bytes: Option<&[u8]>) -> bool {
    bytes.and_then(|b| b.first()).is_none_or(|b| b & 1 == 0)
}

/// Program and arguments of a command line as it stands in the registry, where many forget the quotes.
pub fn split(line: &str) -> (String, String) {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (program, args) = rest.split_once('"').unwrap_or((rest, ""));
        return (program.into(), args.trim().into());
    }
    let lower = line.to_ascii_lowercase();
    let end = [".exe", ".com", ".bat", ".cmd"]
        .iter()
        .filter_map(|e| lower.match_indices(e).map(|(i, _)| i + e.len()).find(|i| lower[*i..].chars().next().is_none_or(char::is_whitespace)))
        .min()
        .or_else(|| line.find(char::is_whitespace))
        .unwrap_or(line.len());
    (line[..end].into(), line[end..].trim().into())
}

/// What is left of a screen for maximised windows.
pub fn work_area(screen: Rect, top: bool, bar: f32) -> Rect {
    let bar = bar.clamp(0.0, screen.h / 2.0);
    crate::rect(screen.x, screen.y + if top { bar } else { 0.0 }, screen.w, screen.h - bar)
}

const RECYCLE_BIN: &str = "{645FF040-5081-101B-9F08-00AA002F954E}";
const USER_FILES: &str = "{59031a47-3f72-44a7-89c5-5595fe6b30ee}";

/// Whether something belongs on the desktop. `name` is its path, or `::{…}` for things that are not files. Everything
/// starts at the desktop, libraries and networks too, so most of that has to be left out: apart from files there is only
/// the recycle bin, and what the user has switched on. `hidden` is what Windows keeps about that.
pub fn on_desktop(name: &str, folders: &[String], home: &str, hidden: impl Fn(&str) -> Option<u32>) -> bool {
    let same = |a: &str, b: &str| !b.is_empty() && a.trim_end_matches('\\').to_lowercase() == b.trim_end_matches('\\').to_lowercase();
    if let Some(id) = name.strip_prefix("::") {
        return match hidden(id) {
            Some(n) => n == 0,
            None => id.eq_ignore_ascii_case(RECYCLE_BIN),
        };
    }
    if same(name, home) {
        return hidden(USER_FILES) == Some(0);
    }
    name.rsplit_once('\\').is_some_and(|(folder, _)| folders.iter().any(|f| same(folder, f)))
}

/// The left or the right half of it.
pub fn half(work: Rect, left: bool) -> Rect {
    let w = (work.w / 2.0).floor();
    if left {
        crate::rect(work.x, work.y, w, work.h)
    } else {
        crate::rect(work.x + w, work.y, work.w - w, work.h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    #[test]
    fn comes_back_after_a_crash_but_not_in_circles() {
        let mut r = Rescue::default();
        assert_eq!([r.ended(101, 0), r.ended(101, 1000), r.ended(101, 2000)], [Next::Again, Next::Again, Next::Explorer]);
        let mut r = Rescue::default();
        for minute in 0..10 {
            assert_eq!(r.ended(0xC000_0005, minute * 61_000), Next::Again, "one a minute is bad, but there still is a desktop");
        }
    }
    #[test]
    fn leaving_brings_windows_back() {
        assert_eq!(Rescue::default().ended(0, 5), Next::Explorer);
    }
    #[test]
    fn task_manager_has_the_last_word() {
        assert!(approved(None) && approved(Some(&[])) && approved(Some(&[2, 0, 0, 0])) && approved(Some(&[6])));
        assert!(!approved(Some(&[3, 0, 0, 0])) && !approved(Some(&[1])));
    }
    #[test]
    fn command_lines() {
        let s = |l: &str| split(l);
        let is = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(s(r#""C:\A b\x.exe" --tray "c d""#), is(r"C:\A b\x.exe", r#"--tray "c d""#));
        assert_eq!(s(r"C:\Program Files\A b\x.EXE /bg"), is(r"C:\Program Files\A b\x.EXE", "/bg"));
        assert_eq!(s(r"C:\my.exe files\y.exe -a"), is(r"C:\my.exe", r"files\y.exe -a"));
        assert_eq!(s(r"C:\a.executor\y.exe -a"), is(r"C:\a.executor\y.exe", "-a"));
        assert_eq!(s("rundll32 a.dll,Run"), is("rundll32", "a.dll,Run"));
        assert_eq!(s("  "), is("", ""));
        assert_eq!(s(r#""C:\open.exe"#), is(r"C:\open.exe", ""));
        assert_eq!(s("ñ.exe é"), is("ñ.exe", "é"));
    }
    #[test]
    fn only_what_belongs_on_the_desktop() {
        let folders = [r"C:\Users\Ada\Desktop".to_string(), r"C:\Users\Public\Desktop".into()];
        let show = |name: &str, set: &[(&str, u32)]| on_desktop(name, &folders, r"C:\Users\Ada", |id| set.iter().find(|s| s.0.eq_ignore_ascii_case(id)).map(|s| s.1));
        assert!(show(r"c:\users\ada\desktop\a.txt", &[]) && show(r"C:\Users\Public\Desktop\b.lnk", &[]));
        assert!(!show(r"C:\Users\Ada\OneDrive", &[]) && !show(r"C:\Users\Ada", &[]) && show(r"C:\Users\Ada", &[(USER_FILES, 0)]));
        let computer = "{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
        let name = format!("::{computer}");
        assert!(!show(&name, &[]) && !show(&name, &[(computer, 1)]) && show(&name, &[(computer, 0)]));
        let bin = format!("::{RECYCLE_BIN}");
        assert!(show(&bin, &[]) && !show(&bin, &[(RECYCLE_BIN, 1)]));
    }
    #[test]
    fn halves_leave_no_gap() {
        let (l, r) = (half(rect(-5.0, 3.0, 1081.0, 700.0), true), half(rect(-5.0, 3.0, 1081.0, 700.0), false));
        assert_eq!((l.right(), l.w + r.w, r.right(), l.h, r.h), (r.x, 1081.0, 1076.0, 700.0, 700.0));
    }
    #[test]
    fn room_for_the_bar() {
        let m = rect(2560.0, -197.0, 1080.0, 1920.0);
        assert_eq!(work_area(m, false, 60.0), rect(2560.0, -197.0, 1080.0, 1860.0));
        assert_eq!(work_area(m, true, 60.0), rect(2560.0, -137.0, 1080.0, 1860.0));
        assert_eq!(work_area(m, false, 9999.0).h, 960.0);
    }
}
