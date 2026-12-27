//! Branch only. No git process, hooks, index scan, persistent watcher or work on the paint path.
use crate::{ui, wm};
use std::{cell::RefCell, fs, io::Read, os::windows::fs::MetadataExt, path::{Component, Path, PathBuf, Prefix}};
use windows_sys::Win32::{Foundation::HWND, Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT}};

#[derive(Default)]
struct State {
    shown: PathBuf,
    running: bool,
    pending: Option<PathBuf>,
}

thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

pub(crate) fn refresh(h: HWND, dir: &Path) {
    let local = dir.is_absolute() && super::poll::network_path(dir, ui::known_local_drive) == Some(false) && !ui::searching();
    crate::repos::project::leaving(h, local.then_some(dir));
    let start = STATE.with_borrow_mut(|s| {
        if local && s.running && s.shown == dir { return false; }
        if s.shown != dir || !local {
            s.shown = dir.to_owned();
        }
        // A fast sequence of folder changes leaves at most the last one waiting.
        s.pending = local.then(|| dir.to_owned());
        !s.running && local
    });
    if start { next(h); }
}

fn next(h: HWND) {
    let Some(dir) = STATE.with_borrow_mut(|s| s.pending.take()) else { return };
    let hw = h as isize;
    let started = std::thread::Builder::new().name("folder-branch".into()).spawn(move || {
        let project = branch(&dir);
        let _ = wm::ROWS.post(hw, super::Answer::Branch(dir, project));
    }).is_ok();
    STATE.with_borrow_mut(|s| s.running = started);
}

pub(super) fn received(h: HWND, dir: PathBuf, project: Option<(PathBuf, String)>) {
    let changed = STATE.with_borrow_mut(|s| {
        s.running = false;
        dir == s.shown && s.pending.is_none()
    });
    if changed {
        if !ui::searching() && dir == crate::cur_dir() { crate::repos::project::detected(h, dir, project); }
        unsafe { ui::status_dirty(h) };
    }
    next(h);
}

fn small_file(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) != 0 { return None; }
    let mut value = String::new();
    fs::File::open(path).ok()?.take(4097).read_to_string(&mut value).ok()?;
    (value.len() <= 4096).then_some(value)
}

fn drive(path: &Path) -> Option<u8> {
    match path.components().next()? {
        Component::Prefix(p) => match p.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter.to_ascii_uppercase()),
            _ => None,
        },
        _ => None,
    }
}

fn branch(dir: &Path) -> Option<(PathBuf, String)> {
    // Even identifying an archive can touch disk, so do that on the worker too.
    if crate::zipx::split_zip(dir).is_some() { return None; }
    for root in dir.ancestors() {
        let marker = root.join(".git");
        let Ok(meta) = fs::symlink_metadata(&marker) else { continue };
        return at_marker(root, marker, meta).map(|name| (root.to_path_buf(), name));
    }
    None
}

pub(crate) fn repo_branch(root: &Path) -> Option<String> {
    let marker = root.join(".git");
    let meta = fs::symlink_metadata(&marker).ok()?;
    at_marker(root, marker, meta)
}

/// Git's own folder of the project at `root`.
pub(crate) fn repo_git(root: &Path) -> Option<PathBuf> {
    let marker = root.join(".git");
    let meta = fs::symlink_metadata(&marker).ok()?;
    git_folder(root, marker, meta)
}

fn at_marker(root: &Path, marker: PathBuf, meta: fs::Metadata) -> Option<String> {
    parse_head(&small_file(&git_folder(root, marker, meta)?.join("HEAD"))?)
}

fn git_folder(root: &Path, marker: PathBuf, meta: fs::Metadata) -> Option<PathBuf> {
    if meta.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) != 0 { return None; }
    let git = if meta.is_dir() { marker } else {
        // Linked worktrees and submodules. Never follow a gitfile to a network share or another drive.
        let line = small_file(&marker)?;
        let target = root.join(line.trim_end().strip_prefix("gitdir: ")?);
        if !target.is_absolute() || drive(&target)? != drive(root)? { return None; }
        target
    };
    Some(git)
}

fn parse_head(head: &str) -> Option<String> {
    let head = head.trim_end_matches(['\r', '\n']);
    if let Some(name) = head.strip_prefix("ref: refs/heads/") {
        return (!name.is_empty() && !name.chars().any(|c| c.is_control() || c.is_whitespace())).then(|| name.to_owned());
    }
    (matches!(head.len(), 40 | 64) && head.bytes().all(|c| c.is_ascii_hexdigit())).then(|| format!("HEAD · {}", &head[..8]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_and_detached_heads() {
        assert_eq!(parse_head("ref: refs/heads/feature/diseño\r\n").as_deref(), Some("feature/diseño"));
        assert_eq!(parse_head(&"a".repeat(40)).as_deref(), Some("HEAD · aaaaaaaa"));
        for bad in ["ref: refs/heads/", "ref: refs/tags/v1", "ref: refs/heads/abc\ndef", "abc", ""] {
            assert_eq!(parse_head(bad), None);
        }
    }

    #[test]
    fn closest_repo_wins_and_worktrees_can_point_to_their_own_head() {
        let root = std::env::temp_dir().join(format!("shellite-branch-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let sub = root.join("sub");
        let git = root.join(".git");
        fs::create_dir(&sub).unwrap();
        fs::create_dir(&git).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(branch(&sub), Some((root.clone(), "main".into())));
        fs::create_dir(git.join("worktree")).unwrap();
        fs::write(git.join("worktree/HEAD"), "ref: refs/heads/side\n").unwrap();
        fs::write(sub.join(".git"), "gitdir: ../.git/worktree\n").unwrap();
        assert_eq!(branch(&sub), Some((sub.clone(), "side".into())));
        fs::write(sub.join(".git"), "gitdir: //example.invalid/share\n").unwrap();
        assert_eq!(branch(&sub), None);
        fs::remove_dir_all(root).unwrap();
    }
}
