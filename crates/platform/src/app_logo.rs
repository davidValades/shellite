//! The logo of a Store app, read from its package. Asked for it, the shell first builds its own picture of the whole Start menu in
//! this process, and keeps XAML and a dozen other libraries loaded for that.
use crate::image::{self, Pixels};
use std::path::Path;

/// How well a file name suits this size. Lower is better. None: another logo, or one for other colours.
fn suits(name: &str, stem: &str, end: &str, px: u32) -> Option<(u32, u32)> {
    let middle = name.strip_prefix(stem)?.strip_suffix(end)?.strip_suffix('.')?;
    let (mut size, mut plain, mut target) = (44, true, false);
    for q in middle.trim_start_matches('.').split(['_', '.']).filter(|q| !q.is_empty()) {
        let (kind, value) = q.split_once('-')?;
        match kind {
            "targetsize" => (size, target) = (value.parse().ok()?, true),
            "scale" => size = 44 * value.parse::<u32>().ok()? / 100,
            "altform" if value == "unplated" => plain = false,
            "contrast" if value == "standard" => {}
            _ => return None,
        }
    }
    // Large enough before too small, without a plate before with one, and made for this use before made for a tile.
    let far = if size >= px { size - px } else { 10_000 + px - size };
    Some((far, u32::from(plain) * 2 + u32::from(!target)))
}
/// `logo` is what the package calls it, without the sizes that it comes in.
pub(crate) fn read(package: &str, logo: &str, px: i32) -> Option<Pixels> {
    let logo = Path::new(package).join(logo);
    let (stem, end) = (logo.file_stem()?.to_str()?.to_lowercase(), logo.extension()?.to_str()?.to_lowercase());
    let all = std::fs::read_dir(logo.parent()?).ok()?.flatten();
    let best = all.filter_map(|f| Some((suits(&f.file_name().to_str()?.to_lowercase(), &stem, &end, px as u32)?, f.path()))).min()?.1;
    image::load(best.to_str()?, px as u32).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_file_for_a_size() {
        let all = [
            "logo.scale-100.png",
            "logo.scale-200.png",
            "logo.targetsize-32.png",
            "logo.targetsize-32_altform-unplated.png",
            "logo.targetsize-32_altform-lightunplated.png",
            "logo.targetsize-48_altform-unplated.png",
            "logo.targetsize-48_altform-unplated_contrast-black.png",
            "logosmall.targetsize-40.png",
        ];
        let best = |px| all.iter().filter_map(|n| Some((suits(n, "logo", "png", px)?, *n))).min().unwrap().1;
        assert_eq!((best(32), best(40), best(64)), ("logo.targetsize-32_altform-unplated.png", "logo.scale-100.png", "logo.scale-200.png"));
        assert_eq!(best(256), "logo.scale-200.png");
        assert!(suits("logo.png", "logo", "png", 32).is_some());
    }
}
