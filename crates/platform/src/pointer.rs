//! The mouse, the touchpad and how fast a key repeats.
use crate::params::{keep, By, Number, Params};
use windows::Win32::UI::WindowsAndMessaging::*;

const SPEED: Number = Number::new(SPI_GETMOUSESPEED.0, By::Second);
const LINES: Number = Number::new(SPI_GETWHEELSCROLLLINES.0, By::First);
const CHARS: Number = Number::new(SPI_GETWHEELSCROLLCHARS.0, By::First);
const RINGS: Number = Number::new(SPI_GETMOUSESONAR.0, By::Second);
const HIDE: Number = Number::new(SPI_GETMOUSEVANISH.0, By::Second);
const DELAY: Number = Number::new(SPI_GETKEYBOARDDELAY.0, By::First);
const RATE: Number = Number::new(SPI_GETKEYBOARDSPEED.0, By::First);
/// As many lines as there are on the screen: `WHEEL_PAGESCROLL`.
pub const PAGE: u32 = u32::MAX;

/// Nothing where Windows does not answer with something that makes sense.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pointer {
    /// 1 to 20.
    pub speed: Option<u32>,
    /// A fast hand moves it further than a slow one.
    pub faster: Option<bool>,
    /// The right button does what the left one usually does.
    pub swapped: bool,
    /// Between the two clicks, in milliseconds.
    pub double: u32,
    pub lines: Option<u32>,
    pub chars: Option<u32>,
    /// Ctrl shows where it is.
    pub rings: Option<bool>,
    /// It hides while somebody types.
    pub hides: Option<bool>,
    /// 0 to 3, the shortest first.
    pub delay: Option<u32>,
    /// 0 to 31, the slowest first.
    pub rate: Option<u32>,
    pub pad: Pad,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pad {
    #[default]
    None,
    /// Before Windows 11 24H2 there is no way to ask.
    Unknown,
    /// One that only its own program can set up.
    Old,
    Here(Touchpad),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Speed(u32),
    Faster(bool),
    Swapped(bool),
    Double(u32),
    Lines(u32),
    Chars(u32),
    Rings(bool),
    Hides(bool),
    Delay(u32),
    Rate(u32),
    Pad(Touch, bool),
    PadSpeed(u32),
    Touchy(u32),
}

/// What a touchpad can be told to do. The numbers are the bits of `TOUCHPAD_PARAMETERS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    WithMouse = 0,
    Tap = 2,
    Drag = 3,
    TwoFingers = 4,
    Corner = 5,
    Pan = 7,
    Zoom = 8,
    Reverse = 9,
}
impl Touch {
    pub const ALL: [Touch; 8] = [Touch::Tap, Touch::TwoFingers, Touch::Corner, Touch::Drag, Touch::Pan, Touch::Reverse, Touch::Zoom, Touch::WithMouse];
}
/// `TOUCHPAD_PARAMETERS_V1`, which the `windows` crate does not know yet: all of it is made of whole numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touchpad([u32; 11]);
const IS: usize = 3;
const DOES: usize = 4;
const TOUCHY: usize = 5;
const PAD_SPEED: usize = 6;
impl Touchpad {
    const SIZE: u32 = size_of::<Touchpad>() as u32;
    fn read(w: &dyn Params) -> Option<Touchpad> {
        let mut t = Touchpad::default();
        t.0[0] = 1;
        (w.call(SPI_GETTOUCHPADPARAMETERS, Self::SIZE, t.0.as_mut_ptr() as _, false) && t.0[0] == 1).then_some(t)
    }
    pub fn does(&self, t: Touch) -> bool {
        self.0[DOES] >> t as u32 & 1 == 1
    }
    /// 1 to 20.
    pub fn speed(&self) -> Option<u32> {
        Some(self.0[PAD_SPEED]).filter(|v| (1..=20).contains(v))
    }
    /// 0 to 4, the one that feels the most first.
    pub fn touchy(&self) -> Option<u32> {
        Some(self.0[TOUCHY]).filter(|v| *v <= 4)
    }
    /// Everything else stays as Windows said it is.
    fn write(w: &dyn Params, f: impl Fn(&mut [u32; 11])) -> bool {
        let Some(now) = Touchpad::read(w).filter(|t| t.0[IS] & 1 == 1) else { return false };
        let mut new = now;
        f(&mut new.0);
        if new == now {
            return true;
        }
        let set = |t: &Touchpad| {
            let mut ask = *t;
            w.call(SPI_GETTOUCHPADPARAMETERS + 1, Self::SIZE, ask.0.as_mut_ptr() as _, true)
        };
        keep(&now, &new, set, || Touchpad::read(w), |t| t.0[DOES..] == new.0[DOES..])
    }
    #[doc(hidden)]
    pub fn demo() -> Touchpad {
        Touchpad([1, 5, 0, 1, 0b1_1011_1101, 2, 10, 50, 50, 0, 0])
    }
}
const SPI_GETTOUCHPADPARAMETERS: u32 = 0xae;

