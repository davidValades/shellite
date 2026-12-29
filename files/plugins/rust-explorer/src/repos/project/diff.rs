//! Commit details, modified-file navigator, intra-line word spans and unified/split diff views.
use super::*;
use data::{ChangedFile, Line, Patch};
use std::ops::Range;
use ui::{fill, text, mix, kept_font, ui_face, icon_motion};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Button { Back, Stage, CopySha, PrevHunk, NextHunk, Space, Mode }

impl Button {
    fn id(self) -> i32 { self as i32 + 10 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SplitRow {
    Banner(usize),
    Pair(Option<usize>, Option<usize>),
}

#[derive(Default)]
pub(super) struct Viewer {
    pub split: bool,
    pub ignore_space: bool,
    pub file: Option<usize>,
    keep_file: Option<String>,
    pub files_focused: bool,
    files_top: usize,
    files_cursor: usize,
    files_hot: Option<usize>,
    files_wheel: i32,
    unified: Range<usize>,
    rows: Vec<SplitRow>,
    pub hunks: Vec<usize>,
    pub anchor: Option<usize>,
    pub width: usize,
    pub hot: Option<Button>,
    pub down: Option<Button>,
    pub copied: bool,
    pub(super) motion: icon_motion::Panel,
    files_motion: icon_motion::Panel,
}

fn tokenize(s: &str) -> Vec<(&str, usize, usize)> {
    let mut out = Vec::with_capacity(s.len().min(24));
    let mut chars = s.char_indices().skip(1).peekable();
    let mut index = 1usize;
    while let Some(&(byte, ch)) = chars.peek() {
        let start = index;
        let kind = |c: char| if c.is_alphanumeric() || c == '_' { 1 } else if c.is_whitespace() { 2 } else { 0 };
        let k = kind(ch);
        let mut end_byte = byte + ch.len_utf8();
        chars.next();
        index += 1;
        if k != 0 {
            while let Some(&(b, next)) = chars.peek() {
                if kind(next) != k { break; }
                end_byte = b + next.len_utf8();
                chars.next();
                index += 1;
            }
        }
        out.push((&s[byte..end_byte], start, index));
    }
    out
}

fn merge_spans(tokens: &[(&str, usize, usize)], kept: &[bool]) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (i, &(_, start, end)) in tokens.iter().enumerate() {
        if kept[i] { continue; }
        if let Some(last) = spans.last_mut() {
            if last.1 == start || (i >= 2 && !kept[i - 2] && kept[i - 1] && tokens[i - 1].0 == " ") {
                last.1 = end;
                continue;
            }
        }
        spans.push((start, end));
    }
    spans
}

fn diff_pair(old_text: &str, new_text: &str) -> (Vec<(usize, usize)>, Vec<(usize, usize)>) {
    const LIMIT: usize = 512;
    if old_text.len() > 1024 || new_text.len() > 1024 { return (Vec::new(), Vec::new()); }
    if old_text.chars().count() > LIMIT || new_text.chars().count() > LIMIT { return (Vec::new(), Vec::new()); }
    let (ot, nt) = (tokenize(old_text), tokenize(new_text));
    let prefix = ot.iter().zip(&nt).take_while(|(a, b)| a.0 == b.0).count();
    let suffix = ot[prefix..].iter().rev().zip(nt[prefix..].iter().rev()).take_while(|(a, b)| a.0 == b.0).count();
    let (om, nm) = (&ot[prefix..ot.len() - suffix], &nt[prefix..nt.len() - suffix]);
    if om.is_empty() && nm.is_empty() { return (Vec::new(), Vec::new()); }
    // Only the middle can change. One flag per token fits in the line limit above.
    let (mut ko, mut kn) = ([false; LIMIT], [false; LIMIT]);
    let (m, n) = (om.len(), nm.len());
    // A lone replacement cannot match after the common ends have been stripped.
    if (2..=4096).contains(&(m * n)) {
        let mut dp = vec![0u16; (m + 1) * (n + 1)];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * (n + 1) + j] = if om[i].0 == nm[j].0 { dp[(i + 1) * (n + 1) + j + 1] + 1 }
                    else { dp[(i + 1) * (n + 1) + j].max(dp[i * (n + 1) + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < m && j < n {
            if om[i].0 == nm[j].0 { ko[i] = true; kn[j] = true; i += 1; j += 1; }
            else if dp[(i + 1) * (n + 1) + j] >= dp[i * (n + 1) + j + 1] { i += 1; }
            else { j += 1; }
        }
    }
    // A token is either entirely whitespace or contains none. Its offsets count characters.
    let weight = |&(word, start, end): &(&str, usize, usize)| if word.starts_with(char::is_whitespace) { 0 } else { end - start };
    let mut shared = 2 * ot[..prefix].iter().chain(&ot[ot.len() - suffix..]).map(weight).sum::<usize>();
    let mut total = shared;
    for (token, &kept) in om.iter().zip(&ko).chain(nm.iter().zip(&kn)) {
        let count = weight(token);
        total += count;
        if kept { shared += count; }
    }
    if shared * 100 < total * 35 { return (Vec::new(), Vec::new()); }
    (merge_spans(om, &ko), merge_spans(nm, &kn))
}

pub(super) fn mark_intraline(lines: &mut [Line]) {
    let mut i = 0;
    while i < lines.len() {
        let r0 = i;
        while i < lines.len() && lines[i].old.is_some() && lines[i].new.is_none() { i += 1; }
        let r1 = i;
        let a0 = i;
        while i < lines.len() && lines[i].old.is_none() && lines[i].new.is_some() { i += 1; }
        let a1 = i;
        if r1 > r0 && a1 > a0 {
            for k in 0..(r1 - r0).min(a1 - a0).min(16) {
                let (os, ns) = diff_pair(&lines[r0 + k].text, &lines[a0 + k].text);
                lines[r0 + k].spans = os;
                lines[a0 + k].spans = ns;
            }
        } else if i == r0 { i += 1; }
    }
}

pub(super) fn build_split(lines: &[Line], range: Range<usize>) -> (Vec<SplitRow>, Vec<usize>) {
    let (mut rows, mut hunks) = (Vec::new(), Vec::new());
    let mut i = range.start;
    while i < range.end {
        let line = &lines[i];
        if line.old.is_none() && line.new.is_none() {
            if line.text.starts_with("@@") { hunks.push(rows.len()); }
            rows.push(SplitRow::Banner(i));
            i += 1;
        } else if line.old.is_some() && line.new.is_some() {
            rows.push(SplitRow::Pair(Some(i), Some(i)));
            i += 1;
        } else {
            let r0 = i;
            while i < range.end && lines[i].old.is_some() && lines[i].new.is_none() { i += 1; }
            let r1 = i;
            let a0 = i;
            while i < range.end && lines[i].old.is_none() && lines[i].new.is_some() { i += 1; }
            let a1 = i;
            for k in 0..(r1 - r0).max(a1 - a0) {
                let left = (r0 + k < r1).then_some(r0 + k);
                let right = (a0 + k < a1).then_some(a0 + k);
                rows.push(SplitRow::Pair(left, right));
            }
        }
    }
    (rows, hunks)
}

fn has_files(p: &Project) -> bool { TAB.get() == Tab::History && (!p.patch.files.is_empty() || p.patch.meta.is_some() && !p.loading) }
fn wide(r: RECT) -> bool { r.right >= sc(640) }
fn files_width(r: RECT) -> i32 { if wide(r) { (r.right / 3).clamp(sc(196), sc(264)) } else { r.right } }
fn row_h() -> i32 { sc(30) }
fn bar_bottom() -> i32 { view::header() + sc(44) }
fn panel_top(p: &Project) -> i32 {
    let meta = p.patch.meta.as_ref().map_or(0, |m| sc(if m.body.is_empty() { 34 } else { 56 }));
    bar_bottom() + meta
}
fn files_list_top(p: &Project) -> i32 { panel_top(p) + sc(34) }
pub(super) fn top(p: &Project, r: RECT) -> i32 {
    panel_top(p) + if has_files(p) && !wide(r) && !p.patch.files.is_empty() { sc(34) } else { 0 }
}
fn files_page(p: &Project, r: RECT) -> usize { ((r.bottom - files_list_top(p)) / row_h()).max(1) as usize }
fn files_total(p: &Project) -> usize { if p.patch.files.is_empty() { 0 } else { 1 + p.patch.files.len() } }

impl Viewer {
    pub fn len(&self) -> usize { if self.split { self.rows.len() } else { self.unified.len() } }
    pub fn preserve_file(&mut self, patch: &Patch) {
        self.keep_file = self.file.and_then(|i| patch.files.get(i)).map(|f| f.path.clone());
    }
    pub fn reset(&mut self) {
        let (split, ignore_space, keep_file) = (self.split, self.ignore_space, self.keep_file.take());
        *self = Self { split, ignore_space, keep_file, ..Default::default() };
    }
    pub fn attach(&mut self, patch: &Patch) {
        if let Some(wanted) = self.keep_file.take() {
            self.file = patch.files.iter().position(|f| f.path == wanted);
        } else if self.file.is_some_and(|i| i >= patch.files.len()) {
            self.file = None;
        }
        self.files_cursor = self.file.map_or(0, |i| i + 1).min(files_count(patch).saturating_sub(1));
        self.rebuild(patch);
    }
    pub fn rebuild(&mut self, patch: &Patch) {
        self.anchor = None;
        let range = self.file.and_then(|i| patch.files.get(i)).map_or(0..patch.lines.len(), |f| f.start..f.end);
        self.width = patch.lines[range.clone()].iter().map(|l| l.text.chars().count()).max().unwrap_or(0);
        self.unified = range.clone();
        if self.split {
            let (rows, hunks) = build_split(&patch.lines, range);
            self.rows = rows;
            self.hunks = hunks;
        } else {
            self.rows.clear();
            self.hunks = patch.lines[range].iter().enumerate().filter_map(|(i, l)| l.text.starts_with("@@").then_some(i)).collect();
        }
    }
    pub fn jump_hunk(&self, current: usize, forward: bool) -> Option<usize> {
        if self.hunks.is_empty() { return None; }
        if forward {
            self.hunks.iter().copied().find(|&h| h > current).or_else(|| self.hunks.first().copied())
        } else {
            self.hunks.iter().rev().copied().find(|&h| h < current).or_else(|| self.hunks.last().copied())
        }
    }
    fn files_limit(&self, p: &Project, r: RECT) -> usize { files_total(p).saturating_sub(files_page(p, r)) }
    pub fn compact_scroll(&self, p: &Project, r: RECT) -> Option<(usize, usize, usize)> {
        (has_files(p) && !p.patch.files.is_empty() && self.files_focused && !wide(r))
            .then(|| (files_total(p), files_page(p, r), self.files_top.min(self.files_limit(p, r))))
    }
    pub fn scroll_files_to(&mut self, p: &Project, r: RECT, next: usize) {
        self.files_top = next.min(self.files_limit(p, r));
        self.files_hot = None;
    }
    pub fn covers_files(&self, p: &Project, r: RECT, x: i32, y: i32) -> bool {
        has_files(p) && !p.patch.files.is_empty() && y >= panel_top(p) && x < files_width(r)
            && (y < files_list_top(p) || wide(r) || self.files_focused)
    }
    fn hit_file(&self, p: &Project, r: RECT, y: i32) -> Option<usize> {
        if y < files_list_top(p) || y >= r.bottom { return None; }
        let i = self.files_top.min(self.files_limit(p, r)) + ((y - files_list_top(p)) / row_h()) as usize;
        (i < files_total(p)).then_some(i)
    }
    pub fn hover(&mut self, p: &Project, r: RECT, x: i32, y: i32) -> bool {
        let btn = (y >= view::header() && y < bar_bottom()).then(|| hit_button(p, r.right, x, y)).flatten();
        let file = if self.covers_files(p, r, x, y) { self.hit_file(p, r, y) } else { None };
        (std::mem::replace(&mut self.hot, btn) != btn) | (std::mem::replace(&mut self.files_hot, file) != file)
    }
    pub fn scroll_files(&mut self, p: &Project, r: RECT, delta: i32) {
        let (steps, rest) = wheel_steps(self.files_wheel, delta * 3);
        self.files_wheel = rest;
        let limit = self.files_limit(p, r) as i32;
        self.files_top = (self.files_top.min(limit as usize) as i32 - steps).clamp(0, limit) as usize;
        self.files_hot = None;
    }
    fn select_cursor(&mut self, patch: &Patch) -> bool {
        let next = if self.files_cursor == 0 { None } else { Some(self.files_cursor - 1) };
        self.files_focused = false;
        self.files_hot = None;
        if self.file == next { return false; }
        self.file = next;
        self.rebuild(patch);
        true
    }
    pub fn click_files(&mut self, p: &Project, r: RECT, y: i32) -> bool {
        if y < files_list_top(p) { self.files_focused = wide(r) || !self.files_focused; return false; }
        self.files_focused = true;
        let Some(i) = self.hit_file(p, r, y) else { return false };
        self.files_cursor = i;
        self.select_cursor(&p.patch)
    }
    pub fn key_files(&mut self, p: &Project, r: RECT, vk: u32) -> bool {
        let total = files_total(p);
        if total == 0 { self.files_focused = false; return false; }
        let last = total - 1;
        let step = files_page(p, r);
        match vk {
            0x0d => return self.select_cursor(&p.patch),
            0x1b => { self.files_focused = false; return false; }
            0x24 => self.files_cursor = 0, 0x23 => self.files_cursor = last,
            0x21 => self.files_cursor = self.files_cursor.saturating_sub(step),
            0x22 => self.files_cursor = (self.files_cursor + step).min(last),
            0x26 => self.files_cursor = self.files_cursor.saturating_sub(1),
            0x28 => self.files_cursor = (self.files_cursor + 1).min(last),
            _ => return false,
        }
        self.files_top = self.files_top.clamp((self.files_cursor + 1).saturating_sub(step), self.files_cursor);
        self.files_hot = None;
        false
    }
}

fn files_count(patch: &Patch) -> usize { if patch.files.is_empty() { 0 } else { 1 + patch.files.len() } }

fn split_label() -> &'static str {
    t!("Раздельно", "Split", es: "Dividido", cs: "Rozděleně", ja: "分割", pt: "Dividido", zh: "并排", de: "Geteilt", fr: "Côte à côte", tr: "Bölünmüş", tw: "並排", ko: "분할", uk: "Роздільно", ar: "مقسّم", pl: "Podzielony")
}
fn space_label() -> &'static str {
    t!("Без пробелов", "Ignore spaces", es: "Sin espacios", cs: "Bez mezer", ja: "空白を無視", pt: "Sem espaços", zh: "忽略空白", de: "Ohne Leerzeichen", fr: "Sans espaces", tr: "Boşluksuz", tw: "忽略空白", ko: "공백 무시", uk: "Без пробілів", ar: "تجاهل المسافات", pl: "Bez spacji")
}
fn stage_word(staged: bool) -> &'static str {
    if staged {
        t!("Убрать", "Unstage", es: "Quitar", cs: "Odebrat", ja: "解除", pt: "Retirar", zh: "取消暂存", de: "Aufheben", fr: "Retirer", tr: "Geri al", tw: "取消暫存", ko: "스테이지 해제", uk: "Прибрати", ar: "إلغاء التجهيز", pl: "Cofnij")
    } else {
        t!("В индекс", "Stage", es: "Preparar", cs: "Připravit", ja: "ステージ", pt: "Preparar", zh: "暂存", de: "Vormerken", fr: "Indexer", tr: "Hazırla", tw: "暫存", ko: "스테이지", uk: "Підготувати", ar: "تجهيز", pl: "Przygotuj")
    }
}
fn all_files_label(n: usize) -> String {
    winrust_common::tf!("Все файлы ({})", "All files ({})", es: "Todos los archivos ({})", cs: "Všechny soubory ({})", ja: "すべてのファイル ({})", pt: "Todos os arquivos ({})", zh: "全部文件 ({})", de: "Alle Dateien ({})", fr: "Tous les fichiers ({})", tr: "Tüm dosyalar ({})", tw: "所有檔案 ({})", ko: "모든 파일 ({})", uk: "Усі файли ({})", ar: "كل الملفات ({})", pl: "Wszystkie pliki ({})", n)
}
fn files_word(n: usize) -> String {
    if n == 1 {
        t!("1 файл", "1 file", es: "1 archivo", cs: "1 soubor", ja: "1 個のファイル", pt: "1 arquivo", zh: "1 个文件", de: "1 Datei", fr: "1 fichier", tr: "1 dosya", tw: "1 個檔案", ko: "파일 1개", uk: "1 файл", ar: "ملف واحد", pl: "1 plik").into()
    } else {
        winrust_common::tf!("{} файлов", "{} files", es: "{} archivos", cs: "{} souborů", ja: "{} 個のファイル", pt: "{} arquivos", zh: "{} 个文件", de: "{} Dateien", fr: "{} fichiers", tr: "{} dosya", tw: "{} 個檔案", ko: "파일 {}개", uk: "{} файлів", ar: "{} ملفات", pl: "{} plików", n)
    }
}

