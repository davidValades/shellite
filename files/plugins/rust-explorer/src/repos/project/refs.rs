//! Local snapshots only. The graph takes object IDs, never a label as a Git argument.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind { Local, Remote, Tag, Stash }

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Local => t!("Локальные ветки", "Local branches", es: "Ramas locales", cs: "Místní větve", ja: "ローカル ブランチ", pt: "Ramos locais", zh: "本地分支", de: "Lokale Branches", fr: "Branches locales", tr: "Yerel dallar", tw: "本機分支", ko: "로컬 브랜치", uk: "Локальні гілки", ar: "الفروع المحلية", pl: "Gałęzie lokalne"),
            Self::Remote => t!("Удалённые", "Remotes", es: "Remotos", cs: "Vzdálená úložiště", ja: "リモート", pt: "Remotos", zh: "远程仓库", de: "Remotes", fr: "Dépôts distants", tr: "Uzak depolar", tw: "遠端存放庫", ko: "원격 저장소", uk: "Віддалені репозиторії", ar: "المستودعات البعيدة", pl: "Zdalne repozytoria"),
            Self::Tag => t!("Метки", "Tags", es: "Etiquetas", cs: "Značky", ja: "タグ", pt: "Etiquetas", zh: "标签", de: "Tags", fr: "Étiquettes", tr: "Etiketler", tw: "標籤", ko: "태그", uk: "Теги", ar: "الوسوم", pl: "Tagi"),
            Self::Stash => "Stashes",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    kind: Kind,
    name: String,
    oid: String,
    current: bool,
}

impl Entry {
    pub(super) fn same(&self, other: &Self) -> bool {
        self.kind == other.kind && if self.kind == Kind::Stash { self.oid == other.oid } else { self.name == other.name }
    }
    pub(super) fn tip(&self) -> (String, bool) { (self.oid.clone(), self.kind == Kind::Stash) }
}

pub(super) fn valid(id: &str) -> bool { matches!(id.len(), 40 | 64) && id.bytes().all(|c| c.is_ascii_hexdigit()) }

