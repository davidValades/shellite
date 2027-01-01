//! Emojis, faces made of letters, and signs: which there are, what they are called, and finding one.
//!
//! The names come from Unicode (`tools/emoji/build.mjs`). They are unpacked when somebody opens the panel and
//! dropped with it, so a `Book` is not something to keep.
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shelf {
    #[default]
    Emoji,
    Kaomoji,
    Signs,
}
impl Shelf {
    pub const ALL: [Shelf; 3] = [Shelf::Emoji, Shelf::Kaomoji, Shelf::Signs];
    /// How many stand next to each other.
    pub fn columns(self) -> usize {
        if self == Shelf::Kaomoji {
            3
        } else {
            11
        }
    }
    /// The one after it, or before it.
    pub fn next(self, back: bool) -> Shelf {
        let i = Self::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Self::ALL[(i + if back { 2 } else { 1 }) % 3]
    }
}

/// The part of the list something is in, with its title in English and what stands for it.
#[derive(Debug, PartialEq)]
pub struct Group {
    key: &'static str,
    pub shelf: Shelf,
    pub title: &'static str,
    pub sign: &'static str,
}
const fn group(key: &'static str, shelf: Shelf, title: &'static str, sign: &'static str) -> Group {
    Group { key, shelf, title, sign }
}
pub static GROUPS: [Group; 23] = [
    group("smileys", Shelf::Emoji, "Smileys", "😀"),
    group("people", Shelf::Emoji, "People", "👋"),
    group("animals", Shelf::Emoji, "Animals and nature", "🐻"),
    group("food", Shelf::Emoji, "Food and drink", "🍔"),
    group("travel", Shelf::Emoji, "Travel and places", "🚗"),
    group("activities", Shelf::Emoji, "Activities", "⚽"),
    group("objects", Shelf::Emoji, "Objects", "💡"),
    group("symbols", Shelf::Emoji, "Symbols", "❤️"),
    group("flags", Shelf::Emoji, "Flags", "🏁"),
    group("joy", Shelf::Kaomoji, "Joy", ""),
    group("love", Shelf::Kaomoji, "Love", ""),
    group("sadness", Shelf::Kaomoji, "Sadness", ""),
    group("anger", Shelf::Kaomoji, "Anger", ""),
    group("surprise", Shelf::Kaomoji, "Surprise", ""),
    group("animals ", Shelf::Kaomoji, "Animals", ""),
    group("actions", Shelf::Kaomoji, "Actions", ""),
    group("punctuation", Shelf::Signs, "Punctuation", ""),
    group("currency", Shelf::Signs, "Currency", ""),
    group("math", Shelf::Signs, "Mathematics", ""),
    group("arrows", Shelf::Signs, "Arrows", ""),
    group("shapes", Shelf::Signs, "Shapes", ""),
    group("latin", Shelf::Signs, "Latin letters", ""),
    group("greek", Shelf::Signs, "Greek letters", ""),
];
const LATIN: &str = "ÀÁÂÃÄÅĀĂĄÆÇĆČĎĐÈÉÊËĒĖĘĚĞÌÍÎÏĪĮİĹĽŁÑŃŇÒÓÔÕÖØŌŐŒŔŘŚŞŠȘŤȚÙÚÛÜŪŮŰÝŸŹŻŽÐÞàáâãäåāăąæçćčďđèéêëēėęěğìíîïīįıĺľłñńňòóôõöøōőœŕřśşšșßťțùúûüūůűýÿźżžðþªº";
const GREEK: &str = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩαβγδεζηθικλμνξοπρσςτυφχψω";

pub const TONES: usize = 6;
const LIGHTEST: char = '\u{1F3FB}';
/// Emojis from this version on may be missing in the font of Windows.
const NEW: f32 = 15.0;

struct Entry {
    group: u8,
    text: Range<u32>,
    /// The same with the lightest skin, if it has a skin.
    light: Range<u32>,
    /// Whose name it has: its own, that of an emoji that means the same, or none.
    name: Option<u16>,
    new: bool,
}

