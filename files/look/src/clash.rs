//! Copying or moving to where a name is taken already. What to do is decided for all of it before the first file is touched;
//! Windows asks its own question in the middle of the work, one file after the other.
use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{Foundation::*, System::Com::*, UI::Shell::*},
    core::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    Skip,
    Replace,
    /// The new one gets a number.
    Both,
}
/// Two files with the same name.
#[derive(Clone, Copy, Debug)]
pub struct Clash<'a> {
    pub new: &'a Path,
    pub old: &'a Path,
    /// There may be more of them.
    pub many: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub from: PathBuf,
    pub dir: PathBuf,
    /// When it is not called what it was called.
    pub name: Option<String>,
    pub replace: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Folders whose contents went into one that was there, the innermost first. After a move they are empty.
    pub merged: Vec<PathBuf>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Planned {
    Go(Plan),
    Cancelled,
    /// Links, a file where a folder should go and the like: Windows knows best what to do about those.
    Unclear,
}

/// `say`: what to do about two files, and whether that is meant for the others too. None gives up everything.
pub fn plan(from: &[PathBuf], dir: &Path, cut: bool, say: &mut dyn FnMut(Clash) -> Option<(Say, bool)>) -> Planned {
    let mut w = Walk { cut, many: from.len() > 1, all: None, plan: Plan::default(), say };
    match w.folder(from, dir) {
        Ok(()) => Planned::Go(w.plan),
        Err(stop) => stop,
    }
}
/// One of these names is taken, by something else than the item itself.
pub fn taken(from: &[PathBuf], dir: &Path) -> bool {
    from.iter().any(|p| p.file_name().is_some_and(|n| fs::symlink_metadata(dir.join(n)).is_ok() && !same(p, &dir.join(n))))
}

struct Walk<'a> {
    cut: bool,
    many: bool,
    all: Option<Say>,
    plan: Plan,
    say: &'a mut dyn FnMut(Clash) -> Option<(Say, bool)>,
}
fn same(a: &Path, b: &Path) -> bool {
    fs::canonicalize(a).ok().zip(fs::canonicalize(b).ok()).is_some_and(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}
/// `name (2).txt`, or the next number that nobody has.
pub fn free(dir: &Path, name: &str, folder: bool, used: &HashSet<String>) -> String {
    let (stem, end) = match name.rsplit_once('.') {
        Some((s, e)) if !folder && !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (2..).map(|n| format!("{stem} ({n}){end}")).find(|c| !used.contains(&c.to_lowercase()) && fs::symlink_metadata(dir.join(c)).is_err()).unwrap_or_default()
}
impl Walk<'_> {
    fn folder(&mut self, from: &[PathBuf], dir: &Path) -> std::result::Result<(), Planned> {
        const LINK: u32 = 0x400;
        let mut used = HashSet::with_capacity(from.len());
        for p in from {
            let name = p.file_name().and_then(|n| n.to_str()).filter(|n| p.is_absolute() && !n.ends_with(['.', ' '])).ok_or(Planned::Unclear)?;
            // Two of the same name from two places.
            if !used.insert(name.to_lowercase()) { return Err(Planned::Unclear); }
        }
        for p in from {
            let name = p.file_name().and_then(|n| n.to_str()).ok_or(Planned::Unclear)?;
            let new = fs::symlink_metadata(p).map_err(|_| Planned::Unclear)?;
            let to = dir.join(name);
            let mut step = Step { from: p.clone(), dir: dir.into(), name: None, replace: false };
            let old = match fs::symlink_metadata(&to) {
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    self.plan.steps.push(step);
                    continue;
                }
                Err(_) => return Err(Planned::Unclear),
                Ok(m) => m,
            };
            if same(p, &to) {
                if self.cut { continue; } // it is there
                let n = free(dir, name, new.is_dir(), &used);
                used.insert(n.to_lowercase());
                step.name = Some(n);
                self.plan.steps.push(step);
                continue;
            }
            if new.is_dir() != old.is_dir() || (new.file_attributes() | old.file_attributes()) & LINK != 0 || p.starts_with(&to) || to.starts_with(p) { return Err(Planned::Unclear); }
            if new.is_dir() {
                // The same as in Windows: the contents of both, and a question only about files.
                let mut inside: Vec<PathBuf> = fs::read_dir(p).and_then(|d| d.map(|e| Ok(e?.path())).collect()).map_err(|_| Planned::Unclear)?;
                inside.sort();
                self.many = true;
                self.folder(&inside, &to)?;
                self.plan.merged.push(p.clone());
                continue;
            }
            let what = match self.all {
                Some(s) => s,
                None => {
                    let (s, all) = (self.say)(Clash { new: p, old: &to, many: self.many }).ok_or(Planned::Cancelled)?;
                    self.all = all.then_some(s);
                    s
                }
            };
            match what {
                Say::Skip => continue,
                Say::Replace => step.replace = true,
                Say::Both => {
                    let n = free(dir, name, false, &used);
                    used.insert(n.to_lowercase());
                    step.name = Some(n);
                }
            }
            self.plan.steps.push(step);
        }
        Ok(())
    }
}