pub(super) fn read(root: &Path, stop: &dyn Fn() -> bool) -> Option<Vec<Entry>> {
    let git = status::executable()?;
    let run = |args: &[&str]| status::run(&git, root, args, stop).map(|p| p.0);
    let bytes = run(&["for-each-ref", "--sort=refname",
        "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(*objectname)%00%(*objecttype)%00%(symref)%00%(HEAD)",
        "refs/heads", "refs/remotes", "refs/tags", "refs/stash"])?;
    let mut list = Vec::new();
    let mut stash = false;
    for line in String::from_utf8_lossy(&bytes).lines() {
        let mut fields = line.split('\0');
        let (key, id, ty, peeled, inner, sym, head) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        if key == "refs/stash" { stash = true; continue; }
        if !sym.is_empty() { continue; } // origin/HEAD is an alias.
        let (kind, name) = if let Some(n) = key.strip_prefix("refs/heads/") { (Kind::Local, n) }
            else if let Some(n) = key.strip_prefix("refs/remotes/") { (Kind::Remote, n) }
            else if let Some(n) = key.strip_prefix("refs/tags/") { (Kind::Tag, n) }
            else { continue };
        let oid = if ty == "commit" { id } else if inner == "commit" { peeled } else { continue };
        if valid(oid) { list.push(Entry { kind, name: name.into(), oid: oid.into(), current: head == "*" }); }
    }
    // A configured remote can have no tracking refs yet. Listing it never performs a fetch.
    if let Some(names) = run(&["remote"]) {
        let branches: Vec<_> = list.iter().filter(|e| e.kind == Kind::Remote).map(|e| e.name.as_str()).collect();
        let mut missing = Vec::new();
        for name in String::from_utf8_lossy(&names).lines().filter(|n| !n.is_empty()) {
            let prefix = format!("{name}/");
            let i = branches.partition_point(|b| *b < prefix.as_str());
            if !branches.get(i).is_some_and(|b| b.starts_with(&prefix)) {
                missing.push(Entry { kind: Kind::Remote, name: name.into(), oid: String::new(), current: false });
            }
        }
        list.extend(missing);
    }
    if stash {
        let log = run(&["log", "-g", "--no-color", "--format=%H%x00%gd%x00%gs", "refs/stash", "--"])?;
        for line in String::from_utf8_lossy(&log).lines() {
            let mut fields = line.splitn(3, '\0');
            let (id, index, msg) = (fields.next()?, fields.next()?, fields.next()?);
            if valid(id) { list.push(Entry { kind: Kind::Stash, oid: id.into(), name: format!("{index}  {msg}"), current: false }); }
        }
    }
    Some(list)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row { All, Group(Kind, usize), Item(usize) }

#[derive(Default)]
pub(super) struct Panel {
    motion: ui::icon_motion::Panel,
    entries: Vec<Entry>,
    rows: Vec<Row>,
    collapsed: [bool; 4],
    pub selected: Option<Entry>,
    pub loaded: bool,
    failed: bool,
    query: String,
    no_matches: bool,
    top: usize,
    cursor: usize,
    hot: Option<usize>,
    wheel: i32,
    pub focused: bool,
}

pub(super) fn top() -> i32 { view::header() + toolbar::height() }
pub(super) fn start() -> i32 { top() + sc(37) }
fn row_h() -> i32 { sc(30) }
fn page(r: RECT) -> usize { ((r.bottom - start()) / row_h()).max(1) as usize }
fn wide(r: RECT) -> bool { r.right >= sc(610) }
fn width(r: RECT) -> i32 { if wide(r) { (r.right / 3).clamp(sc(202), sc(274)) } else { r.right } }
fn all() -> &'static str { t!("Все ветки", "All branches", es: "Todas las ramas", cs: "Všechny větve", ja: "すべてのブランチ", pt: "Todos os ramos", zh: "所有分支", de: "Alle Branches", fr: "Toutes les branches", tr: "Tüm dallar", tw: "所有分支", ko: "모든 브랜치", uk: "Усі гілки", ar: "كل الفروع", pl: "Wszystkie gałęzie") }

impl Panel {
    pub fn replace(&mut self, entries: Option<Vec<Entry>>) {
        self.failed = entries.is_none();
        self.entries = entries.unwrap_or_default();
        self.loaded = true;
        self.selected = self.selected.as_ref().and_then(|old| self.entries.iter().find(|e| e.same(old))).cloned();
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let needle = self.query.to_lowercase();
        self.rows.clear();
        self.rows.push(Row::All);
        for kind in [Kind::Local, Kind::Remote, Kind::Tag, Kind::Stash] {
            let pos = self.rows.len();
            self.rows.push(Row::Group(kind, 0));
            let mut count = 0;
            for (i, e) in self.entries.iter().enumerate() {
                if e.kind != kind || !needle.is_empty() && !e.name.to_lowercase().contains(&needle) { continue; }
                count += 1;
                if !self.collapsed[kind as usize] || !self.query.is_empty() { self.rows.push(Row::Item(i)); }
            }
            self.rows[pos] = Row::Group(kind, count);
        }
        self.hot = None;
        self.no_matches = !needle.is_empty() && !self.rows.iter().any(|row| matches!(row, Row::Item(_)));
        self.cursor = self.cursor.min(self.rows.len() - 1);
    }

    fn limit(&self, r: RECT) -> usize { self.rows.len().saturating_sub(page(r)) }
    pub fn compact_scroll(&self, r: RECT) -> Option<(usize, usize, usize)> {
        (self.focused && !wide(r)).then(|| (self.rows.len(), page(r), self.top.min(self.limit(r))))
    }
    pub fn scroll_to(&mut self, r: RECT, top: usize) {
        self.top = top.min(self.limit(r));
        self.hot = None;
    }
    fn hit(&self, r: RECT, y: i32) -> Option<usize> {
        if y < start() || y >= r.bottom { return None; }
        let i = self.top.min(self.limit(r)) + ((y - start()) / row_h()) as usize;
        (i < self.rows.len()).then_some(i)
    }
    pub fn covers(&self, r: RECT, x: i32, y: i32) -> bool {
        y >= top() && x < width(r) && (y < start() || wide(r) || self.focused)
    }
    pub fn hover(&mut self, r: RECT, x: i32, y: i32) -> bool {
        let next = if self.covers(r, x, y) { self.hit(r, y) } else { None };
        std::mem::replace(&mut self.hot, next) != next
    }
    pub fn scroll(&mut self, r: RECT, delta: i32) {
        let (steps, rest) = wheel_steps(self.wheel, delta * 3);
        self.wheel = rest;
        self.top = (self.top.min(self.limit(r)) as i32 - steps).clamp(0, self.limit(r) as i32) as usize;
        self.hot = None;
    }
    // Returns true only for a new history request. Expanding a group is entirely local.
    fn activate(&mut self, r: RECT) -> bool {
        match self.rows.get(self.cursor).copied() {
            Some(Row::Group(kind, _)) => {
                if self.query.is_empty() {
                    self.collapsed[kind as usize] ^= true;
                    self.rebuild();
                    self.top = self.top.min(self.limit(r));
                }
                return false;
            }
            Some(Row::Item(i)) if self.entries[i].oid.is_empty() => return false,
            Some(Row::Item(i)) => self.selected = Some(self.entries[i].clone()),
            Some(Row::All) => {
                self.selected = None;
                self.query.clear();
                self.filter();
            }
            None => return false,
        }
        self.focused = false;
        self.hot = None;
        true
    }

    pub fn click(&mut self, r: RECT, y: i32) -> bool {
        if y < start() { self.focused = wide(r) || !self.focused; return false; }
        self.focused = true;
        let Some(i) = self.hit(r, y) else { return false };
        self.cursor = i;
        self.activate(r)
    }
    pub fn key(&mut self, r: RECT, vk: u32) -> bool {
        let last = self.rows.len().saturating_sub(1);
        let step = page(r);
        match vk {
            0x0d if self.no_matches => return false,
            0x0d => return self.activate(r),
            0x1b if self.query.is_empty() => self.focused = false,
            0x1b | 0x08 => {
                if vk == 0x1b { self.query.clear(); } else { self.query.pop(); }
                self.filter();
            }
            0x24 => self.cursor = 0, 0x23 => self.cursor = last,
            0x21 => self.cursor = self.cursor.saturating_sub(step),
            0x22 => self.cursor = (self.cursor + step).min(last),
            0x26 => self.cursor = self.cursor.saturating_sub(1),
            0x28 => self.cursor = (self.cursor + 1).min(last),
            _ => return false,
        }
        self.top = self.top.clamp((self.cursor + 1).saturating_sub(step), self.cursor);
        self.hot = None;
        false
    }
    fn filter(&mut self) {
        self.rebuild();
        self.cursor = if self.query.is_empty() { 0 } else { self.rows.iter().position(|v| matches!(v, Row::Item(_))).unwrap_or(0) };
        self.top = self.cursor.saturating_sub(3);
    }
    pub fn type_char(&mut self, c: char) {
        if !c.is_control() && self.query.len() < 128 {
            self.query.push(c);
            self.filter();
        }
    }
}

impl Panel {
    /// The graph gets the remaining width. On compact windows only one page is visible.
    pub unsafe fn draw(&self, dc: HDC, r: RECT) -> i32 {
        use ui::{fill, text, mix, kept_font, ui_face};
        let old = SaveDC(dc);
        let edge = width(r);
        let bg = ui::listbg();
        let link = view::link();
        let current = self.selected.as_ref().map_or_else(|| all(), |e| e.name.as_str());
        let search = t!("Поиск ссылок", "Find refs", es: "Buscar referencias", cs: "Hledat reference", ja: "参照を検索", pt: "Buscar referências", zh: "查找引用", de: "Referenzen suchen", fr: "Rechercher une référence", tr: "Başvuru ara", tw: "搜尋參照", ko: "참조 검색", uk: "Пошук посилань", ar: "البحث في المراجع", pl: "Szukaj referencji");
        let caption = if !wide(r) && !self.focused { current } else if self.query.is_empty() { search } else { &self.query };
        let face = |size, bold| SelectObject(dc, kept_font(size, if bold { 600 } else { 400 }, ui_face()) as _);
        let hover = self.hot.and_then(|i| self.rows.get(i)).and_then(|row| match row {
            Row::Group(k, _) if self.query.is_empty() => Some(*k as i32),
            _ => None,
        });
        let mut frame = ui::icon_motion::Frame::for_panel(&self.motion, hover.unwrap_or(-1));
        let mut icon = |glyph: &str, x, y, color, key| {
            SelectObject(dc, kept_font(13, 400, winrust_common::style::icon_face()) as _);
            frame.draw(dc, key, glyph, rc(x, y, x + sc(22), y + row_h()), color, 13);
        };
        let box_r = rc(sc(10), top(), edge - sc(10), top() + row_h());
        fill(dc, box_r, if self.focused { mix(bg, pal().accent, 0.15) } else { pal().hover }, sc(8));
        icon(if wide(r) || self.focused { "\u{E721}" } else { "\u{E70D}" }, sc(13), top(), link, None);
        face(13, false);
        text(dc, caption, rc(sc(39), top(), edge - sc(18), box_r.bottom), if self.focused { pal().text } else { pal().dim }, DT_LEFT);
        if wide(r) {
            face(13, true);
            text(dc, current, rc(edge + sc(17), top(), r.right - sc(12), box_r.bottom), link, DT_LEFT);
        } else if !self.focused { RestoreDC(dc, old); return 0; }
        fill(dc, rc(edge - 1, top(), edge, r.bottom), pal().line, 0);
        let first = self.top.min(self.limit(r));
        for (i, row) in self.rows.iter().enumerate().skip(first).take(page(r) + 1) {
            let y = start() + (i - first) as i32 * row_h();
            let b = rc(sc(8), y, edge - sc(8), y + row_h());
            let active = match row {
                Row::All => self.selected.is_none(),
                Row::Item(index) => self.selected.as_ref().is_some_and(|s| s.same(&self.entries[*index])),
                _ => false,
            };
            let focus = self.focused && self.cursor == i;
            if focus || active || self.hot == Some(i) {
                fill(dc, b, if active { mix(bg, pal().accent, 0.15) } else { pal().hover }, sc(7));
                if focus { fill(dc, rc(b.left, y + sc(5), b.left + sc(3), b.bottom - sc(5)), pal().accent, sc(3)); }
            }
            let empty = matches!(row, Row::Item(i) if self.entries[*i].oid.is_empty());
            let ink = if empty { pal().dim } else if active { link } else { pal().text };
            let (glyph, name, indent, bold) = match *row {
                Row::All => ("\u{E8FD}", all(), 13, true),
                Row::Group(k, count) => {
                    face(12, false);
                    text(dc, &count.to_string(), rc(edge - sc(58), y, edge - sc(17), b.bottom), pal().dim, DT_RIGHT);
                    (if self.collapsed[k as usize] && self.query.is_empty() { "\u{E76C}" } else { "\u{E70D}" }, k.title(), 13, true)
                }
                Row::Item(index) => {
                    let e = &self.entries[index];
                    let glyph = match e.kind {
                        Kind::Local if e.current => "\u{E73E}",
                        Kind::Local => "", Kind::Remote => "\u{E753}", Kind::Tag => "\u{E8EC}", Kind::Stash => "\u{E7B8}",
                    };
                    (glyph, e.name.as_str(), 27, e.current)
                }
            };
            if glyph.is_empty() { super::super::view::fork(dc, sc(indent + 7), y + row_h() / 2, ink); }
            else {
                let key = if let Row::Group(k, _) = row { Some(*k as i32) } else { None };
                icon(glyph, sc(indent), y, if active || !bold { ink } else { link }, key);
            }
            face(13, bold);
            let end = if matches!(row, Row::Group(..)) { edge - sc(55) } else { b.right - sc(4) };
            let hint;
            let label = if empty {
                hint = format!("{} · {}", name, t!("нет веток", "no branches", es: "sin ramas", cs: "bez větví", ja: "ブランチなし", pt: "sem ramos", zh: "无分支", de: "keine Branches", fr: "aucune branche", tr: "dal yok", tw: "無分支", ko: "브랜치 없음", uk: "немає гілок", ar: "بلا فروع", pl: "brak gałęzi"));
                &hint
            } else { name };
            text(dc, label, rc(sc(indent + 25), y, end, b.bottom), ink, DT_LEFT);
        }
        if frame.finish_panel(&self.motion) { SetTimer(WINDOW.get(), toolbar::TIMER, 16, None); }
        if !self.failed && self.loaded && self.no_matches {
            let none = t!("Нет совпадений", "No matches", es: "Sin coincidencias", cs: "Žádné shody", ja: "一致なし", pt: "Sem resultados", zh: "无匹配项", de: "Keine Treffer", fr: "Aucun résultat", tr: "Eşleşme yok", tw: "沒有相符項目", ko: "일치하는 항목 없음", uk: "Немає збігів", ar: "لا توجد نتائج", pl: "Brak wyników");
            let y = start() + row_h() * (self.rows.len() - first) as i32;
            face(12, false);
            text(dc, none, rc(sc(14), y, edge, y + row_h()), pal().dim, DT_LEFT);
        }
        if self.failed {
            face(12, false);
            text(dc, t!("Ошибка Git", "Cannot read refs", es: "Error al leer referencias", cs: "Nelze číst reference", ja: "参照を読み込めません", pt: "Erro ao ler referências", zh: "无法读取引用", de: "Referenzen nicht lesbar", fr: "Références illisibles", tr: "Başvurular okunamadı", tw: "無法讀取參照", ko: "참조를 읽을 수 없음", uk: "Не вдалося прочитати посилання", ar: "تعذرت قراءة المراجع", pl: "Błąd odczytu referencji"), rc(sc(14), start() + row_h() * 5, edge, start() + row_h() * 6), ui::error_red(), DT_LEFT);
        }
        if wide(r) && self.limit(r) > 0 {
            let track = (r.bottom - start()).max(0);
            let size = (track * page(r) as i32 / self.rows.len() as i32).max(sc(18)).min(track);
            let y = start() + ((track - size) as usize * first / self.limit(r)) as i32;
            fill(dc, rc(edge - sc(5), y, edge - 1, y + size), pal().dim, sc(3));
        }
        RestoreDC(dc, old);
        edge
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::windows::process::CommandExt, process::Command};

    #[test]
    fn refs_and_stashes_filter_history_without_a_checkout() {
        let Some(git) = status::executable() else { return };
        let dir = env::temp_dir().join(format!("shellite-refs-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(dir.clone());
        let run = |args: &[&str]| {
            let out = Command::new(&git).arg("-C").arg(&dir).args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "-c", "commit.gpgSign=false", "-c", "tag.gpgSign=false", "-c", "core.hooksPath=NUL"]).args(args).creation_flags(0x08000000).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        run(&["init", "-b", "main"]);
        fs::write(dir.join("a"), "base").unwrap();
        run(&["add", "a"]);
        run(&["commit", "-m", "base"]);
        run(&["branch", "feature/read"]);
        run(&["tag", "-a", "v1", "-m", "release"]);
        run(&["tag", "simple"]);
        run(&["remote", "add", "empty", "../empty.git"]);
        run(&["update-ref", "refs/remotes/origin/release", "HEAD"]);
        run(&["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/release"]);
        run(&["commit", "--allow-empty", "-m", "newer"]);
        for name in ["first", "second"] {
            fs::write(dir.join("a"), name).unwrap();
            run(&["stash", "push", "-m", name]);
        }
        fs::write(dir.join("a"), "keep").unwrap();
        let before = run(&["rev-parse", "HEAD"]);
        let list = read(&dir, &|| false).unwrap();
        assert_eq!(list.len(), 8);
        assert!(list.iter().any(|e| e.name.starts_with("empty") && e.oid.is_empty()));
        assert!(list.iter().any(|e| e.name == "main" && e.current));
        assert!(list.iter().any(|e| e.name == "origin/release" && e.kind == Kind::Remote));
        for e in list.iter().filter(|e| !e.oid.is_empty()) {
            let Some(Content::List(rows)) = data::read(&dir, Request::History(0, Some(e.tip())), &|| false) else { panic!("no history for {}", e.name) };
            assert!(matches!(&rows[0], Item::Commit { hash, .. } if hash == &e.oid));
            if e.kind == Kind::Stash {
                assert_eq!(rows.len(), 1);
                let Some(Content::Patch(patch)) = data::read(&dir, Request::Preview(rows[0].clone(), false, None), &|| false) else { panic!("missing stash") };
                assert_eq!(patch.added, 1);
            } else if !e.current { assert_eq!(rows[0].title(), "base"); }
        }
        assert_eq!(before, run(&["rev-parse", "HEAD"]));
        assert_eq!(run(&["branch", "--show-current"]), "main");
        assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "keep");
        assert!(read(&dir, &|| true).is_none());
    }

    #[test]
    fn filter_collapse_resize_and_refresh_keep_the_right_tip() {
        let compact = rc(0, 0, sc(390), sc(400));
        let wide = rc(0, 0, sc(800), sc(500));
        let mut panel = Panel::default();
        let entries = |id: &str| vec![Entry { kind: Kind::Tag, name: "vTwo".into(), oid: id.into(), current: false }];
        panel.replace(Some(entries("old")));
        assert!(panel.covers(wide, sc(60), start()));
        assert!(!panel.covers(compact, sc(60), start()));
        panel.click(compact, top());
        assert!(panel.covers(compact, sc(60), start()));
        panel.click(compact, start() + 3 * row_h());
        assert!(panel.collapsed[Kind::Tag as usize]);
        panel.type_char('T');
        assert_eq!(panel.query, "T");
        assert!(panel.key(compact, 0x0d));
        assert_eq!(panel.selected.as_ref().unwrap().name, "vTwo");
        assert!(!panel.focused);
        panel.replace(Some(entries("new")));
        assert_eq!(panel.selected.as_ref().unwrap().oid, "new");
        panel.type_char('x');
        assert!(!panel.key(compact, 0x0d));
        assert_eq!(panel.selected.as_ref().unwrap().oid, "new");
        panel.replace(Some(vec![]));
        assert!(panel.selected.is_none());
    }
}