pub(super) fn footer(p: &Project) -> String {
    if p.patch.clipped {
        return t!("Часть изменений", "Partial preview", es: "Vista previa parcial", cs: "Částečný náhled", ja: "一部のみ表示", pt: "Pré-visualização parcial", zh: "部分预览", de: "Teilweise Vorschau", fr: "Aperçu partiel", tr: "Kısmi önizleme", tw: "部分預覽", ko: "일부만 표시", uk: "Частковий перегляд", ar: "معاينة جزئية", pl: "Podgląd częściowy").into();
    }
    let mut parts = vec![format!("{} {}", p.len(), t!("стр.", "lines", es: "líneas", cs: "řádků", ja: "行", pt: "linhas", zh: "行", de: "Zeilen", fr: "lignes", tr: "satır", tw: "行", ko: "줄", uk: "рядків", ar: "أسطر", pl: "wierszy"))];
    if !p.diff.hunks.is_empty() {
        parts.push(winrust_common::tf!("{} фрагм.", "{} hunks", es: "{} bloques", cs: "{} bloků", ja: "{} 個の差分", pt: "{} blocos", zh: "{} 处改动", de: "{} Blöcke", fr: "{} blocs", tr: "{} blok", tw: "{} 處變更", ko: "{}개 블록", uk: "{} блоків", ar: "{} مقاطع", pl: "{} bloków", p.diff.hunks.len()));
    }
    if p.diff.split { parts.push(split_label().into()); }
    if p.diff.ignore_space { parts.push(space_label().into()); }
    parts.join("  ·  ")
}

