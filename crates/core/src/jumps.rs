//! What a program keeps in its jump list: documents used lately, what was pinned there, and its own tasks.
//!
//! Windows has two files for each program, named after its id. One it writes by itself (documents and pins, an OLE file with a
//! stream called `DestList`), the other comes from the program (categories and tasks). Neither is documented by Microsoft.
//! Everything here accepts any bytes without panicking.

use std::collections::HashMap;

/// The most that is shown of the documents, like in Windows. Pins and tasks count on their own.
pub const DOCUMENTS: usize = 10;

/// The name of both files: a checksum of the program's id, whose case does not matter.
pub fn file_name(id: &str) -> String {
    let sum = id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes).fold(u64::MAX, |sum, b| {
        let mut x = (sum ^ b as u64) & 0xff;
        for _ in 0..8 {
            x = if x & 1 != 0 { x >> 1 ^ 0x92C6_4265_D321_39A4 } else { x >> 1 };
        }
        sum >> 8 ^ x
    });
    format!("{sum:x}")
}

/// A document in `DestList`.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The stream that holds its shortcut.
    pub stream: String,
    /// What it leads to, in the words of Windows. Only good for telling entries apart.
    pub path: String,
    /// Its place among the pinned ones.
    pub pin: Option<u32>,
    /// When it was used last, in the units of Windows.
    pub used: u64,
    /// How often, more or less.
    pub count: f32,
}

struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

fn utf16(b: &[u8]) -> String {
    String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())
}

/// The documents of a `DestList` stream, in the order they are in. What cannot be read ends the list.
pub fn documents(list: &[u8]) -> Vec<Entry> {
    let mut b = Bytes(list);
    let mut out = vec![];
    let Some(version) = b.u32() else { return out };
    if b.take(28).is_none() {
        return out;
    }
    let mut one = || {
        b.take(88)?;
        let number = b.u32()?;
        b.take(4)?;
        let count = f32::from_bits(b.u32()?);
        let used = b.u64()?;
        let pin = b.u32()? as i32;
        // Windows 10 made the entries longer, at both ends of the path.
        b.take(if version > 1 { 16 } else { 0 })?;
        let n = b.u16()? as usize * 2;
        let path = utf16(b.take(n)?);
        b.take(if version > 1 { 4 } else { 0 })?;
        Some(Entry { stream: format!("{number:x}"), path, pin: u32::try_from(pin).ok(), used, count: if count.is_finite() { count } else { 0.0 } })
    };
    while let Some(e) = one() {
        out.push(e);
    }
    out
}

/// Whether opening this file the usual way could run what is in it. Windows has a list of its own, without the languages that
/// bring their own program along.
pub fn runs(path: &str) -> bool {
    const KINDS: [&str; 46] = [
        "exe",
        "com",
        "scr",
        "pif",
        "cpl",
        "msc",
        "msi",
        "msp",
        "msix",
        "appx",
        "msixbundle",
        "appxbundle",
        "appinstaller",
        "appref-ms",
        "application",
        "gadget",
        "bat",
        "cmd",
        "ps1",
        "psm1",
        "psc1",
        "vbs",
        "vbe",
        "vb",
        "js",
        "jse",
        "ws",
        "wsf",
        "wsh",
        "wsc",
        "sct",
        "hta",
        "reg",
        "inf",
        "lnk",
        "url",
        "scf",
        "jar",
        "py",
        "pyw",
        "pyz",
        "pl",
        "rb",
        "sh",
        "ahk",
        "au3",
    ];
    // Windows leaves out dots and spaces at the end of a name.
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default().trim_end_matches(['.', ' ']);
    name.rsplit_once('.').is_some_and(|(_, kind)| KINDS.iter().any(|k| kind.eq_ignore_ascii_case(k)))
}

/// Which entries are gone from a list, or are no longer pinned. Where several lead to the same place, the one with the same
/// stream is the same.
pub fn lost<'a>(was: &'a [Entry], now: &[Entry]) -> Vec<&'a Entry> {
    let mut left: HashMap<String, Vec<&Entry>> = HashMap::new();
    for e in now {
        left.entry(e.path.to_lowercase()).or_default().push(e);
    }
    let (mut out, mut moved) = (vec![], vec![]);
    for e in was {
        match left.get_mut(&e.path.to_lowercase()).and_then(|v| Some(v.swap_remove(v.iter().position(|n| n.stream == e.stream)?))) {
            Some(n) if e.pin.is_some() && n.pin.is_none() => out.push(e),
            Some(_) => {}
            None => moved.push(e),
        }
    }
    // Pins first, so that no other entry takes theirs.
    moved.sort_by_key(|e| e.pin.is_none());
    for e in moved {
        let v = left.entry(e.path.to_lowercase()).or_default();
        match v.iter().position(|n| n.pin.is_some() == e.pin.is_some()).or_else(|| v.iter().position(|n| n.pin.is_some())) {
            Some(i) => drop(v.swap_remove(i)),
            None => out.push(e),
        }
    }
    out
}

