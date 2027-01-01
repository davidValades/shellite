//! Colours: the accent taken from the wallpaper and the palettes built from it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}

impl Color {
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0);
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsl(self) -> (f32, f32, f32) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(rgb)
    }
}

/// The hue covering the most of an image, weighted towards colours that read as colours.
/// `None` for a grey image.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    let mut w = [0f32; 36];
    let mut sum = [(0f32, 0f32, 0f32); 36];
    let mut n = 0f32;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let c = Color { r: p[0] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[2] as f32 / 255.0, a: 1.0 };
        let (h, s, l) = c.hsl();
        n += 1.0;
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % 36;
        w[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    let smooth = |i: usize| w[i] + 0.6 * (w[(i + 1) % 36] + w[(i + 35) % 36]);
    let i = (0..36).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))?;
    if w[i] < n * 0.004 || w[i] == 0.0 {
        return None;
    }
    let c = Color { r: sum[i].0 / w[i], g: sum[i].1 / w[i], b: sum[i].2 / w[i], a: 1.0 };
    Some(vivid(c))
}

/// Same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    readable(Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68)))
}
/// Same colour, only lighter where it would be lost on dark glass. A grey one stays grey.
pub fn readable(mut out: Color) -> Color {
    // Blues and violets look darker than their lightness says.
    for _ in 0..8 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub card: Color,
    /// Buttons and the empty part of sliders, rings and switches.
    pub track: Color,
    /// What fields and pickers sit in, and what lies on top there: the chosen item.
    pub well: Color,
    pub raised: Color,
    /// Under the pointer.
    pub glow: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// Glass tint, top and bottom.
    pub tint: (Color, Color),
    /// The opaque fallback when Windows' transparency effects are off.
    pub solid: Color,
    pub rim: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
    /// With a contrast theme every surface has an edge, since all of them have the colour of the window.
    pub edges: bool,
}

impl Palette {
    /// The colours of a contrast theme: those of a window and its text, and of what is selected and its text. They are
    /// chosen by whoever needs them, so nothing is mixed or faded, and a colour alone never says anything.
    pub fn contrast([window, text, chosen, on_chosen]: [Color; 4]) -> Self {
        // Themes of one's own can have a selection that hardly differs from the window.
        let (accent, on_accent) = if chosen.contrast(window) >= 3.0 { (chosen, on_chosen) } else { (text, window) };
        Self {
            dark: window.luminance() < 0.5,
            text,
            dim: text,
            faint: text,
            card: window,
            track: window,
            well: window,
            raised: window,
            // It lies above the text.
            glow: accent.alpha(0.22),
            line: text,
            accent,
            on_accent,
            tint: (window, window),
            solid: window,
            rim: text,
            good: text,
            warn: text,
            bad: text,
            edges: true,
        }
    }
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        let (h, _, _) = accent.hsl();
        let strength = strength.clamp(0.3, 0.95);
        let on_accent = if accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
        if dark {
            let base = Color::from_hsl(h, 0.16, 0.075);
            let deep = Color::from_hsl(h, 0.20, 0.055);
            Self {
                dark,
                text: rgb(0xf6f6f8),
                dim: Color::WHITE.alpha(0.66),
                faint: Color::WHITE.alpha(0.42),
                card: Color::WHITE.alpha(0.065),
                track: Color::WHITE.alpha(0.12),
                well: Color::WHITE.alpha(0.065),
                raised: Color::WHITE.alpha(0.17),
                glow: Color::WHITE.alpha(0.065),
                line: Color::WHITE.alpha(0.09),
                accent,
                on_accent,
                tint: (base.alpha(strength), deep.alpha((strength + 0.08).min(0.97))),
                solid: Color::from_hsl(h, 0.10, 0.09),
                rim: Color::WHITE.alpha(0.16),
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
                edges: false,
            }
        } else {
            // White glass needs more body than black, or a dark wallpaper makes it look dirty.
            let strength = 1.0 - (1.0 - strength) * 0.62;
            let base = Color::from_hsl(h, 0.30, 0.97);
            let mut accent = accent;
            while accent.contrast(Color::WHITE) < 4.5 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            Self {
                dark,
                text: rgb(0x16161a),
                dim: Color::BLACK.alpha(0.62),
                faint: Color::BLACK.alpha(0.44),
                card: Color::WHITE.alpha(0.46),
                track: Color::BLACK.alpha(0.08),
                well: Color::BLACK.alpha(0.055),
                raised: Color::WHITE.alpha(0.88),
                glow: Color::BLACK.alpha(0.045),
                line: Color::BLACK.alpha(0.08),
                accent,
                on_accent: Color::WHITE,
                tint: (base.alpha(strength), base.mix(Color::from_hsl(h, 0.35, 0.9), 0.6).alpha((strength + 0.06).min(0.97))),
                solid: Color::from_hsl(h, 0.16, 0.95),
                rim: Color::WHITE.alpha(0.7),
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xdc2626),
                edges: false,
            }
        }
    }
    /// Around the windows of other programs: the line of the one in front, that of the others, the title bar and its text.
    pub fn frames(&self) -> [Color; 4] {
        let title = self.solid.mix(self.accent, 0.10);
        let mut text = self.text;
        let end = if self.dark { Color::WHITE } else { Color::BLACK };
        while text.contrast(title) < 4.5 && text != end {
            text = if text.contrast(end) < 1.05 { end } else { text.mix(end, 0.2) };
        }
        [self.accent, self.solid.mix(self.text, 0.22), title, text]
    }
    /// These colours for the folder windows, which paint everything opaque: what is glass here lies on the plain
    /// background there. `tint` is that of the settings, none without transparency; see `folder_opacity`.
    pub fn folders(&self, tint: Option<f32>) -> String {
        let on = |c: Color| self.solid.mix(c.alpha(1.0), c.a);
        let active = if self.edges { self.accent.alpha(0.35) } else { self.track };
        let mut out = format!("light={}\nopacity={}\n", u8::from(!self.dark), tint.map_or(100, folder_opacity));
        for (name, c) in [("bg", self.solid), ("line", on(self.line)), ("hover", on(self.glow)), ("active", on(active)), ("accent", self.accent), ("text", self.text), ("dim", on(self.dim))] {
            out += &format!("{name}={}\n", c.hex().trim_start_matches('#'));
        }
        out
    }
}

