//! What a program shows on its button: how far it has come, a small picture, and buttons for its preview.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// At work, without saying how far.
    Busy,
    Normal,
    Paused,
    Error,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    pub percent: u8,
}

/// The two things a program sets apart from each other, in any order.
#[derive(Clone, Copy, Debug, Default)]
pub struct Meter {
    phase: Option<Phase>,
    percent: u8,
}
impl Meter {
    /// `share` of 65535.
    pub fn value(&mut self, share: u32) {
        self.percent = ((share.min(0xFFFF) * 100 + 0x7FFF) / 0xFFFF) as u8;
        // Whoever counts is at work, and knows how far. A pause or an error stays what it is.
        if matches!(self.phase, None | Some(Phase::Busy)) {
            self.phase = Some(Phase::Normal);
        }
    }
    /// One of the `TBPF_` numbers.
    pub fn state(&mut self, flag: u32) {
        let phase = match flag {
            0 => None,
            1 => Some(Phase::Busy),
            2 => Some(Phase::Normal),
            4 => Some(Phase::Error),
            8 => Some(Phase::Paused),
            _ => return,
        };
        if phase.is_none() {
            self.percent = 0;
        } else if self.phase == Some(Phase::Busy) && matches!(phase, Some(Phase::Error | Phase::Paused)) {
            // It never said how far it was, and the colour has to be seen.
            self.percent = 100;
        }
        self.phase = phase;
    }
    pub fn shown(&self) -> Option<Progress> {
        self.phase.map(|phase| Progress { phase, percent: if phase == Phase::Busy { 0 } else { self.percent } })
    }
}

/// One button stands for several windows: what needs the user comes first, and then the one with most left to do.
pub fn together(all: impl Iterator<Item = Progress>) -> Option<Progress> {
    let rank = |p: Phase| match p {
        Phase::Error => 0,
        Phase::Paused => 1,
        Phase::Normal => 2,
        Phase::Busy => 3,
    };
    all.min_by_key(|p| (rank(p.phase), p.percent))
}

/// A button of the preview as programs send it. `icon` and `image` are only good in the message they came with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sent {
    pub id: u32,
    pub image: Option<i32>,
    pub icon: Option<u32>,
    pub tip: Option<String>,
    pub flags: Option<u32>,
}
/// Windows allows no more on one window.
pub const MOST_BUTTONS: usize = 7;
/// Mask, id, picture, icon, a text of 260 letters and flags, all of them 32 bits wide between processes.
const SENT: usize = 4 * 4 + 260 * 2 + 4;

/// The buttons in one message: how many, then one after the other.
pub fn sent(b: &[u8]) -> Option<Vec<Sent>> {
    let word = |b: &[u8], at: usize| b.get(at..at + 4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
    let n = word(b, 0)? as usize;
    if n == 0 || n > MOST_BUTTONS {
        return None;
    }
    (0..n)
        .map(|i| {
            let b = b.get(4 + i * SENT..4 + (i + 1) * SENT)?;
            let mask = word(b, 0)?;
            let tip = || String::from_utf16_lossy(&b[16..16 + 520].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect::<Vec<_>>());
            Some(Sent {
                id: word(b, 4)?,
                image: (mask & 1 != 0).then(|| word(b, 8).unwrap_or_default() as i32),
                icon: (mask & 2 != 0).then(|| word(b, 12).unwrap_or_default()),
                tip: (mask & 4 != 0).then(tip),
                flags: if mask & 8 != 0 { word(b, SENT - 4) } else { None },
            })
        })
        .collect()
}

/// A button as it is shown. `P` is a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Button<P> {
    pub id: u32,
    pub tip: String,
    pub icon: Option<P>,
    flags: u32,
}
impl<P> Button<P> {
    pub fn new(id: u32, tip: &str, icon: Option<P>, flags: u32) -> Self {
        Button { id, tip: tip.into(), icon, flags }
    }
    pub fn map<Q>(self, f: impl FnOnce(P) -> Q) -> Button<Q> {
        Button { id: self.id, tip: self.tip, icon: self.icon.map(f), flags: self.flags }
    }
    pub fn hidden(&self) -> bool {
        self.flags & 8 != 0
    }
    /// It can be pressed: neither switched off nor only there to say something.
    pub fn works(&self) -> bool {
        self.flags & (1 | 8 | 0x10) == 0
    }
    /// The preview closes with it.
    pub fn closes(&self) -> bool {
        self.flags & 2 != 0
    }
}

