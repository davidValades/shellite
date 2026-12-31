//! DirectWrite lays out only the visible range. The scroll position is a block and a pixel offset.
#![allow(unsafe_op_in_unsafe_fn)]
use super::{*, parse::*};
use ui::{fill, kept_font, ui_face, mix};

fn branches() -> &'static str {
    t!("Ветки", "Branches", es: "Ramas", cs: "Větve", ja: "ブランチ", pt: "Ramos", zh: "分支", de: "Zweige", fr: "Branches", tr: "Dallar", tw: "分支", ko: "브랜치", uk: "Гілки", ar: "الفروع", pl: "Gałęzie")
}
fn back() -> &'static str {
    t!("Назад", "Back", es: "Volver", cs: "Zpět", ja: "戻る", pt: "Voltar", zh: "返回", de: "Zurück", fr: "Retour", tr: "Geri", tw: "返回", ko: "뒤로", uk: "Назад", ar: "رجوع", pl: "Wstecz")
}
fn copy() -> &'static str {
    t!("Копировать", "Copy", es: "Copiar", cs: "Kopírovat", ja: "コピー", pt: "Copiar", zh: "复制", de: "Kopieren", fr: "Copier", tr: "Kopyala", tw: "複製", ko: "복사", uk: "Копіювати", ar: "نسخ", pl: "Kopiuj")
}
fn truncated() -> &'static str {
    t!("Показана только часть", "Partial preview", es: "Vista parcial", cs: "Částečný náhled", ja: "一部のみ表示", pt: "Prévia parcial", zh: "部分预览", de: "Teilansicht", fr: "Aperçu partiel", tr: "Kısmi önizleme", tw: "部分預覽", ko: "일부만 표시", uk: "Частковий перегляд", ar: "معاينة جزئية", pl: "Podgląd częściowy")
}
fn edit() -> &'static str {
    t!("Открыть в редакторе", "Open in editor", es: "Abrir en el editor", cs: "Otevřít v editoru", ja: "エディターで開く", pt: "Abrir no editor", zh: "在编辑器中打开", de: "Im Editor öffnen", fr: "Ouvrir dans l’éditeur", tr: "Düzenleyicide aç", tw: "在編輯器中開啟", ko: "편집기에서 열기", uk: "Відкрити в редакторі", ar: "فتح في المحرر", pl: "Otwórz w edytorze")
}

const FLAGS: u32 = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
thread_local! { static WIDE: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) }; }
pub(in crate::repos) fn trim() { let _ = WIDE.try_with(|w| *w.borrow_mut() = Vec::new()); }
fn blue() -> u32 { mix(pal().accent, pal().text, 0.26) }
unsafe fn width(dc: HDC, s: &str) -> i32 {
    if s.is_empty() { return 0; }
    WIDE.with_borrow_mut(|buf| {
        buf.clear();
        buf.extend(s.encode_utf16());
        let mut size = RECT::default();
        DrawTextW(dc, buf.as_ptr(), buf.len() as i32, &mut size, DT_CALCRECT | FLAGS);
        size.right
    })
}
unsafe fn draw_str(dc: HDC, s: &str, mut b: RECT, ink: u32, flags: u32) {
    if s.is_empty() || b.right <= b.left || b.bottom <= b.top { return; }
    SetTextColor(dc, ink);
    WIDE.with_borrow_mut(|buf| {
        buf.clear();
        buf.extend(s.encode_utf16());
        DrawTextW(dc, buf.as_ptr(), buf.len() as i32, &mut b, flags);
    });
}
unsafe fn font(dc: HDC, size: i32, bold: bool) {
    SelectObject(dc, kept_font(size, if bold { 600 } else { 400 }, ui_face()) as _);
}
unsafe fn label(dc: HDC, s: &str, b: RECT, ink: u32) {
    draw_str(dc, s, b, ink, FLAGS | DT_CENTER);
}
impl Reader {
    pub(in crate::repos) unsafe fn header(&self, dc: HDC, right: i32) -> i32 {
        let v = &mut *self.view.borrow_mut();
        v.hits.clear();
        let old = SaveDC(dc);
        let mut available = right;
        if let Some(site) = &self.site {
            font(dc, 12, true);
            let name = format!("{} ↗", site.label);
            let b = rc(right - width(dc, &name) - sc(18), sc(39), right, sc(65));
            fill(dc, b, mix(ui::listbg(), blue(), 0.50), sc(11));
            fill(dc, rc(b.left + 1, b.top + 1, b.right - 1, b.bottom - 1), mix(ui::listbg(), blue(), 0.12), sc(10));
            label(dc, &name, b, blue());
            v.hits.push((b, Action::Site));
            available = b.left - sc(6);
        }
        if self.tabs() {
            let mut x = sc(19);
            font(dc, 14, true);
            fill(dc, rc(1, sc(113), right + sc(14), sc(114)), pal().line, 0);
            for (name, action) in [("README", Action::Readme), (branches(), Action::Branches)] {
                let active = self.reading() == (action == Action::Readme);
                let b = rc(x, sc(74), x + width(dc, name) + sc(2), sc(111));
                label(dc, name, b, if active { pal().text } else { pal().dim });
                if active { fill(dc, rc(x, sc(111), b.right, sc(114)), pal().accent, 0); }
                else { v.hits.push((b, action)); }
                x = b.right + sc(23);
            }
            if !self.back.is_empty() {
                font(dc, 12, true);
                let b = rc(x - sc(10), sc(74), right, sc(111));
                label(dc, &format!("← {}", back()), b, blue());
                v.hits.push((b, Action::Back));
            }
        }
        RestoreDC(dc, old);
        available
    }

