//! Git's stable porcelain format. Never refresh the index, fetch, or ask for credentials.
use std::{
    env, io::Read, os::windows::process::CommandExt, path::{Path, PathBuf},
    process::{Command, Stdio}, time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Summary {
    pub changed: usize,
    pub conflicts: usize,
    pub ahead: usize,
    pub behind: usize,
}

fn parse(data: &[u8]) -> Option<Summary> {
    let mut result = Summary::default();
    let mut head = false;
    let mut lines = data.split(|b| *b == 0);
    while let Some(line) = lines.next() {
        if line.starts_with(b"# branch.head ") { head = true; }
        if let Some(ab) = line.strip_prefix(b"# branch.ab +") {
            let (a, b) = std::str::from_utf8(ab).ok()?.split_once(" -")?;
            result.ahead = a.parse().ok()?;
            result.behind = b.parse().ok()?;
        }
        match line.first() {
            Some(b'1' | b'?') => result.changed += 1,
            Some(b'2') => { result.changed += 1; lines.next()?; } // the original name follows a rename
            Some(b'u') => { result.changed += 1; result.conflicts += 1; }
            Some(b'#' | b'!') | None => {}
            _ => return None,
        }
    }
    (head && data.last() == Some(&0)).then_some(result)
}

// Never resolve an executable against the repository or the explorer's working directory.
pub(super) fn executable() -> Option<PathBuf> {
    let paths = env::var_os("PATH").unwrap_or_default();
    let installed = env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"Git\cmd"));
    installed.into_iter().chain(env::split_paths(&paths))
        .filter(|p| p.is_absolute() && !p.as_os_str().as_encoded_bytes().starts_with(b"\\\\"))
        .map(|p| p.join("git.exe")).find(|p| p.is_file())
}

pub(super) fn inspect(git: &Path, path: &Path, cancelled: &dyn Fn() -> bool) -> Option<Summary> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let mut child = Command::new(git)
        .arg("-C").arg(path)
        .args(["--no-optional-locks", "--no-lazy-fetch", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL",
               "status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal", "--ignore-submodules=all"])
        .env("GIT_TERMINAL_PROMPT", "0").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE")
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
    let out = child.stdout.take()?;
    // Drain in parallel: a full pipe must not keep a large working tree blocked until the timeout.
    let reader = std::thread::Builder::new().spawn(move || {
        let mut data = Vec::new();
        out.take(LIMIT + 1).read_to_end(&mut data).ok()?;
        (data.len() as u64 <= LIMIT).then(|| parse(&data)).flatten()
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => return reader.ok()?.join().ok()?,
            Ok(Some(_)) => return None,
            Ok(None) if reader.is_ok() && !cancelled() && start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => { let _ = child.kill(); let _ = child.wait(); return None; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_renames_and_upstream_counts_are_independent() {
        let data = b"# branch.head feature/x\x00# branch.ab +3 -2\x001 MM file\x002 R. dest\x00? original\x00? new\xff\x00u UU conflict\x00";
        assert_eq!(parse(data), Some(Summary { changed: 4, conflicts: 1, ahead: 3, behind: 2 }));
    }
    #[test]
    fn incomplete_output_is_not_clean() {
        assert_eq!(parse(b""), None);
        assert_eq!(parse(b"# branch.head main\x001 unfinished"), None);
        assert_eq!(parse(b"# branch.head (detached)\0"), Some(Summary::default()));
    }
}
