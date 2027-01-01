//! What Windows keeps behind `SystemParametersInfoW`. Everything that is set is read again, and the checks talk to a
//! double: what they ask never reaches the real session.
use std::ffi::c_void;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Whoever answers: Windows, or a double.
pub trait Params {
    /// `save`: it is to be kept and announced, so it changes something.
    fn call(&self, code: u32, n: u32, p: *mut c_void, save: bool) -> bool;
    fn double_click(&self) -> u32;
    fn swapped(&self) -> bool;
}
pub struct Windows;
impl Params for Windows {
    fn call(&self, code: u32, n: u32, p: *mut c_void, save: bool) -> bool {
        if save && (cfg!(test) || crate::desktop::testing()) {
            return false;
        }
        let how = if save { SPIF_UPDATEINIFILE | SPIF_SENDCHANGE } else { Default::default() };
        unsafe { SystemParametersInfoW(SYSTEM_PARAMETERS_INFO_ACTION(code), n, Some(p), how).is_ok() }
    }
    fn double_click(&self) -> u32 {
        unsafe { GetDoubleClickTime() }
    }
    fn swapped(&self) -> bool {
        unsafe { GetSystemMetrics(SM_SWAPBUTTON) != 0 }
    }
}

/// Sets something and reads it again. If it is not `good` then, what there was before comes back.
pub(crate) fn keep<T: PartialEq>(old: &T, new: &T, set: impl Fn(&T) -> bool, read: impl Fn() -> Option<T>, good: impl Fn(&T) -> bool) -> bool {
    let said = set(new);
    let now = read();
    if said && now.as_ref().is_some_and(good) {
        return true;
    }
    if now.as_ref() != Some(old) {
        set(old);
    }
    false
}

/// Which of the two arguments takes the new value.
#[derive(Clone, Copy)]
pub(crate) enum By {
    First,
    Second,
    /// Microsoft writes of the second one, and the older programs use the first. The other one is ignored.
    Both,
}
/// A number, or a yes or no.
#[derive(Clone, Copy)]
pub(crate) struct Number {
    pub get: u32,
    pub set: u32,
    pub by: By,
}
impl Number {
    pub const fn new(get: u32, by: By) -> Number {
        Number { get, set: get + 1, by }
    }
    pub fn read(self, w: &dyn Params) -> Option<u32> {
        let mut v = 0u32;
        w.call(self.get, 0, &mut v as *mut _ as _, false).then_some(v)
    }
    /// What is so already is not written again.
    pub fn write(self, w: &dyn Params, v: u32) -> bool {
        let Some(old) = self.read(w) else { return false };
        let set = |v: &u32| {
            let (n, p) = match self.by {
                By::First => (*v, 0),
                By::Second => (0, *v),
                By::Both => (*v, *v),
            };
            w.call(self.set, n, p as usize as _, true)
        };
        old == v || keep(&old, &v, set, || self.read(w), |now| *now == v)
    }
    pub fn on(self, w: &dyn Params) -> Option<bool> {
        self.read(w).map(|v| v != 0)
    }
    pub fn switch(self, w: &dyn Params, on: bool) -> bool {
        self.on(w) == Some(on) || self.write(w, on as u32)
    }
}

/// Windows that are put to the edges of a screen. Shellite goes by the same settings where there is no Explorer.
pub mod snap {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Snap {
        /// Nothing of the rest happens without it.
        All,
        /// Dragged to an edge or a corner.
        Edges,
        /// As high as the screen when its upper or lower edge is pulled there.
        Height,
        /// A full window comes loose when it is dragged by its title.
        Loose,
    }
    impl Snap {
        pub const ALL: [Snap; 4] = [Snap::All, Snap::Edges, Snap::Height, Snap::Loose];
        fn number(self) -> Number {
            let of = |a: SYSTEM_PARAMETERS_INFO_ACTION| Number::new(a.0, By::Both);
            match self {
                Snap::All => of(SPI_GETWINARRANGING),
                Snap::Edges => of(SPI_GETDOCKMOVING),
                Snap::Height => of(SPI_GETSNAPSIZING),
                Snap::Loose => of(SPI_GETDRAGFROMMAXIMIZE),
            }
        }
    }
    /// While Windows does not dock in this session because of us, the switch for the edges says what the user wants.
    pub fn read(w: &dyn Params) -> Vec<(Snap, bool)> {
        let ours = |s| if s == Snap::Edges { crate::arranging::wish() } else { None };
        Snap::ALL.into_iter().filter_map(|s| Some((s, ours(s).or_else(|| s.number().on(w))?))).collect()
    }
    pub fn set(w: &dyn Params, s: Snap, on: bool) -> bool {
        if s == Snap::Edges && crate::arranging::wish().is_some() {
            return crate::arranging::wish_for(on);
        }
        s.number().switch(w, on)
    }
}

