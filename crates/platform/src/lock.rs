//! The picture of the lock screen.
use std::path::Path;
use windows::core::*;
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;

/// Nothing if Windows does not say, as with a show of several or the pictures of the day.
pub fn picture() -> Option<String> {
    let url = LockScreen::OriginalImageFile().ok()?.RawUri().ok()?;
    from_url(&url.to_string_lossy())
}
/// Whether the pictures change by themselves: a show of several, or those of the day. Only Windows can bring these back
/// after one picture has taken their place, so this may be said too often, but not too seldom.
pub fn changing() -> bool {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    const P: &str = r"Software\Microsoft\Windows\CurrentVersion\";
    let on = |key: &str, name| crate::util::reg_u32(HKEY_CURRENT_USER, &format!("{P}{key}"), name) == Some(1);
    picture().is_none() || on("ContentDeliveryManager", "RotatingLockScreenEnabled") || on("Lock Screen", "SlideshowEnabled")
}
/// Windows gives a plain path for its own pictures and a URL for others.
/// `PathCreateFromUrlW` reads letters beyond A to Z as if they were ANSI.
fn from_url(url: &str) -> Option<String> {
    if Path::new(url).is_absolute() {
        return Some(url.into());
    }
    let mut rest = url.strip_prefix("file:///")?.bytes();
    let mut out = vec![];
    while let Some(b) = rest.next() {
        out.push(match b {
            b'%' => {
                let mut digit = || (rest.next()? as char).to_digit(16);
                (digit()? * 16 + digit()?) as u8
            }
            b'/' => b'\\',
            b => b,
        });
    }
    String::from_utf8(out).ok().filter(|p| !p.is_empty())
}
/// What Windows takes for it.
pub fn fits(path: &str) -> bool {
    let end = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase());
    end.is_some_and(|e| ["jpg", "jpeg", "png", "bmp"].contains(&e.as_str()))
}
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    Cancelled,
    Failed,
}

fn replace(confirmed: bool, changing: impl FnOnce() -> bool, ask: impl FnOnce() -> bool, write: impl FnOnce() -> bool) -> Outcome {
    if !confirmed && changing() && !ask() {
        return Outcome::Cancelled;
    }
    if write() {
        Outcome::Applied
    } else {
        Outcome::Failed
    }
}

/// Check after opening the file, since a slideshow may have started while the picker was open.
/// Wait for Windows to report the new picture even when the write succeeded.
pub fn set(path: &str, confirmed: bool, ask: impl FnOnce() -> bool) -> Outcome {
    if cfg!(test) || crate::desktop::testing() || !fits(path) || !Path::new(path).is_file() {
        return Outcome::Failed;
    }
    let Ok(file) = StorageFile::GetFileFromPathAsync(&HSTRING::from(path)).and_then(|op| op.join()) else {
        return Outcome::Failed;
    };
    replace(confirmed, changing, ask, || LockScreen::SetImageFileAsync(&file).and_then(|op| op.join()).is_ok() && shows(path, picture, || std::thread::sleep(std::time::Duration::from_millis(100))))
}
/// Whether Windows says that it is this picture, or a copy of it. It may need a moment.
fn shows(path: &str, now: impl Fn() -> Option<String>, pause: impl FnMut()) -> bool {
    verify(path, now, pause, equal_bytes)
}

fn equal_bytes(a: &str, b: &str, mut size: u64) -> std::io::Result<bool> {
    use std::io::Read;
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    let (mut x, mut y) = ([0; 16384], [0; 16384]);
    while size > 0 {
        let n = size.min(x.len() as u64) as usize;
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        size -= n as u64;
    }
    Ok(a.read(&mut x[..1])? == 0 && b.read(&mut y[..1])? == 0)
}

