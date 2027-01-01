//! Files that Windows shows like a folder, in a window of Explorer: archives, cabinets and saved searches.
//! The program chosen for them counts: with another one for archives they stay files.
use std::path::Path;
use windows::{core::{HSTRING, PWSTR}, Win32::UI::Shell::{ASSOCF_NONE, ASSOCSTR_PROGID, AssocQueryStringW}};

/// What Windows calls them. A program that somebody chooses for one of the endings has a name of its own.
const KINDS: [&str; 4] = ["CompressedFolder", "ArchiveFolder", "CABFolder", "SearchFolder"];
const ENDINGS: [&str; 14] = ["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "cab", "search-ms"];

fn ending(path: &Path) -> Option<&'static str> {
    let e = path.extension()?;
    ENDINGS.into_iter().find(|known| e.eq_ignore_ascii_case(known))
}

fn chosen(ending: &str) -> Option<String> {
    let mut kind = [0u16; 128];
    let mut n = kind.len() as u32;
    unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_PROGID, &HSTRING::from(format!(".{ending}")), None, Some(PWSTR(kind.as_mut_ptr())), &mut n).ok().ok()?; }
    String::from_utf16(kind.split(|&c| c == 0).next()?).ok()
}

/// A file that would open in Explorer. Reads the disk only for one of the known endings.
pub fn explorers(path: &Path) -> bool { explorers_with(path, chosen) }

fn explorers_with(path: &Path, chosen: impl FnOnce(&str) -> Option<String>) -> bool {
    ending(path).is_some_and(|e| path.is_file() && chosen(e).is_some_and(|k| KINDS.iter().any(|kind| k.eq_ignore_ascii_case(kind))))
}

/// By its name it may need the view of Windows. Files has a view of its own for a .zip.
pub(crate) fn may_need_windows(path: &Path) -> bool { ending(path).is_some_and(|e| e != "zip") }

/// One that Files shows with the view of Windows, in a window of its own.
pub fn needs_windows(path: &Path) -> bool { may_need_windows(path) && explorers(path) }

/// The same for one that somebody hands to Files. With several programs and none chosen Windows asks, and the answer for
/// this once is written down nowhere: the start itself is the answer then.
pub fn handed(path: &Path) -> bool { handed_with(path, chosen) }

fn handed_with(path: &Path, chosen: impl FnOnce(&str) -> Option<String>) -> bool {
    may_need_windows(path) && explorers_with(path, |e| chosen(e).map(|k| if k == "Unknown" { KINDS[1].into() } else { k }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_explorer_would_show_is_a_folder() {
        let dir = std::env::temp_dir().join(format!("shellite-archive-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder.7z")).unwrap();
        for name in ["a, b.ZIP", "b.7z", "c.tar.gz", "d.CAB", "e.search-ms", "f.txt"] { std::fs::write(dir.join(name), b"").unwrap(); }
        for (name, kind) in [("a, b.ZIP", "CompressedFolder"), ("b.7z", "archivefolder"), ("c.tar.gz", "ArchiveFolder"), ("d.CAB", "CABFolder"), ("e.search-ms", "SearchFolder")] {
            assert!(explorers_with(&dir.join(name), |_| Some(kind.into())), "{name}");
            for other in [Some("7-Zip.7z".to_owned()), Some("WinRAR".into()), None] {
                assert!(!explorers_with(&dir.join(name), |_| other), "{name}");
            }
        }
        let several = dir.join("b.7z");
        assert!(handed_with(&several, |_| Some("Unknown".into())) && !explorers_with(&several, |_| Some("Unknown".into())));
        assert!(!handed_with(&several, |_| Some("7-Zip.7z".into())));
        for name in ["f.txt", "folder.7z", "gone.rar"] {
            assert!(!explorers_with(&dir.join(name), |_| panic!("nothing to ask")), "{name}");
        }
        assert!(!may_need_windows(Path::new("a.zip")) && may_need_windows(Path::new("a.Rar")) && !may_need_windows(Path::new("rar")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