/// A list that Windows fills in where a program asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    Frequent,
    Recent,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Category<T> {
    /// By a name of the program's own.
    Own(String, Vec<T>),
    Known(Known),
    Tasks(Vec<T>),
}

/// What a program has put together itself. `object` reads one entry, given the id of its class and everything after that, and
/// says how many bytes it was. Only it knows the length, so what it cannot read ends the list. `None`: the file asks for nothing.
/// Most are like that, because Windows writes them for programs that never made a list.
pub fn categories<T>(file: &[u8], mut object: impl FnMut([u8; 16], &[u8]) -> Option<(T, usize)>) -> Option<Vec<Category<T>>> {
    const END: u32 = 0xBABF_FBAB;
    let mut out = vec![];
    let mut b = Bytes(file);
    let (version, n, _) = (b.u32()?, b.u32()?, b.u32()?);
    if version != 2 || n == 0 {
        return None;
    }
    let mut read = || {
        for _ in 0..n {
            let kind = b.u32()?;
            let name = if kind == 0 {
                let n = b.u16()? as usize * 2;
                utf16(b.take(n)?)
            } else {
                String::new()
            };
            let mut whole = true;
            match kind {
                1 => match b.u32()? {
                    1 => out.push(Category::Known(Known::Frequent)),
                    2 => out.push(Category::Known(Known::Recent)),
                    _ => {}
                },
                0 | 2 => {
                    let mut items = vec![];
                    for _ in 0..b.u32()? {
                        let one = b.take(16).and_then(|class| object(class.try_into().ok()?, b.0)).and_then(|(x, n)| b.take(n).map(|_| x));
                        match one {
                            Some(x) => items.push(x),
                            None => {
                                whole = false;
                                break;
                            }
                        }
                    }
                    out.push(if kind == 0 { Category::Own(name, items) } else { Category::Tasks(items) });
                }
                _ => return None,
            }
            if !whole || b.u32()? != END {
                return None;
            }
        }
        Some(())
    };
    let _ = read();
    Some(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Title {
    Pinned,
    Frequent,
    Recent,
    Own(String),
    Tasks,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Group<T> {
    pub title: Title,
    pub items: Vec<T>,
}

/// Puts the list together the way Windows does: pins first and tasks last. A program without categories of its own gets what
/// was used lately. One that has a file gets only what it asked for. `same` tells whether two entries lead to the same place.
pub fn arrange<T: Clone>(documents: &[(Entry, T)], own: Option<Vec<Category<T>>>, same: impl Fn(&T, &T) -> bool) -> Vec<Group<T>> {
    let mut pinned: Vec<_> = documents.iter().filter(|d| d.0.pin.is_some()).collect();
    pinned.sort_by_key(|d| d.0.pin);
    let mut shown: Vec<T> = pinned.iter().map(|d| d.1.clone()).collect();
    let mut out = vec![Group { title: Title::Pinned, items: shown.clone() }];
    let (mut left, mut tasks) = (DOCUMENTS, vec![]);
    for c in own.unwrap_or_else(|| vec![Category::Known(Known::Recent)]) {
        let (title, items) = match c {
            Category::Tasks(t) => {
                tasks.extend(t);
                continue;
            }
            Category::Own(name, items) => (Title::Own(name), items),
            Category::Known(k) => {
                let mut v: Vec<_> = documents.iter().filter(|d| d.0.pin.is_none()).collect();
                match k {
                    Known::Recent => v.sort_by_key(|d| std::cmp::Reverse(d.0.used)),
                    Known::Frequent => v.sort_by(|a, b| b.0.count.total_cmp(&a.0.count).then(b.0.used.cmp(&a.0.used))),
                }
                (if k == Known::Recent { Title::Recent } else { Title::Frequent }, v.into_iter().map(|d| d.1.clone()).collect())
            }
        };
        let mut kept = vec![];
        for i in items {
            if left > 0 && !shown.iter().any(|s| same(s, &i)) {
                shown.push(i.clone());
                kept.push(i);
                left -= 1;
            }
        }
        out.push(Group { title, items: kept });
    }
    out.push(Group { title: Title::Tasks, items: tasks });
    out.retain(|g| !g.items.is_empty());
    out
}

/// Leaves out what there is no room for: a group takes a line for its title and one for each entry. Documents go first, the
/// oldest before the others, then tasks, then pins.
pub fn fit<T>(groups: &mut Vec<Group<T>>, lines: usize) {
    let last = |g: &Group<T>| match g.title {
        Title::Pinned => 2,
        Title::Tasks => 1,
        _ => 0,
    };
    while groups.iter().map(|g| g.items.len() + 1).sum::<usize>() > lines {
        let Some(i) = (0..groups.len()).rev().min_by_key(|&i| last(&groups[i])) else { return };
        groups[i].items.pop();
        if groups[i].items.is_empty() {
            groups.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_are_named_after_the_program() {
        // As seen in the folders of Windows: Notepad and Explorer.
        assert_eq!(file_name(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe"), "9b9cdc69c1c24e2b");
        assert_eq!(file_name("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a");
        assert_eq!(file_name("MICROSOFT.windows.explorer"), "f01b4d95cf55d32a");
    }

    fn entry(version: u32, number: u32, pin: i32, used: u64, count: f32) -> Vec<u8> {
        let mut v = vec![0u8; 88];
        v.extend(number.to_le_bytes());
        v.extend([0; 4]);
        v.extend(count.to_le_bytes());
        v.extend(used.to_le_bytes());
        v.extend(pin.to_le_bytes());
        v.extend(vec![0; if version > 1 { 16 } else { 0 }]);
        v.extend(3u16.to_le_bytes());
        v.extend("C:x".encode_utf16().flat_map(u16::to_le_bytes));
        v.extend(vec![0; if version > 1 { 4 } else { 0 }]);
        v
    }
    fn dest_list(version: u32) -> Vec<u8> {
        let mut v = version.to_le_bytes().to_vec();
        v.extend([0; 28]);
        v.extend(entry(version, 0x1f, -1, 20, 1.0));
        v.extend(entry(version, 2, 0, 10, 5.0));
        v
    }

    #[test]
    fn documents_of_old_and_new_windows() {
        for version in [1, 3, 4, 6] {
            let d = documents(&dest_list(version));
            assert_eq!(d.iter().map(|e| (e.stream.as_str(), e.pin, e.used, e.count)).collect::<Vec<_>>(), [("1f", None, 20, 1.0), ("2", Some(0), 10, 5.0)]);
            assert!(d.iter().all(|e| e.path == "C:x"));
        }
    }

    #[test]
    fn programs_and_scripts_are_told_from_documents() {
        for path in [r"C:\a\Setup.EXE", r"C:\a.txt\b.cmd", "x.ps1", r"C:\a\b.py", r"C:\a\letter.txt.vbs", r"C:\a\b.bat. ", "https://x/y.js"] {
            assert!(runs(path), "{path}");
        }
        for path in ["", r"C:\a\letter.txt", r"C:\a.exe\letter", r"C:\a\exe", r"C:\a\b.exe.txt", r"C:\a\page.html", r"C:\a\b.json"] {
            assert!(!runs(path), "{path}");
        }
    }

    #[test]
    fn every_entry_that_is_gone_is_noticed() {
        let list = |all: &[(&str, &str, Option<u32>)]| all.iter().map(|(s, p, pin)| Entry { stream: (*s).into(), path: (*p).into(), pin: *pin, used: 0, count: 0.0 }).collect::<Vec<_>>();
        let was = list(&[("1", "a", None), ("2", "b", Some(0)), ("3", "c", Some(1)), ("4", "x", None), ("5", "x", Some(2))]);
        let gone = |now: &[(&str, &str, Option<u32>)]| lost(&was, &list(now)).iter().map(|e| e.stream.clone()).collect::<Vec<_>>().join("");
        // In another order, with other numbers and places, with something new, and one more pinned.
        assert_eq!(gone(&[("9", "C", Some(0)), ("5", "x", Some(1)), ("4", "x", None), ("1", "A", Some(3)), ("7", "b", Some(2)), ("8", "new", None)]), "");
        // One is gone, and another in its place does not hide that.
        assert_eq!(gone(&[("2", "b", Some(0)), ("3", "c", Some(1)), ("4", "x", None), ("5", "x", Some(2)), ("6", "new", Some(3))]), "1");
        // Still there, but not pinned.
        assert_eq!(gone(&[("1", "a", None), ("2", "b", None), ("3", "c", Some(1)), ("4", "x", None), ("5", "x", Some(2))]), "2");
        // Two that lead to the same place are two.
        assert_eq!(gone(&[("1", "a", None), ("2", "b", Some(0)), ("3", "c", Some(1)), ("4", "x", None)]), "5");
        assert_eq!(gone(&[("1", "a", None), ("2", "b", Some(0)), ("3", "c", Some(1)), ("7", "x", Some(2))]), "4");
        assert_eq!(gone(&[]), "23514");
    }

    /// An object here is a length and that many bytes.
    fn object(class: [u8; 16], b: &[u8]) -> Option<(u8, usize)> {
        let n = *b.first()? as usize;
        (class == [7; 16]).then_some((*b.get(1)?, n + 1))
    }
    fn custom() -> Vec<u8> {
        let mut v = vec![];
        let end = 0xBABF_FBABu32;
        let mut put = |b: &[u8]| v.extend(b);
        [2u32, 3, 0, 0].iter().for_each(|n| put(&n.to_le_bytes()));
        put(&2u16.to_le_bytes());
        "Ab".encode_utf16().for_each(|c| put(&c.to_le_bytes()));
        put(&2u32.to_le_bytes());
        for x in *b"xy" {
            put(&[7; 16]);
            put(&[2, x, 0]);
        }
        [end, 1, 2, end, 2, 1].iter().for_each(|n| put(&n.to_le_bytes()));
        put(&[7; 16]);
        put(&[1, b't']);
        put(&end.to_le_bytes());
        v
    }

    #[test]
    fn categories_and_tasks_of_a_program() {
        let all = [Category::Own("Ab".into(), vec![b'x', b'y']), Category::Known(Known::Recent), Category::Tasks(vec![b't'])];
        assert_eq!(categories(&custom(), object), Some(all.into()));
        // Something of a class nobody knows: what came before it stays.
        let mut n = 0;
        let some = categories(&custom(), |c, b| {
            n += 1;
            object(c, b).filter(|_| n < 2)
        });
        assert_eq!(some, Some(vec![Category::Own("Ab".into(), vec![b'x'])]));
        // Written by Windows itself, and one that asks for no list at all.
        let bytes = |n: &[u32]| n.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
        assert_eq!(categories(&bytes(&[2, 0, 0]), object), None);
        assert_eq!(categories(&bytes(&[2, 1, 0, 1, u32::MAX, 0xBABF_FBAB]), object), Some(vec![]));
    }

    #[test]
    fn broken_files_never_panic() {
        for (good, custom) in [(dest_list(1), false), (dest_list(4), false), (custom(), true)] {
            for i in 0..good.len() {
                let read = |b: &[u8]| if custom { drop(categories(b, |_, b| Some(((), b.len() + 1)))) } else { drop(documents(b)) };
                read(&good[..i]);
                let mut bad = good.clone();
                bad[i] = 0xff;
                read(&bad);
                let _ = categories(&bad, object);
            }
        }
    }

    fn doc(pin: Option<u32>, used: u64, count: f32, x: u8) -> (Entry, u8) {
        (Entry { stream: String::new(), path: String::new(), pin, used, count }, x)
    }

    #[test]
    fn pins_lead_and_tasks_come_last() {
        let docs = [doc(None, 1, 9.0, b'a'), doc(Some(1), 5, 0.0, b'b'), doc(None, 3, 1.0, b'c'), doc(Some(0), 0, 0.0, b'd')];
        let show = |own| arrange(&docs, own, |a, b| a == b).into_iter().map(|g| (g.title, String::from_utf8(g.items).unwrap())).collect::<Vec<_>>();
        assert_eq!(show(None), [(Title::Pinned, "db".into()), (Title::Recent, "ca".into())]);
        assert_eq!(show(Some(vec![Category::Tasks(vec![b't'])])), [(Title::Pinned, "db".into()), (Title::Tasks, "t".into())]);
        let own = vec![Category::Tasks(vec![b't']), Category::Own("Mine".into(), vec![b'b', b'c']), Category::Known(Known::Frequent)];
        assert_eq!(show(Some(own)), [(Title::Pinned, "db".into()), (Title::Own("Mine".into()), "c".into()), (Title::Frequent, "a".into()), (Title::Tasks, "t".into())]);
    }

    #[test]
    fn a_long_list_is_cut_at_ten() {
        let docs: Vec<_> = (0..30).map(|i| doc(None, i, 0.0, i as u8)).collect();
        let g = arrange(&docs, None, |a, b| a == b);
        assert_eq!(g[0].items, (20..30).rev().collect::<Vec<u8>>());
    }

    #[test]
    fn little_room_costs_the_oldest_documents_first() {
        let group = |title, n: u8| Group { title, items: (0..n).collect() };
        let all = vec![group(Title::Pinned, 2), group(Title::Recent, 4), group(Title::Tasks, 2)];
        let left = |lines| {
            let mut g = all.clone();
            fit(&mut g, lines);
            g.into_iter().map(|g| (g.title, g.items.len())).collect::<Vec<_>>()
        };
        assert_eq!(left(11), [(Title::Pinned, 2), (Title::Recent, 4), (Title::Tasks, 2)]);
        assert_eq!(left(9), [(Title::Pinned, 2), (Title::Recent, 2), (Title::Tasks, 2)]);
        assert_eq!(left(7), [(Title::Pinned, 2), (Title::Tasks, 2)]);
        assert_eq!(left(3), [(Title::Pinned, 2)]);
        assert_eq!(left(0), []);
    }
}
