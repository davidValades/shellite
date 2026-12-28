//! Flat, bounded blocks. Attributes are data, never passed to a browser.
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

pub(super) const BOLD: u8 = 1;
pub(super) const ITALIC: u8 = 2;
pub(super) const STRIKE: u8 = 4;
pub(super) const CODE: u8 = 8;
pub(super) const SUB: u8 = 16;
pub(super) const SUP: u8 = 32;

#[derive(Default, Debug)]
pub(super) enum Kind {
    #[default] Text,
    Heading(u8),
    Code,
    Rule,
    Picture(String, i32),
    Row(usize, bool),
}
#[derive(Default)]
pub(super) struct Span {
    pub text: String,
    pub style: u8,
    pub link: Option<usize>,
    pub cell: usize,
}
#[derive(Default)]
pub(super) struct Block {
    pub kind: Kind,
    pub spans: Vec<Span>,
    pub indent: i32,
    pub quote: bool,
    pub align: i32,
}
#[derive(Default)]
pub(crate) struct Document {
    pub(super) blocks: Vec<Block>,
    pub(super) links: Vec<String>,
    pub(super) cut: bool,
}

fn slug(value: &str) -> String {
    value.trim().chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
        .flat_map(char::to_lowercase).map(|c| if c == ' ' { '-' } else { c }).collect()
}
impl Document {
    pub(super) fn heading(&self, anchor: &str) -> Option<usize> {
        let wanted = slug(anchor);
        self.blocks.iter().position(|b| matches!(b.kind, Kind::Heading(_))
            && slug(&b.spans.iter().map(|s| s.text.as_str()).collect::<String>()) == wanted)
    }
}

#[derive(Default)]
struct Builder {
    doc: Document,
    block: Block,
    style: u8,
    link: Option<usize>,
    lists: Vec<Option<u64>>,
    quotes: usize,
    columns: usize,
    cell: usize,
    align: i32,
    suppress: Option<&'static str>,
    count: usize,
    bytes: usize,
}
impl Builder {
    fn flush(&mut self) {
        let mut b = std::mem::take(&mut self.block);
        if b.spans.is_empty() && matches!(b.kind, Kind::Text) { return; }
        b.indent = self.lists.len().saturating_sub(1).min(5) as i32;
        b.quote = self.quotes > 0;
        b.align = self.align;
        self.doc.blocks.push(b);
        self.cell = 0;
    }
    fn begin(&mut self, kind: Kind) {
        self.flush();
        self.block.kind = kind;
    }
    fn push(&mut self, text: &str, extra: u8) {
        if self.suppress.is_some() || text.is_empty() || self.doc.cut { return; }
        self.bytes += text.len();
        if self.bytes > super::local::LIMIT || self.count >= 6000 || self.block.spans.len() >= 512 {
            self.doc.cut = true;
            return;
        }
        let style = self.style | extra;
        if let Some(span) = self.block.spans.last_mut()
            && (span.style, span.link, span.cell) == (style, self.link, self.cell) {
            span.text.push_str(text);
        } else {
            self.count += 1;
            self.block.spans.push(Span { text: text.to_owned(), style, link: self.link, cell: self.cell });
        }
    }
    fn link(&mut self, url: &str) {
        self.link = None;
        if !url.is_empty() && url.len() <= 4096 && self.doc.links.len() < 1024 {
            self.bytes += url.len();
            if self.bytes > super::local::LIMIT { self.doc.cut = true; return; }
            self.link = Some(self.doc.links.len());
            self.doc.links.push(url.to_owned());
        }
    }
    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Heading { level, .. } => self.begin(Kind::Heading(level as u8)),
            Tag::CodeBlock(_) => self.begin(Kind::Code),
            Tag::Emphasis => self.style |= ITALIC,
            Tag::Strong => self.style |= BOLD,
            Tag::Strikethrough => self.style |= STRIKE,
            Tag::BlockQuote(_) => { self.flush(); self.quotes += 1; }
            Tag::List(start) => { self.flush(); self.lists.push(start); }
            Tag::Item => {
                self.flush();
                if let Some(Some(n)) = self.lists.last_mut() {
                    let marker = format!("{n}. ");
                    *n = n.saturating_add(1);
                    self.push(&marker, BOLD);
                } else { self.push("• ", BOLD); }
            }
            Tag::Table(cols) => self.columns = cols.len(),
            Tag::TableHead => self.begin(Kind::Row(self.columns, true)),
            Tag::TableRow => self.begin(Kind::Row(self.columns, false)),
            Tag::Link { dest_url, .. } => self.link(&dest_url),
            Tag::Image { dest_url, .. } => {
                if !matches!(self.block.kind, Kind::Row(..)) { self.begin(Kind::Picture(dest_url.to_string(), 0)); }
            }
            _ => {}
        }
    }
    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Emphasis => self.style &= !ITALIC,
            TagEnd::Strong => self.style &= !BOLD,
            TagEnd::Strikethrough => self.style &= !STRIKE,
            TagEnd::Link => self.link = None,
            TagEnd::Image if matches!(self.block.kind, Kind::Picture(..)) => self.flush(),
            TagEnd::List(_) => { self.flush(); self.lists.pop(); }
            TagEnd::BlockQuote(_) => { self.flush(); self.quotes = self.quotes.saturating_sub(1); }
            TagEnd::TableCell => self.cell += 1,
            TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::CodeBlock | TagEnd::Item |
            TagEnd::TableRow | TagEnd::TableHead | TagEnd::HtmlBlock => self.flush(),
            _ => {}
        }
    }
    fn html(&mut self, mut s: &str) {
        while !s.is_empty() && !self.doc.cut {
            if let Some(end) = self.suppress {
                let Some(i) = s.as_bytes().windows(end.len()).position(|v| v.eq_ignore_ascii_case(end.as_bytes())) else { return };
                s = &s[i + end.len()..];
                self.suppress = None;
                continue;
            }
            let Some((before, after)) = s.split_once('<') else { self.push(s.trim_end_matches('\n'), 0); break };
            self.push(before, 0);
            if let Some(rest) = after.strip_prefix("!--") { self.suppress = Some("-->"); s = rest; continue; }
            let Some((element, rest)) = after.split_once('>') else { break };
            s = rest;
            if element.len() > 8192 { continue; }
            let close = element.starts_with('/');
            let tag = element.trim_matches('/').trim();
            let name = tag.split_whitespace().next().unwrap_or("");
            let attrs = &tag[name.len()..];
            let flag = match &*name.to_ascii_lowercase() {
                "script" => { self.suppress = Some("</script>"); continue; }
                "style" => { self.suppress = Some("</style>"); continue; }
                "br" => { self.push("\n", 0); continue; }
                "a" => { if close { self.link = None; } else { self.link(attr(attrs, "href")); } continue; }
                "img" => {
                    let alt = attr(attrs, "alt");
                    if matches!(self.block.kind, Kind::Row(..)) { self.push(alt, 0); continue; }
                    self.begin(Kind::Picture(attr(attrs, "src").to_owned(), attr(attrs, "width").parse::<i32>().unwrap_or(0).clamp(0, 2048)));
                    self.push(alt, 0);
                    self.flush();
                    continue;
                }
                n @ ("p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                    self.flush();
                    self.align = if close { 0 } else { match attr(attrs, "align") { "center" => 1, "right" => 2, _ => 0 } };
                    if !close && n != "p" { self.block.kind = Kind::Heading(n.as_bytes()[1] - b'0'); }
                    continue;
                }
                "kbd" => CODE,
                "b" | "strong" => BOLD,
                "i" | "em" => ITALIC,
                "sub" => SUB,
                "sup" => SUP,
                _ => continue,
            };
            if close { self.style &= !flag; } else { self.style |= flag; }
        }
    }
}

