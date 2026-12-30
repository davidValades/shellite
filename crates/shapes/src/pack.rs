//! Compact RFC 1951 raw DEFLATE decoder for embedded assets. Zero dependencies.

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const CL_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

struct Bits<'a> {
    src: &'a [u8],
    pos: usize,
    acc: u64,
    n: u32,
}

impl<'a> Bits<'a> {
    fn new(src: &'a [u8]) -> Self {
        Self { src, pos: 0, acc: 0, n: 0 }
    }
    fn refill(&mut self) {
        while self.n <= 56 && self.pos < self.src.len() {
            self.acc |= (self.src[self.pos] as u64) << self.n;
            self.pos += 1;
            self.n += 8;
        }
    }
    fn peek(&mut self, k: u32) -> u32 {
        if self.n < k {
            self.refill();
        }
        (self.acc & ((1u64 << k) - 1)) as u32
    }
    fn take(&mut self, k: u32) -> Option<()> {
        if self.n < k {
            return None;
        }
        self.acc >>= k;
        self.n -= k;
        Some(())
    }
    fn bits(&mut self, k: u32) -> Option<u32> {
        if k == 0 {
            return Some(0);
        }
        let v = self.peek(k);
        self.take(k)?;
        Some(v)
    }
    fn bytes(&mut self, mut len: usize, out: &mut Vec<u8>) -> Option<()> {
        while len > 0 && self.n >= 8 {
            out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
            len -= 1;
        }
        if self.pos + len > self.src.len() {
            return None;
        }
        out.extend_from_slice(&self.src[self.pos..self.pos + len]);
        self.pos += len;
        Some(())
    }
}

struct Table {
    max: u32,
    entries: Vec<u16>,
}

impl Table {
    fn new(lengths: &[u8]) -> Option<Self> {
        let max = lengths.iter().copied().max().unwrap_or(0) as u32;
        if max > 15 {
            return None;
        }
        let mut count = [0u32; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        count[0] = 0;
        let (mut next, mut code) = ([0u32; 16], 0u32);
        for b in 1..16 {
            code = (code + count[b - 1]) << 1;
            next[b] = code;
            if count[b] > 0 && code + count[b] > (1 << b) {
                return None;
            }
        }
        let mut entries = vec![0u16; 1 << max];
        for (sym, &l) in lengths.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let rev = (next[l as usize] as u16).reverse_bits() as usize >> (16 - l as usize);
            next[l as usize] += 1;
            for k in (rev..entries.len()).step_by(1 << l) {
                entries[k] = (l as u16) << 9 | (sym as u16);
            }
        }
        Some(Self { max, entries })
    }

    fn sym(&self, b: &mut Bits) -> Option<usize> {
        let e = *self.entries.get(b.peek(self.max) as usize)?;
        if e == 0 {
            return None;
        }
        b.take((e >> 9) as u32)?;
        Some((e & 511) as usize)
    }
}

pub fn inflate(input: &[u8]) -> Option<Vec<u8>> {
    let mut b = Bits::new(input);
    let mut out = Vec::with_capacity(input.len() * 2);
    let mut fixed = None;
    loop {
        let last = b.bits(1)? == 1;
        match b.bits(2)? {
            0 => {
                b.take(b.n % 8)?;
                let len = b.bits(16)? as usize;
                if b.bits(16)? as usize != (!len & 0xFFFF) {
                    return None;
                }
                b.bytes(len, &mut out)?;
            }
            kind @ (1 | 2) => {
                let dynamic;
                let (lt, dt) = if kind == 1 {
                    let pair = fixed.get_or_insert_with(|| {
                        let mut l = [8u8; 288];
                        l[144..256].fill(9);
                        l[256..280].fill(7);
                        (Table::new(&l).unwrap(), Table::new(&[5u8; 30]).unwrap())
                    });
                    (&pair.0, &pair.1)
                } else {
                    let (hlit, hdist, hclen) = (b.bits(5)? as usize + 257, b.bits(5)? as usize + 1, b.bits(4)? as usize + 4);
                    if hlit > 286 || hdist > 30 {
                        return None;
                    }
                    let mut cl = [0u8; 19];
                    for &o in &CL_ORDER[..hclen] {
                        cl[o] = b.bits(3)? as u8;
                    }
                    let ct = Table::new(&cl)?;
                    let mut lens = vec![0u8; hlit + hdist];
                    let mut i = 0;
                    while i < lens.len() {
                        let (val, rep) = match ct.sym(&mut b)? {
                            s @ 0..=15 => (s as u8, 1),
                            16 => (*lens[..i].last()?, 3 + b.bits(2)? as usize),
                            17 => (0, 3 + b.bits(3)? as usize),
                            _ => (0, 11 + b.bits(7)? as usize),
                        };
                        if i + rep > lens.len() {
                            return None;
                        }
                        lens[i..i + rep].fill(val);
                        i += rep;
                    }
                    dynamic = (Table::new(&lens[..hlit])?, Table::new(&lens[hlit..])?);
                    (&dynamic.0, &dynamic.1)
                };
                loop {
                    let s = lt.sym(&mut b)?;
                    if s < 256 {
                        out.push(s as u8);
                    } else if s == 256 {
                        break;
                    } else {
                        let c = s - 257;
                        if c >= 29 {
                            return None;
                        }
                        let len = LBASE[c] as usize + b.bits(LEXT[c] as u32)? as usize;
                        let d = dt.sym(&mut b)?;
                        if d >= 30 {
                            return None;
                        }
                        let dist = DBASE[d] as usize + b.bits(DEXT[d] as u32)? as usize;
                        if dist > out.len() {
                            return None;
                        }
                        let from = out.len() - dist;
                        let mut left = len;
                        while left > 0 {
                            let step = left.min(out.len() - from);
                            out.extend_from_within(from..from + step);
                            left -= step;
                        }
                    }
                }
            }
            _ => return None,
        }
        if last {
            return Some(out);
        }
    }
}

#[cfg(test)]
#[path = "deflate.rs"]
mod deflate;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_empty_repetitive_and_incompressible_inputs() {
        for sample in [Vec::new(), b"hello".to_vec(), b"abcabcabcabcabcabcabcabcabcabcabcabc".repeat(300), (0..20_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect()] {
            let packed = deflate::deflate(&sample);
            assert_eq!(inflate(&packed).as_deref(), Some(sample.as_slice()));
        }
        assert!(inflate(&[0xff, 0xff]).is_none());
    }
}
