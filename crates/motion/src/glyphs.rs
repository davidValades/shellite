//! Small, single-shot gestures for Segoe Fluent Icons, in degrees, ems or scale.
//! The live compositor and the stills use the same normalized keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Gear,
    Spin,
    Bell,
    Left,
    Right,
    Up,
    Down,
    Quarter,
    Shake,
    Lean,
    Pulse,
}

pub fn gesture(glyph: char) -> Gesture {
    use Gesture::*;
    match glyph {
        '\u{E713}' => Gear,
        '\u{E72C}' | '\u{E777}' => Spin,
        '\u{EA8F}' => Bell,
        '\u{E76B}' | '\u{E72B}' | '\u{F8AC}' => Left,
        '\u{E76C}' | '\u{F8AD}' | '\u{E72A}' | '\u{E72D}' => Right,
        '\u{E70E}' | '\u{E74A}' => Up,
        '\u{E70D}' | '\u{E896}' | '\u{E74B}' => Down,
        '\u{E710}' | '\u{E711}' => Quarter,
        '\u{E74D}' => Shake,
        '\u{E718}' | '\u{E77A}' | '\u{E70F}' | '\u{E771}' | '\u{E8D7}' => Lean,
        _ => Pulse,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub degrees: f32,
    pub scale: f32,
    pub x: f32,
    pub y: f32,
    pub pivot_y: f32,
}

impl Gesture {
    /// Each segment uses smoothstep. The first value is implicit so the
    /// compositor can also start a return from its actual position.
    pub fn keys(self, calm: bool) -> &'static [(f32, f32)] {
        use Gesture::*;
        match self {
            Gear if calm => &[(1., 18.)],
            Gear => &[(1., 30.)],
            Spin => &[(1., 360.)],
            Bell if calm => &[(0.45, 10.), (1., 0.)],
            Bell => &[(0.22, 16.), (0.50, -12.), (0.76, 6.), (1., 0.)],
            Left | Right | Up | Down if calm => &[(0.5, 0.09), (1., 0.)],
            Left | Right | Up | Down => &[(0.42, 0.15), (1., 0.)],
            Quarter => &[(1., 90.)],
            Shake if calm => &[(0.5, -0.07), (1., 0.)],
            Shake => &[(0.18, -0.10), (0.40, 0.10), (0.62, -0.07), (0.82, 0.04), (1., 0.)],
            Lean if calm => &[(0.5, -8.), (1., 0.)],
            Lean => &[(0.4, -15.), (1., 0.)],
            Pulse if calm => &[(0.5, 0.07), (1., 0.)],
            Pulse => &[(0.43, 0.14), (1., 0.)],
        }
    }

    pub fn sample(self, calm: bool, t: f32, start: f32) -> f32 {
        let (mut at, mut from) = (0., start);
        for &(end, value) in self.keys(calm) {
            if t <= end {
                return ease(from, value, (t - at) / (end - at));
            }
            (at, from) = (end, value);
        }
        from
    }

    pub fn pose(self, value: f32, size: f32) -> Pose {
        use Gesture::*;
        let mut p = Pose { degrees: 0., scale: 1., x: 0., y: 0., pivot_y: 0. };
        match self {
            Left => p.x = -value * size,
            Right | Shake => p.x = value * size,
            Up => p.y = -value * size,
            Down => p.y = value * size,
            Pulse => p.scale += value,
            Bell => {
                p.pivot_y = -0.40 * size;
                p.degrees = value;
            }
            _ => p.degrees = value,
        }
        p
    }

    /// The gear alone keeps its pose. A plus or cross is symmetric at 90°.
    pub fn held(self, calm: bool) -> f32 {
        if self == Self::Gear {
            self.sample(calm, 1., 0.)
        } else {
            0.
        }
    }

    /// Turns in place, so around the middle of what is seen of the symbol. Fonts
    /// leave uneven room around it: around the middle of its box a cross ends beside itself.
    pub fn in_place(self) -> bool {
        matches!(self, Self::Gear | Self::Spin | Self::Quarter)
    }

    pub fn home(self, value: f32) -> f32 {
        match self {
            Self::Spin if value > 180. => 360.,
            Self::Quarter if value > 45. => 90.,
            _ => 0.,
        }
    }
}

pub fn ease(a: f32, b: f32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    a + (b - a) * (t * t * (3. - 2. * t))
}

#[cfg(test)]
mod tests {
    use super::{Gesture::*, *};

    #[test]
    fn symbols_and_directions() {
        for (symbol, kind) in [
            ('\u{E713}', Gear),
            ('\u{E72C}', Spin),
            ('\u{E777}', Spin),
            ('\u{EA8F}', Bell),
            ('\u{E896}', Down),
            ('\u{F8AC}', Left),
            ('\u{F8AD}', Right),
            ('\u{E72D}', Right),
            ('\u{E70E}', Up),
            ('\u{E711}', Quarter),
            ('\u{E710}', Quarter),
            ('\u{E74D}', Shake),
            ('\u{E718}', Lean),
            ('\u{E70F}', Lean),
            ('\u{E771}', Lean),
            ('\u{E8D7}', Lean),
            ('\u{E701}', Pulse),
        ] {
            assert_eq!(gesture(symbol), kind);
        }
        assert!(Bell.pose(12., 15.).pivot_y < 0.);
        assert!(Left.pose(0.1, 15.).x < 0. && Down.pose(0.1, 15.).y > 0.);
    }

    #[test]
    fn one_shot_and_continuous_return() {
        for g in [Gear, Spin, Bell, Left, Right, Up, Down, Quarter, Shake, Lean, Pulse] {
            for calm in [false, true] {
                assert_eq!(g.sample(calm, 0., 0.), 0.);
                assert_eq!(g.sample(calm, 1., 0.), g.sample(calm, 2., 0.));
                let at = g.sample(calm, 0.37, 0.);
                assert_eq!(ease(at, g.home(at), 0.), at);
                assert_eq!(g.sample(calm, 0., at), at);
                assert_eq!(g.held(calm) != 0., g == Gear);
                assert_eq!(g.keys(calm).last().unwrap().0, 1.);
                if calm {
                    assert!(g.keys(true).len() <= 2);
                }
            }
        }
        assert_eq!(Spin.home(300.), 360.);
        assert_eq!(Quarter.home(70.), 90.);
    }
}