    pub(in crate::repos) unsafe fn draw(&self, dc: HDC, mut area: RECT, task: Task) {
        let Some(page) = &self.book else { return };
        let v = &mut *self.view.borrow_mut();
        let saved = SaveDC(dc);
        let bg = ui::listbg();
        let key = (area.right - area.left, sc(100), bg, ui_face());
        if key != v.layout { v.images.clear(); v.heights.clear(); v.layouts.clear(); v.layout = key; }
        if page.document.cut {
            font(dc, 12, true);
            let line = rc(area.left, area.top, area.right, area.top + sc(24));
            label(dc, truncated(), line, pal().dim);
            let b = rc(area.left, line.bottom, area.right, line.bottom + sc(24));
            label(dc, edit(), b, blue());
            v.hits.push((b, Action::Editor));
            area.top = b.bottom;
        }
        if area.bottom > area.top && area.right > area.left {
            IntersectClipRect(dc, area.left, area.top, area.right, area.bottom);
            v.paint(dc, area, page, task, self.ticket);
            v.thumb(dc, area, page.document.blocks.len());
        }
        RestoreDC(dc, saved);
    }
}

/// Some words of a span, or the room of a tab, which has none.
struct Piece {
    span: usize,
    from: u32,
    to: u32,
    x: i32,
    y: i32,
    width: i32,
    band: i32,
    style: u8,
}
impl Piece {
    fn text<'a>(&self, b: &'a Block) -> &'a str { &b.spans[self.span].text[self.from as usize..self.to as usize] }
}
pub(super) struct Layout {
    pieces: Vec<Piece>,
    height: i32,
    line: i32,
    px: i32,
    cols: usize,
    row_height: i32,
}

