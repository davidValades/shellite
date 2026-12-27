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

impl Summary {
    pub fn pending(&self) -> bool { self.changed + self.conflicts + self.ahead + self.behind > 0 }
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
    parse(&run(git, path, &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal", "--ignore-submodules=all"], cancelled)?.0)
}

fn command(git: &Path, path: &Path) -> Option<Command> {
    // An incomplete .git must not make Git silently report the enclosing project's status.
    let ceiling = env::join_paths([path.parent()?]).ok()?;
    let mut run = Command::new(git);
    run.arg("-C").arg(path)
        .args(["--no-optional-locks", "--literal-pathspecs", "--no-pager",
               "-c", "core.fsmonitor=false", "-c", "core.hooksPath=NUL", "-c", "log.showSignature=false",
               "-c", "core.quotepath=false", "-c", "diff.noprefix=false", "-c", "diff.mnemonicprefix=false"])
        .env("GIT_CEILING_DIRECTORIES", ceiling)
        .env("GIT_TERMINAL_PROMPT", "0").env("GIT_NO_LAZY_FETCH", "1").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE")
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .stdin(Stdio::null()).stderr(Stdio::null());
    Some(run)
}

/// The filters a repository brings in its own configuration. Git would run them to compare a file, so looking at a
/// downloaded folder could start a program of its author. Those of the user, such as Git LFS, are not among them.
fn own_filters(git: &Path, path: &Path) -> Option<Vec<String>> {
    let out = command(git, path)?.args(["config", "--show-scope", "--name-only", "-z", "--get-regexp", r"^filter\."]).output().ok()?;
    match out.status.code() {
        Some(0) => {}
        Some(1) => return Some(Vec::new()), // none at all
        _ => return None,
    }
    let fields: Vec<_> = out.stdout.strip_suffix(&[0])?.split(|&b| b == 0).collect();
    let mut found = Vec::new();
    for pair in fields.chunks(2) {
        let [scope, name] = pair else { return None };
        if matches!(*scope, b"system" | b"global") { continue; }
        let filter = std::str::from_utf8(name).ok()?.rsplit_once('.')?.0.to_owned();
        if !found.contains(&filter) { found.push(filter); }
    }
    Some(found)
}

// Bound both the time and the captured bytes. Only previews may be partial.
pub(super) fn run(git: &Path, path: &Path, args: &[&str], cancelled: &dyn Fn() -> bool) -> Option<(Vec<u8>, bool)> {
    let preview = matches!(args.first(), Some(&"diff" | &"show"));
    let limit = if preview { 512 * 1024 } else { 4 * 1024 * 1024 };
    if cancelled() { return None; }
    let mut git_command = command(git, path)?;
    git_command.args(args).stdout(Stdio::piped());
    if matches!(args.first(), Some(&"status" | &"diff")) {
        let mut count = 0;
        for filter in own_filters(git, path)? {
            for (key, value) in [("clean", ""), ("process", ""), ("required", "false")] {
                git_command.env(format!("GIT_CONFIG_KEY_{count}"), format!("{filter}.{key}")).env(format!("GIT_CONFIG_VALUE_{count}"), value);
                count += 1;
            }
        }
        if count > 0 { git_command.env("GIT_CONFIG_COUNT", count.to_string()); }
    }
    if cancelled() { return None; }
    let mut child = git_command.spawn().ok()?;
    let out = child.stdout.take()?;
    // Drain in parallel: a full pipe must not keep a large working tree blocked until the timeout.
    let reader = std::thread::Builder::new().spawn(move || {
        let mut data = Vec::new();
        out.take(limit + 1).read_to_end(&mut data).ok()?;
        Some(data)
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(exit)) => {
                let mut data = reader.ok()?.join().ok()??;
                if data.len() as u64 > limit {
                    data.pop();
                    return preview.then_some((data, true));
                }
                let differences = args.contains(&"--no-index") && exit.code() == Some(1);
                return (exit.success() || differences).then_some((data, false));
            }
            Ok(None) if reader.is_ok() && !cancelled() && start.elapsed() < Duration::from_secs(5) => {
                use std::os::windows::io::AsRawHandle;
                use windows_sys::Win32::System::Threading::WaitForSingleObject;
                // Wake immediately on exit, while still observing cancellation on a slow working tree.
                unsafe { WaitForSingleObject(child.as_raw_handle(), 20); }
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
    fn incomplete_nested_checkout_does_not_inherit_the_outer_status() {
        let Some(git) = executable() else { return };
        let outer = env::temp_dir().join(format!("shellite-outer-{}", std::process::id()));
        std::fs::create_dir(&outer).unwrap();
        let inner = outer.join("inner");
        for dir in [outer.join(".git/objects"), outer.join(".git/refs"), inner.join(".git")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for path in [&outer, &inner] {
            std::fs::write(path.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        let parent = inspect(&git, &outer, &|| false);
        let child = inspect(&git, &inner, &|| false);
        std::fs::remove_dir_all(outer).unwrap();
        assert!(parent.is_some());
        assert_eq!(child, None);
    }

    #[test]
    fn a_filter_of_the_repository_itself_never_runs() {
        let Some(git) = executable() else { return };
        let root = env::temp_dir().join(format!("shellite-filter-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let own = |args: &[&str]| assert!(Command::new(&git).arg("-C").arg(&root).args(args).creation_flags(0x08000000).output().unwrap().status.success());
        own(&["init", "-q"]);
        std::fs::write(root.join("a.txt"), "one\n").unwrap();
        own(&["-c", "core.autocrlf=false", "add", "a.txt"]);
        std::fs::write(root.join(".gitattributes"), "* filter=a.b=c\n").unwrap();
        // Both straight in the configuration and by way of a file it includes.
        std::fs::write(root.join(".git/more"), "[filter \"a.b=c\"]\n\tclean = echo ran > ran.txt; cat\n\trequired = true\n").unwrap();
        own(&["config", "include.path", "more"]);
        std::fs::write(root.join("a.txt"), "two\n").unwrap();
        let summary = inspect(&git, &root, &|| false);
        let diff = run(&git, &root, &["diff", "--", "a.txt"], &|| false);
        let ran = root.join("ran.txt").exists();
        let _ = std::fs::remove_dir_all(&root);
        assert!(!ran);
        assert_eq!(summary.map(|s| s.changed), Some(2)); // a.txt and .gitattributes
        assert!(String::from_utf8_lossy(&diff.unwrap().0).contains("+two"));
    }

    #[test]
    fn incomplete_output_is_not_clean() {
        assert_eq!(parse(b""), None);
        assert_eq!(parse(b"# branch.head main\x001 unfinished"), None);
        assert_eq!(parse(b"# branch.head (detached)\0"), Some(Summary::default()));
    }
}