/// Percent. There is no blur behind those windows, so the clearest glass still leaves names that can be read.
fn folder_opacity(tint: f32) -> u8 {
    (80.0 + 20.0 * ((tint - 0.3) / 0.65).clamp(0.0, 1.0)).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn titles_of_other_windows_can_be_read_with_any_accent() {
        for hue in 0..36 {
            for (s, l) in [(0., 0.), (0., 1.), (1., 0.2), (1., 0.5), (0.8, 0.9)] {
                for dark in [true, false] {
                    let [active, other, title, text] = Palette::new(dark, Color::from_hsl(hue as f32 / 36., s, l), 0.62).frames();
                    assert!(text.contrast(title) >= 4.5, "{hue} {s} {l} {dark}");
                    assert!([active, other, title, text].iter().all(|c| c.a == 1.0));
                }
            }
        }
    }
    #[test]
    fn folder_windows_get_readable_colours_in_both_themes() {
        for (dark, accent) in [(true, 0xd76689), (true, 0x7aa2f7), (false, 0xfbbf24), (false, 0x10ff80)] {
            let text = Palette::new(dark, rgb(accent), 0.62).folders(Some(0.62));
            let get = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('=')).unwrap();
            let colour = |name: &str| Color::parse(get(name)).unwrap();
            assert_eq!(get("light"), if dark { "0" } else { "1" });
            for bg in ["bg", "hover", "active"] {
                assert!(colour("text").contrast(colour(bg)) >= 7.0, "{text}");
            }
            assert!(colour("dim").contrast(colour("bg")) >= 4.5, "{text}");
            assert!(colour("accent").contrast(colour("bg")) >= 3.0, "{text}");
        }
    }
    #[test]
    fn folder_windows_are_never_too_clear_to_read() {
        assert_eq!([0.0, 0.3, 0.62, 0.95, 1.0].map(folder_opacity), [80, 80, 90, 100, 100]);
        assert!(Palette::new(true, rgb(0x7aa2f7), 0.3).folders(None).contains("opacity=100\n"));
    }
    #[test]
    fn hsl_round_trip() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex());
        }
    }
    #[test]
    fn a_dull_colour_becomes_readable_and_keeps_its_hue() {
        let c = readable(rgb(0x7b797d));
        assert!(c.contrast(rgb(0x131318)) >= 5.0);
        assert!(c.hsl().1 < 0.1, "grey stays grey");
        assert_eq!(readable(Color::WHITE), Color::WHITE);
    }
    #[test]
    fn accent_follows_the_image() {
        let img = |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
    }
    #[test]
    fn text_is_readable_on_every_accent() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                assert!(p.text.contrast(p.solid) > 7.0);
                assert!(p.on_accent.contrast(p.accent) > 3.0, "hue {h} dark {dark}: {}", p.on_accent.contrast(p.accent));
            }
        }
    }

    #[test]
    fn a_contrast_theme_keeps_its_own_colours() {
        // Aquatic, Desert, Dusk, Night sky, and one whose selection looks like its window.
        let themes = [
            [0x202020, 0xffffff, 0x8ee3f0, 0x263b50],
            [0xfffaef, 0x3d3d3d, 0x903909, 0xfff5e3],
            [0x2d3236, 0xffffff, 0xa1bfde, 0x212d3b],
            [0x000000, 0xffffff, 0xd6b4fd, 0x2b2b2b],
            [0x000000, 0xffff00, 0x101010, 0xffffff],
        ];
        for t in themes {
            let p = Palette::contrast(t.map(rgb));
            let plain = [p.text, p.dim, p.faint, p.line, p.rim, p.good, p.warn, p.bad];
            assert!(plain.iter().all(|c| *c == rgb(t[1])) && p.edges, "{t:x?}");
            for ground in [p.solid, p.card, p.track, p.well, p.raised, p.tint.0, p.tint.1] {
                assert!(ground == rgb(t[0]) && p.text.contrast(ground) >= 7.0 && p.accent.contrast(ground) >= 3.0, "{t:x?}");
            }
            assert!(p.on_accent.contrast(p.accent) >= 4.5, "{t:x?}");
            // Under the pointer the text can still be read.
            assert!(p.text.mix(p.accent, p.glow.a).contrast(p.solid.mix(p.accent, p.glow.a)) >= 4.5, "{t:x?}");
            assert!(p.dark == (t[0] != 0xfffaef) && !p.folders(None).is_empty());
        }
        assert!(!Palette::new(true, rgb(0x7aa2f7), 0.5).edges);
    }
}