fn commit_hash(p: &Project) -> Option<&str> {
    if let Some(m) = &p.patch.meta { return Some(m.hash.as_str()); }
    match p.rows.get(p.selected) { Some(Item::Commit { hash, .. }) => Some(hash.as_str()), _ => None }
}

fn stage_target(p: &Project) -> Option<bool> {
    if TAB.get() != Tab::Changes { return None; }
    match p.rows.get(p.selected) { Some(Item::File { code, staged, .. }) if *code != b'U' => Some(*staged), _ => None }
}

struct Pill { button: Button, rect: RECT, glyph: &'static str, label: String, active: bool, enabled: bool }

fn toolbar_pills(p: &Project, width: i32) -> (RECT, Vec<Pill>, i32) {
    let back = rc(sc(10), view::header() + sc(4), sc(44), bar_bottom() - sc(4));
    let full = width >= sc(780);
    let (top, bottom, gap) = (view::header() + sc(6), bar_bottom() - sc(6), sc(6));
    let mut right = width - sc(14);
    let mut pills = Vec::with_capacity(5);
    let mut push = |button, glyph: &'static str, label: String, active, enabled| {
        let w = if label.is_empty() { sc(32) } else { sc(32) + (label.chars().count() as i32 * sc(7)).max(sc(42)) };
        let r = rc(right - w, top, right, bottom);
        right = r.left - gap;
        pills.push(Pill { button, rect: r, glyph, label, active, enabled });
    };
    push(Button::Mode, "\u{E8A9}", if full { split_label().into() } else { String::new() }, p.diff.split, true);
    push(Button::Space, "\u{E7B3}", if full { space_label().into() } else { String::new() }, p.diff.ignore_space, !p.loading);
    let has_hunks = !p.diff.hunks.is_empty() && !p.loading;
    push(Button::NextHunk, "\u{E74B}", String::new(), false, has_hunks);
    push(Button::PrevHunk, "\u{E74A}", String::new(), false, has_hunks);
    if let Some(staged) = stage_target(p) {
        let busy = local::busy() || remote::busy().is_some() || p.loading || p.failed;
        push(Button::Stage, if staged { "−" } else { "\u{E710}" }, if full { stage_word(staged).into() } else { String::new() }, false, !busy);
    } else if let Some(hash) = commit_hash(p) {
        let short = &hash[..hash.len().min(8)];
        let glyph = if p.diff.copied { "\u{E73E}" } else { "\u{E8C8}" };
        push(Button::CopySha, glyph, if width >= sc(520) { short.into() } else { String::new() }, p.diff.copied, true);
    }
    (back, pills, right + gap)
}