fn verify(path: &str, now: impl Fn() -> Option<String>, mut pause: impl FnMut(), mut compare: impl FnMut(&str, &str, u64) -> std::io::Result<bool>) -> bool {
    let stamp = |p: &str| {
        let m = std::fs::metadata(p).ok()?;
        Some((m.len(), m.modified().ok()?))
    };
    let mut last = None;
    let mut same = |p: String| {
        if p.eq_ignore_ascii_case(path) {
            return true;
        }
        let (Some(a), Some(b)) = (stamp(path), stamp(&p)) else { return false };
        let pair = (p, a, b);
        if a.0 != b.0 || a.0 == 0 || last.as_ref() == Some(&pair) {
            return false;
        }
        match compare(path, &pair.0, a.0) {
            Ok(true) => return true,
            Ok(false) => last = Some(pair),
            Err(_) => {}
        }
        false
    };
    for _ in 0..20 {
        if now().is_some_and(&mut same) {
            return true;
        }
        pause();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slideshow_started_while_picking_needs_consent() {
        for (confirmed, changing, answer, expected) in [(false, true, false, false), (false, true, true, true), (true, true, false, true), (false, false, false, true)] {
            let (mut asked, mut wrote) = (false, false);
            let result = replace(
                confirmed,
                || changing,
                || {
                    asked = true;
                    answer
                },
                || {
                    wrote = true;
                    true
                },
            );
            assert_eq!(asked, !confirmed && changing);
            assert_eq!(wrote, expected);
            assert_eq!(result, if expected { Outcome::Applied } else { Outcome::Cancelled });
        }
        assert_eq!(replace(false, || false, || unreachable!(), || false), Outcome::Failed);
    }

    #[test]
    fn a_different_copy_is_read_once_until_it_changes() {
        let dir = std::env::temp_dir().join(format!("shellite-lock-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (source, copy) = (dir.join("source.jpg"), dir.join("copy.jpg"));
        let bytes = vec![42; 256 * 1024 + 1];
        std::fs::write(&source, &bytes).unwrap();
        std::fs::write(&copy, b"short").unwrap();
        let mut comparisons = 0;
        let mut poll = 0;
        let found = verify(
            &source.to_string_lossy(),
            || Some(copy.to_string_lossy().into_owned()),
            || {
                poll += 1;
                if poll == 2 {
                    let mut different = bytes.clone();
                    *different.last_mut().unwrap() = 0;
                    std::fs::write(&copy, different).unwrap();
                } else if poll == 9 {
                    std::fs::write(&source, b"replacement").unwrap();
                    std::fs::write(&copy, b"replacement").unwrap();
                }
            },
            |a, b, size| {
                comparisons += 1;
                equal_bytes(a, b, size)
            },
        );
        assert!(found);
        assert_eq!(poll, 9);
        assert_eq!(comparisons, 2, "short file skipped, different pair once, replacement once");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_what_windows_can_show_is_sent() {
        assert!(fits(r"C:\a\b.JPG") && fits("x.png") && !fits("x.jxl") && !fits("x") && !fits("x.webp"));
        assert_eq!(from_url("file:///C:/My%20pictures/%C3%A9.jpg").as_deref(), Some(r"C:\My pictures\é.jpg"));
        assert_eq!(from_url(r"C:\WINDOWS\Web\50%25.jpg").as_deref(), Some(r"C:\WINDOWS\Web\50%25.jpg"));
        assert!(from_url("https://example.com/a.jpg").is_none() && from_url("file:///C:/%4").is_none());
        let real = r"C:\Windows\Web\Screen\img100.jpg";
        assert_eq!(set(real, false, || unreachable!()), Outcome::Failed);
    }
    #[test]
    fn it_is_only_done_once_windows_says_so() {
        let dir = std::env::temp_dir().join(format!("shellite-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, what: &str| {
            let p = dir.join(name);
            std::fs::write(&p, what).unwrap();
            p.to_string_lossy().into_owned()
        };
        let (new, copy, old) = (file("new.jpg", "new"), file("copy.jpg", "new"), file("old.jpg", "old"));
        let waited = std::cell::Cell::new(0);
        // `after`: how often Windows still names the old one.
        let says = |after: u32, then: Option<&str>| {
            waited.set(0);
            let now = || if waited.get() < after { Some(old.clone()) } else { then.map(String::from) };
            shows(&new, now, || waited.set(waited.get() + 1))
        };
        assert!(says(0, Some(&new)) && says(0, Some(&new.to_uppercase())) && says(0, Some(&copy)) && says(3, Some(&new)));
        assert!(!says(0, Some(&old)), "somebody else decides");
        assert_eq!(waited.get(), 20);
        assert!(!says(0, None) && !says(0, Some(r"C:\nowhere\x.jpg")), "a show of several is still on");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// Only reads.
    #[test]
    fn this_computer_says_which_it_is() {
        println!("{:?} {} {:?}", picture(), changing(), LockScreen::OriginalImageFile().and_then(|u| u.RawUri()));
    }
}
