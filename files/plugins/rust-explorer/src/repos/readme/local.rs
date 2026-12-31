//! Treat every document as untrusted, even one reached through another document.
use crate::menu::assets::{is_local, open_local};
use std::{io::Read, path::{Path, PathBuf, Component, Prefix}};
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

pub(super) const LIMIT: usize = 500_000;

pub(super) fn local_root(root: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = root.components().next() else { return false };
    let Prefix::Disk(letter) = prefix.kind() else { return false };
    if !root.is_absolute() { return false; }
    let drive = [letter as u16, 58, 92, 0];
    // Removable, fixed or RAM disk. Never probe a mapped network drive.
    if !matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3 | 6) { return false; }
    let mut path = PathBuf::new();
    for part in root.components() {
        path.push(part);
        if matches!(part, Component::Normal(_)) && !directory(&path) { return false; }
    }
    true
}

fn directory(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir() && is_local(&m))
}

pub(super) fn markdown(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

pub(super) fn find(root: &Path, stop: &dyn Fn() -> bool) -> Option<PathBuf> {
    for sub in ["", ".github", "docs"] {
        let dir = root.join(sub);
        if stop() { return None; }
        if !directory(&dir) { continue; }
        for name in ["README.md", "README.markdown"] {
            let path = dir.join(name);
            if path.symlink_metadata().is_ok_and(|m| m.is_file() && is_local(&m)) { return Some(path); }
        }
    }
    let mut single = None;
    for entry in root.read_dir().ok()? {
        if stop() { return None; }
        let entry = entry.ok()?;
        if entry.path().extension().is_some_and(|s| s.eq_ignore_ascii_case("md")) && entry.file_type().ok()?.is_file() {
            if single.is_some() { return None; }
            single = Some(entry.path());
        }
    }
    single.filter(|p| p.symlink_metadata().is_ok_and(|m| is_local(&m)))
}

pub(super) fn decode(value: &str) -> Option<String> {
    let mut bytes = value.bytes();
    let mut out = Vec::new();
    while let Some(b) = bytes.next() {
        let mut digit = || (bytes.next()? as char).to_digit(16);
        out.push(if b == b'%' { (digit()? * 16 + digit()?) as u8 } else { b });
    }
    String::from_utf8(out).ok()
}

fn normal(part: &str) -> bool {
    if part.ends_with(['.', ' ']) || part.contains([':', '\\', '"', '<', '>', '|', '*', '?']) || part.chars().any(char::is_control) { return false; }
    let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    !matches!(&*stem, "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$")
        && !["COM", "LPT"].iter().any(|p| stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.contains(|c: char| c.is_numeric())))
}

pub(super) fn resolve(root: &Path, source: &Path, link: &str) -> Option<PathBuf> {
    let link = decode(link.split(['#', '?']).next()?)?;
    if link.is_empty() || link.starts_with('/') || link.len() > 4096 || !local_root(root) { return None; }
    let mut target = source.parent()?.strip_prefix(root).ok()?.to_owned();
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => if !target.pop() { return None; },
            name if normal(name) => target.push(name),
            _ => return None,
        }
    }
    let path = root.join(target);
    checked(root, &path).then_some(path)
}

pub(super) fn checked(root: &Path, file: &Path) -> bool {
    let Ok(relative) = file.strip_prefix(root) else { return false };
    let mut path = root.to_path_buf();
    for part in relative.components() {
        let Component::Normal(name) = part else { return false };
        if !name.to_str().is_some_and(normal) { return false; }
        path.push(name);
        if !path.symlink_metadata().is_ok_and(|m| is_local(&m)) { return false; }
    }
    true
}

pub(super) fn read(root: &Path, path: &Path) -> Option<(String, bool)> {
    if !markdown(path) || !local_root(root) || !checked(root, path) { return None; }
    let file = open_local(path, u64::MAX)?;
    let mut data = Vec::with_capacity(file.metadata().map_or(0, |m| m.len().min(LIMIT as u64 + 1) as usize));
    file.take((LIMIT + 1) as u64).read_to_end(&mut data).ok()?;
    let cut = data.len() > LIMIT;
    data.truncate(LIMIT);
    let mut text = String::from_utf8(data).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    if let Some(bom) = text.strip_prefix('\u{feff}') { text = bom.to_owned(); }
    Some((text, cut))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn only_a_local_readme_in_priority_order() {
        let root = std::env::temp_dir().join(format!("reader-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let pick = || find(&root, &|| false);
        assert!(pick().is_none());
        let file = root.join("intro.md");
        fs::write(&file, "").unwrap();
        assert_eq!(pick(), Some(file.clone()));
        assert_eq!(read(&root, &file), Some((String::new(), false)));
        fs::write(root.join("Other.MD"), "").unwrap();
        assert!(pick().is_none());
        for sub in ["docs", ".github", ""] {
            fs::create_dir_all(root.join(sub)).unwrap();
            let name = root.join(sub).join("readme.MARKDOWN");
            fs::write(&name, "demo").unwrap();
            assert!(pick().unwrap().to_string_lossy().eq_ignore_ascii_case(&name.to_string_lossy()));
        }
        let main = root.join("README.md");
        fs::write(&main, vec![b'a'; LIMIT + 30]).unwrap();
        assert_eq!(pick(), Some(main.clone()));
        let (s, cut) = read(&root, &main).unwrap();
        assert!(cut && s.len() == LIMIT);
        fs::write(&main, [0xffu8, 0]).unwrap();
        assert!(read(&root, &main).unwrap().0.contains('\u{fffd}'));
        for bad in ["../file", "%2e%2e/README.md", "file:///C:/", "//host/share", r"\\a\b", "C:/intro.md", "intro.md:stream", "NUL.md", "con .txt", "foo%00", "/intro.md", "docs/../../intro.md"] {
            assert!(resolve(&root, &main, bad).is_none(), "{bad}");
        }
        assert_eq!(resolve(&root, &main, "intro%2emd#file"), Some(file.clone()));
        if std::os::windows::fs::symlink_file(&file, root.join("link.md")).is_ok() {
            assert!(resolve(&root, &main, "link.md").is_none());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