pub(super) fn hit_button(p: &Project, width: i32, x: i32, y: i32) -> Option<Button> {
    let (back, pills, _) = toolbar_pills(p, width);
    if ui::inside(&back, x, y) { return Some(Button::Back); }
    pills.into_iter().find(|pill| pill.enabled && ui::inside(&pill.rect, x, y)).map(|pill| pill.button)
}

pub(super) fn update<T>(p: &mut Project, change: impl FnOnce(&mut Viewer, &Project) -> T) -> T {
    let mut viewer = std::mem::take(&mut p.diff);
    let result = change(&mut viewer, p);
    p.diff = viewer;
    result
}

pub(super) unsafe fn files(win: HWND, change: impl FnOnce(&mut Viewer, &Project) -> bool) {
    let changed = PROJECT.with_borrow_mut(|p| {
        if !update(p, change) { return false; }
        p.top = 0;
        p.column = 0;
        true
    });
    view::sync(win);
    if changed { ui::status_dirty(GetParent(win)); }
}

pub(super) unsafe fn key(win: HWND, msg: &MSG, mods: u32) -> bool {
    use winrust_common::shortcuts::{MOD_CONTROL, MOD_SHIFT};
    let vk = msg.wParam as u32;
    let first = msg.lParam & (1 << 30) == 0;
    if mods == 0 && PROJECT.with_borrow(|p| p.diff.files_focused) && matches!(vk, 0x0d | 0x1b | 0x21..=0x28) {
        let area = view::client(win);
        files(win, |v, p| v.key_files(p, area, vk));
        return true;
    }
    let button = match (mods, vk) {
        (0, 0x72) => Button::NextHunk,
        (MOD_SHIFT, 0x72) => Button::PrevHunk,
        (0, 0x44) => Button::Mode,
        (0, 0x57) if PROJECT.with_borrow(|p| !p.loading) => Button::Space,
        (0, 0x20) if PROJECT.with_borrow(|p| stage_target(p).is_some() && !p.loading && !p.failed) => Button::Stage,
        (MOD_CONTROL, 0x43) => Button::CopySha,
        (0, 9) if PROJECT.with_borrow(|p| !p.patch.files.is_empty() && has_files(p)) => {
            if first { files(win, |v, _| { v.files_focused ^= true; false }); }
            return true;
        }
        _ => return false,
    };
    if first { activate(win, button); }
    true
}

