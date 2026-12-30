//! A single outline for the liquid in the performance editor. Each icon
//! contributes a soft disk. Their sum grows a neck on approach and pinches
//! it off on separation, including when one icon passes above another.
use smooth_shapes::Rect;
use windows_numerics::Vector2;

const STEP: f32 = 2.;
const LEVEL: f32 = 0.25;

pub(super) fn contours(drops: &[(Rect, f32)], mut draw: impl FnMut(&[Vector2])) {
    if drops.is_empty() {
        return;
    }
    // Only sample the small band occupied by the preview. Keep the lattice
    // fixed in panel coordinates, with a ring of outside samples on every side.
    let bound = |f: fn(Rect) -> f32| drops.iter().map(|(r, _)| f(*r)).fold(f32::INFINITY, f32::min);
    let margin = -bound(|r| -r.h) + STEP;
    let x = ((bound(|r| r.x) - margin) / STEP).floor() * STEP;
    let y = ((bound(|r| r.y) - margin) / STEP).floor() * STEP;
    let w = ((-bound(|r| -r.right()) + margin - x) / STEP).ceil() as usize + 1;
    let h = ((-bound(|r| -r.bottom()) + margin - y) / STEP).ceil() as usize + 1;
    let mut field = vec![0f32; w * h];
    let mut row = vec![0.; w];
    for &(r, weight) in drops {
        let radius = r.h / 2.;
        let half = (r.w / 2. - radius).max(0.);
        // Separable Gaussian. A capsule is a disk swept along a horizontal line.
        let k = LEVEL.ln() / (radius * radius);
        for (i, sample) in row.iter_mut().enumerate() {
            let dx = ((x + STEP * i as f32 - r.cx()).abs() - half).max(0.);
            *sample = (dx * dx * k).exp() * weight;
        }
        for (j, line) in field.chunks_exact_mut(w).enumerate() {
            let dy = y + STEP * j as f32 - r.cy();
            let strength = (dy * dy * k).exp();
            for (p, value) in line.iter_mut().zip(&row) {
                *p += strength * value;
            }
        }
    }

    // Follow each contour once. The directed grid edge always points from
    // outside to inside. Only left-to-right edges can start a new contour.
    let mut seen = vec![false; field.len()];
    let mut points = Vec::new();
    for start in w..field.len() - w {
        if seen[start] || field[start] >= LEVEL || field[start + 1] < LEVEL {
            continue;
        }
        let (mut a, mut b) = (start, start + 1);
        points.clear();
        loop {
            let t = (LEVEL - field[a]) / (field[b] - field[a]);
            let (dx, dy) = ((b % w) as i32 - (a % w) as i32, (b / w) as i32 - (a / w) as i32);
            points.push(Vector2 { X: x + STEP * ((a % w) as f32 + t * dx as f32), Y: y + STEP * ((a / w) as f32 + t * dy as f32) });
            if dx == 1 {
                seen[a] = true;
            }
            let step = dx as isize * w as isize - dy as isize;
            let (d, c) = (a.wrapping_add_signed(step), b.wrapping_add_signed(step));
            if field[c] < LEVEL {
                a = c;
            } else if field[d] >= LEVEL {
                b = d;
            } else {
                (a, b) = (d, c);
            }
            if (a, b) == (start, start + 1) {
                break;
            }
        }
        draw(&points);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;

    fn outlines(distance: f32, lift: f32) -> usize {
        let mut n = 0;
        contours(&[(rect(0., 0., 42., 42.), 1.), (rect(distance, lift, 42., 42.), 1.)], |points| {
            assert!(points.iter().all(|p| p.X.is_finite() && p.Y.is_finite()));
            assert!(points.len() > 40);
            n += 1;
        });
        n
    }

    #[test]
    fn one_rim_through_the_crossing_and_two_after_separation() {
        for i in -48..=48 {
            let dx = i as f32;
            assert_eq!(outlines(dx, -32. * (1. - (dx / 48.).abs())), 1);
        }
        assert_eq!(outlines(64., 0.), 2);
        assert_eq!(outlines(0., 56.), 2);
    }
}
