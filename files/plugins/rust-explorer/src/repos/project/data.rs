//! Read-only, on-demand Git views. File names in porcelain v2 are NUL-delimited.
use super::{graph, super::status};
use std::path::Path;
use winrust_common::t;

pub(super) const PAGE: usize = 50;

#[derive(Clone, Debug)]
pub(crate) enum Item {
    File { path: String, old: Option<String>, code: u8, staged: bool },
    Commit { hash: String, subject: String, author: String, date: String, names: Vec<(graph::Kind, String)>, graph: graph::Row },
    Previous,
    Next,
}
impl Item {
    pub fn title(&self) -> &str {
        match self {
            Self::File { path, .. } => path,
            Self::Commit { subject, .. } => subject,
            Self::Previous => t!("Назад", "Newer commits", es: "Más recientes", cs: "Novější commity", ja: "新しいコミット", pt: "Commits mais recentes", zh: "更新的提交", de: "Neuere Commits", fr: "Commits plus récents", tr: "Daha yeni commitler", tw: "較新的提交", ko: "최근 커밋", uk: "Новіші коміти", ar: "عمليات إيداع أحدث", pl: "Nowsze commity"),
            Self::Next => t!("Далее", "Older commits", es: "Más antiguos", cs: "Starší commity", ja: "古いコミット", pt: "Commits mais antigos", zh: "更早的提交", de: "Ältere Commits", fr: "Commits plus anciens", tr: "Daha eski commitler", tw: "較早的提交", ko: "이전 커밋", uk: "Старіші коміти", ar: "عمليات إيداع أقدم", pl: "Starsze commity"),
        }
    }
}

pub(super) enum Request { Changes, History(usize, Option<(String, bool)>), Preview(Item, bool, Option<String>) }
pub(crate) enum Content { List(Vec<Item>), Changes(Vec<Item>, Vec<u8>), References(Option<Vec<super::refs::Entry>>), Patch(Patch), Failed }