pub(super) unsafe fn activate(win: HWND, button: Button) {
    let h = GetParent(win);
    match button {
        Button::Back => super::back(),
        Button::Stage => {
            let i = PROJECT.with_borrow(|p| p.selected);
            super::back();
            local::start(win, compose::Button::Toggle(i));
        }
        Button::CopySha => {
            let hash = PROJECT.with_borrow(|p| commit_hash(p).map(str::to_owned));
            if let Some(hash) = hash {
                if crate::sh::clip_text(h as _, &hash).is_ok() {
                    PROJECT.with_borrow_mut(|p| p.diff.copied = true);
                    InvalidateRect(win, ptr::null(), 0);
                }
            }
        }
        Button::PrevHunk | Button::NextHunk => {
            if PROJECT.with_borrow_mut(|p| {
                let Some(next) = p.diff.jump_hunk(p.diff.anchor.unwrap_or(p.top), button == Button::NextHunk) else { return false };
                p.diff.anchor = Some(next);
                p.top = next;
                true
            }) { view::sync(win); }
        }
        Button::Space => {
            PROJECT.with_borrow_mut(|p| {
                p.diff.ignore_space ^= true;
                p.diff.preserve_file(&p.patch);
            });
            super::reload();
        }
        Button::Mode => {
            PROJECT.with_borrow_mut(|p| {
                p.diff.split ^= true;
                p.diff.rebuild(&p.patch);
            });
            view::sync(win);
            ui::status_dirty(h);
        }
    }
}

pub(super) fn active_stats(p: &Project) -> (usize, usize) {
    p.diff.file.and_then(|i| p.patch.files.get(i)).map_or((p.patch.added, p.patch.removed), |f| (f.added, f.removed))
}

fn green() -> u32 { if winrust_common::style::style().light() { 0x337219 } else { 0x71C051 } }
fn red() -> u32 { if winrust_common::style::style().light() { ui::error_red() } else { 0x8585ff } }
fn blue() -> u32 { if winrust_common::style::style().light() { 0x005987 } else { 0x53BFE3 } }

fn file_badge(code: u8) -> (&'static str, u32) {
    match code {
        b'A' => ("A", green()), b'D' => ("D", red()), b'R' => ("R", view::link()), b'B' => ("B", pal().dim), _ => ("M", blue()),
    }
}

unsafe fn font(dc: HDC, size: i32, bold: bool) {
    SelectObject(dc, kept_font(size, if bold { 600 } else { 400 }, ui_face()) as _);
}

unsafe fn extent(dc: HDC, buf: &[u16]) -> i32 {
    if buf.is_empty() { return 0; }
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(dc, buf.as_ptr(), buf.len() as i32, &mut size);
    size.cx
}

unsafe fn paint_code(dc: HDC, r: RECT, line: &Line, column: usize, color: u32, span_tone: Option<u32>) {
    let mut start_byte = line.text.len();
    for (idx, (b, _)) in line.text.char_indices().enumerate() {
        if idx == column { start_byte = b; break; }
    }
    let slice = &line.text[start_byte..];
    if slice.is_empty() || r.left >= r.right { return; }
    if let Some(tone) = span_tone.filter(|_| !line.spans.is_empty()) {
        let mut units = Vec::with_capacity(slice.len() + 1);
        let mut offsets = Vec::with_capacity(slice.len() + 1);
        offsets.push(0usize);
        for ch in slice.chars() {
            let mut tmp = [0u16; 2];
            units.extend_from_slice(ch.encode_utf16(&mut tmp));
            offsets.push(units.len());
        }
        let max_chars = offsets.len() - 1;
        let bg = mix(ui::listbg(), tone, if winrust_common::style::style().light() { 0.30 } else { 0.34 });
        for &(s, e) in &line.spans {
            if e <= column || s >= column + max_chars { continue; }
            let a = s.saturating_sub(column).min(max_chars);
            let b = e.saturating_sub(column).min(max_chars);
            if a >= b { continue; }
            let x1 = (r.left + extent(dc, &units[..offsets[a]])).min(r.right);
            let x2 = (r.left + extent(dc, &units[..offsets[b]])).min(r.right);
            if x2 > x1 { fill(dc, rc(x1, r.top + sc(1), x2, r.bottom - sc(1)), bg, sc(3)); }
        }
    }
    text(dc, slice, r, color, DT_LEFT);
}

unsafe fn draw_unified_line(dc: HDC, r: RECT, line: &Line, column: usize) {
    let code = line.old.is_some() || line.new.is_some();
    let (color, tint, span_tone) = match (line.old, line.new) {
        (None, None) if line.file => (pal().text, 0.09, None),
        (None, None) if line.text.starts_with("@@") => (view::link(), 0.12, None),
        (None, Some(_)) => (green(), 0.13, Some(green())),
        (Some(_), None) => (red(), 0.12, Some(red())),
        (Some(_), Some(_)) => (pal().text, 0.0, None),
        _ => (pal().dim, 0.0, None),
    };
    if tint > 0.0 { fill(dc, r, mix(ui::listbg(), color, tint), 0); }
    let mut left = r.left + sc(10);
    if code {
        SelectObject(dc, kept_font(12, 400, "Consolas") as _);
        for n in [line.old, line.new] {
            if let Some(n) = n { text(dc, &n.to_string(), rc(left, r.top, left + sc(38), r.bottom), pal().dim, DT_RIGHT); }
            left += sc(44);
        }
        fill(dc, rc(left, r.top, left + 1, r.bottom), pal().line, 0);
        left += sc(12);
    }
    if line.file {
        font(dc, 13, true);
        text(dc, &line.text, rc(left, r.top, r.right, r.bottom), color, DT_LEFT);
    } else {
        SelectObject(dc, kept_font(14, 400, "Consolas") as _);
        paint_code(dc, rc(left, r.top, r.right, r.bottom), line, if code { column } else { 0 }, color, span_tone);
    }
}

unsafe fn draw_split_half(dc: HDC, cell: RECT, line: Option<&Line>, right_side: bool, column: usize) {
    let bg = ui::listbg();
    let Some(line) = line else {
        fill(dc, cell, mix(bg, pal().text, 0.035), 0);
        return;
    };
    let (color, tint, span_tone) = match (line.old, line.new) {
        (None, Some(_)) => (green(), 0.13, Some(green())),
        (Some(_), None) => (red(), 0.12, Some(red())),
        _ => (pal().text, 0.0, None),
    };
    if tint > 0.0 { fill(dc, cell, mix(bg, color, tint), 0); }
    let saved = SaveDC(dc);
    IntersectClipRect(dc, cell.left, cell.top, cell.right, cell.bottom);
    let num = if right_side { line.new } else { line.old };
    let num_right = cell.left + sc(42);
    SelectObject(dc, kept_font(12, 400, "Consolas") as _);
    if let Some(n) = num { text(dc, &n.to_string(), rc(cell.left + sc(4), cell.top, num_right - sc(4), cell.bottom), pal().dim, DT_RIGHT); }
    fill(dc, rc(num_right, cell.top, num_right + 1, cell.bottom), pal().line, 0);
    SelectObject(dc, kept_font(14, 400, "Consolas") as _);
    paint_code(dc, rc(num_right + sc(8), cell.top, cell.right - sc(4), cell.bottom), line, column, color, span_tone);
    RestoreDC(dc, saved);
}

