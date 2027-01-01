//! Menus and questions in the look of Shellite. The desktop and the folders are two programs, in two workspaces; this is what
//! both draw them with, so that a question looks the same wherever it comes from.
pub mod ask;
pub mod bin;
pub mod clash;
pub mod glass;
pub mod menu;
pub mod paint;

use windows::{Win32::{Foundation::*, UI::Shell::*}, core::*};

/// Why something could not be done with a file. For the codes of the copy engine Windows has no text, or that of something else
/// with the same number. `open`: what to say when somebody still uses the file, the most common of them.
pub fn reason(e: &Error, open: &str) -> String {
    let (code, text) = (e.code(), e.message());
    let used = [COPYENGINE_E_SHARING_VIOLATION_SRC, COPYENGINE_E_SHARING_VIOLATION_DEST, HRESULT::from_win32(ERROR_SHARING_VIOLATION.0), HRESULT::from_win32(ERROR_LOCK_VIOLATION.0)];
    match text.trim() {
        _ if used.contains(&code) => open.into(),
        t if t.is_empty() || code.0 as u32 >> 16 == 0x8027 => format!("0x{:08X}", code.0),
        t => t.into(),
    }
}

/// Colours are those of GDI: 0x00BBGGRR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub light: bool,
    pub bg: u32,
    pub line: u32,
    pub hover: u32,
    pub active: u32,
    pub accent: u32,
    pub text: u32,
    pub dim: u32,
}
impl Look {
    /// From what the bar writes down for the folders, see `Palette::folders` in `crates/shapes`.
    pub fn parse(text: &str) -> Option<Look> {
        let get = |name: &str| text.lines().find_map(|l| l.trim().strip_prefix(name)?.strip_prefix('='));
        let colour = |name: &str| {
            let v = u32::from_str_radix(get(name)?, 16).ok().filter(|v| *v <= 0xFFFFFF)?;
            Some((v & 0xFF) << 16 | v & 0xFF00 | v >> 16)
        };
        Some(Look {
            light: get("light")? == "1",
            bg: colour("bg")?,
            line: colour("line")?,
            hover: colour("hover")?,
            active: colour("active")?,
            accent: colour("accent")?,
            text: colour("text")?,
            dim: colour("dim")?,
        })
    }
}
impl Look {
    /// What lies on top of a window is a little lighter than the window, or in a light look darker.
    pub fn raised(self) -> Look { Look { bg: paint::mix(self.bg, self.text, 0.05), ..self } }
}
/// Until the bar has said what it looks like.
impl Default for Look {
    fn default() -> Look {
        Look { light: false, bg: 0x1A1413, line: 0x322B2A, hover: 0x322B2A, active: 0x3D3635, accent: 0xF7A27A, text: 0xF6F2F1, dim: 0xB4A8A5 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_always_a_reason() {
        let r = |c: HRESULT| reason(&c.into(), "open");
        assert_eq!((r(COPYENGINE_E_SHARING_VIOLATION_SRC), r(HRESULT::from_win32(ERROR_SHARING_VIOLATION.0))), ("open".into(), "open".into()));
        assert_eq!(r(COPYENGINE_E_REQUIRES_ELEVATION), format!("0x{:08X}", COPYENGINE_E_REQUIRES_ELEVATION.0));
        assert!(!r(E_ACCESSDENIED).starts_with("0x"));
    }
    #[test]
    fn a_whole_look_or_none() {
        let text = "light=1\nopacity=90\nbg=102030\nline=111111\nhover=121212\nactive=131313\naccent=ff0000\ntext=000000\ndim=222222\n";
        let look = Look::parse(text).unwrap();
        assert_eq!((look.light, look.bg, look.accent), (true, 0x302010, 0x0000FF));
        assert!(Look::parse(&text.replace("dim=222222\n", "")).is_none() && Look::parse(&text.replace("=102030", "=red")).is_none());
        assert!(Look::parse("").is_none());
    }
}