unsafe fn slanted(px: i32, weight: i32, face: &'static str) -> isize {
    thread_local!(static KEPT: RefCell<HashMap<(i32, i32, &'static str), isize>> = RefCell::new(HashMap::new()));
    let height = sc(px);
    KEPT.with_borrow_mut(|k| *k.entry((height, weight, face)).or_insert_with(|| CreateFontW(-height, 0, 0, 0, weight, 1, 0, 0, 1, 0, 0, 5, 0, w(face).as_ptr()) as isize))
}
/// The fonts are kept: a frame of text may still need them after the block is drawn.
unsafe fn select(dc: HDC, px: i32, style: u8) {
    let px = if style & (SUB | SUP) != 0 { px * 3 / 4 } else { px };
    let base = ui_face();
    let face = if style & CODE != 0 { "Consolas" } else if px >= 24 && base.starts_with("Segoe UI Variable") { "Segoe UI Variable Display" } else { base };
    let weight = if style & BOLD != 0 { 600 } else { 400 };
    SelectObject(dc, if style & ITALIC != 0 { slanted(px, weight, face) } else { kept_font(px, weight, face) } as _);
}

/// Split even an unbroken URL on a character boundary. Never ask DirectWrite to shape a whole book.
unsafe fn fit(dc: HDC, s: &str, room: i32) -> usize {
    let end = s.floor_char_boundary(s.len().min(384));
    if width(dc, &s[..end]) <= room { return end; }
    let (mut lo, mut hi) = (0, end);
    while lo < hi {
        let mid = s.ceil_char_boundary((lo + hi).div_ceil(2));
        if width(dc, &s[..mid]) <= room { lo = mid; }
        else { hi = s.floor_char_boundary(mid - 1); }
    }
    lo
}

/// Letters that all have the same width in Consolas, so that a line of them need not be measured.
fn fixed(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{a1}'..='\u{ac}' | '\u{ae}'..='\u{17f}' | '\u{391}'..='\u{3a1}' | '\u{3a3}'..='\u{3c9}' | '\u{410}'..='\u{44f}')
}

impl Layout {
    unsafe fn build(dc: HDC, b: &Block, room: i32) -> Self {
        let code = matches!(b.kind, Kind::Code);
        let px = match b.kind {
            Kind::Heading(1) => 25, Kind::Heading(2) => 20, Kind::Heading(_) => 17, Kind::Code => 13, _ => 14,
        };
        let line = sc(px + 7);
        let (cols, total) = match b.kind {
            Kind::Row(n, _) => (n.min((room / sc(64)).max(1) as usize).max(1), n),
            _ => (1, 1),
        };
        let cell_w = room / cols as i32;
        let pad = match b.kind { Kind::Code => sc(10), Kind::Row(..) => sc(6), _ => 0 };
        let limit = (cell_w - pad * 2).max(1);
        let mut pieces: Vec<Piece> = Vec::new();
        let mut row_height = line + 2 * pad;
        let (mut x, mut y, mut cell) = (0, 0, 0);
        let mut rows = vec![0usize];
        // Measuring is what takes time, so a document that needs a lot of it ends sooner.
        let mut effort = 64_000;
        for (index, span) in b.spans.iter().enumerate() {
            if span.cell != cell { cell = span.cell; x = 0; y = 0; }
            let mut style = span.style;
            match b.kind {
                Kind::Heading(_) | Kind::Row(_, true) => style |= BOLD,
                Kind::Code => style |= CODE,
                _ => {}
            }
            select(dc, px, style);
            // Of eight letters. Long listings stay quick without measuring each line.
            let advance = if code { width(dc, "00000000").max(8) } else { 0 };
            let mut s = span.text.as_str();
            while !s.is_empty() && effort > 0 {
                if let Some(rest) = s.strip_prefix('\n') {
                    s = rest;
                    x = 0;
                    y += line;
                    rows.push(pieces.len());
                    continue;
                }
                let from = (span.text.len() - s.len()) as u32;
                if let Some(rest) = s.strip_prefix('\t').filter(|_| code) {
                    let stop = advance / 2;
                    let len = stop - x % stop;
                    pieces.push(Piece { span: index, from, to: from, x: pad + x, y: y + pad, width: len.min((limit - x).max(0)), band: 0, style });
                    x += len;
                    effort -= 1;
                    s = rest;
                    continue;
                }
                let inline = style & CODE != 0 && !code;
                let margin = if inline { sc(3) } else { 0 };
                let part = s[..s.floor_char_boundary(s.len().min(512))].split(|c| c == '\n' || code && c == '\t').next().unwrap_or("");
                let plain = code && part.chars().all(fixed);
                let mut n = if plain {
                    let letters = ((limit - x).max(0) * 8 / advance) as usize;
                    part.char_indices().nth(letters).map_or(part.len(), |(i, _)| i)
                } else { fit(dc, part, limit - x - 2 * margin) };
                // A space that no longer fits ends its line: it must not start the next one.
                let hangs = !code && !inline && part[n..].starts_with(' ');
                if hangs { n += 1; }
                else if n < part.len() {
                    // Code keeps its indentation: only a space far enough to the right ends a line there.
                    if let Some(space) = part[..n].rfind(' ').filter(|&s| !code || s * 2 > n) { n = space + 1; }
                    else if x > 0 && !code { n = 0; }
                }
                if n == 0 && x > 0 { x = 0; y += line; rows.push(pieces.len()); continue; }
                if n == 0 { n = part.ceil_char_boundary(1); }
                effort -= if plain { 1 } else { 4 };
                let word = &part[..n];
                let len = if plain { (word.chars().count() as i32 * advance + 7) / 8 } else { width(dc, word) + 2 * margin };
                let len = if hangs { len.min((limit - x).max(0)) } else { len };
                pieces.push(Piece { span: index, from, to: from + n as u32, x: (cell % cols) as i32 * cell_w + pad + x, y: y + pad,
                    width: len, band: (cell / cols) as i32, style });
                x += len;
                s = &s[n..];
                if n < part.len() { x = 0; y += line; rows.push(pieces.len()); }
            }
            row_height = row_height.max(y + line + 2 * pad);
        }
        if b.align != 0 && total == 1 {
            rows.push(pieces.len());
            for edge in rows.windows(2) {
                let group = &mut pieces[edge[0]..edge[1]];
                if let Some(last) = group.last() {
                    let shift = (room - last.x - last.width).max(0) / if b.align == 1 { 2 } else { 1 };
                    for p in group { p.x += shift; }
                }
            }
        }
        for piece in &mut pieces { piece.y += piece.band * row_height; }
        let height = match b.kind {
            Kind::Heading(_) => row_height + sc(18),
            Kind::Rule => sc(14),
            Kind::Row(..) => row_height * total.div_ceil(cols) as i32,
            Kind::Code => row_height + sc(31),
            _ => row_height + sc(9),
        };
        pieces.shrink_to_fit();
        Self { pieces, height, line, px, cols, row_height }
    }
}

fn inset(block: &Block) -> i32 { sc(block.indent * 14 + if block.quote { 13 } else { 0 }) }
fn clip(b: RECT, area: RECT) -> RECT {
    rc(b.left.max(area.left), b.top.max(area.top), b.right.min(area.right), b.bottom.min(area.bottom))
}

#[test]
fn narrow_panel_at_both_scales() {
    let doc = parse::parse("# Heading\n\n| Name | Details | More | Other | Last |\n|---|---|---|---|---|\n| x | 123456789012345678901234567890 | y | z | 🙂 |\n\n**Hello** *world*", false, &|| false);
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        assert!(!dc.is_null());
        for dpi in [96, 192] {
            ui::set_dpi(dpi);
            let room = sc(300 - 36);
            for block in &doc.blocks {
                let layout = Layout::build(dc, block, room);
                assert!(layout.height > 0);
                assert!(layout.pieces.iter().all(|p| p.x + p.width <= room && p.y < layout.height));
            }
            font(dc, 14, true);
            for name in ["Zweige", "Ветки"] {
                assert!(width(dc, name) + width(dc, "README") + sc(23 + 85) <= room);
            }
        }
        ui::set_dpi(96);
        DeleteDC(dc);
    }
}

#[test]
fn long_code_keeps_its_indentation() {
    let doc = parse::parse("```\n    first_word(a_very_long_name_without_any_space_that_does_not_fit_in_one_line_of_this_panel)\nlast\n```", false, &|| false);
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        ui::set_dpi(96);
        let layout = Layout::build(dc, &doc.blocks[0], sc(300 - 36));
        assert!(layout.pieces[0].text(&doc.blocks[0]).starts_with("    first_word("), "{:?}", layout.pieces[0].text(&doc.blocks[0]));
        assert_eq!(layout.pieces.last().map(|p| p.text(&doc.blocks[0])), Some("last"));
        assert_eq!(layout.pieces.iter().map(|p| p.text(&doc.blocks[0])).collect::<String>().len(), doc.blocks[0].spans[0].text.len() - 1);
        assert!(layout.height <= layout.pieces.last().unwrap().y + layout.line + sc(10 + 31)); // nothing below the last line
        DeleteDC(dc);
    }
}