/// The names in one language, each with other words for the same after it: `name|word|word`.
struct Names {
    text: String,
    /// The same without capitals and accents, for searching.
    low: String,
    /// Where each line begins and its name ends, in both.
    at: Vec<[Range<u32>; 2]>,
    lines: Vec<Range<u32>>,
}
impl Names {
    fn read(packed: &[u8]) -> Names {
        let text = unpack(packed);
        let (mut low, mut at, mut lines) = (String::with_capacity(text.len()), vec![], vec![]);
        let mut start = 0;
        for l in text.lines() {
            let name = l.find('|').unwrap_or(l.len());
            let from = low.len() as u32;
            low.extend(l[..name].chars().map(plain));
            let end = low.len() as u32;
            low.extend(l[name..].chars().map(plain));
            at.push([start..start + name as u32, from..end]);
            lines.push(from..low.len() as u32);
            start += l.len() as u32 + 1;
        }
        Names { text, low, at, lines }
    }
    fn name(&self, i: usize) -> &str {
        self.at.get(i).map_or("", |a| cut(&self.text, &a[0]))
    }
    fn score(&self, i: usize, words: &[String]) -> Option<i32> {
        let (line, name) = (self.lines.get(i)?, &self.at[i][1]);
        let long = (name.end - name.start) as usize;
        let line = cut(&self.low, line);
        words.iter().map(|w| rank(line, long, w)).sum::<Option<i32>>().map(|s| s - (long / 4) as i32)
    }
}

fn unpack(packed: &[u8]) -> String {
    crate::pack::inflate(packed).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default()
}
fn cut<'a>(s: &'a str, r: &Range<u32>) -> &'a str {
    &s[r.start as usize..r.end as usize]
}

/// A letter as somebody in a hurry types it. Without its accents, those of Vietnamese too, whose names would
/// otherwise need an input method.
fn plain(c: char) -> char {
    match crate::search::fold(c) {
        'ā' | '\u{1EA0}'..='\u{1EB7}' => 'a',
        'ē' | 'ė' | '\u{1EB8}'..='\u{1EC7}' => 'e',
        'ī' | 'į' | 'ı' | 'ĩ' | '\u{1EC8}'..='\u{1ECB}' => 'i',
        'ō' | 'ơ' | '\u{1ECC}'..='\u{1EE3}' => 'o',
        'ū' | 'ư' | 'ũ' | '\u{1EE4}'..='\u{1EF1}' => 'u',
        '\u{1EF2}'..='\u{1EF9}' => 'y',
        'ğ' => 'g',
        'ё' => 'е',
        c => c,
    }
}

/// How well a word fits a line of names; the first `long` bytes are the name itself.
fn rank(line: &str, long: usize, word: &str) -> Option<i32> {
    // Nothing separates the words there.
    let dense = word.chars().any(|c| c >= '\u{2E80}');
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    line.match_indices(word)
        .filter_map(|(i, _)| {
            let end = i + word.len();
            let (named, starts, ends) = (i < long, !letter(line[..i].chars().next_back()), !letter(line[end..].chars().next()));
            Some(match (named, starts, ends) {
                (true, true, _) if i == 0 && end == long => 1000,
                (true, true, true) => 700,
                (false, true, true) => 650,
                (true, true, false) => 600,
                (false, true, false) => 450,
                _ if dense => 400,
                _ if word.len() >= 3 => 150,
                _ => return None,
            })
        })
        .max()
}

macro_rules! names {
    ($($code:literal)*) => {
        fn packed(code: &str) -> Option<&'static [u8]> {
            match code {
                $($code => Some(include_bytes!(concat!(env!("OUT_DIR"), "/emoji-", $code, ".deflate"))),)*
                _ => None,
            }
        }
    };
}
names!("en" "cs" "de" "es" "fr" "it" "hu" "pl" "pt" "vi" "tr" "ru" "ja" "zh-cn" "zh-tw" "ko");

