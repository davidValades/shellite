//! Flat, bounded blocks. Attributes are data, never passed to a browser.
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use super::local::LIMIT;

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
    /// The level of the heading that a picture interrupts.
    resume: Option<u8>,
    /// An HTML block arrives line by line, and a tag may go over several.
    markup: String,
    count: usize,
    bytes: usize,
}
impl Builder {
    fn flush(&mut self) {
        let mut b = std::mem::take(&mut self.block);
        self.cell = 0;
        let blank = b.spans.iter().all(|s| s.text.trim().is_empty());
        if blank && !matches!(b.kind, Kind::Rule | Kind::Picture(..) | Kind::Row(..)) { return; }
        for s in &mut b.spans { s.text.shrink_to_fit(); }
        b.spans.shrink_to_fit();
        b.indent = self.lists.len().saturating_sub(1).min(5) as i32;
        b.quote = self.quotes > 0;
        b.align = self.align;
        self.doc.blocks.push(b);
    }
    fn begin(&mut self, kind: Kind) {
        self.flush();
        self.block.kind = kind;
    }
    fn push(&mut self, text: &str, extra: u8) {
        if self.suppress.is_some() || text.is_empty() || self.doc.cut { return; }
        self.bytes += text.len();
        if self.bytes > LIMIT || self.count >= 20_000 {
            self.doc.cut = true;
            return;
        }
        // A paragraph of thousands of links is laid out in pieces.
        if self.block.spans.len() >= 512 {
            if matches!(self.block.kind, Kind::Row(..)) { return; }
            self.flush();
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
        if !url.is_empty() && url.len() <= 4096 && self.doc.links.len() < 8192 {
            self.bytes += url.len();
            if self.bytes > LIMIT { self.doc.cut = true; return; }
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
                if !self.inline(&dest_url) { self.picture(&dest_url, 0); }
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
            TagEnd::Image => self.pictured(),
            TagEnd::List(_) => { self.flush(); self.lists.pop(); }
            TagEnd::BlockQuote(_) => { self.flush(); self.quotes = self.quotes.saturating_sub(1); }
            TagEnd::TableCell => self.cell += 1,
            TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::Item |
            TagEnd::TableRow | TagEnd::TableHead => self.flush(),
            TagEnd::CodeBlock => {
                // The end of its last line is no line of its own.
                if let Some(span) = self.block.spans.last_mut() && span.text.ends_with('\n') { span.text.pop(); }
                self.flush();
            }
            TagEnd::HtmlBlock => {
                let all = std::mem::take(&mut self.markup);
                self.html(&all);
                self.flush();
            }
            _ => {}
        }
    }
    /// A picture of the internet is not fetched. Its words stay in the line, so ten badges do not take ten lines.
    fn inline(&self, source: &str) -> bool {
        matches!(self.block.kind, Kind::Row(..)) || source.contains("://") || source.starts_with("//")
    }
    fn picture(&mut self, source: &str, width: i32) {
        // A heading goes on after its picture.
        self.resume = if let Kind::Heading(n) = self.block.kind { Some(n) } else { None };
        self.begin(Kind::Picture(source.to_owned(), width));
    }
    fn pictured(&mut self) {
        if !matches!(self.block.kind, Kind::Picture(..)) { return; }
        self.flush();
        if let Some(n) = self.resume.take() { self.block.kind = Kind::Heading(n); }
    }
    /// Text between tags: line ends are spaces there, and the usual entities are written out.
    fn words(&mut self, s: &str) {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            let c = if c.is_ascii_whitespace() { ' ' } else { c };
            if c != ' ' || !out.ends_with(' ') { out.push(c); }
        }
        if out.contains('&') {
            for (from, to) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&middot;", "·"), ("&amp;", "&")] { out = out.replace(from, to); }
        }
        let start = self.block.spans.last().is_none_or(|s| s.text.ends_with([' ', '\n']) || s.cell != self.cell);
        self.push(if start { out.trim_start_matches(' ') } else { &out }, 0);
    }
    fn html(&mut self, mut s: &str) {
        while !s.is_empty() && !self.doc.cut {
            if let Some(end) = self.suppress {
                let Some(i) = s.as_bytes().windows(end.len()).position(|v| v.eq_ignore_ascii_case(end.as_bytes())) else { return };
                s = &s[i + end.len()..];
                self.suppress = None;
                continue;
            }
            let Some((before, after)) = s.split_once('<') else { self.words(s); break };
            self.words(before);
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
                    let source = attr(attrs, "src");
                    if self.inline(source) { self.push(alt, 0); continue; }
                    self.picture(source, attr(attrs, "width").trim_end_matches("px").parse::<i32>().unwrap_or(0).clamp(0, 2048));
                    self.push(alt, 0);
                    self.pictured();
                    continue;
                }
                n @ ("p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                    self.flush();
                    self.align = if close { 0 } else { match attr(attrs, "align") { "center" => 1, "right" => 2, _ => 0 } };
                    if !close && n != "p" { self.block.kind = Kind::Heading(n.as_bytes()[1] - b'0'); }
                    continue;
                }
                "li" => { self.flush(); if !close { self.push("• ", BOLD); } continue; }
                "div" | "center" | "ul" | "ol" | "table" | "tr" | "details" | "summary" | "blockquote" | "pre" | "hr" | "dt" | "dd" => { self.flush(); continue; }
                "td" | "th" => { self.push("  ", 0); continue; }
                "kbd" | "code" => CODE,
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
        // Attributes without a value may stand before it.
        if key.split_whitespace().next_back().is_some_and(|k| k.eq_ignore_ascii_case(wanted)) { return v; }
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
        budget > 60_000
    }).unwrap_or(text.len());
    let mut depth = 0usize;
    for event in Parser::new_ext(&text[..end], opts) {
        if cancelled() || b.doc.cut || b.doc.blocks.len() >= 12_000 || depth > 64 { b.doc.cut = true; break; }
        match event {
            Event::Html(s) => b.markup.push_str(&s),
            Event::InlineHtml(s) => b.html(&s),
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
    b.doc.blocks.shrink_to_fit();
    b.doc.links.shrink_to_fit();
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

    fn plain(d: &Document) -> Vec<String> { d.blocks.iter().map(|b| b.spans.iter().map(|s| s.text.as_str()).collect()).collect() }

    #[test]
    fn a_tag_over_several_lines_and_words_between_tags() {
        let d = parse("<p align=\"center\">\n  <img hidden\n    src=\"docs/a.png\"\n    width=\"160\"\n    alt=\"A crab\">\n</p>\n<div>One\ntwo &amp; <b>three</b></div>\n", false, &|| false);
        assert!(matches!(&d.blocks[0].kind, Kind::Picture(s, 160) if s == "docs/a.png"), "{:?}", d.blocks[0].kind);
        assert_eq!(d.blocks[0].align, 1);
        assert_eq!(plain(&d), ["A crab", "One two & three"]);
    }

    #[test]
    fn badges_stay_in_one_line_and_a_heading_goes_on_after_its_picture() {
        let d = parse("[![build](https://x.org/a.svg)](https://x.org) [![docs](https://x.org/b.svg)](https://y.org)\n\n# ![logo](logo.png) Name\n", false, &|| false);
        assert_eq!(plain(&d), ["build docs", "logo", " Name"]);
        assert_eq!(d.links.len(), 2);
        assert_eq!(d.heading("name"), Some(2));
    }

    #[test]
    fn a_long_document_is_whole_and_a_long_paragraph_is_split() {
        let list = "- [thing](https://x.org/a_b) does *something*\n".repeat(3000);
        let d = parse(&list, false, &|| false);
        assert!(!d.cut);
        assert_eq!(d.blocks.len(), 3000);
        let d = parse(&"[a](b) ".repeat(2000), false, &|| false);
        assert!(!d.cut && d.blocks.len() > 1 && d.blocks.iter().all(|b| b.spans.len() <= 512));
    }

    #[test]
    fn hostile_nesting_and_truncation() {
        assert!(parse(&"> ".repeat(5000), false, &|| false).cut);
        assert!(parse("", true, &|| false).cut);
        assert!(parse("", false, &|| false).blocks.is_empty());
    }
}