#[test]
fn tabs_and_accents_in_code_are_laid_out_without_measuring() {
    let doc = parse::parse("```\n\tif a {\n\t\t// año, ветка\n\t}\n```", false, &|| false);
    let b = &doc.blocks[0];
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        ui::set_dpi(96);
        let layout = Layout::build(dc, b, sc(264));
        let words: Vec<_> = layout.pieces.iter().filter(|p| p.from < p.to).collect();
        assert_eq!(words.iter().map(|p| p.text(b)).collect::<Vec<_>>(), ["if a {", "// año, ветка", "}"]);
        assert!(words[1].x > words[0].x && words[2].x == words[0].x && words[0].x > sc(10));
        select(dc, 13, CODE);
        assert!((words[1].width - width(dc, words[1].text(b))).abs() <= 2);
        DeleteDC(dc);
    }
}

#[test]
fn no_line_of_text_starts_with_a_space() {
    let doc = parse::parse("Opens the project in **one** new window, and *another* one with a [longer name](a.md) after it\n\n| Order | What it does |\n|---|---|\n| open | Opens the project in a new window |", false, &|| false);
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        ui::set_dpi(96);
        for block in &doc.blocks {
            for room in sc(64)..sc(264) {
                let layout = Layout::build(dc, block, room);
                assert_eq!(layout.pieces.iter().map(|p| p.text(block)).collect::<String>(), block.spans.iter().map(|s| s.text.as_str()).collect::<String>());
                assert!(layout.pieces.iter().all(|p| p.x + p.width <= room));
                for p in layout.pieces.windows(2).filter(|p| p[1].y > p[0].y) {
                    assert!(!p[1].text(block).starts_with(' '), "{room}: {:?}", p[1].text(block));
                }
            }
        }
        DeleteDC(dc);
    }
}