/// Everything there is to choose from, with its names in one language.
pub struct Book {
    text: String,
    list: Vec<Entry>,
    names: Names,
    /// Many people search in English, whatever language they read.
    english: Option<Names>,
}
impl Book {
    /// `drawn`: whether the font of Windows has a new emoji.
    pub fn open(language: &str, drawn: impl Fn(&str) -> bool) -> Book {
        let mut text = unpack(include_bytes!(concat!(env!("OUT_DIR"), "/emoji-list.deflate")));
        let mut list: Vec<Entry> = vec![];
        let (mut now, mut start, mut n) = (None, 0u32, 0u16);
        for l in text.lines() {
            let next = start + l.len() as u32 + 1;
            if let Some(g) = l.strip_prefix('@') {
                now = GROUPS.iter().position(|x| x.key == g);
            } else {
                let mut parts = l.split('\t');
                let (s, light, version) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
                let end = start + s.len() as u32;
                if let Some(g) = now {
                    let new = version.parse::<f32>().is_ok_and(|v| v >= NEW);
                    let light = if light.is_empty() { 0..0 } else { end + 1..end + 1 + light.len() as u32 };
                    list.push(Entry { group: g as u8, text: start..end, light, name: Some(n), new });
                }
                n += 1;
            }
            start = next;
        }
        list.retain(|e| !e.new || drawn(cut(&text, &e.text)));
        for l in unpack(include_bytes!(concat!(env!("OUT_DIR"), "/emoji-kaomoji.deflate"))).lines() {
            if let Some(g) = l.strip_prefix('@') {
                now = GROUPS.iter().position(|x| x.shelf == Shelf::Kaomoji && x.key.trim_end() == g);
            } else if let (Some((like, face)), Some(g)) = (l.split_once('\t'), now) {
                let name = list.iter().find(|e| cut(&text, &e.text) == like).and_then(|e| e.name);
                let at = text.len() as u32;
                text.push_str(face);
                list.push(Entry { group: g as u8, text: at..text.len() as u32, light: 0..0, name, new: false });
            }
        }
        for (key, letters) in [("latin", LATIN), ("greek", GREEK)] {
            let g = GROUPS.iter().position(|x| x.key == key).unwrap_or(0) as u8;
            for c in letters.chars() {
                let at = text.len() as u32;
                text.push(c);
                list.push(Entry { group: g, text: at..text.len() as u32, light: 0..0, name: None, new: false });
            }
        }
        let english = (language != "en").then(|| Names::read(packed("en").unwrap_or_default()));
        Book { text, list, names: Names::read(packed(language).or_else(|| packed("en")).unwrap_or_default()), english }
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    /// As it is without a colour of skin.
    pub fn text(&self, i: usize) -> &str {
        self.list.get(i).map_or("", |e| cut(&self.text, &e.text))
    }
    /// With a colour of skin, from 1 for the lightest to 5; 0 is the yellow one. Most have none to change.
    pub fn toned(&self, i: usize, tone: u8) -> String {
        let light = self.list.get(i).map_or("", |e| cut(&self.text, &e.light));
        match char::from_u32(LIGHTEST as u32 + tone.wrapping_sub(1) as u32).filter(|_| (1..TONES as u8).contains(&tone) && !light.is_empty()) {
            Some(t) => light.replace(LIGHTEST, t.encode_utf8(&mut [0; 4])),
            None => self.text(i).to_string(),
        }
    }
    pub fn name(&self, i: usize) -> &str {
        let Some(e) = self.list.get(i) else { return "" };
        let own = e.name.map_or("", |n| self.names.name(n as usize));
        match &self.english {
            Some(en) if own.is_empty() => e.name.map_or("", |n| en.name(n as usize)),
            _ => own,
        }
    }
    /// What a colour of skin is called; nothing for the yellow one.
    pub fn tone_name(&self, tone: u8) -> &str {
        // They are the last ones with a name.
        (self.names.at.len() + tone as usize).checked_sub(TONES).filter(|_| tone > 0).map_or("", |i| self.names.name(i))
    }
    pub fn position(&self, text: &str) -> Option<usize> {
        self.list.iter().position(|e| cut(&self.text, &e.text) == text)
    }
    fn on(&self, s: Shelf) -> impl Iterator<Item = (usize, &Entry)> {
        self.list.iter().enumerate().filter(move |(_, e)| GROUPS[e.group as usize].shelf == s)
    }

    /// What a shelf shows: what was used last and then all of it, or what fits the search, best first.
    pub fn show(&self, s: Shelf, query: &str, recent: &[String]) -> Grid {
        let mut g = Grid { items: vec![], heads: vec![], columns: s.columns() };
        let words: Vec<String> = query.split_whitespace().map(|w| w.chars().map(plain).collect()).collect();
        if !words.is_empty() {
            let mut hits: Vec<(i32, usize)> = self
                .on(s)
                .filter_map(|(i, e)| {
                    let Some(n) = e.name else {
                        // Letters are found by the letter they come from.
                        let c = plain(self.text(i).chars().next()?);
                        return (words.len() == 1 && words[0].chars().eq([c])).then_some((900, i));
                    };
                    let own = self.names.score(n as usize, &words);
                    let english = self.english.as_ref().and_then(|e| e.score(n as usize, &words)).map(|s| s - 120);
                    own.max(english).or_else(|| (self.text(i) == query.trim()).then_some(2000)).map(|s| (s, i))
                })
                .collect();
            hits.sort_by_key(|h| -h.0);
            g.items = hits.into_iter().map(|h| h.1 as u16).collect();
            return g;
        }
        let used = recent.iter().filter_map(|t| self.position(t)).filter(|i| GROUPS[self.list[*i].group as usize].shelf == s).take(2 * g.columns);
        g.items = used.map(|i| i as u16).collect();
        if !g.items.is_empty() {
            g.heads.push((None, 0));
        }
        let mut last = None;
        for (i, e) in self.on(s) {
            if last.replace(e.group) != Some(e.group) {
                g.heads.push((Some(e.group), g.items.len()));
            }
            g.items.push(i as u16);
        }
        g
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// The title of a group; `None` for what was used last.
    Head(Option<u8>),
    /// These places of the grid.
    Row(Range<usize>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    First,
    Last,
}

/// What is shown, in rows with titles between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    pub items: Vec<u16>,
    /// The titles and the place of the first thing below each.
    heads: Vec<(Option<u8>, usize)>,
    pub columns: usize,
}
impl Grid {
    pub fn lines(&self) -> Vec<Line> {
        let mut v = vec![];
        let first = self.heads.first().map_or(self.items.len(), |h| h.1);
        let parts = std::iter::once((None, 0, first)).chain(self.heads.iter().enumerate().map(|(i, h)| (Some(h.0), h.1, self.heads.get(i + 1).map_or(self.items.len(), |n| n.1))));
        for (head, from, to) in parts {
            v.extend(head.map(Line::Head));
            v.extend((from..to).step_by(self.columns.max(1)).map(|a| Line::Row(a..(a + self.columns).min(to))));
        }
        v
    }
    /// Where a group begins.
    pub fn first(&self, group: u8) -> Option<usize> {
        self.heads.iter().find(|h| h.0 == Some(group)).map(|h| h.1)
    }
    /// The group a place is in.
    pub fn group(&self, at: usize) -> Option<u8> {
        self.heads.iter().rev().find(|h| h.1 <= at)?.0
    }
    pub fn go(&self, at: usize, go: Go) -> usize {
        const PAGE: usize = 5;
        let last = self.items.len().saturating_sub(1);
        let rows = match go {
            Go::Left => return at.saturating_sub(1),
            Go::Right => return (at + 1).min(last),
            Go::First => return 0,
            Go::Last => return last,
            Go::Up | Go::Down => 1,
            Go::PageUp | Go::PageDown => PAGE,
        };
        let all: Vec<Range<usize>> = self.lines().into_iter().filter_map(|l| if let Line::Row(r) = l { Some(r) } else { None }).collect();
        let Some(row) = all.iter().position(|r| r.contains(&at)) else { return 0 };
        let to = if matches!(go, Go::Up | Go::PageUp) { row.saturating_sub(rows) } else { (row + rows).min(all.len() - 1) };
        // The last row of a group may be a short one.
        (all[to].start + at - all[row].start).min(all[to].end - 1)
    }
}

/// What is remembered between two times.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The last one first, without its colour of skin.
    pub recent: Vec<String>,
    pub tone: u8,
}
impl Memory {
    const MOST: usize = 66;
    pub fn used(&mut self, text: &str) {
        self.recent.retain(|t| t != text);
        self.recent.insert(0, text.to_string());
        self.recent.truncate(Self::MOST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CODES: [&str; 16] = ["en", "cs", "de", "es", "fr", "it", "hu", "pl", "pt", "vi", "tr", "ru", "ja", "zh-cn", "zh-tw", "ko"];
    fn best(code: &str, q: &str) -> String {
        let b = Book::open(code, |_| true);
        let g = b.show(Shelf::Emoji, q, &[]);
        g.items.first().map_or(String::new(), |i| b.text(*i as usize).to_string())
    }

    #[test]
    fn every_language_names_everything() {
        for code in crate::i18n::locales().iter().map(|l| l.code) {
            assert!(CODES.contains(&code) && packed(code).is_some(), "{code}: node tools/emoji/build.mjs");
            let b = Book::open(code, |_| true);
            assert!(b.len() > 2400, "{code}: {}", b.len());
            assert_eq!(b.names.at.len(), b.list.iter().filter_map(|e| e.name).max().unwrap() as usize + 1 + 5, "{code}: a line for each");
            for (i, e) in b.list.iter().enumerate() {
                assert!(!b.text(i).is_empty());
                assert!(e.name.is_none() == (GROUPS[e.group as usize].key == "latin" || GROUPS[e.group as usize].key == "greek"), "{code}: {}", b.text(i));
                assert!(e.name.is_none() || !b.name(i).is_empty(), "{code}: {}", b.text(i));
            }
            assert!((1..6).all(|t| !b.tone_name(t).is_empty()) && b.tone_name(0).is_empty(), "{code}");
        }
        let es = Book::open("es", |_| true);
        assert_eq!(es.tone_name(1), "tono de piel claro");
    }
    #[test]
    fn every_group_has_something_and_a_title() {
        let b = Book::open("en", |_| true);
        for (i, g) in GROUPS.iter().enumerate() {
            assert!(b.list.iter().any(|e| e.group as usize == i), "{}", g.title);
            assert_eq!(g.sign.is_empty(), g.shelf != Shelf::Emoji);
            assert!(g.sign.is_empty() || b.position(g.sign).is_some(), "{}", g.sign);
        }
    }
    #[test]
    fn found_in_the_language_and_in_english() {
        for (code, q, what) in [
            ("en", "red heart", "❤️"),
            ("es", "corazon rojo", "❤️"),
            ("es", "Corazón Rojo", "❤️"),
            ("es", "red heart", "❤️"),
            ("de", "rotes herz", "❤️"),
            ("ru", "красное сердце", "❤️"),
            ("vi", "trai tim do", "❤️"),
            ("ja", "赤いハート", "❤️"),
            ("es", "pizza", "🍕"),
            ("es", "bandera españa", "🇪🇸"),
            ("es", "🍕", "🍕"),
            ("es", "qwertz", ""),
        ] {
            assert_eq!(best(code, q), what, "{code}: {q}");
        }
    }
    #[test]
    fn each_shelf_is_searched_on_its_own() {
        let b = Book::open("es", |_| true);
        let first = |s, q| b.show(s, q, &[]).items.first().map(|i| b.text(*i as usize).to_string()).unwrap_or_default();
        assert_eq!(first(Shelf::Kaomoji, "oso"), "ʕ•ᴥ•ʔ");
        assert_eq!(first(Shelf::Signs, "euro"), "€");
        assert_eq!(first(Shelf::Signs, "ñ"), "Ñ");
        assert_eq!(first(Shelf::Signs, "n"), "Ñ");
    }
    #[test]
    fn skin_goes_where_there_is_skin() {
        let b = Book::open("en", |_| true);
        let toned = |s: &str, t| b.toned(b.position(s).unwrap(), t);
        assert_eq!([toned("👋", 0), toned("👋", 1), toned("👋", 5), toned("👋", 9)], ["👋", "👋🏻", "👋🏿", "👋"]);
        assert_eq!(toned("🕵️‍♂️", 3), "🕵🏽‍♂️");
        assert_eq!(toned("🧑‍🤝‍🧑", 2), "🧑🏼‍🤝‍🧑🏼");
        assert_eq!(toned("🍕", 3), "🍕");
    }
    #[test]
    fn what_the_font_lacks_is_left_out() {
        let all = Book::open("en", |_| true);
        let some = Book::open("en", |_| false);
        assert!(some.len() < all.len() && some.position("😀").is_some());
        let last = |b: &Book| b.name(b.position("€").unwrap()).to_string();
        assert_eq!(last(&some), last(&all), "names stay with what they belong to");
    }
    #[test]
    fn the_keyboard_goes_through_short_rows_and_titles() {
        let g = Grid { items: (0..14).collect(), heads: vec![(None, 0), (Some(1), 2), (Some(2), 9)], columns: 4 };
        // 0 1 | 2 3 4 5 / 6 7 8 | 9 10 11 12 / 13
        assert_eq!(g.lines().iter().filter(|l| matches!(l, Line::Row(_))).count(), 5);
        assert_eq!(g.lines()[..3], [Line::Head(None), Line::Row(0..2), Line::Head(Some(1))]);
        assert_eq!([g.go(0, Go::Up), g.go(1, Go::Down), g.go(5, Go::Down), g.go(8, Go::Down), g.go(12, Go::Down), g.go(13, Go::Down)], [0, 3, 8, 11, 13, 13]);
        assert_eq!([g.go(3, Go::Up), g.go(5, Go::Up), g.go(0, Go::Left), g.go(13, Go::Right), g.go(13, Go::PageUp), g.go(1, Go::PageDown)], [1, 1, 0, 13, 0, 13]);
        assert_eq!((g.first(2), g.group(9), g.group(8), g.group(0)), (Some(9), Some(2), Some(1), None));
        assert_eq!(Grid::default().go(0, Go::Down), 0);
        assert!(Grid::default().lines().is_empty());
    }
    #[test]
    fn the_last_ones_come_first_and_once() {
        let mut m = Memory::default();
        for t in ["😀", "€", "👋", "😀", "?"] {
            m.used(t);
        }
        assert_eq!(m.recent, ["?", "😀", "👋", "€"]);
        let b = Book::open("en", |_| true);
        let g = b.show(Shelf::Emoji, "", &m.recent);
        assert_eq!(g.items[..2].iter().map(|i| b.text(*i as usize)).collect::<Vec<_>>(), ["😀", "👋"]);
        assert_eq!(g.lines()[0], Line::Head(None));
        assert_eq!(b.show(Shelf::Kaomoji, "", &m.recent).lines()[0], Line::Head(Some(9)));
        (0..100).for_each(|i| m.used(&i.to_string()));
        assert_eq!(m.recent.len(), Memory::MOST);
    }
}
