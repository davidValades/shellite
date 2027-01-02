//! Save As selects a path. Only the host knows its default extension, overwrite policy and file format.
use std::path::{Component, Path, PathBuf, Prefix};

/// Only accept one ordinary name. A whole path is another matter, see `full_path`.
pub fn valid_name(name: &str) -> bool {
    if name.is_empty() || name.ends_with(['.', ' ']) || name.encode_utf16().count() > 255
        || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || name.chars().any(|c| c < ' ') { return false; }
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    !matches!(stem.as_str(), "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$")
        && !matches!(port, Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

/// Never send UNC, device or drive-relative paths to the hidden dialog.
pub fn local(path: &Path) -> bool {
    path.is_absolute() && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
}

/// A whole path in place of the name, as the dialog of Windows takes it too. Quotes around it come with "Copy as path".
pub fn full_path(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    let text = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(text);
    let path: PathBuf = Path::new(text).components().collect(); // with the separators of Windows
    (!text.contains('"') && local(&path) && path.file_name().and_then(|n| n.to_str()).is_some_and(valid_name)).then_some(path)
}

/// EM_SETSEL counts UTF-16 code units. Leave the extension out of the initial selection.
pub fn selection(name: &str) -> isize {
    let stem = name.rsplit_once('.').filter(|(s, _)| !s.is_empty()).map_or(name, |(s, _)| s);
    stem.encode_utf16().count() as isize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file_in_the_chosen_folder() {
        for name in ["v1", "Mi versión 2.html", "a.b.c", ".env", "COM10", "東京"] { assert!(valid_name(name), "{name}"); }
        for name in ["", " ", ".", "..", "aux.", "prn.txt", "NUL .txt", "COM¹", "lpt9.foo", "x:y", "*.txt", r"..\x",
            r"\\server\share", "a/b", "a\0b", "end ", "\"one\" \"two\""] { assert!(!valid_name(name), "{name}"); }
        assert!(!valid_name(&"x".repeat(256)));
        assert!(local(Path::new(r"C:\Descargas")));
        for path in [r"\\server\share", r"\\?\C:\", r"\\.\NUL", "D:tmp", r"\tmp"] { assert!(!local(Path::new(path))); }
    }

    #[test]
    fn a_whole_path_in_place_of_the_name() {
        for text in [r"C:\Mis fotos\v1.png", r#" "C:\Mis fotos\v1.png" "#, "C:/Mis fotos/v1.png"] {
            assert_eq!(full_path(text), Some(PathBuf::from(r"C:\Mis fotos\v1.png")), "{text}");
        }
        for text in ["", "v1.png", r"fotos\v1.png", r"\fotos\v1.png", "C:v1.png", r"C:\", r"C:\fotos\..", r"C:\fotos\a:b", r"C:\fotos\*.png", r"C:\fotos\NUL",
            r"\\server\share\v1.png", r"\\?\C:\v1.png", r#""C:\a.png" "C:\b.png""#] { assert_eq!(full_path(text), None, "{text}"); }
    }

    #[test]
    fn selects_only_the_stem_when_there_is_a_suffix() {
        assert_eq!(selection("v1"), 2);
        assert_eq!(selection("a📎.html"), 3);
        assert_eq!(selection("datos.tar.gz"), 9);
        assert_eq!(selection(".gitignore"), 10);
    }
}
