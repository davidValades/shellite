//! What a `search-ms:` link asks for. The link itself is never given to Windows: that would start Explorer.
use crate::namespace::search;

#[derive(Debug, PartialEq, Eq)]
pub struct Search { pub name: String, pub words: String, pub places: Vec<String> }

fn decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' { out.push(b); continue; }
        let mut digit = || (bytes.next()? as char).to_digit(16);
        out.push((digit()? * 16 + digit()?) as u8);
    }
    String::from_utf8(out).ok().filter(|s| !s.contains('\0'))
}

fn after<'a>(s: &'a str, start: &str) -> Option<&'a str> {
    s.get(..start.len()).filter(|p| p.eq_ignore_ascii_case(start)).map(|_| &s[start.len()..])
}

/// None for one that names neither words nor a place, or that is not written as a link.
pub fn read(link: &str) -> Option<Search> {
    if !search(link) { return None; }
    let (mut name, mut words, mut places) = (String::new(), vec![], vec![]);
    for part in link.split_once(':')?.1.trim_start_matches('/').trim_start_matches('?').split('&') {
        let Some((key, value)) = part.split_once('=') else { continue };
        let value = decode(value)?;
        if value.is_empty() { continue; }
        if key.eq_ignore_ascii_case("displayname") { name = value; }
        else if key.eq_ignore_ascii_case("query") { words.push(value); }
        else if key.eq_ignore_ascii_case("crumb") {
            match after(&value, "location:") {
                Some(place) => {
                    let place = ["recursive", "nonrecursive"].iter().find_map(|how| place.strip_suffix(how)?.strip_suffix(',')).unwrap_or(place);
                    places.push(place.trim_matches('"').to_owned());
                }
                None => words.push(value),
            }
        }
    }
    places.retain(|p| !p.is_empty());
    if words.is_empty() && places.is_empty() { return None; }
    let words = words.join(" ");
    if name.is_empty() { name.clone_from(&words); }
    Some(Search { name, words, places })
}

#[test]
fn links_say_what_and_where() {
    let s = |name: &str, words: &str, places: &[&str]| Some(Search { name: name.into(), words: words.into(), places: places.iter().map(|p| p.to_string()).collect() });
    assert_eq!(read(r"search-ms:query=one&crumb=location:C:\Fotos, José"), s("one", "one", &[r"C:\Fotos, José"]));
    assert_eq!(read("search-ms:displayname=Search%20Results&crumb=System.Generic.String%3Aa%26b&crumb=location%3AC%3A%5CJos%C3%A9,recursive"), s("Search Results", "System.Generic.String:a&b", &[r"C:\José"]));
    assert_eq!(read("SEARCH:query=100%25&crumb=kind:pics&crumb=location:C%3A%5Ca&crumb=location:D%3A%5C"), s("100% kind:pics", "100% kind:pics", &[r"C:\a", r"D:\"]));
    assert_eq!(read("search-ms:crumb=location:shell%3ADownloads"), s("", "", &["shell:Downloads"]));
    for bad in ["search-ms:", "search:query=", "search-ms:query=%", "search-ms:query=%zz", "search-ms:query=%ff", "search-ms:query=a%00", "search-ms:é", "https://a?query=b"] { assert_eq!(read(bad), None, "{bad}"); }
}
