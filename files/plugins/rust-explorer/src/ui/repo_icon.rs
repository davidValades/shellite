//! The Repositories branch grows once on entry. Menus always show the finished icon.
use super::*;
use crate::ownstyle::IconMotion;

thread_local! { static START: Cell<Option<u64>> = const { Cell::new(None) }; }

fn motion() -> Option<IconMotion> {
    ownstyle::icon_motion().filter(|_| winrust_common::motion::enabled())
}

pub(super) fn enter() {
    START.set(motion().map(|_| now()));
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Branch { length: f32, node: f32 }

pub(crate) const FULL: Branch = Branch { length: 1., node: 1. };

fn sample(elapsed: u64, motion: IconMotion) -> Branch {
    // Leave the last fifth of the gesture for the new node to settle.
    let t = elapsed as f32 / motion.enter as f32;
    if t >= 1. { return FULL; }
    let length = ease((t / 0.78).min(1.));
    let node = if motion.calm {
        ease(((t - 0.66) / 0.34).max(0.))
    } else if t < 0.86 {
        1.17 * ease(((t - 0.66) / 0.20).max(0.))
    } else {
        1.17 - 0.17 * ease((t - 0.86) / 0.14)
    };
    Branch { length, node }
}

pub(super) fn frame(hot: bool) -> Branch {
    let Some(start) = START.get() else { return FULL; };
    let elapsed = now().saturating_sub(start);
    advance(elapsed, motion().filter(|_| hot))
}

fn advance(elapsed: u64, motion: Option<IconMotion>) -> Branch {
    if let Some(m) = motion.filter(|m| elapsed < m.enter) {
        BUSY.set(true);
        return sample(elapsed, m);
    }
    START.set(None);
    FULL
}

/// First part of M6 15 C13.5 15 18 12.5 18 6.25, split at t by de Casteljau.
fn curve(t: f32) -> [(f32, f32); 3] {
    let lerp = |(x, y): (f32, f32), (u, v): (f32, f32)| (x + (u - x) * t, y + (v - y) * t);
    let a = lerp((6., 15.), (13.5, 15.));
    let b = lerp((13.5, 15.), (18., 12.5));
    let c = lerp((18., 12.5), (18., 6.25));
    let d = lerp(a, b);
    [a, d, lerp(d, lerp(b, c))]
}

/// The caller has selected the icon font for the plain GDI fallback.
pub(crate) unsafe fn draw(dc: HDC, r: RECT, size: i32, ink: u32, branch: Branch) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let k = size as f32 / 24.;
    let x = |v: f32| (r.left + r.right) as f32 * 0.5 + (v - 12.) * k;
    let y = |v: f32| (r.top + r.bottom) as f32 * 0.5 + (v - 12.) * k;
    let argb = 0xff00_0000 | (ink & 255) << 16 | (ink & 0xff00) | (ink >> 16 & 255);
    let (mut g, mut pen, mut path) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
    let ready = GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null()
        && GdipCreatePen1(argb, 1.8 * k, UnitPixel, &mut pen) == 0 && !pen.is_null()
        && GdipCreatePath(FillModeWinding, &mut path) == 0 && !path.is_null();
    if ready {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        // One antialiased path avoids a separate GDI+ flush for every stroke.
        let ring = |cx, cy| {
            let d = 2.25 * k;
            GdipAddPathEllipse(path, x(cx) - d, y(cy) - d, d * 2., d * 2.);
        };
        GdipAddPathLine(path, x(6.), y(6.25), x(6.), y(17.75));
        ring(6., 4.);
        ring(6., 20.);
        if branch.length > 0. {
            let [(a, b), (c, d), (e, f)] = curve(branch.length);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipStartPathFigure(path);
            GdipAddPathBezier(path, x(6.), y(15.), x(a), y(b), x(c), y(d), x(e), y(f));
        }
        if branch.node == 1. { ring(18., 4.); }
        GdipDrawPath(g, pen, path);
        if branch.node > 0. && branch.node != 1. {
            let d = 2.25 * k * branch.node;
            GdipSetPenWidth(pen, 1.8 * k * branch.node);
            GdipDrawEllipse(g, pen, x(18.) - d, y(4.) - d, d * 2., d * 2.);
        }
    }
    if !path.is_null() { GdipDeletePath(path); }
    if !pen.is_null() { GdipDeletePen(pen); }
    if !g.is_null() { GdipDeleteGraphics(g); }
    if !ready { text(dc, "\u{E943}", r, ink, DT_CENTER); }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: IconMotion = IconMotion { calm: false, enter: 500, leave: 200 };

    #[test]
    fn the_branch_precedes_the_node_and_settles_once() {
        assert_eq!(sample(0, NORMAL), Branch { length: 0., node: 0. });
        let growing = sample(200, NORMAL);
        assert!(growing.length > 0. && growing.length < 1.);
        assert_eq!(growing.node, 0.);
        assert!(sample(430, NORMAL).node > 1.);
        let calm = IconMotion { calm: true, ..NORMAL };
        assert!((0.0..=1.0).contains(&sample(430, calm).node));
        assert_eq!(sample(500, NORMAL), FULL);
        assert_eq!(sample(2000, calm), FULL);
    }

    #[test]
    fn leaving_or_disabling_motion_ends_the_frame_requests() {
        for (elapsed, motion) in [(500, Some(NORMAL)), (100, None)] {
            START.set(Some(0));
            BUSY.set(false);
            assert_ne!(advance(100, Some(NORMAL)), FULL);
            assert!(BUSY.replace(false));
            assert_eq!(advance(elapsed, motion), FULL);
            assert_eq!(START.get(), None);
            assert_eq!(frame(true), FULL);
            assert!(!BUSY.get());
        }
    }

    #[test]
    fn branch_stays_in_its_slot_at_different_scales() {
        gdiplus_start();
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            let bmp = CreateBitmap(48, 48, 1, 32, ptr::null());
            let old = SelectObject(dc, bmp);
            for size in [17, 18, 27, 36] {
                let pixels = |branch| {
                    PatBlt(dc, 0, 0, 48, 48, BLACKNESS);
                    draw(dc, rc(0, 0, 48, 48), size, 0xffffff, branch);
                    let mut right = 0;
                    let mut left = 0;
                    for y in 0..48 {
                        for x in 0..48 {
                            if GetPixel(dc, x, y) == 0 { continue; }
                            assert!((x * 2 - 47_i32).abs().max((y * 2 - 47_i32).abs()) <= size + 1);
                            if x >= 24 { right += 1; } else { left += 1; }
                        }
                    }
                    (left, right)
                };
                let (stem, start) = pixels(sample(0, NORMAL));
                let (_, mid) = pixels(sample(220, NORMAL));
                let (_, end) = pixels(FULL);
                assert!(stem > 0 && start == 0 && mid > 0 && end > mid);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }
}