fn attr<'a>(mut attrs: &'a str, wanted: &str) -> &'a str {
    while let Some((key, rest)) = attrs.trim_start().split_once('=') {
        let value = rest.trim_start();
        let (v, tail) = if let Some(q @ ('"' | '\'')) = value.chars().next() {
            value[1..].split_once(q).unwrap_or(("", ""))
        } else { value.split_once(char::is_whitespace).unwrap_or((value, "")) };
        if key.trim().eq_ignore_ascii_case(wanted) { return v; }
        attrs = tail;
    }
    ""
}

pub(super) fn parse(text: &str, cut: bool, cancelled: &dyn Fn() -> bool) -> Document {
    let opts = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_MATH;
    let mut b = Builder::default();
    // Bound the parser's own work before constructing its tree, including malformed inputs.
    let mut budget = 0;
    let end = text.bytes().position(|c| {
        if b"\n[]<>*_~$`|".contains(&c) { budget += 1; }
        budget > 14000
    }).unwrap_or(text.len());
    let mut depth = 0usize;
    for event in Parser::new_ext(&text[..end], opts) {
        if cancelled() || b.doc.cut || b.doc.blocks.len() >= 2400 || depth > 64 { b.doc.cut = true; break; }
        match event {
            Event::Html(s) | Event::InlineHtml(s) => b.html(&s),
            _ if b.suppress.is_some() => {}
            Event::Start(t) => { depth += 1; b.start(t); }
            Event::End(t) => { depth = depth.saturating_sub(1); b.end(t); }
            Event::Text(s) => b.push(&s, 0),
            Event::Code(s) | Event::InlineMath(s) => b.push(&s, CODE),
            Event::DisplayMath(s) => { b.begin(Kind::Code); b.push(&s, 0); b.flush(); }
            Event::Rule => { b.begin(Kind::Rule); b.flush(); }
            Event::HardBreak => b.push("\n", 0),
            Event::SoftBreak => b.push(" ", 0),
            Event::TaskListMarker(done) => {
                if b.block.spans.last().is_some_and(|s| s.text == "• ") { b.block.spans.pop(); }
                b.push(if done { "☑ " } else { "☐ " }, BOLD);
            }
            _ => {}
        }
    }
    b.flush();
    b.doc.cut |= cut || end < text.len();
    b.doc
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn headings_code_tables_html_and_links() {
        let d = parse("# Hi there!\n\n**Bold** *i* ~~s~~ [Go](#hi-there)\n\n- [x] Done\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n```mermaid\ngraph\n```\n\n<p align='center'><b>ok</b><br><kbd>Tab</kbd></p>\n<!--secret-->\n<script>secret</script>\n<style>secret</style>", false, &|| false);
        assert_eq!(d.heading("hi-there"), Some(0));
        assert_eq!(d.links, ["#hi-there"]);
        assert!(d.blocks.iter().any(|b| matches!(b.kind, Kind::Code)));
        assert!(d.blocks.iter().any(|b| matches!(b.kind, Kind::Row(2, false))));
        assert!(d.blocks.iter().any(|b| b.align == 1));
        assert!(!d.blocks.iter().flat_map(|b| &b.spans).any(|s| s.text.contains("secret")));
    }

    #[test]
    fn hostile_nesting_and_truncation() {
        assert!(parse(&"> ".repeat(5000), false, &|| false).cut);
        assert!(parse("", true, &|| false).cut);
        assert!(parse("", false, &|| false).blocks.is_empty());
    }
}
