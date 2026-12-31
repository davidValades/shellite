//! Any movement as a row of cubic pieces, for compositors that take nothing else.
use crate::Spring;

/// One piece: it begins at `at` seconds and is `c[0] + c[1]·t + c[2]·t² + c[3]·t³` from there on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub at: f32,
    pub c: [f32; 4],
}

/// Follow `f` for `secs`. The pieces meet in place and speed, so no joint can be seen.
pub fn pieces(f: impl Fn(f32) -> f32, secs: f32, step: f32) -> Vec<Piece> {
    let n = (secs / step).ceil().max(1.0) as usize;
    let d = secs / n as f32;
    let x: Vec<f32> = (0..=n).map(|i| f(i as f32 * d)).collect();
    let speed = |i: usize| match i {
        0 => (f(1e-3) - x[0]) / 1e-3,
        i if i == n => (x[n] - f(secs - 1e-3)) / 1e-3,
        i => (x[i + 1] - x[i - 1]) / (2.0 * d),
    };
    (0..n)
        .map(|i| {
            let (a, b, v, w) = (x[i], x[i + 1], speed(i), speed(i + 1));
            let mean = (b - a) / d;
            Piece { at: i as f32 * d, c: [a, v, (3.0 * mean - 2.0 * v - w) / d, (v + w - 2.0 * mean) / (d * d)] }
        })
        .collect()
}

/// Slow, fast, slow, from 0 to 1.
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Spring {
    /// How many seconds it takes from rest to get `part` of the way for the first time.
    pub fn reach(&self, part: f32) -> f32 {
        const STEP: f32 = 0.004;
        let end = self.settle(0.0005);
        (0..).map(|i| i as f32 * STEP).find(|&t| t >= end || self.sample(0.0, 0.0, 1.0, t).0 >= part).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(p: &[Piece], t: f32) -> f32 {
        let q = p.iter().rev().find(|q| q.at <= t).unwrap();
        let d = t - q.at;
        q.c[0] + d * (q.c[1] + d * (q.c[2] + d * q.c[3]))
    }

    #[test]
    fn pieces_follow_a_spring() {
        let s = Spring::new(15.0, 0.8);
        let f = |t| s.sample(40.0, 0.0, 900.0, t).0;
        let p = pieces(f, 0.6, 1.0 / 60.0);
        for i in 0..600 {
            let t = i as f32 / 1000.0;
            assert!((value(&p, t) - f(t)).abs() < 3.0, "{t}: {} and {}", value(&p, t), f(t));
        }
    }
    #[test]
    fn pieces_meet() {
        let p = pieces(|t| smooth(t / 0.4) * 500.0, 0.4, 1.0 / 60.0);
        assert_eq!(p[0].at, 0.0);
        for w in p.windows(2) {
            let d = w[1].at - w[0].at;
            let end = w[0].c[0] + d * (w[0].c[1] + d * (w[0].c[2] + d * w[0].c[3]));
            assert!((end - w[1].c[0]).abs() < 0.05);
        }
    }
    #[test]
    fn a_stiffer_spring_gets_there_first() {
        let (a, b) = (Spring::new(15.0, 0.8).reach(0.9), Spring::new(21.0, 0.8).reach(0.9));
        assert!(b < a && a < 0.25, "{a} {b}");
        assert!(Spring::new(15.0, 1.0).reach(1.5) < 1.0, "what it never reaches ends too");
    }
}
