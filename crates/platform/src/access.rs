//! Help with seeing, hearing and typing. An aid is switched only when somebody asks for exactly that one, and everything
//! else that is set for it stays: its sounds, its times, its shortcut and its colours.
use crate::params::{keep, By, Number, Params};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const ANIMATIONS: Number = Number::new(SPI_GETCLIENTAREAANIMATION.0, By::Second);
const MESSAGES: Number = Number::new(SPI_GETMESSAGEDURATION.0, By::Second);
const CARET: Number = Number::new(SPI_GETCARETWIDTH.0, By::Second);
const LETTERS: Number = Number::new(SPI_GETKEYBOARDCUES.0, By::Second);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aid {
    /// The contrast theme.
    Contrast,
    /// Shift, Ctrl and Alt stay down after they were pressed.
    Sticky,
    /// Short and repeated presses are ignored.
    Filter,
    /// A sound for Caps Lock and the like.
    Toggle,
    /// The keys with numbers move the pointer.
    Mouse,
}
/// The two bits all five have in the same place.
const ON: u32 = 1;
const SHORTCUT: u32 = 4;
impl Aid {
    pub const ALL: [Aid; 5] = [Aid::Contrast, Aid::Sticky, Aid::Filter, Aid::Toggle, Aid::Mouse];
    /// The code that reads it, and the size of what it reads. The next code writes.
    fn code(self) -> (u32, usize) {
        match self {
            Aid::Contrast => (SPI_GETHIGHCONTRAST.0, size_of::<HIGHCONTRASTW>()),
            Aid::Sticky => (SPI_GETSTICKYKEYS.0, size_of::<STICKYKEYS>()),
            Aid::Filter => (SPI_GETFILTERKEYS.0, size_of::<FILTERKEYS>()),
            Aid::Toggle => (SPI_GETTOGGLEKEYS.0, size_of::<TOGGLEKEYS>()),
            Aid::Mouse => (SPI_GETMOUSEKEYS.0, size_of::<MOUSEKEYS>()),
        }
    }
    /// All of them begin with their size and their flags. One has an address, so it has to lie straight.
    fn read(self, w: &dyn Params) -> Option<Block> {
        let (code, size) = self.code();
        let mut b = Block([0; 4]);
        b.words()[0] = size as u32;
        (w.call(code, size as u32, b.0.as_mut_ptr() as _, false) && b.words()[0] == size as u32).then_some(b)
    }
    /// Changes one bit of what Windows says now.
    fn write(self, w: &dyn Params, bit: u32, on: bool) -> bool {
        let Some(old) = self.read(w) else { return false };
        let is = |b: &Block| (b.clone().words()[1] & bit != 0) == on;
        if is(&old) {
            return true;
        }
        let mut new = old.clone();
        new.words()[1] ^= bit;
        let (code, size) = self.code();
        let set = |b: &Block| w.call(code + 1, size as u32, b.clone().0.as_mut_ptr() as _, true);
        keep(&old, &new, set, || self.read(w), is)
    }
}
#[derive(Clone, PartialEq)]
struct Block([u64; 4]);
impl Block {
    fn words(&mut self) -> &mut [u32; 8] {
        unsafe { &mut *(self.0.as_mut_ptr() as *mut [u32; 8]) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    /// Each with whether it is on, and whether its shortcut is.
    pub aids: Vec<(Aid, bool, bool)>,
    /// What the filter keys do once they are on: for how long a key has to be held, and how soon after it the same one counts
    /// again. In milliseconds.
    pub filter: Option<(u32, u32)>,
    pub animations: Option<bool>,
    /// In seconds.
    pub messages: Option<u32>,
    /// The line where one types, in pixels.
    pub caret: Option<u32>,
    /// The letters to press in menus are always underlined.
    pub letters: Option<bool>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Aid(Aid, bool),
    Shortcut(Aid, bool),
    Animations(bool),
    Messages(u32),
    Caret(u32),
    Letters(bool),
}
pub fn read(w: &dyn Params) -> Access {
    let aid = |a: Aid| a.read(w).map(|mut b| (a, b.words()[1] & ON != 0, b.words()[1] & SHORTCUT != 0));
    Access {
        aids: Aid::ALL.into_iter().filter_map(aid).collect(),
        filter: Aid::Filter.read(w).map(|mut b| (b.words()[2], b.words()[5])),
        animations: ANIMATIONS.on(w),
        messages: MESSAGES.read(w).filter(|v| (1..=3600).contains(v)),
        caret: CARET.read(w).filter(|v| (1..=20).contains(v)),
        letters: LETTERS.on(w),
    }
}
pub fn set(w: &dyn Params, c: Change) -> bool {
    match c {
        Change::Aid(a, on) => a.write(w, ON, on),
        Change::Shortcut(a, on) => a.write(w, SHORTCUT, on),
        Change::Animations(on) => ANIMATIONS.switch(w, on),
        Change::Messages(s) => (5..=300).contains(&s) && MESSAGES.write(w, s),
        Change::Caret(n) => (1..=20).contains(&n) && CARET.write(w, n),
        Change::Letters(on) => LETTERS.switch(w, on),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::double::Double;
    use crate::params::Windows;

    fn desk() -> Double {
        Double::with(&[
            (SPI_GETHIGHCONTRAST.0, &[16, 126, 0x1234_5678, 0x0000_7ffe]),
            (SPI_GETSTICKYKEYS.0, &[8, 510]),
            (SPI_GETFILTERKEYS.0, &[24, 126, 1000, 1000, 500, 0]),
            (SPI_GETTOGGLEKEYS.0, &[8, 62]),
            (SPI_GETMOUSEKEYS.0, &[28, 62, 80, 3000, 0, 9, 9]),
            (SPI_GETCLIENTAREAANIMATION.0, &[1]),
            (SPI_GETMESSAGEDURATION.0, &[5]),
            (SPI_GETCARETWIDTH.0, &[1]),
            (SPI_GETKEYBOARDCUES.0, &[0]),
        ])
    }
    #[test]
    fn says_what_the_filter_keys_will_do() {
        assert_eq!(read(&desk()).filter, Some((1000, 0)));
        let d = Double::with(&[(SPI_GETFILTERKEYS.0, &[24, 126, 0, 250, 33, 700])]);
        assert_eq!(read(&d).filter, Some((0, 700)));
        assert_eq!(read(&Double::with(&[])).filter, None);
        // The times are where Windows has them.
        let f = FILTERKEYS { cbSize: 24, iWaitMSec: 1, iDelayMSec: 2, iRepeatMSec: 3, iBounceMSec: 4, ..Default::default() };
        let words: [u32; 6] = unsafe { std::mem::transmute(f) };
        assert_eq!((words[2], words[5]), (1, 4));
    }
    #[test]
    fn an_aid_keeps_its_own_settings() {
        for a in Aid::ALL {
            let d = desk();
            let before = Aid::ALL.map(|x| d.words(x.code().0));
            assert!(set(&d, Change::Aid(a, true)));
            for (x, old) in Aid::ALL.into_iter().zip(&before) {
                let mut want = old.clone();
                want[1] |= (x == a) as u32;
                assert_eq!(d.words(x.code().0), want, "{a:?} {x:?}");
            }
            // Its shortcut goes, and the aid stays on.
            assert!(set(&d, Change::Shortcut(a, false)));
            assert_eq!(read(&d).aids.iter().find(|x| x.0 == a), Some(&(a, true, false)));
            assert!(set(&d, Change::Shortcut(a, true)) && set(&d, Change::Aid(a, false)));
            assert_eq!(Aid::ALL.map(|x| d.words(x.code().0)), before);
        }
    }
    #[test]
    fn nothing_else_touches_an_aid_that_is_on() {
        let d = desk();
        for a in Aid::ALL {
            assert!(set(&d, Change::Aid(a, true)));
        }
        let before = Aid::ALL.map(|x| d.words(x.code().0));
        for c in [Change::Animations(false), Change::Messages(30), Change::Caret(5), Change::Letters(true)] {
            assert!(set(&d, c), "{c:?}");
        }
        assert_eq!(Aid::ALL.map(|x| d.words(x.code().0)), before);
        let now = read(&d);
        assert_eq!((now.animations, now.messages, now.caret, now.letters), (Some(false), Some(30), Some(5), Some(true)));
        // Asked for what is so already.
        let n = d.log.borrow().len();
        assert!(set(&d, Change::Aid(Aid::Contrast, true)) && d.log.borrow().len() == n);
        assert!(![Change::Messages(0), Change::Caret(0), Change::Caret(21)].into_iter().any(|c| set(&d, c)) && d.log.borrow().len() == n);
        d.deaf.set(true);
        assert!(!set(&d, Change::Aid(Aid::Sticky, false)) && !set(&d, Change::Animations(true)));
    }
    /// Nobody is left with half an aid, or without the one that was on.
    #[test]
    fn an_aid_that_did_not_take_is_as_it_was() {
        for a in Aid::ALL {
            let d = desk();
            let before = d.has.borrow().clone();
            d.spoil.set(Some((1, 0)));
            assert!(!set(&d, Change::Aid(a, true)) && d.spoil.get().is_none() && *d.has.borrow() == before, "{a:?}");
        }
    }
    /// Only reads.
    #[test]
    fn this_computer_answers_and_is_never_changed() {
        let now = read(&Windows);
        assert!(now.aids.len() == 5 && now.animations.is_some() && now.messages.is_some() && now.caret.is_some() && now.letters.is_some(), "{now:?}");
        for (a, on, _) in &now.aids {
            assert!(!set(&Windows, Change::Aid(*a, !on)));
        }
        assert_eq!(read(&Windows), now);
    }
}