#[cfg(test)]
pub(crate) mod double {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    /// Keeps what it is told by the code that reads it. What it does not know it refuses.
    #[derive(Default)]
    pub struct Double {
        pub has: RefCell<HashMap<u32, Vec<u8>>>,
        pub click: Cell<u32>,
        pub swap: Cell<bool>,
        /// The codes of what was set.
        pub log: RefCell<Vec<u32>>,
        /// Says yes and changes nothing.
        pub deaf: Cell<bool>,
        /// After the next change this word says something else than what was asked.
        pub spoil: Cell<Option<(usize, u32)>>,
    }
    impl Double {
        pub fn with(all: &[(u32, &[u32])]) -> Double {
            let d = Double::default();
            d.has.borrow_mut().extend(all.iter().map(|(c, v)| (*c, v.iter().flat_map(|x| x.to_le_bytes()).collect())));
            d
        }
        pub fn words(&self, code: u32) -> Vec<u32> {
            self.has.borrow()[&code].as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect()
        }
    }
    impl Params for Double {
        fn call(&self, code: u32, n: u32, p: *mut c_void, save: bool) -> bool {
            if !save {
                let has = self.has.borrow();
                let Some(v) = has.get(&code) else { return false };
                unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), p as *mut u8, v.len()) };
                return true;
            }
            self.log.borrow_mut().push(code);
            if self.deaf.get() {
                return true;
            }
            let spoil = self.spoil.take();
            if code == SPI_SETDOUBLECLICKTIME.0 {
                self.click.set(spoil.map_or(n, |s| s.1));
                return true;
            }
            if code == SPI_SETMOUSEBUTTONSWAP.0 {
                self.swap.set(n != 0);
                return true;
            }
            let mut has = self.has.borrow_mut();
            let Some(v) = has.get_mut(&(code - 1)) else { return false };
            if v.len() == 4 {
                let by_first = code < 0x70;
                *v = (if by_first { n } else { p as usize as u32 }).to_le_bytes().to_vec();
            } else {
                unsafe { std::ptr::copy_nonoverlapping(p as *const u8, v.as_mut_ptr(), v.len()) };
            }
            if let Some((i, word)) = spoil {
                v[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
            }
            true
        }
        fn double_click(&self) -> u32 {
            self.click.get()
        }
        fn swapped(&self) -> bool {
            self.swap.get()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::double::Double;
    use super::snap::{self, Snap};
    use super::*;

    #[test]
    fn only_what_windows_knows_can_be_switched() {
        let d = Double::with(&[(SPI_GETWINARRANGING.0, &[1]), (SPI_GETDOCKMOVING.0, &[1]), (SPI_GETSNAPSIZING.0, &[0])]);
        assert_eq!(snap::read(&d), [(Snap::All, true), (Snap::Edges, true), (Snap::Height, false)]);
        assert!(!snap::set(&d, Snap::Loose, false) && d.log.borrow().is_empty());
        // What is so already is left alone.
        assert!(snap::set(&d, Snap::All, true) && d.log.borrow().is_empty());
        assert!(snap::set(&d, Snap::Edges, false));
        assert_eq!(snap::read(&d), [(Snap::All, true), (Snap::Edges, false), (Snap::Height, false)]);
        // A yes alone proves nothing.
        d.deaf.set(true);
        assert!(!snap::set(&d, Snap::Edges, true));
    }
    #[test]
    fn what_did_not_take_goes_back() {
        let d = Double::with(&[(SPI_GETWHEELSCROLLLINES.0, &[3])]);
        let lines = Number { get: SPI_GETWHEELSCROLLLINES.0, set: SPI_GETWHEELSCROLLLINES.0 + 1, by: By::First };
        d.spoil.set(Some((0, 7)));
        assert!(!lines.write(&d, 5) && lines.read(&d) == Some(3));
        assert!(lines.write(&d, 5) && lines.read(&d) == Some(5));
    }
    /// Only reads.
    #[test]
    fn this_computer_answers_and_is_never_changed() {
        let now = snap::read(&Windows);
        assert!(now.len() == 4, "{now:?}");
        for (s, on) in &now {
            assert!(snap::set(&Windows, *s, *on) && !snap::set(&Windows, *s, !on));
        }
        assert_eq!(snap::read(&Windows), now);
    }
}