impl Viewport {
    unsafe fn paint(&mut self, dc: HDC, area: RECT, page: &Book, task: Task, ticket: usize) {
        let blocks = &page.document.blocks;
        if blocks.is_empty() { return; }
        self.first = self.first.min(blocks.len() - 1);
        while self.offset < 0 && self.first > 0 {
            self.first -= 1;
            let block = &blocks[self.first];
            self.offset += if let Some(h) = self.heights.get(&self.first) { h + sc(10) } else {
                self.layouts.entry(self.first).or_insert_with(|| Layout::build(dc, block, area.right - area.left - inset(block))).height
            };
        }
        self.offset = self.offset.max(0);
        let mut y = area.top + sc(10) - self.offset;
        let mut last = self.first;
        let mut missing = None;
        for (i, block) in blocks.iter().enumerate().skip(self.first) {
            if y >= area.bottom { break; }
            let left = area.left + inset(block);
            let room = area.right - left;
            let layout = self.layouts.remove(&i).unwrap_or_else(|| Layout::build(dc, block, room));
            let height = self.heights.get(&i).map_or(layout.height, |h| h + sc(10));
            if y + height <= area.top && i + 1 < blocks.len() {
                self.first = i + 1;
                self.offset -= height;
                y += height;
                continue;
            }
            if i + 1 == blocks.len() && y + height < area.top + sc(24) {
                let adjust = area.top + sc(24) - y - height;
                self.offset = (self.offset - adjust).max(0);
                y += adjust;
            }
            last = i;
            let mut picture = false;
            if let Kind::Picture(ref source, size) = block.kind {
                match self.images.get(&i) {
                    Some(Some(p)) => {
                        let shift = (room - p.width).max(0);
                        let x = left + match block.align { 1 => shift / 2, 2 => shift, _ => 0 };
                        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: p.size.0, biHeight: -p.size.1, biPlanes: 1,
                            biBitCount: 24, biCompression: BI_RGB, ..Default::default()
                        }, ..Default::default() };
                        SetStretchBltMode(dc, HALFTONE);
                        StretchDIBits(dc, x, y, p.width, p.height, 0, 0, p.size.0, p.size.1, p.data.as_ptr().cast(), &info, DIB_RGB_COLORS, SRCCOPY);
                        if let Some(link) = block.spans.first().and_then(|s| s.link) {
                            self.hits.push((clip(rc(x, y, x + p.width, y + p.height), area), Action::Link(link)));
                        }
                        picture = true;
                    }
                    None if missing.is_none() && !source.contains("://") => {
                        missing = Some((i, source.clone(), if size > 0 { room.min(sc(size)) } else { room }));
                    }
                    _ => {}
                }
            }
            if !picture { self.block(dc, rc(left, y, area.right, y + layout.height), area, block, &layout, i); }
            self.layouts.insert(i, layout);
            y += height;
        }
        self.bottom = last + 1 == blocks.len() && y <= area.bottom;
        self.images.retain(|i, _| (self.first..=last).contains(i));
        self.layouts.retain(|i, _| (self.first..=last).contains(i));
        if self.pending.is_none() && let Some((id, url, w)) = missing {
            let used: usize = self.images.values().flatten().map(|p| p.data.len()).sum();
            let budget = image::BUDGET.saturating_sub(used);
            let file = page.path.clone();
            let bg = ui::listbg();
            if budget >= 4096 && task.run(move |root, _| {
                Some(Reply::Picture(ticket, id, image::load(root, &file, &url, w, budget, bg)))
            }) { self.pending = Some(id); }
        }
    }

    /// Where one is, by blocks: the heights further down are not known before they are seen.
    unsafe fn thumb(&self, dc: HDC, area: RECT, blocks: usize) {
        if self.first == 0 && self.offset == 0 && self.bottom { return; }
        let track = area.bottom - area.top;
        let size = (track / 6).max(sc(28)).min(track);
        let share = if self.bottom { 1.0 } else { self.first as f64 / blocks.max(1) as f64 };
        let y = area.top + ((track - size) as f64 * share) as i32;
        SelectClipRgn(dc, ptr::null_mut());
        fill(dc, rc(area.right + sc(13), y, area.right + sc(16), y + size), mix(ui::listbg(), pal().text, 0.25), sc(3));
    }

    unsafe fn block(&mut self, dc: HDC, b: RECT, area: RECT, block: &Block, layout: &Layout, index: usize) {
        let bg = ui::listbg();
        let shade = mix(bg, pal().text, 0.06);
        let edge = mix(bg, pal().text, 0.17);
        let code = matches!(block.kind, Kind::Code);
        let mut top = b.top;
        if block.quote { fill(dc, rc(b.left - sc(12), b.top, b.left - sc(9), b.bottom - sc(8)), edge, 0); }
        match block.kind {
            Kind::Heading(_) => {
                top += sc(5);
                fill(dc, rc(b.left, b.bottom - sc(9), b.right, b.bottom - sc(9) + 1), edge, 0);
            }
            Kind::Rule => fill(dc, rc(b.left, b.top + sc(4), b.right, b.top + sc(6)), edge, 0),
            Kind::Code => {
                fill(dc, rc(b.left, b.top, b.right, b.bottom - sc(9)), shade, sc(10));
                font(dc, 12, true);
                let name = copy();
                let button = rc(b.right - width(dc, name) - sc(20), b.top + sc(3), b.right - sc(4), b.top + sc(25));
                draw_str(dc, name, button, blue(), FLAGS | DT_CENTER);
                self.hits.push((clip(button, area), Action::Copy(index)));
                top += sc(22);
            }
            Kind::Row(total, header) => {
                fill(dc, b, edge, 0);
                let cell = (b.right - b.left) / layout.cols as i32;
                // A row in several bands ends with cells that nothing belongs to.
                for i in 0..total.next_multiple_of(layout.cols) {
                    let x = b.left + (i % layout.cols) as i32 * cell;
                    let y = b.top + (i / layout.cols) as i32 * layout.row_height;
                    fill(dc, rc(x + 1, y + 1, (x + cell).min(b.right - 1), y + layout.row_height - 1), if header { shade } else { bg }, 0);
                }
            }
            _ => {}
        }
        for p in &layout.pieces {
            let mut y = top + p.y;
            if p.from == p.to || y >= area.bottom || y + layout.line <= area.top { continue; }
            let target = block.spans[p.span].link;
            if p.style & SUB != 0 { y += sc(3); }
            if p.style & SUP != 0 { y -= sc(3); }
            let x = b.left + p.x;
            let mut r = rc(x, y, (x + p.width).min(b.right), y + layout.line);
            if !code && p.style & CODE != 0 {
                fill(dc, r, mix(bg, pal().text, 0.10), sc(5));
                r.left += sc(3);
            }
            let ink = if target.is_some() { blue() } else if block.quote { pal().dim } else { pal().text };
            select(dc, layout.px, p.style);
            draw_str(dc, p.text(block), r, ink, FLAGS);
            if p.style & STRIKE != 0 {
                let middle = y + layout.line / 2;
                fill(dc, rc(x, middle, r.right, middle + 1), ink, 0);
            }
            if let Some(link) = target { self.hits.push((clip(r, area), Action::Link(link))); }
        }
    }
}