/// Do it. `false`: somebody stopped it on the way. `sink` hears about each file.
///
/// # Safety
/// COM has to be there, on a thread with a message loop of its own or none.
pub unsafe fn perform(plan: &Plan, cut: bool, owner: isize, sink: Option<&IFileOperationProgressSink>) -> Result<bool> {
    unsafe {
        let item = |p: &Path| SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p), None);
        // What was agreed to is replaced without another question. A name that somebody took a moment ago was not agreed to.
        for replace in [false, true] {
            let steps: Vec<&Step> = plan.steps.iter().filter(|s| s.replace == replace).collect();
            if steps.is_empty() { continue; }
            let o: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            if owner != 0 { o.SetOwnerWindow(HWND(owner as _))?; }
            o.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | if replace { FOF_NOCONFIRMATION } else { FILEOPERATION_FLAGS(0) })?;
            for s in steps {
                let name = s.name.as_ref().map(HSTRING::from);
                let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
                if cut { o.MoveItem(&item(&s.from)?, &item(&s.dir)?, name, None)?; } else { o.CopyItem(&item(&s.from)?, &item(&s.dir)?, name, None)?; }
            }
            let cookie = sink.and_then(|s| o.Advise(s).ok());
            let done = o.PerformOperations();
            if let Some(c) = cookie { let _ = o.Unadvise(c); }
            done?;
            if o.GetAnyOperationsAborted()?.as_bool() { return Ok(false); }
        }
        if cut {
            // Only those that are empty go.
            for d in &plan.merged { let _ = fs::remove_dir(d); }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Tmp {
            let d = std::env::temp_dir().join(format!("shellite-clash-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            for (f, t) in [("a/one.txt", "new one"), ("a/two.txt", "new two"), ("a/sub/deep.txt", "new deep"), ("a/sub/only.txt", "only"), ("b/one.txt", "old one"), ("b/sub/deep.txt", "old deep"), ("b/sub/stays.txt", "stays")] {
                fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
                fs::write(d.join(f), t).unwrap();
            }
            Tmp(d)
        }
        fn p(&self, s: &str) -> PathBuf { s.split('/').fold(self.0.clone(), |p, x| p.join(x)) }
        fn read(&self, s: &str) -> String { fs::read_to_string(self.p(s)).unwrap_or_default() }
    }
    impl Drop for Tmp {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    fn all(t: &Tmp) -> Vec<PathBuf> { ["a/one.txt", "a/two.txt", "a/sub"].map(|s| t.p(s)).into() }

    #[test]
    fn everything_is_decided_first() {
        let t = Tmp::new("plan");
        let mut asked = vec![];
        let r = plan(&all(&t), &t.p("b"), false, &mut |c| {
            asked.push(c.old.to_owned());
            Some((if asked.len() == 1 { Say::Replace } else { Say::Both }, false))
        });
        let Planned::Go(r) = r else { panic!("{r:?}") };
        assert_eq!(asked, [t.p("b/one.txt"), t.p("b/sub/deep.txt")]);
        let steps: Vec<_> = r.steps.iter().map(|s| (s.from.file_name().unwrap().to_str().unwrap(), s.dir == t.p("b"), s.name.as_deref(), s.replace)).collect();
        assert_eq!(steps, [("one.txt", true, None, true), ("two.txt", true, None, false), ("deep.txt", false, Some("deep (2).txt"), false), ("only.txt", false, None, false)]);
        assert_eq!(r.merged, [t.p("a/sub")]);
        assert_eq!(t.read("b/one.txt"), "old one");
        // One answer for all of them, and none at all.
        let mut n = 0;
        let r = plan(&all(&t), &t.p("b"), false, &mut |_| { n += 1; Some((Say::Skip, true)) });
        assert!(matches!(r, Planned::Go(p) if n == 1 && p.steps.len() == 2));
        assert_eq!(plan(&all(&t), &t.p("b"), false, &mut |_| None), Planned::Cancelled);
    }
    #[test]
    fn what_is_not_ours_to_decide() {
        let t = Tmp::new("unclear");
        fs::create_dir(t.p("b/two.txt")).unwrap(); // a folder where a file should go
        let mut never = |_: Clash| -> Option<(Say, bool)> { panic!("asked") };
        assert_eq!(plan(&[t.p("a/two.txt")], &t.p("b"), false, &mut never), Planned::Unclear);
        assert_eq!(plan(&[t.p("a/one.txt"), t.p("b/one.txt")], &t.p("c"), false, &mut never), Planned::Unclear); // twice the same name
        assert_eq!(plan(&[t.p("a/nothing")], &t.p("b"), false, &mut never), Planned::Unclear);
        // Into the folder it is in: a second one, or nothing to move.
        let Planned::Go(p) = plan(&[t.p("a/one.txt")], &t.p("a"), false, &mut never) else { panic!() };
        assert_eq!(p.steps[0].name.as_deref(), Some("one (2).txt"));
        assert_eq!(plan(&[t.p("a/one.txt")], &t.p("a"), true, &mut never), Planned::Go(Plan::default()));
        assert!(taken(&[t.p("a/one.txt")], &t.p("b")) && !taken(&[t.p("a/one.txt")], &t.p("a")) && !taken(&[t.p("a/two.txt")], &t.p("c")));
    }
    #[test]
    fn the_shell_does_what_was_decided() {
        let t = Tmp::new("perform");
        let from = all(&t);
        let r = plan(&from, &t.p("b"), true, &mut |c| Some((if c.old.ends_with("one.txt") { Say::Replace } else { Say::Both }, false)));
        let Planned::Go(p) = r else { panic!("{r:?}") };
        let done = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            perform(&p, true, 0, None)
        });
        assert_eq!(done.join().unwrap(), Ok(true));
        assert_eq!((t.read("b/one.txt"), t.read("b/two.txt"), t.read("b/sub/deep.txt"), t.read("b/sub/deep (2).txt")), ("new one".into(), "new two".into(), "old deep".into(), "new deep".into()));
        assert_eq!((t.read("b/sub/only.txt"), t.read("b/sub/stays.txt")), ("only".into(), "stays".into()));
        assert_eq!(fs::read_dir(t.p("a")).unwrap().count(), 0); // the folder that was emptied is gone, too
    }
}
