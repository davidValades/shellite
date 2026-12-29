//! Shared by both workspaces. The offline generator in tools/icons emits
//! a little-endian block index followed by losslessly compressed 4-bit masks.
use std::cell::RefCell;
use std::sync::OnceLock;

// A path relative to this file, so the file manager can include it too.
#[path = "inflate.rs"]
mod inflate;

const DATA: &[u8] = include_bytes!("icons.bin");
pub const SIDE: usize = 40;
pub const STEPS: usize = 18;
const COUNT: usize = 125;
const MASK: usize = SIDE * SIDE / 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Icon(usize);

impl Icon {
    pub fn get(ch: char) -> Option<Self> {
        let id = match ch as u32 {
            0xE711 => 1,
            0xE839 => 2,
            0xF384 => 3,
            0xE950 => 4,
            0xEEA0 => 5,
            0xE706 => 6,
            0xE708 => 7,
            0xF08C => 8,
            0xE722 => 9,
            0xE720 => 10,
            0xEC0A => 11,
            0xEC15 => 12,
            0xE776 => 13,
            0xE707 => 14,
            0xEA18 => 15,
            0xE8D7 => 16,
            0xE7F6 => 17,
            0xE7F5 => 18,
            0xF5B0 => 19,
            0xE71A => 20,
            0xE77B => 21,
            0xE721 => 22,
            0xE72C => 23,
            0xE710 => 24,
            0xE77A => 25,
            0xE72B => 26,
            0xE72A => 27,
            0xE74A => 28,
            0xE74B => 29,
            0xE76C => 30,
            0xE76B => 31,
            0xE70D => 32,
            0xE70E => 33,
            0xE70F => 34,
            0xE771 => 35,
            0xE946 => 36,
            0xE71D => 37,
            0xE8A7 => 38,
            0xE8B7 => 39,
            0xE8C8 => 40,
            0xE8C6 => 41,
            0xE77F => 42,
            0xE8AC => 43,
            0xF0E3 => 44,
            0xE9D5 => 45,
            0xE71B => 46,
            0xE8D2 => 47,
            0xED1A => 48,
            0xE774 => 49,
            0xE8EF => 50,
            0xE787 => 51,
            0xE945 => 52,
            0xE765 => 53,
            0xE7FC => 54,
            0xE80A => 55,
            0xE8FD => 56,
            0xE756 => 57,
            0xE735 => 58,
            0xE8CE => 59,
            0xE8EA => 60,
            0xE8A9 => 61,
            0xE7B3 => 62,
            0xE80F => 63,

            0xE7F4 => 65,
            0xE896 => 66,
            0xE718 => 67,
            0xE8A5 => 68,
            0xE8B9 => 69,
            0xE8D6 => 70,
            0xE714 => 71,
            0xE753 => 72,
            0xE74D => 73,
            0xF001 => 74,
            0xEDA2 => 75,
            0xF002 => 76,

            0xE74F => 80,
            0xEC4A => 81,
            0xE702 => 82,
            0xE968 => 83,

            0xEA8F => 87,
            0xE823 => 88,
            0xE916 => 89,
            0xF272 => 90,

            0xF003 => 92,
            0xEF3C => 93,
            0xF8AE => 94,
            0xF8AD => 95,
            0xF8AC => 96,
            0xE7E8 => 97,
            0xE777 => 98,
            0xE72E => 99,
            0xF3B1 => 100,
            0xE712 => 101,
            0xE73E => 102,
            0xE943 => 103,
            0xE81C => 104,
            0xE992 => 105,
            0xE993 => 106,
            0xE994 => 107,
            0xE995 => 108,
            0xEB5E => 109,
            0xE872 => 110,
            0xE873 => 111,
            0xE874 => 112,
            0xE701 => 113,
            0xE850 => 114,
            0xE851 => 115,
            0xE852 => 116,
            0xE853 => 117,
            0xE854 => 118,
            0xE855 => 119,
            0xE856 => 120,
            0xE857 => 121,
            0xE858 => 122,
            0xE859 => 123,
            0xE83F => 124,
            0xE9CA => 125,
            0xE838 => 39,
            0xE91B => 69,
            0xE85A..=0xE862 | 0xE83E | 0xEA93 => 85,
            _ => return None,
        };
        Some(Self(id))
    }

    /// The PC screen is blank until the pointer enters.
    pub fn resting(self, hot: bool) -> usize {
        if self.0 == 74 && hot {
            STEPS
        } else {
            0
        }
    }

    /// The bar only needs block zero until the first hover. Keep just the
    /// most recent gesture per drawing thread, even after visiting every icon.
    pub fn mask(self, frame: usize) -> [u8; MASK] {
        static REST: OnceLock<Vec<u8>> = OnceLock::new();
        thread_local! {
            static LAST: RefCell<(usize, Vec<u8>)> = const { RefCell::new((0, Vec::new())) };
        }
        let extract = |bytes: &[u8], i: usize| bytes[i * MASK..(i + 1) * MASK].try_into().unwrap();
        if frame == 0 {
            return extract(REST.get_or_init(|| unpack(0, COUNT)), self.0 - 1);
        }
        LAST.with_borrow_mut(|(id, masks)| {
            if *id != self.0 {
                *masks = unpack(self.0, STEPS);
                *id = self.0;
            }
            extract(masks, frame - 1)
        })
    }

    pub fn pixels(self, frame: usize, [b, g, r, a]: [u8; 4], dst: &mut [u8]) {
        for (&pair, out) in self.mask(frame).iter().zip(dst.as_chunks_mut::<8>().0) {
            for (alpha, pixel) in [pair >> 4, pair & 15].into_iter().zip(out.as_chunks_mut::<4>().0) {
                let v = (a as u16 * alpha as u16 + 7) / 15;
                let premul = |c: u8| ((c as u16 * v + 127) / 255) as u8;
                pixel.copy_from_slice(&[premul(b), premul(g), premul(r), v as u8]);
            }
        }
    }
}

fn unpack(block: usize, frames: usize) -> Vec<u8> {
    let offset = |i: usize| u32::from_le_bytes(DATA[i * 4..i * 4 + 4].try_into().unwrap()) as usize;
    inflate::inflate(&DATA[offset(block)..offset(block + 1)], frames * MASK).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thermometer_returns_to_rest_after_hover() {
        let icon = Icon::get('\u{E9CA}').unwrap();
        assert_ne!(icon.mask(0), icon.mask(STEPS / 2));
        assert_eq!(icon.mask(0), icon.mask(STEPS));
    }

    #[test]
    fn all_masks_decode_and_have_visible_resting_art() {
        let mut pixels = [0; SIDE * SIDE * 4];
        for id in 1..=COUNT {
            for frame in 0..=STEPS {
                Icon(id).pixels(frame, [20, 100, 255, 190], &mut pixels);
                if frame == 0 {
                    assert!(pixels.iter().any(|&v| v > 0), "{id}");
                }
                assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[2] == p[3] && p[3] <= 190));
            }
        }
    }
}