fn pad(w: &dyn Params) -> Pad {
    match Touchpad::read(w) {
        None => Pad::Unknown,
        Some(t) if t.0[IS] & 1 == 1 => Pad::Here(t),
        Some(t) if t.0[IS] >> 1 & 1 == 1 => Pad::Old,
        _ => Pad::None,
    }
}
/// Two limits and whether there is a third speed at all.
fn curve(w: &dyn Params) -> Option<[i32; 3]> {
    let mut v = [0i32; 3];
    w.call(SPI_GETMOUSE.0, 0, v.as_mut_ptr() as _, false).then_some(v)
}

pub fn read(w: &dyn Params) -> Pointer {
    Pointer {
        speed: SPEED.read(w).filter(|v| (1..=20).contains(v)),
        faster: curve(w).map(|v| v[2] != 0),
        swapped: w.swapped(),
        double: w.double_click(),
        lines: LINES.read(w),
        chars: CHARS.read(w),
        rings: RINGS.on(w),
        hides: HIDE.on(w),
        delay: DELAY.read(w).filter(|v| *v <= 3),
        rate: RATE.read(w).filter(|v| *v <= 31),
        pad: pad(w),
    }
}
pub fn set(w: &dyn Params, c: Change) -> bool {
    match c {
        Change::Speed(v) => (1..=20).contains(&v) && SPEED.write(w, v),
        Change::Faster(on) => match curve(w) {
            None => false,
            Some(v) if (v[2] != 0) == on => true,
            Some(old) => {
                // What Windows itself writes for both.
                let new = if on { [6, 10, 1] } else { [0; 3] };
                let set = |v: &[i32; 3]| {
                    let mut v = *v;
                    w.call(SPI_SETMOUSE.0, 0, v.as_mut_ptr() as _, true)
                };
                keep(&old, &new, set, || curve(w), |v| (v[2] != 0) == on)
            }
        },
        Change::Swapped(on) => w.swapped() == on || w.call(SPI_SETMOUSEBUTTONSWAP.0, on as u32, std::ptr::null_mut(), true) && w.swapped() == on,
        Change::Double(ms) => {
            let (old, set) = (w.double_click(), |v: &u32| w.call(SPI_SETDOUBLECLICKTIME.0, *v, std::ptr::null_mut(), true));
            (200..=900).contains(&ms) && (old == ms || keep(&old, &ms, set, || Some(w.double_click()), |now| *now == ms))
        }
        // None at all would look like a broken wheel.
        Change::Lines(n) => ((1..=100).contains(&n) || n == PAGE) && LINES.write(w, n),
        Change::Chars(n) => (1..=100).contains(&n) && CHARS.write(w, n),
        Change::Rings(on) => RINGS.switch(w, on),
        Change::Hides(on) => HIDE.switch(w, on),
        Change::Delay(v) => v <= 3 && DELAY.write(w, v),
        Change::Rate(v) => v <= 31 && RATE.write(w, v),
        Change::Pad(t, on) => Touchpad::write(w, |v| v[DOES] = v[DOES] & !(1 << t as u32) | (on as u32) << t as u32),
        Change::PadSpeed(n) => (1..=20).contains(&n) && Touchpad::write(w, |v| v[PAD_SPEED] = n),
        Change::Touchy(n) => n <= 4 && Touchpad::write(w, |v| v[TOUCHY] = n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::double::Double;
    use crate::params::Windows;

    fn desk() -> Double {
        let d = Double::with(&[
            (SPI_GETMOUSESPEED.0, &[10]),
            (SPI_GETMOUSE.0, &[6, 10, 1]),
            (SPI_GETWHEELSCROLLLINES.0, &[3]),
            (SPI_GETWHEELSCROLLCHARS.0, &[3]),
            (SPI_GETMOUSESONAR.0, &[0]),
            (SPI_GETMOUSEVANISH.0, &[1]),
            (SPI_GETKEYBOARDDELAY.0, &[1]),
            (SPI_GETKEYBOARDSPEED.0, &[31]),
            (SPI_GETTOUCHPADPARAMETERS, &[1, 5, 0, 1, 0b1_1011_1101, 2, 10, 50, 50, 7, 8]),
        ]);
        d.click.set(500);
        d
    }
    #[test]
    fn each_change_touches_nothing_else() {
        let d = desk();
        let mut want = read(&d);
        assert_eq!((want.speed, want.faster, want.double, want.hides, want.rate), (Some(10), Some(true), 500, Some(true), Some(31)));
        let mut go = |c, f: &dyn Fn(&mut Pointer)| {
            assert!(set(&d, c), "{c:?}");
            f(&mut want);
            assert_eq!(read(&d), want, "{c:?}");
            // Once more changes nothing and asks nothing.
            let n = d.log.borrow().len();
            assert!(set(&d, c) && d.log.borrow().len() == n, "{c:?}");
        };
        go(Change::Speed(14), &|p| p.speed = Some(14));
        go(Change::Faster(false), &|p| p.faster = Some(false));
        go(Change::Faster(true), &|p| p.faster = Some(true));
        go(Change::Swapped(true), &|p| p.swapped = true);
        go(Change::Double(300), &|p| p.double = 300);
        go(Change::Lines(PAGE), &|p| p.lines = Some(PAGE));
        go(Change::Chars(5), &|p| p.chars = Some(5));
        go(Change::Rings(true), &|p| p.rings = Some(true));
        go(Change::Hides(false), &|p| p.hides = Some(false));
        go(Change::Delay(0), &|p| p.delay = Some(0));
        go(Change::Rate(12), &|p| p.rate = Some(12));
    }
    #[test]
    fn a_touchpad_keeps_what_nobody_asked_about() {
        let d = desk();
        let Pad::Here(t) = read(&d).pad else { panic!() };
        assert!(t.does(Touch::Tap) && !t.does(Touch::Reverse) && t.does(Touch::WithMouse) && t.does(Touch::Zoom));
        assert!(set(&d, Change::Pad(Touch::Reverse, true)) && set(&d, Change::Pad(Touch::Tap, false)) && set(&d, Change::PadSpeed(20)) && set(&d, Change::Touchy(0)));
        assert_eq!(d.words(SPI_GETTOUCHPADPARAMETERS), [1, 5, 0, 1, 0b11_1011_1001, 0, 20, 50, 50, 7, 8]);
        // None, one of the old kind, and a Windows that does not know the question.
        d.has.borrow_mut().insert(SPI_GETTOUCHPADPARAMETERS, [1u32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].iter().flat_map(|x| x.to_le_bytes()).collect());
        assert!(read(&d).pad == Pad::None && !set(&d, Change::PadSpeed(5)));
        d.has.borrow_mut().insert(SPI_GETTOUCHPADPARAMETERS, [1u32, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0].iter().flat_map(|x| x.to_le_bytes()).collect());
        assert!(read(&d).pad == Pad::Old && !set(&d, Change::Pad(Touch::Tap, true)));
        d.has.borrow_mut().remove(&SPI_GETTOUCHPADPARAMETERS);
        assert!(read(&d).pad == Pad::Unknown && !set(&d, Change::Touchy(1)));
    }
    #[test]
    fn nonsense_is_neither_shown_nor_sent() {
        let d = desk();
        for c in [
            Change::Speed(0),
            Change::Speed(21),
            Change::Double(0),
            Change::Double(5000),
            Change::Lines(0),
            Change::Chars(0),
            Change::Delay(4),
            Change::Rate(32),
            Change::PadSpeed(0),
            Change::Touchy(5),
        ] {
            assert!(!set(&d, c), "{c:?}");
        }
        assert!(d.log.borrow().is_empty());
        d.has.borrow_mut().insert(SPI_GETMOUSESPEED.0, 99u32.to_le_bytes().into());
        assert_eq!(read(&d).speed, None);
        d.deaf.set(true);
        assert!(!set(&d, Change::Swapped(true)) && !set(&d, Change::Double(300)) && !set(&d, Change::Faster(false)) && !set(&d, Change::Pad(Touch::Tap, false)));
    }
    #[test]
    fn what_did_not_take_goes_back() {
        for (c, spoil) in
            [(Change::Speed(5), (0, 7)), (Change::Faster(false), (2, 2)), (Change::Double(300), (0, 900)), (Change::Pad(Touch::Tap, false), (PAD_SPEED, 20)), (Change::PadSpeed(3), (PAD_SPEED, 20))]
        {
            let d = desk();
            let before = (d.has.borrow().clone(), d.click.get());
            d.spoil.set(Some(spoil));
            assert!(!set(&d, c), "{c:?}");
            assert!(d.spoil.get().is_none() && (d.has.borrow().clone(), d.click.get()) == before, "{c:?}");
        }
    }
    /// Only reads.
    #[test]
    fn this_computer_answers_and_is_never_changed() {
        let now = read(&Windows);
        assert!(now.speed.is_some() && now.faster.is_some() && now.lines.is_some() && now.rate.is_some() && now.double > 0, "{now:?}");
        println!("{now:?}");
        assert!(!set(&Windows, Change::Swapped(!now.swapped)) && !set(&Windows, Change::Rings(!now.rings.unwrap())));
        assert_eq!(read(&Windows), now);
    }
}
