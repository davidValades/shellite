//! Desktop account glyphs. Rasterise once per requested DPI and reuse the result.
type Rgb = [u8; 3];

/// A square of premultiplied BGRA, or an empty buffer for unsupported input.
/// Coordinates below are in a 64-unit design grid, independent of desktop scaling.
pub fn icon(kind: &str, size: u32) -> Vec<u8> {
    let paint = match kind {
        "mail" => mail,
        "calendar" => calendar,
        "github" => github,
        _ => return Vec::new(),
    };
    if !(1..=512).contains(&size) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    // Coverage samples include transparent pixels in the divisor, so there is
    // no second alpha multiplication and no fringe on light wallpapers.
    let samples = if size <= 64 { 4 } else { 2 };
    let count = samples * samples;
    let step = 64.0 / (size * samples) as f32;
    for row in 0..size {
        for col in 0..size {
            let mut sum = [0; 4];
            for v in 0..samples {
                for u in 0..samples {
                    let x = ((col * samples + u) as f32 + 0.5) * step;
                    let y = ((row * samples + v) as f32 + 0.5) * step;
                    if let Some([r, g, b]) = paint(x, y) {
                        sum[0] += b as u32;
                        sum[1] += g as u32;
                        sum[2] += r as u32;
                        sum[3] += 255;
                    }
                }
            }
            out.extend(sum.map(|value| ((value + count / 2) / count) as u8));
        }
    }
    out
}

fn shade(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| (a[i] as f32 * (1.0 - t) + b[i] as f32 * t + 0.5) as u8)
}

fn rect(x: f32, y: f32, [l, t, r, b]: [f32; 4], radius: f32) -> bool {
    let dx = x - x.clamp(l + radius, r - radius);
    let dy = y - y.clamp(t + radius, b - radius);
    dx * dx + dy * dy <= radius * radius
}

fn mail(x: f32, y: f32) -> Option<Rgb> {
    if !rect(x, y, [3., 11., 61., 54.], 6.) {
        return None;
    }
    let d = (x - 32.).abs();
    let flap = 36.0 - 0.72 * (d * d + 4.).sqrt();
    let seam = 31.0 + 0.76 * d;
    Some(if y < flap {
        shade([246, 252, 255], [172, 210, 249], (y - 11.) / 26.)
    } else if y < flap + 2.2 {
        [20, 72, 152]
    } else if y > seam + 0.9 {
        shade([45, 136, 222], [18, 74, 163], (x + y - 45.) / 64.)
    } else if y > seam {
        [21, 86, 175]
    } else {
        shade([75, 181, 244], [26, 95, 188], (y - 15.) / 40.)
    })
}

fn calendar(x: f32, y: f32) -> Option<Rgb> {
    let d = (x - 32.).abs();
    if rect(d, y, [12., 3., 16., 15.], 2.) {
        return Some(shade([220, 228, 238], [100, 117, 143], (d - 12.) / 4.));
    }
    if !rect(x, y, [6., 7., 58., 59.], 6.) {
        return None;
    }
    if y < 22. {
        return Some(shade([213, 78, 70], [159, 39, 48], (x + 2. * y - 20.) / 80.));
    }
    if y > 56. {
        return Some([164, 179, 201]);
    }
    // A month grid rather than a hard-coded day that would go stale at midnight.
    if rect(x, y, [32., 35., 43., 45.], 2.0) {
        return Some([191, 55, 55]);
    }
    let col = ((x - 15.5) / 11.).round();
    let row = ((y - 30.) / 10.).round();
    if (0.0..=3.0).contains(&col) && (0.0..=2.0).contains(&row) && (x - 15.5 - col * 11.).abs() < 3. && (y - 30. - row * 10.).abs() < 2. {
        return Some([67, 83, 106]);
    }
    Some(shade([255, 255, 255], [217, 226, 238], (y - 22.) / 40.))
}

fn github(x: f32, y: f32) -> Option<Rgb> {
    let d = (x - 32.).abs();
    let r2 = d * d + (y - 32.).powi(2);
    if r2 > 29.5 * 29.5 {
        return None;
    }
    let paper = [246, 248, 252];
    let u = (d / 17.6).powi(2);
    let v = ((y - 30.) / 13.5).powi(2);
    let head = u + v - 0.46 * u * v.min(1.) <= 1.;
    let ear = y >= 14. + 0.052 * (d - 15.).powi(2) && d < 15.7 - 0.085 * (y - 19.).powi(2) && y < 25.;
    let body = y > 41. && d < 7. - 0.087 * (48. - y).max(0.).powi(2);
    let t = ((x - 11.) / 11.).clamp(0., 1.);
    let tail_y = 43. + 6. * t * t * (3. - 2. * t) - 0.08 * (x - 22.).max(0.).powi(2);
    let tail = (10.0..27.0).contains(&x) && (y - tail_y).abs() < 1.9 * ((x - 10.) / 5.).min(1.);
    Some(if r2 > 28. * 28. || head || ear || body || tail { paper } else { [31, 35, 40] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_premultiplied_at_fractional_and_whole_scales() {
        for kind in ["mail", "calendar", "github"] {
            for size in [16, 24, 32, 40, 48, 60, 72, 96] {
                let pixels = icon(kind, size);
                assert_eq!(pixels.len(), (size * size * 4) as usize);
                assert_eq!(pixels[..4], [0; 4]);
                let mut partial = false;
                let mut opaque = 0;
                for bgra in pixels.chunks_exact(4) {
                    assert!(bgra[..3].iter().all(|v| *v <= bgra[3]));
                    partial |= (1..255).contains(&bgra[3]);
                    opaque += u32::from(bgra[3] == 255);
                }
                assert!(partial && opaque > size * size / 3, "{kind} at {size}px");
            }
        }
    }

    #[test]
    fn rejects_invalid_requests_before_allocating() {
        assert!(icon("unknown", 48).is_empty());
        assert!(icon("mail", 0).is_empty());
        assert!(icon("calendar", u32::MAX).is_empty());
    }
}