/// Only what is named in it changes. A program adds its buttons once; later news for others is no reason to make new ones.
pub fn update<P>(list: &mut Vec<Button<P>>, news: Vec<Sent>, add: bool, picture: impl Fn(&Sent) -> Option<P>) {
    if add {
        list.clear();
    }
    for s in news {
        let at = list.iter().position(|b| b.id == s.id);
        let b = match at {
            Some(i) => &mut list[i],
            None if add => {
                list.push(Button { id: s.id, tip: String::new(), icon: None, flags: 0 });
                list.last_mut().unwrap()
            }
            None => continue,
        };
        if s.icon.is_some() || s.image.is_some() {
            b.icon = picture(&s);
        }
        if let Some(f) = s.flags {
            b.flags = f;
        }
        if let Some(t) = s.tip {
            b.tip = t;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(phase: Phase, percent: u8) -> Option<Progress> {
        Some(Progress { phase, percent })
    }
    #[test]
    fn value_and_state_come_in_any_order() {
        let mut m = Meter::default();
        assert_eq!(m.shown(), None);
        m.value(0x4CCC);
        assert_eq!(m.shown(), at(Phase::Normal, 30));
        m.state(4);
        m.value(0xFFFF);
        assert_eq!(m.shown(), at(Phase::Error, 100));
        m.state(99);
        assert_eq!(m.shown(), at(Phase::Error, 100));
        m.state(0);
        assert_eq!(m.shown(), None);
        // The next piece of work does not begin where the last one ended.
        m.state(2);
        assert_eq!(m.shown(), at(Phase::Normal, 0));
        m.state(1);
        assert_eq!(m.shown(), at(Phase::Busy, 0));
        m.state(8);
        assert_eq!(m.shown(), at(Phase::Paused, 100));
        m.state(1);
        m.value(u32::MAX);
        assert_eq!(m.shown(), at(Phase::Normal, 100));
    }
    #[test]
    fn one_button_for_several_windows() {
        let all = |v: &[(Phase, u8)]| together(v.iter().map(|&(phase, percent)| Progress { phase, percent }));
        assert_eq!(all(&[]), None);
        assert_eq!(all(&[(Phase::Busy, 0), (Phase::Normal, 80), (Phase::Normal, 20)]), at(Phase::Normal, 20));
        assert_eq!(all(&[(Phase::Normal, 5), (Phase::Paused, 50), (Phase::Error, 90)]), at(Phase::Error, 90));
    }
    fn bytes(v: &[(u32, u32, u32, u32, &str, u32)]) -> Vec<u8> {
        let mut b = (v.len() as u32).to_le_bytes().to_vec();
        for (mask, id, image, icon, tip, flags) in v {
            for w in [mask, id, image, icon] {
                b.extend(w.to_le_bytes());
            }
            let mut t: Vec<u8> = tip.encode_utf16().flat_map(u16::to_le_bytes).collect();
            t.resize(520, 0);
            b.extend(t);
            b.extend(flags.to_le_bytes());
        }
        b
    }
    #[test]
    fn buttons_change_only_in_what_is_named() {
        let news = sent(&bytes(&[(0xE, 0x77, 0, 0x34_0863, "Play", 0), (0xB, 0x78, 2, 5, "ignored", 1)])).unwrap();
        assert_eq!(news[0], Sent { id: 0x77, image: None, icon: Some(0x34_0863), tip: Some("Play".into()), flags: Some(0) });
        assert_eq!(news[1], Sent { id: 0x78, image: Some(2), icon: Some(5), tip: None, flags: Some(1) });
        let mut list = vec![];
        update(&mut list, news, true, |s| s.icon);
        assert_eq!(list, [Button::new(0x77, "Play", Some(0x34_0863), 0), Button::new(0x78, "", Some(5), 1)]);
        assert!(list[0].works() && !list[1].works());
        update(&mut list, sent(&bytes(&[(4, 0x77, 9, 9, "Pause", 8), (8, 0x99, 0, 0, "", 0), (8, 0x78, 0, 0, "", 2)])).unwrap(), false, |s| s.icon);
        assert_eq!(list, [Button::new(0x77, "Pause", Some(0x34_0863), 0), Button::new(0x78, "", Some(5), 2)]);
        assert!(list[1].closes() && list[1].works());
    }
    #[test]
    fn broken_messages_are_left_out() {
        let good = bytes(&[(8, 1, 0, 0, "", 0)]);
        for b in [&[][..], &[1, 0], &good[..good.len() - 1], &8u32.to_le_bytes(), &0u32.to_le_bytes(), &u32::MAX.to_le_bytes()] {
            assert_eq!(sent(b), None);
        }
        assert!(sent(&[good, vec![0; 3000]].concat()).is_some());
    }
}
