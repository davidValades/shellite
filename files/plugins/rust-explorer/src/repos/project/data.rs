//! Read-only, on-demand Git views. File names in porcelain v2 are NUL-delimited.
use super::super::status;
use std::path::Path;
use winrust_common::t;

pub(super) const PAGE: usize = 50;

#[derive(Clone, Debug)]
pub(crate) enum Item {
    File { path: String, old: Option<String>, code: u8, staged: bool },
    Commit { hash: String, subject: String, author: String, date: String },
    Previous,
    Next,
}
impl Item {
    pub fn title(&self) -> &str {
        match self {
            Self::File { path, .. } => path,
            Self::Commit { subject, .. } => subject,
            Self::Previous => t!("Назад", "Newer commits", es: "Más recientes"),
            Self::Next => t!("Далее", "Older commits", es: "Más antiguos"),
        }
    }
}

pub(super) enum Request { Changes, History(usize), Preview(Item) }
pub(crate) enum Content { List(Vec<Item>), Patch(Patch), Failed }

#[derive(Default)]
pub(crate) struct Patch {
    pub(super) lines: Vec<Line>,
    pub added: usize,
    pub removed: usize,
    pub width: usize,
    pub clipped: bool,
}

pub(super) struct Line {
    pub text: String,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub file: bool,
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

fn history(bytes: &[u8], offset: usize) -> Option<Vec<Item>> {
    let mut list = Vec::new();
    if offset > 0 { list.push(Item::Previous); }
    if bytes.is_empty() { return Some(list); }
    let raw = bytes.strip_suffix(&[0])?;
    let fields = raw.split(|b| *b == 0).collect::<Vec<_>>();
    if fields.len() % 4 != 0 { return None; }
    for (i, row) in fields.chunks_exact(4).enumerate() {
        if i == PAGE { list.push(Item::Next); break; }
        let hash = std::str::from_utf8(row[0]).ok()?;
        if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        let field = |n: usize| String::from_utf8_lossy(row[n]).into_owned();
        list.push(Item::Commit { hash: hash.into(), author: field(1), date: field(2), subject: field(3) });
    }
    Some(list)
}

fn hunk(line: &str) -> Option<(u32, u32)> {
    let mut ranges = line.strip_prefix("@@ -")?.split_whitespace();
    let old = ranges.next()?.split(',').next()?.parse().ok()?;
    let new = ranges.next()?.strip_prefix('+')?.split(',').next()?.parse().ok()?;
    Some((old, new))
}

fn patch(bytes: &[u8], clipped: bool, commit: bool) -> Patch {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Patch { clipped, ..Default::default() };
    let mut numbers = None;
    let mut header = true; // Git's own lines, before the first change of a file
    for line in text.lines() {
        if out.lines.len() == 8000 { out.clipped = true; break; }
        let (mut old, mut new) = (None, None);
        let file = line.starts_with("diff --git ");
        let mut line = if let Some(paths) = line.strip_prefix("diff --git ") {
            numbers = None;
            header = true;
            if !commit { continue; }
            // A file name may itself contain " b/".
            let path = paths.strip_prefix("a/").unwrap_or(paths);
            path.split_once(" b/").filter(|(a, b)| a == b).map_or(paths, |(_, b)| b).to_owned()
        } else {
            if line.starts_with("@@") { numbers = hunk(line); header = false; }
            else if let Some((a, b)) = &mut numbers {
                let sign = line.as_bytes().first();
                if matches!(sign, Some(b'-' | b' ')) { old = Some(*a); *a = a.saturating_add(1); }
                if matches!(sign, Some(b'+' | b' ')) { new = Some(*b); *b = b.saturating_add(1); }
                out.added += usize::from(sign == Some(&b'+'));
                out.removed += usize::from(sign == Some(&b'-'));
            } else if header && ["diff --cc ", "index ", "--- ", "+++ "].iter().any(|s| line.starts_with(s)) { continue; }
            if header && line.starts_with("new file mode ") { t!("Новый файл", "New file", es: "Archivo nuevo").into() }
            else if header && line.starts_with("deleted file mode ") { t!("Удалённый файл", "Deleted file", es: "Archivo eliminado").into() }
            else { line.replace('\t', "    ") }
        };
        if line.len() > 4096 {
            line.truncate(line.floor_char_boundary(4096));
            line.push('…');
            out.clipped = true;
        }
        out.width = out.width.max(line.chars().count());
        out.lines.push(Line { text: line, old, new, file });
    }
    out
}

pub(super) fn read(root: &Path, request: Request, stop: &dyn Fn() -> bool) -> Option<Content> {
    let git = status::executable()?;
    let run = |args: &[&str]| status::run(&git, root, args, stop);
    match request {
        Request::Changes => {
            let (raw, _) = run(&["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all", "--ignore-submodules=all"])?;
            Some(Content::List(changes(&raw)?))
        }
        Request::History(offset) => {
            let count = format!("--max-count={}", PAGE + 1);
            let skip = format!("--skip={offset}");
            let result = run(&["log", &count, &skip, "-z", "--format=%H%x00%an%x00%as%x00%s", "--no-decorate", "--"]);
            if result.is_none() && offset == 0 {
                let (head, _) = run(&["status", "--porcelain=v2", "--branch", "--untracked-files=no", "--ignore-submodules=all"])?;
                if head.starts_with(b"# branch.oid (initial)") { return Some(Content::List(Vec::new())); }
            }
            Some(Content::List(history(&result?.0, offset)?))
        }
        Request::Preview(item) => {
            let commit = matches!(item, Item::Commit { .. });
            let flags = ["--no-ext-diff", "--no-textconv", "--no-color", "--ignore-submodules=all", "--unified=3"];
            let (bytes, clipped) = match item {
                Item::Commit { hash, .. } => {
                    let mut args = vec!["show", "--format=", "--diff-merges=first-parent", "--no-renames"];
                    args.extend(flags);
                    args.extend([hash.as_str(), "--"]);
                    run(&args)?
                }
                Item::File { path, old, code, staged } => {
                    let mut args = vec!["diff"];
                    args.extend(flags);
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
        let numbers = |i: usize| (result.lines[i].old, result.lines[i].new);
        assert_eq!(numbers(2), (Some(5), Some(8)));
        assert_eq!(numbers(3), (Some(6), None));
        assert_eq!(numbers(4), (None, Some(9)));
        assert_eq!(numbers(6), (Some(12), Some(17)));
    }

    #[test]
    fn a_conflict_shows_every_line_even_one_that_looks_like_a_header() {
        let diff = b"diff --cc x\nindex a,b..0\n--- a/x\n+++ b/x\n@@@ -1,1 -1,1 +1,2 @@@\n++<<<<<<< HEAD\n+++ plus\n--- minus\n";
        let shown: Vec<_> = patch(diff, false, false).lines.into_iter().map(|l| l.text).collect();
        assert_eq!(shown, ["@@@ -1,1 -1,1 +1,2 @@@", "++<<<<<<< HEAD", "+++ plus", "--- minus"]);
    }

    #[test]
    fn page_boundaries_and_literal_subjects() {
        let entry = format!("{}\0A B\x002026-01-01\0fix: a|b\0", "a".repeat(40));
        let page = history(entry.repeat(PAGE + 1).as_bytes(), PAGE).unwrap();
        assert!(matches!(page.first(), Some(Item::Previous)));
        assert_eq!(page[1].title(), "fix: a|b");
        assert!(matches!(page.last(), Some(Item::Next)));
        assert!(history(b"--bad\0a\0b\0c\0", 0).is_none());
    }
}
