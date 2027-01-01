//! Layouts in the drop at the top of a screen. Adjacent windows use the very same pixel as their boundary.
use crate::{rect, Rect};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Halves,
    Wide,
    Thirds,
    Reading,
    Quarters,
}

impl Layout {
    pub const ALL: [Self; 5] = [Self::Halves, Self::Wide, Self::Thirds, Self::Reading, Self::Quarters];

    pub fn zones(self) -> impl DoubleEndedIterator<Item = Zone> + ExactSizeIterator {
        let count = match self {
            Self::Halves | Self::Wide => 2,
            Self::Thirds | Self::Reading => 3,
            Self::Quarters => 4,
        };
        (0..count).map(move |index| Zone { layout: self, index })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Zone {
    pub layout: Layout,
    index: u8,
}

impl Zone {
    pub fn number(self) -> u8 {
        self.index + 1
    }

    /// Use the same slot number on a screen of another shape. In portrait read from top to bottom.
    pub fn place(self, work: Rect) -> Rect {
        let portrait = work.h > work.w;
        let i = self.index as usize;
        let cut = |length: f32, fraction: f32| (length * fraction).round();
        let (w, h) = (work.w, work.h);
        let (half_w, half_h) = (cut(w, 0.5), cut(h, 0.5));
        if self.layout == Layout::Quarters {
            let (x, width) = if i.is_multiple_of(2) { (0., half_w) } else { (half_w, w - half_w) };
            let (y, height) = if i < 2 { (0., half_h) } else { (half_h, h - half_h) };
            return rect(work.x + x, work.y + y, width, height);
        }
        let edges: &[f32] = match self.layout {
            Layout::Halves => &[0., 0.5, 1.],
            Layout::Wide => &[0., 0.6, 1.],
            Layout::Thirds => &[0., 1. / 3., 2. / 3., 1.],
            Layout::Reading if portrait => {
                return match i {
                    0 => rect(work.x, work.y, w, half_h),
                    1 => rect(work.x, work.y + half_h, half_w, h - half_h),
                    _ => rect(work.x + half_w, work.y + half_h, w - half_w, h - half_h),
                }
            }
            Layout::Reading => &[0., 0.25, 0.75, 1.],
            Layout::Quarters => unreachable!(),
        };
        let length = if portrait { h } else { w };
        let start = cut(length, edges[i]);
        let size = cut(length, edges[i + 1]) - start;
        if portrait {
            rect(work.x, work.y + start, w, size)
        } else {
            rect(work.x + start, work.y, size, h)
        }
    }
}

/// Diagram in physical pixels for hit testing, or at scale 1 in the view. The whole row fits a narrow screen.
pub fn drop_bar(screen: Rect, scale: f32) -> Rect {
    let wide = if screen.w >= screen.h { 608. } else { 368. };
    let k = scale.min((screen.w - 16.).max(1.) / wide);
    let w = (wide * k).round();
    rect(screen.x + ((screen.w - w) / 2.).round(), screen.y, w, ((if screen.w >= screen.h { 94. } else { 118. }) * k).round())
}

pub fn choices(bar: Rect) -> impl Iterator<Item = (Zone, Rect)> {
    let step = bar.w / 5.;
    Layout::ALL.into_iter().enumerate().flat_map(move |(i, layout)| {
        let diagram = rect(bar.x + (step * i as f32).round(), bar.y, step.round(), bar.h).inset((step * 0.09).round(), (bar.h * 0.14).round());
        layout.zones().map(move |z| (z, z.place(diagram)))
    })
}

/// A moving pointer, including the small handle before the drop opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Handle,
    Open(Option<Zone>),
}
pub fn point(screen: Rect, scale: f32, x: f32, y: f32) -> Drop {
    let bar = drop_bar(screen, scale);
    if y > bar.bottom() + 36. * scale {
        return Drop::Handle;
    }
    Drop::Open(choices(bar).find(|(_, r)| r.contains(x, y)).map(|(z, _)| z))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_gaps_overlaps_or_unreachable_choices() {
        for r in [rect(-2560., 0., 2560., 1386.), rect(2560., -197., 1080., 1866.), rect(-103., -97., 613., 991.), rect(0., 0., 1351., 711.)] {
            for l in Layout::ALL {
                let mut area = 0.;
                for z in l.zones() {
                    let a = z.place(r);
                    assert!(a.x >= r.x && a.y >= r.y && a.right() <= r.right() && a.bottom() <= r.bottom());
                    area += a.w * a.h;
                    for other in l.zones().filter(|o| *o != z) {
                        assert_eq!(crate::layout::part(a, other.place(r)), 0.);
                    }
                }
                assert_eq!(area, r.w * r.h);
            }
            for scale in [1., 1.25, 1.5, 2.] {
                let bar = drop_bar(r, scale);
                assert!(bar.x >= r.x && bar.right() <= r.right());
                for (z, a) in choices(bar) {
                    assert_eq!(point(r, scale, a.cx(), a.cy()), Drop::Open(Some(z)));
                }
                assert_eq!(point(r, scale, r.cx(), r.cy()), Drop::Handle);
            }
        }
    }
    #[test]
    fn the_first_column_becomes_the_top_row() {
        let first = Layout::Thirds.zones().next().unwrap();
        assert_eq!(first.place(rect(0., 0., 2560., 1386.)), rect(0., 0., 853., 1386.));
        assert_eq!(first.place(rect(2560., -197., 1080., 1866.)), rect(2560., -197., 1080., 622.));
    }
}