pub(super) fn snapshot(git: &Path, root: &Path, stop: &dyn Fn() -> bool) -> Option<Vec<u8>> {
    Some(status::run(git, root, &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all", "--ignore-submodules=all"], stop)?.0)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Meta {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: String,
    pub subject: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ChangedFile {
    pub path: String,
    pub old: Option<String>,
    pub code: u8,
    pub added: usize,
    pub removed: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Default)]
pub(crate) struct Patch {
    pub(super) meta: Option<Meta>,
    pub(super) files: Vec<ChangedFile>,
    pub(super) lines: Vec<Line>,
    pub added: usize,
    pub removed: usize,
    pub clipped: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Line {
    pub text: String,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub file: bool,
    pub spans: Vec<(usize, usize)>,
}

fn changes(bytes: &[u8]) -> Option<Vec<Item>> {
    let mut list = Vec::new();
    let mut records = bytes.strip_suffix(&[0])?.split(|&b| b == 0);
    while let Some(record) = records.next() {
        let kind = *record.first()?;
        let fields = match kind {
            b'#' | b'!' => continue, b'?' => 2, b'1' => 9, b'2' => 10, b'u' => 11, _ => return None,
        };
        let path = std::str::from_utf8(record.splitn(fields, |&b| b == b' ').nth(fields - 1)?).ok()?;
        let old = if kind == b'2' { Some(std::str::from_utf8(records.next()?).ok()?.to_owned()) } else { None };
        let xy = match kind { b'?' => b".?", b'u' => b".U", _ => record.get(2..4)? };
        for (index, &code) in xy.iter().enumerate() {
            if code == b'.' { continue; }
            let staged = index == 0;
            list.push(Item::File { path: path.into(), old: old.clone().filter(|_| matches!(code, b'R' | b'C')), code, staged });
        }
    }
    Some(list)
}

// From the first commit on, whatever the page: only so the lines of its first row are known.
fn history(bytes: &[u8], offset: usize) -> Option<Vec<Item>> {
    let mut list = Vec::new();
    if offset > 0 { list.push(Item::Previous); }
    if bytes.is_empty() { return Some(list); }
    let raw = bytes.strip_suffix(&[0])?;
    let fields = raw.split(|b| *b == 0).collect::<Vec<_>>();
    if fields.len() % 6 != 0 { return None; }
    let mut lanes = graph::Lanes::default();
    for (i, row) in fields.chunks_exact(6).enumerate() {
        if i == offset + PAGE { list.push(Item::Next); break; }
        let hash = std::str::from_utf8(row[0]).ok()?;
        if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        let graph = lanes.next(hash, std::str::from_utf8(row[1]).ok()?);
        if i < offset { continue; }
        let field = |n: usize| String::from_utf8_lossy(row[n]).into_owned();
        list.push(Item::Commit { hash: hash.into(), author: field(2), date: field(3), names: graph::names(&field(4)), subject: field(5), graph });
    }
    Some(list)
}

fn hunk(line: &str) -> Option<(u32, u32)> {
    let mut ranges = line.strip_prefix("@@ -")?.split_whitespace();
    let old = ranges.next()?.split(',').next()?.parse().ok()?;
    let new = ranges.next()?.strip_prefix('+')?.split(',').next()?.parse().ok()?;
    Some((old, new))
}

fn split_meta(bytes: &[u8]) -> (Option<Meta>, &[u8]) {
    let Some(end) = bytes.windows(3).position(|w| w == b"\0\x1f\0") else { return (None, bytes) };
    let mut rest = &bytes[end + 3..];
    if let Some(after) = rest.strip_prefix(b"\r\n").or_else(|| rest.strip_prefix(b"\n")) { rest = after; }
    let mut parts = bytes[..end].splitn(6, |&b| b == 0);
    let mut next = || parts.next().map(|b| String::from_utf8_lossy(b).trim().to_owned());
    let meta = (|| {
        let hash = next().filter(|h| matches!(h.len(), 40 | 64) && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        let parents = next()?.split_whitespace().map(str::to_owned).collect();
        let (author, email, date) = (next()?, next()?, next()?);
        let full = next()?.replace('\r', "");
        let mut lines = full.lines();
        let subject = lines.next().unwrap_or("").trim().to_owned();
        let body = lines.map(str::trim).filter(|l| !l.is_empty()).take(24).collect::<Vec<_>>().join("  ·  ");
        let body = body.chars().take(1024).collect();
        Some(Meta { hash, parents, author, email, date, subject, body })
    })();
    (meta, rest)
}

fn patch(bytes: &[u8], clipped: bool, commit: bool) -> Patch {
    let (meta, body) = if commit { split_meta(bytes) } else { (None, bytes) };
    let text = String::from_utf8_lossy(body);
    let mut out = Patch { meta, clipped, ..Default::default() };
    let mut numbers = None;
    let mut header = true; // Git's own lines, before the first change of a file
    for line in text.lines() {
        if line.is_empty() && out.lines.is_empty() { continue; }
        if out.lines.len() == 8000 { out.clipped = true; break; }
        let (mut old, mut new) = (None, None);
        let file = line.starts_with("diff --git ");
        let mut line = if let Some(paths) = line.strip_prefix("diff --git ") {
            numbers = None;
            header = true;
            if let Some(prev) = out.files.last_mut() { prev.end = out.lines.len(); }
            // A file name may itself contain " b/".
            let stripped = paths.strip_prefix("a/").unwrap_or(paths);
            let name = stripped.split_once(" b/").filter(|(a, b)| a == b)
                .or_else(|| stripped.rsplit_once(" b/")).map_or(paths, |(_, b)| b).to_owned();
            out.files.push(ChangedFile { path: name.clone(), code: b'M', start: out.lines.len(), end: out.lines.len(), ..Default::default() });
            if !commit { continue; }
            name
        } else {
            if line.starts_with("@@") { numbers = hunk(line); header = false; }
            else if let Some((a, b)) = &mut numbers {
                let sign = line.as_bytes().first();
                if matches!(sign, Some(b'-' | b' ')) { old = Some(*a); *a = a.saturating_add(1); }
                if matches!(sign, Some(b'+' | b' ')) { new = Some(*b); *b = b.saturating_add(1); }
                let add = usize::from(sign == Some(&b'+'));
                let rem = usize::from(sign == Some(&b'-'));
                out.added += add;
                out.removed += rem;
                if let Some(cur) = out.files.last_mut() { cur.added += add; cur.removed += rem; }
            } else if header {
                if let Some(from) = line.strip_prefix("rename from ").or_else(|| line.strip_prefix("copy from ")) {
                    if let Some(cur) = out.files.last_mut() { cur.old = Some(from.into()); cur.code = b'R'; }
                    continue;
                }
                if let Some(to) = line.strip_prefix("rename to ").or_else(|| line.strip_prefix("copy to ")) {
                    if let Some(cur) = out.files.last_mut() {
                        cur.path = to.into();
                        if commit {
                            if let Some(head) = out.lines.get_mut(cur.start).filter(|l| l.file) {
                                head.text = match &cur.old { Some(old) => format!("{old} → {to}"), None => to.into() };
                            }
                        }
                    }
                    continue;
                }
                if ["diff --cc ", "index ", "--- ", "+++ ", "similarity index ", "dissimilarity index ", "old mode ", "new mode "]
                    .iter().any(|s| line.starts_with(s)) { continue; }
            }
            if header && line.starts_with("new file mode ") {
                if let Some(cur) = out.files.last_mut() { cur.code = b'A'; }
                t!("Новый файл", "New file", es: "Archivo nuevo", cs: "Nový soubor", ja: "新しいファイル", pt: "Arquivo novo", zh: "新文件", de: "Neue Datei", fr: "Nouveau fichier", tr: "Yeni dosya", tw: "新檔案", ko: "새 파일", uk: "Новий файл", ar: "ملف جديد", pl: "Nowy plik").into()
            } else if header && line.starts_with("deleted file mode ") {
                if let Some(cur) = out.files.last_mut() { cur.code = b'D'; }
                t!("Удалённый файл", "Deleted file", es: "Archivo eliminado", cs: "Smazaný soubor", ja: "削除されたファイル", pt: "Arquivo excluído", zh: "已删除的文件", de: "Gelöschte Datei", fr: "Fichier supprimé", tr: "Silinen dosya", tw: "已刪除的檔案", ko: "삭제된 파일", uk: "Видалений файл", ar: "ملف محذوف", pl: "Usunięty plik").into()
            } else if header && line.starts_with("Binary files ") && line.ends_with(" differ") {
                if let Some(cur) = out.files.last_mut() { if cur.code == b'M' { cur.code = b'B'; } }
                t!("Двоичный файл", "Binary file", es: "Archivo binario", cs: "Binární soubor", ja: "バイナリファイル", pt: "Arquivo binário", zh: "二进制文件", de: "Binärdatei", fr: "Fichier binaire", tr: "İkili dosya", tw: "二進位檔案", ko: "바이너리 파일", uk: "Двійковий файл", ar: "ملف ثنائي", pl: "Plik binarny").into()
            } else { line.replace('\t', "    ") }
        };
        if line.len() > 4096 {
            line.truncate(line.floor_char_boundary(4096));
            line.push('…');
            out.clipped = true;
        }
        out.lines.push(Line { text: line, old, new, file, spans: Vec::new() });
    }
    if let Some(prev) = out.files.last_mut() { prev.end = out.lines.len(); }
    super::diff::mark_intraline(&mut out.lines);
    out
}

pub(super) fn read(root: &Path, request: Request, stop: &dyn Fn() -> bool) -> Option<Content> {
    let git = status::executable()?;
    let run = |args: &[&str]| status::run(&git, root, args, stop);
    match request {
        Request::Changes => {
            let raw = snapshot(&git, root, stop)?;
            let mut rows = changes(&raw)?;
            rows.sort_by_key(|i| !matches!(i, Item::File { staged: true, .. }));
            Some(Content::Changes(rows, raw))
        }
        Request::History(offset, selected) => {
            let count = format!("--max-count={}", if selected.as_ref().is_some_and(|s| s.1) { 1 } else { offset + PAGE + 1 });
            let log = |tips: &[&str]| run(&[&["log", &count, "-z", "--topo-order", "--decorate=full",
                "--format=%H%x00%P%x00%an%x00%as%x00%D%x00%s"], tips, &["--"]].concat());
            if let Some((id, _)) = selected { return Some(Content::List(history(&log(&[&id])?.0, offset)?)); }
            // One broken name must not hide the history of the branch in use.
            let result = log(&["HEAD", "--branches", "--remotes", "--tags"]).or_else(|| log(&["HEAD"]));
            if result.is_none() && offset == 0 {
                let (head, _) = run(&["status", "--porcelain=v2", "--branch", "--untracked-files=no", "--ignore-submodules=all"])?;
                if head.starts_with(b"# branch.oid (initial)") { return Some(Content::List(Vec::new())); }
            }
            Some(Content::List(history(&result?.0, offset)?))
        }
        Request::Preview(item, ignore_space, base) => {
            let commit = matches!(item, Item::Commit { .. });
            let flags = ["--no-ext-diff", "--no-textconv", "--no-color", "--ignore-submodules=all", "--unified=3"];
            let (bytes, clipped) = match item {
                Item::Commit { hash, .. } if base.is_some() => {
                    let from = base.as_deref()?;
                    if !super::refs::valid(from) || !super::refs::valid(&hash) { return None; }
                    let mut args = vec!["diff", "--find-renames"];
                    args.extend(flags);
                    if ignore_space { args.push("--ignore-all-space"); }
                    args.extend([from, &hash, "--"]);
                    run(&args)?
                }
                Item::Commit { hash, .. } => {
                    let mut args = vec!["show", "--format=%H%x00%P%x00%an%x00%ae%x00%as%x00%B%x00%x1f%x00",
                        "--diff-merges=first-parent", "--find-renames"];
                    args.extend(flags);
                    if ignore_space { args.push("--ignore-all-space"); }
                    args.extend([hash.as_str(), "--"]);
                    run(&args)?
                }
                Item::File { path, old, code, staged } => {
                    let mut args = vec!["diff"];
                    args.extend(flags);
                    if ignore_space { args.push("--ignore-all-space"); }
                    if code == b'?' {
                        if !safe_preview(root, &path) { return None; }
                        args.extend(["--no-index", "--", "/dev/null", &path]);
                    } else {
                        if staged { args.push("--cached"); }
                        args.extend(["--", &path]);
                        if let Some(old) = &old { args.push(old); }
                    }
                    run(&args)?
                }
                _ => return None,
            };
            Some(Content::Patch(patch(&bytes, clipped, commit)))
        }
    }
}

// Never descend into a directory or follow a reparse point for an untracked preview.
fn safe_preview(root: &Path, relative: &str) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT};
    let mut path = root.to_path_buf();
    for part in Path::new(relative).components() {
        let std::path::Component::Normal(name) = part else { return false };
        path.push(name);
        let Ok(meta) = path.symlink_metadata() else { return false };
        if meta.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) != 0 { return false; }
    }
    path.metadata().is_ok_and(|m| m.is_file() && m.len() <= 8 * 1024 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_index_and_worktree_even_for_renames() {
        let raw = b"# branch.head main\x002 RM N... 1 1 1 a b R100 new name\x00old name\x00? foo bar\x00u UU N... 1 1 1 1 a b c clash\x00";
        let items = changes(raw).unwrap();
        assert_eq!(items.len(), 4);
        assert!(matches!(&items[0], Item::File { staged: true, code: b'R', old: Some(old), .. } if old == "old name"));
        assert!(matches!(&items[1], Item::File { staged: false, code: b'M', old: None, .. }));
        assert_eq!(items[2].title(), "foo bar");
        assert_eq!(items[3].title(), "clash");
        assert!(changes(b"2 R. incomplete\0").is_none());
    }
    #[test]
    fn line_numbers_follow_hunks_and_skip_git_headers() {
        let diff = b"diff --git a/x b/x\nindex a..b\n--- a/x\n+++ b/x\n@@ -5,2 +8,2 @@\n same\n--- removed\n+++ added\n@@ -12 +17 @@\n last";
        let result = patch(diff, false, true);
        assert_eq!((result.added, result.removed), (1, 1));
        assert_eq!(result.lines[0].text, "x");
        assert_eq!(result.files.len(), 1);
        assert_eq!((result.files[0].path.as_str(), result.files[0].added, result.files[0].removed), ("x", 1, 1));
        let numbers = |i: usize| (result.lines[i].old, result.lines[i].new);
        assert_eq!(numbers(2), (Some(5), Some(8)));
        assert_eq!(numbers(3), (Some(6), None));
        assert_eq!(numbers(4), (None, Some(9)));
        assert_eq!(numbers(6), (Some(12), Some(17)));
    }

    #[test]
    fn commit_metadata_renames_and_binary_files_are_parsed() {
        let oid = "0123456789abcdef0123456789abcdef01234567";
        let parent = "fedcba9876543210fedcba9876543210fedcba98";
        let raw = format!("{oid}\0{parent}\0Ada\0ada@example.invalid\x002026-12-28\0Refactor UI\n\nKeep idle CPU at zero.\n\0\x1f\0\
diff --git a/old.rs b/src/new.rs\nsimilarity index 88%\nrename from old.rs\nrename to src/new.rs\n@@ -1 +1 @@\n-let count = 1;\n+let total = 1;\n\
diff --git a/logo.png b/logo.png\nnew file mode 100644\nBinary files /dev/null and b/logo.png differ\n");
        let p = patch(raw.as_bytes(), false, true);
        let m = p.meta.unwrap();
        assert_eq!((m.hash.as_str(), m.author.as_str(), m.subject.as_str(), m.body.as_str()), (oid, "Ada", "Refactor UI", "Keep idle CPU at zero."));
        assert_eq!(m.parents, [parent]);
        assert_eq!(p.files.len(), 2);
        assert_eq!((p.files[0].path.as_str(), p.files[0].old.as_deref(), p.files[0].code), ("src/new.rs", Some("old.rs"), b'R'));
        assert_eq!(p.lines[p.files[0].start].text, "old.rs → src/new.rs");
        assert!(!p.lines[p.files[0].start + 2].spans.is_empty());
        assert_eq!((p.files[1].path.as_str(), p.files[1].code), ("logo.png", b'A'));
    }

    #[test]
    fn a_conflict_shows_every_line_even_one_that_looks_like_a_header() {
        let diff = b"diff --cc x\nindex a,b..0\n--- a/x\n+++ b/x\n@@@ -1,1 -1,1 +1,2 @@@\n++<<<<<<< HEAD\n+++ plus\n--- minus\n";
        let shown: Vec<_> = patch(diff, false, false).lines.into_iter().map(|l| l.text).collect();
        assert_eq!(shown, ["@@@ -1,1 -1,1 +1,2 @@@", "++<<<<<<< HEAD", "+++ plus", "--- minus"]);
    }

    #[test]
    fn page_boundaries_and_literal_subjects() {
        let entry = |i: usize| format!("{i:040x}\0{:040x}\0A B\x002026-01-01\0refs/heads/x\0fix: a|b\0", i + 1);
        let all: String = (0..=2 * PAGE).map(entry).collect();
        let page = history(all.as_bytes(), PAGE).unwrap();
        assert_eq!(page.len(), PAGE + 2);
        // The line goes on from the page before.
        assert!(matches!(&page[1], Item::Commit { graph, names, .. } if graph.above == [(0, 0)] && names.len() == 1));
        assert!(matches!(page.first(), Some(Item::Previous)));
        assert_eq!(page[1].title(), "fix: a|b");
        assert!(matches!(page.last(), Some(Item::Next)));
        assert!(history(b"--bad\0\0a\0b\0\0c\0", 0).is_none());
    }
}
