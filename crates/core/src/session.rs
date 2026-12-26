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
    fn room_for_the_bar() {
        let m = rect(2560.0, -197.0, 1080.0, 1920.0);
        assert_eq!(work_area(m, false, 60.0), rect(2560.0, -197.0, 1080.0, 1860.0));
        assert_eq!(work_area(m, true, 60.0), rect(2560.0, -137.0, 1080.0, 1860.0));
        assert_eq!(work_area(m, false, 9999.0).h, 960.0);
    }
}
