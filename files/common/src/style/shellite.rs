//! The look of the bar this program goes with, which its settings write down for us (see `Palette::folders` there).
use super::{Style, own, palette::parse_colors, windows_looks::Look};
use std::sync::Mutex;

static LOOK: Mutex<Option<Look>> = Mutex::new(None);

fn parse(text: &str) -> Option<Look> {
    let get = |name: &str| text.lines().find_map(|l| l.trim().strip_prefix(name)?.strip_prefix('='));
    let colors = parse_colors(text);
    // Half a file would give half a look, such as dark text on a dark background.
    if colors.contains(&u32::MAX) { return None; }
    Some(Look {
        style: if get("light")? == "1" { Style::Win11Light } else { Style::Normal },
        colors,
        opacity: get("opacity").and_then(|v| v.parse::<u8>().ok()).map_or(100, |v| v.clamp(80, 100)),
    })
}

/// Follow the look in `text`, before the shared style; none or a broken one: the shared style again.
pub fn follow_look(text: Option<&str>) {
    *LOOK.lock().unwrap() = text.filter(|_| std::env::var_os("WINRUST_STYLE").is_none()).and_then(parse);
}

pub(super) fn active() -> Option<Look> { *LOOK.lock().unwrap() }

/// How opaque the windows are, percent; none while this program does not follow that bar or has a style of its own.
pub fn followed() -> Option<u8> {
    if own::active().is_some() { return None; }
    active().map(|l| l.opacity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_look_is_taken_and_half_a_one_is_not() {
        let text = "light=1\nopacity=90\nbg=102030\nline=111111\nhover=121212\nactive=131313\naccent=ff0000\ntext=000000\ndim=222222\n";
        let look = parse(text).unwrap();
        assert!(look.style == Style::Win11Light && look.opacity == 90);
        assert_eq!((look.colors[0], look.colors[4]), (0x302010, 0x0000ff));
        assert!(parse(&text.replace("light=1", "light=0")).unwrap().style == Style::Normal);
        assert_eq!(parse(&text.replace("=90", "=3")).unwrap().opacity, 80);
        assert!(parse(&text.replace("text=000000\n", "")).is_none());
        assert!(parse("").is_none() && parse("light=0").is_none());
    }
}