unsafe fn draw_files_panel(dc: HDC, r: RECT, p: &Project) -> Option<i32> {
    if !has_files(p) || p.patch.files.is_empty() { return Some(r.left); }
    let old = SaveDC(dc);
    let edge = files_width(r);
    let top_y = panel_top(p);
    let start_y = files_list_top(p);
    let bg = ui::listbg();
    let link = view::link();
    let current = p.diff.file.and_then(|i| p.patch.files.get(i)).map_or_else(|| all_files_label(p.patch.files.len()), |f| f.path.clone());
    let header_box = rc(sc(10), top_y + sc(2), edge - sc(10), start_y - sc(2));
    fill(dc, header_box, if p.diff.files_focused { mix(bg, pal().accent, 0.15) } else { pal().hover }, sc(8));
    let mut frame = icon_motion::Frame::for_panel(&p.diff.files_motion, if p.diff.files_hot.is_some() { 1 } else { -1 });
    SelectObject(dc, kept_font(13, 400, winrust_common::style::icon_face()) as _);
    let head_glyph = if wide(r) { "\u{E8B7}" } else if p.diff.files_focused { "\u{E70E}" } else { "\u{E70D}" };
    frame.draw(dc, Some(0), head_glyph, rc(sc(14), header_box.top, sc(36), header_box.bottom), link, 13);
    font(dc, 12, true);
    let head_label = if wide(r) { files_word(p.patch.files.len()) } else { current };
    text(dc, &head_label, rc(sc(38), header_box.top, edge - sc(16), header_box.bottom), if p.diff.files_focused || wide(r) { pal().text } else { link }, DT_LEFT);
    let moving = frame.finish_panel(&p.diff.files_motion);
    if moving { SetTimer(WINDOW.get(), toolbar::TIMER, 16, None); }
    if !wide(r) && !p.diff.files_focused {
        fill(dc, rc(0, start_y - 1, r.right, start_y), pal().line, 0);
        RestoreDC(dc, old);
        return Some(r.left);
    }
    fill(dc, rc(edge - 1, top_y, edge, r.bottom), pal().line, 0);
    let limit = p.diff.files_limit(p, r);
    let first = p.diff.files_top.min(limit);
    let page = files_page(p, r);
    let total = files_total(p);
    for i in first..(first + page + 1).min(total) {
        let y = start_y + (i - first) as i32 * row_h();
        let b = rc(sc(8), y, edge - sc(8), y + row_h());
        let active = if i == 0 { p.diff.file.is_none() } else { p.diff.file == Some(i - 1) };
        let focus = p.diff.files_focused && p.diff.files_cursor == i;
        if focus || active || p.diff.files_hot == Some(i) {
            fill(dc, b, if active { mix(bg, pal().accent, 0.15) } else { pal().hover }, sc(7));
            if focus { fill(dc, rc(b.left, y + sc(5), b.left + sc(3), b.bottom - sc(5)), pal().accent, sc(3)); }
        }
        if i == 0 {
            SelectObject(dc, kept_font(13, 400, winrust_common::style::icon_face()) as _);
            text(dc, "\u{E8FD}", rc(sc(13), y, sc(35), b.bottom), link, DT_CENTER);
            font(dc, 13, true);
            let all = all_files_label(p.patch.files.len());
            text(dc, &all, rc(sc(38), y, b.right - sc(6), b.bottom), if active { link } else { pal().text }, DT_LEFT);
        } else {
            let f: &ChangedFile = &p.patch.files[i - 1];
            let (sym, sym_color) = file_badge(f.code);
            font(dc, 12, true);
            text(dc, sym, rc(sc(13), y, sc(33), b.bottom), sym_color, DT_CENTER);
            let name = &f.path;
            let stats_w = if f.added + f.removed > 0 { sc(58) } else { 0 };
            font(dc, 13, active);
            text(dc, name, rc(sc(36), y, b.right - stats_w - sc(6), b.bottom), if active { link } else { pal().text }, DT_LEFT);
            if stats_w > 0 {
                font(dc, 11, true);
                let mid = b.right - sc(32);
                if f.added > 0 { text(dc, &format!("+{}", f.added), rc(b.right - stats_w, y, mid, b.bottom), green(), DT_RIGHT); }
                if f.removed > 0 { text(dc, &format!("−{}", f.removed), rc(mid + sc(2), y, b.right - sc(6), b.bottom), red(), DT_RIGHT); }
            }
        }
    }
    if wide(r) && limit > 0 {
        let track = (r.bottom - start_y).max(0);
        let size = (track * page as i32 / total as i32).max(sc(18)).min(track);
        let y = start_y + ((track - size) as usize * first / limit) as i32;
        fill(dc, rc(edge - sc(5), y, edge - 1, y + size), pal().dim, sc(3));
    }
    RestoreDC(dc, old);
    wide(r).then_some(edge)
}

pub(super) unsafe fn draw(dc: HDC, r: RECT, p: &Project) {
    let bg = ui::listbg();
    let link = view::link();
    let (back, pills, toolbar_left) = toolbar_pills(p, r.right);
    let hot = p.diff.hot;
    let mut frame = icon_motion::Frame::for_panel(&p.diff.motion, hot.map_or(-1, Button::id));
    if hot == Some(Button::Back) {
        fill(dc, back, mix(bg, pal().text, if p.diff.down == hot { 0.18 } else { 0.10 }), sc(8));
    }
    SelectObject(dc, kept_font(15, 400, winrust_common::style::icon_face()) as _);
    frame.draw(dc, Some(Button::Back.id()), "\u{E72B}", back, link, 15);
    for pill in &pills {
        let over = pill.enabled && hot == Some(pill.button);
        let pressed = over && p.diff.down == hot;
        let strength = if pressed { 0.28 } else if pill.active && over { 0.24 } else if pill.active || over { 0.17 } else { 0.06 };
        let tone = if pill.active || over { pal().accent } else { pal().text };
        fill(dc, pill.rect, mix(bg, tone, strength), sc(8));
        let ink = if !pill.enabled { pal().dim } else if pill.active || over { link } else { pal().text };
        if pill.label.is_empty() {
            let icon_font = pill.glyph != "−";
            SelectObject(dc, kept_font(14, 600, if icon_font { winrust_common::style::icon_face() } else { ui_face() }) as _);
            frame.draw(dc, Some(pill.button.id()), pill.glyph, pill.rect, ink, 14);
        } else {
            let mono = pill.button == Button::CopySha;
            SelectObject(dc, kept_font(12, if mono { 400 } else { 600 }, if mono { "Consolas" } else { ui_face() }) as _);
            let w = view::measure(dc, &pill.label);
            let x = pill.rect.left + ((pill.rect.right - pill.rect.left - w - sc(20)) / 2).max(sc(6));
            text(dc, &pill.label, rc(x + sc(20), pill.rect.top, pill.rect.right - sc(4), pill.rect.bottom), ink, DT_LEFT);
            let icon_font = pill.glyph != "−";
            SelectObject(dc, kept_font(13, 600, if icon_font { winrust_common::style::icon_face() } else { ui_face() }) as _);
            frame.draw(dc, Some(pill.button.id()), pill.glyph, rc(x, pill.rect.top, x + sc(18), pill.rect.bottom), ink, 13);
        }
    }
    if frame.finish_panel(&p.diff.motion) { SetTimer(WINDOW.get(), toolbar::TIMER, 16, None); }

    let (added, removed) = active_stats(p);
    let show_stats = (added + removed > 0) && !p.patch.clipped && toolbar_left > sc(240);
    let title_end = toolbar_left - sc(if show_stats { 118 } else { 10 });
    if let Some(item) = p.rows.get(p.selected) {
        let comparison = p.compare.as_ref().zip(commit_hash(p)).map(|(from, to)| format!("{:.8} → {:.8}", from, to));
        let title = comparison.as_deref().unwrap_or_else(|| p.diff.file.and_then(|i| p.patch.files.get(i)).map_or_else(|| item.title(), |f| f.path.as_str()));
        if title_end > sc(54) {
            font(dc, 14, true);
            text(dc, title, rc(sc(50), view::header(), title_end, bar_bottom()), pal().text, DT_LEFT);
        }
        if show_stats {
            font(dc, 13, true);
            text(dc, &format!("+{added}"), rc(title_end, view::header(), title_end + sc(50), bar_bottom()), green(), DT_RIGHT);
            text(dc, &format!("−{removed}"), rc(title_end + sc(54), view::header(), toolbar_left - sc(12), bar_bottom()), red(), DT_RIGHT);
        }
    }
    fill(dc, rc(0, bar_bottom() - 1, r.right, bar_bottom()), pal().line, 0);

    if let Some(m) = &p.patch.meta {
        let meta_end = panel_top(p);
        fill(dc, rc(0, bar_bottom(), r.right, meta_end - 1), mix(bg, pal().text, 0.025), 0);
        let who = if r.right >= sc(720) && !m.email.is_empty() { format!("{} <{}>", m.author, m.email) } else { m.author.clone() };
        let mut info = format!("{who}  ·  {}", m.date);
        if m.parents.len() > 1 {
            let parents: Vec<_> = m.parents.iter().map(|h| &h[..h.len().min(8)]).collect();
            info.push_str(&format!("  ·  Merge {}", parents.join(" + ")));
        }
        font(dc, 12, false);
        let count_text = files_word(p.patch.files.len());
        let right_col = r.right - sc(16);
        text(dc, &count_text, rc(right_col - sc(110), bar_bottom() + sc(2), right_col, bar_bottom() + sc(32)), link, DT_RIGHT);
        text(dc, &info, rc(sc(16), bar_bottom() + sc(2), right_col - sc(116), bar_bottom() + sc(32)), pal().dim, DT_LEFT);
        if !m.body.is_empty() {
            font(dc, 12, false);
            text(dc, &m.body, rc(sc(16), bar_bottom() + sc(28), right_col, meta_end - sc(4)), pal().text, DT_LEFT);
        }
        fill(dc, rc(0, meta_end - 1, r.right, meta_end), pal().line, 0);
    }

    let Some(code_left) = draw_files_panel(dc, r, p) else { return };
    let start_y = top(p, r);
    let line_h = sc(21);
    let vis = ((r.bottom - start_y) / line_h).max(1) as usize;
    if p.len() == 0 {
        let message = if p.loading {
            t!("Загрузка…", "Loading…", es: "Cargando…", cs: "Načítání…", ja: "読み込み中…", pt: "Carregando…", zh: "正在加载…", de: "Wird geladen…", fr: "Chargement…", tr: "Yükleniyor…", tw: "載入中…", ko: "불러오는 중…", uk: "Завантаження…", ar: "جارٍ التحميل…", pl: "Wczytywanie…")
        } else if p.failed {
            t!("Нет просмотра", "Preview unavailable", es: "Vista previa no disponible", cs: "Náhled není k dispozici", ja: "プレビューできません", pt: "Pré-visualização indisponível", zh: "无法预览", de: "Keine Vorschau verfügbar", fr: "Aperçu indisponible", tr: "Önizleme yok", tw: "無法預覽", ko: "미리 보기 없음", uk: "Перегляд недоступний", ar: "المعاينة غير متاحة", pl: "Podgląd niedostępny")
        } else {
            t!("Нет различий", "No differences", es: "Sin diferencias", cs: "Žádné rozdíly", ja: "差分はありません", pt: "Sem diferenças", zh: "没有差异", de: "Keine Unterschiede", fr: "Aucune différence", tr: "Fark yok", tw: "沒有差異", ko: "차이 없음", uk: "Немає відмінностей", ar: "لا توجد اختلافات", pl: "Brak różnic")
        };
        font(dc, 14, false);
        text(dc, message, rc(code_left, start_y, r.right, start_y + sc(90)), pal().dim, DT_CENTER);
        return;
    }

    for i in p.top..(p.top + vis + 1).min(p.len()) {
        let y = start_y + (i - p.top) as i32 * line_h;
        let row = rc(code_left + sc(8), y, r.right - sc(8), y + line_h);
        if p.diff.anchor == Some(i) { fill(dc, rc(row.left - sc(4), y, row.left, row.bottom), pal().accent, sc(2)); }
        if p.diff.split {
            match p.diff.rows[i] {
                SplitRow::Banner(idx) => draw_unified_line(dc, row, &p.patch.lines[idx], 0),
                SplitRow::Pair(left, right) => {
                    let mid = (row.left + row.right) / 2;
                    draw_split_half(dc, rc(row.left, row.top, mid, row.bottom), left.map(|k| &p.patch.lines[k]), false, p.column);
                    fill(dc, rc(mid, row.top, mid + 1, row.bottom), pal().line, 0);
                    draw_split_half(dc, rc(mid + 1, row.top, row.right, row.bottom), right.map(|k| &p.patch.lines[k]), true, p.column);
                }
            }
        } else {
            let idx = p.diff.unified.start + i;
            draw_unified_line(dc, row, &p.patch.lines[idx], p.column);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, old: Option<u32>, new: Option<u32>, file: bool) -> Line {
        Line { text: text.into(), old, new, file, spans: Vec::new() }
    }

    #[test]
    fn intraline_keeps_unicode_offsets_and_handles_empty_sides() {
        assert_eq!(diff_pair("-café gris.", "+café azul."), (vec![(6, 10)], vec![(6, 10)]));
        assert_eq!(diff_pair("-café.", "+café!."), (vec![], vec![(5, 6)]));
        assert_eq!(diff_pair("-café!.", "+café."), (vec![(5, 6)], vec![]));
        assert_eq!(diff_pair("-\u{2003}a", "+\u{2003}b"), (vec![], vec![]));
        let prefix = ".".repeat(510);
        assert_eq!(diff_pair(&format!("-{prefix}x"), &format!("+{prefix}y")), (vec![(511, 512)], vec![(511, 512)]));
    }

    #[test]
    fn intraline_highlights_only_changed_tokens_and_skips_rewrites() {
        let mut lines = vec![
            line("-    let count = items.len() + 1;", Some(4), None, false),
            line("+    let total = items.len() + 2;", None, Some(4), false),
            line("-completely_different_call(alpha, beta);", Some(9), None, false),
            line("+return Err(Failure::Index);", None, Some(9), false),
        ];
        mark_intraline(&mut lines);
        let slice = |l: &Line, (s, e): (usize, usize)| l.text.chars().skip(s).take(e - s).collect::<String>();
        let old_words: Vec<_> = lines[0].spans.iter().map(|&sp| slice(&lines[0], sp)).collect();
        let new_words: Vec<_> = lines[1].spans.iter().map(|&sp| slice(&lines[1], sp)).collect();
        assert_eq!(old_words, ["count", "1"]);
        assert_eq!(new_words, ["total", "2"]);
        assert!(lines[2].spans.is_empty() && lines[3].spans.is_empty());
    }

    #[test]
    fn split_pairs_modifications_and_tracks_hunk_positions() {
        let lines = vec![
            line("src/lib.rs", None, None, true),
            line("@@ -1,3 +1,4 @@", None, None, false),
            line(" fn a() {", Some(1), Some(1), false),
            line("-    old_one();", Some(2), None, false),
            line("+    new_one();", None, Some(2), false),
            line("+    extra();", None, Some(3), false),
            line("@@ -10 +11 @@", None, None, false),
            line(" }", Some(10), Some(11), false),
        ];
        let (rows, hunks) = build_split(&lines, 0..lines.len());
        assert_eq!(hunks, [1, 5]);
        assert_eq!(rows, [
            SplitRow::Banner(0),
            SplitRow::Banner(1),
            SplitRow::Pair(Some(2), Some(2)),
            SplitRow::Pair(Some(3), Some(4)),
            SplitRow::Pair(None, Some(5)),
            SplitRow::Banner(6),
            SplitRow::Pair(Some(7), Some(7)),
        ]);
    }

    #[test]
    fn file_selection_and_hunk_navigation_wrap_cleanly() {
        let patch = Patch {
            files: vec![
                ChangedFile { path: "a.rs".into(), code: b'M', added: 1, removed: 1, start: 0, end: 4, ..Default::default() },
                ChangedFile { path: "b.rs".into(), code: b'A', added: 2, removed: 0, start: 4, end: 8, ..Default::default() },
            ],
            lines: vec![
                line("a.rs", None, None, true),
                line("@@ -1 +1 @@", None, None, false),
                line("-x", Some(1), None, false),
                line("+y", None, Some(1), false),
                line("b.rs", None, None, true),
                line("@@ -0,0 +1,2 @@", None, None, false),
                line("+one", None, Some(1), false),
                line("+two", None, Some(2), false),
            ],
            added: 3,
            removed: 1,
            ..Default::default()
        };
        let mut v = Viewer::default();
        v.attach(&patch);
        assert_eq!(v.len(), 8);
        assert_eq!(v.hunks, [1, 5]);
        assert_eq!(v.jump_hunk(0, true), Some(1));
        assert_eq!(v.jump_hunk(1, true), Some(5));
        assert_eq!(v.jump_hunk(5, true), Some(1));
        assert_eq!(v.jump_hunk(1, false), Some(5));
        v.file = Some(1);
        v.rebuild(&patch);
        assert_eq!(v.len(), 4);
        assert_eq!(v.hunks, [1]);
        v.split = true;
        v.rebuild(&patch);
        assert_eq!(v.len(), 4);
        v.preserve_file(&patch);
        v.reset();
        v.attach(&patch);
        assert_eq!(v.file, Some(1));
        assert!(v.split);
    }
}
