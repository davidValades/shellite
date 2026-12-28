//! The memory panel only ever closes windows from a confirmed snapshot.
use crate::i18n::tr;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub hwnd: isize,
    pub pid: u32,
    pub started: u64,
}

pub struct Candidate {
    pub window: Window,
    pub exe: String,
    pub icon: String,
    pub name: String,
    pub elevated: bool,
}

pub struct Program {
    pub exe: String,
    pub name: String,
    pub icon: String,
    pub windows: Vec<Window>,
    pub elevated: bool,
    pub checked: bool,
    pub game: bool,
    /// Has windows on another virtual desktop, which are not closed.
    pub elsewhere: bool,
}

fn filename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or("")
}

pub(crate) fn protected(exe: &str, windows: &str) -> bool {
    exe.is_empty()
        || windows.is_empty()
        || exe.starts_with(windows)
        || matches!(
            filename(exe),
            "shellite.exe"
                | "shellite-files.exe"
                | "rust-explorer.exe"
                | "explorer.exe"
                | "applicationframehost.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "searchhost.exe"
                | "systemsettings.exe"
                | "securityhealthsystray.exe"
                | "sechealthui.exe"
                | "msmpeng.exe"
                | "audiodg.exe"
                | "sndvol.exe"
        )
}

/// Input is the taskbar window list across all monitors. A disabled window disables
/// the whole row so selecting a program always means all the windows shown.
pub fn rows(windows: &str, candidates: impl IntoIterator<Item = Candidate>, remembered: &[String], game: impl Fn(&str) -> bool) -> Vec<Program> {
    let dir = windows.trim_end_matches(['\\', '/']).to_lowercase();
    if dir.is_empty() {
        return vec![];
    }
    let dir = format!("{dir}\\");
    let mut rows: Vec<Program> = Vec::new();
    for c in candidates {
        let exe = c.exe.to_lowercase();
        if protected(&exe, &dir) {
            continue;
        }
        if let Some(row) = rows.iter_mut().find(|r| r.exe == exe) {
            row.elevated |= c.elevated;
            row.checked &= !row.elevated;
            if !row.windows.contains(&c.window) {
                row.windows.push(c.window)
            }
        } else {
            rows.push(Program {
                checked: !c.elevated && remembered.contains(&exe),
                game: game(&exe),
                elsewhere: false,
                exe,
                name: c.name,
                icon: c.icon,
                elevated: c.elevated,
                windows: vec![c.window],
            });
        }
    }
    rows
}

/// Built once per open list. The process snapshot only supplies file names.
/// A matching name is a reason to check the full path, never enough to count bytes.
pub struct Targets {
    names: HashSet<Vec<u16>>,
    paths: HashMap<String, usize>,
}

impl Targets {
    pub fn new(rows: &[Program]) -> Self {
        Self { names: rows.iter().map(|p| filename(&p.exe).encode_utf16().collect()).collect(), paths: rows.iter().enumerate().map(|(i, p)| (p.exe.clone(), i)).collect() }
    }

    /// Avoid allocating a string or opening a process for unrelated executables.
    /// Leave non-ASCII and possibly truncated names to the full Unicode check.
    pub fn may_match(&self, name: &mut [u16]) -> bool {
        let Some(n) = name.iter().position(|&c| c == 0) else { return true };
        if n == 0 || n + 1 == name.len() {
            return true;
        }
        for c in &mut name[..n] {
            if *c > 127 {
                return true;
            }
            *c = (*c as u8).to_ascii_lowercase() as u16;
        }
        self.names.contains(&name[..n])
    }

    pub fn index(&self, mut path: String) -> Option<usize> {
        if path.is_ascii() {
            path.make_ascii_lowercase();
        } else {
            path = path.to_lowercase();
        }
        self.paths.get(&path).copied()
    }

    pub fn totals(&self) -> Vec<Option<u64>> {
        vec![None; self.paths.len()]
    }
}

/// Called on confirmation only. A program absent today keeps its preference.
pub fn remember(saved: &mut Vec<String>, rows: &[Program]) -> bool {
    let old_len = saved.len();
    saved.retain(|exe| !rows.iter().any(|r| !r.checked && !r.elevated && r.exe == *exe));
    let removed = saved.len() != old_len;
    for row in rows {
        if row.checked && !row.elevated && !saved.contains(&row.exe) {
            saved.push(row.exe.clone());
        }
    }
    removed || saved.len() != old_len
}

impl Program {
    /// Keep the row in place until confirmation, but never target a replacement.
    pub fn forget(&mut self, hwnd: isize) {
        self.windows.retain(|w| w.hwnd != hwnd);
    }

    pub fn toggle(&mut self) {
        if !self.elevated {
            self.checked = !self.checked;
        }
    }

    /// What to know before closing it, on one line or two.
    pub fn note(&self) -> String {
        let warning = self.warning();
        match (warning.is_empty(), self.elsewhere) {
            (_, false) => warning.into(),
            (true, true) => tr("Also on another desktop").into(),
            (false, true) => format!("{warning} · {}", tr("Also on another desktop")),
        }
    }

    fn warning(&self) -> &'static str {
        if self.elevated {
            return tr("Opened as administrator");
        }
        if self.game {
            return tr("Unsaved progress will be lost");
        }
        match filename(&self.exe) {
            "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe" | "vivaldi.exe" => tr("You may lose an unfinished form"),
            "windowsterminal.exe" | "wezterm-gui.exe" | "alacritty.exe" | "cmd.exe" | "powershell.exe" | "pwsh.exe" => tr("Running commands will stop"),
            "notepad.exe" | "notepad++.exe" | "code.exe" | "devenv.exe" | "winword.exe" | "excel.exe" | "powerpnt.exe" | "soffice.bin" => tr("Usually asks about unsaved changes"),
            "discord.exe" | "slack.exe" | "telegram.exe" | "whatsapp.exe" | "ms-teams.exe" | "steam.exe" | "epicgameslauncher.exe" | "gog galaxy.exe" => tr("May stay open next to the clock"),
            _ => "",
        }
    }
}

/// Compare available physical memory, never the processes' private bytes.
pub fn result(before: u64, after: u64, format: impl Fn(u64) -> String) -> (String, String) {
    let gain = after.saturating_sub(before);
    let title = if gain < 50 * 1024 * 1024 { tr("Free memory barely changed").to_owned() } else { tr("{} more free").replace("{}", &format(gain)) };
    let detail = tr("Previously {} free. Now {}.").replacen("{}", &format(before), 1).replacen("{}", &format(after), 1);
    (title, detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(exe: &str, h: isize, elevated: bool) -> Candidate {
        Candidate { exe: exe.into(), name: exe.into(), icon: exe.into(), elevated, window: Window { hwnd: h, pid: h as u32, started: 1 } }
    }
    fn pick(list: Vec<Candidate>, saved: &[String]) -> Vec<Program> {
        rows(r"C:\Windows", list, saved, |_| false)
    }
    #[test]
    fn snapshot_groups_windows_and_skips_protected_programs() {
        let list = pick(
            vec![
                app("B.exe", 1, false),
                app("a.exe", 2, false),
                app("b.EXE", 3, false),
                app("shellite.exe", 4, false),
                app("Shellite-files.exe", 5, false),
                app(r"C:\WINDOWS\System32\foo.exe", 6, false),
                app("", 7, false),
            ],
            &[],
        );
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|r| !r.checked));
        assert_eq!(list[0].windows.iter().map(|w| w.hwnd).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(list[1].exe, "a.exe");
        assert_ne!(list[0].windows[0], Window { hwnd: 1, pid: 1, started: 2 });
    }
    #[test]
    fn a_reused_handle_is_never_added_back() {
        let mut list = pick(vec![app("editor.exe", 1, false), app("editor.exe", 2, false)], &[]);
        list[0].forget(1);
        assert_eq!(list[0].windows, [app("editor.exe", 2, false).window]);
        list[0].forget(2);
        assert!(list[0].windows.is_empty());
        assert_eq!(list.len(), 1);
    }
    #[test]
    fn confirmation_changes_only_visible_choices() {
        let mut saved = vec!["gone.exe".into(), "a.exe".into(), "admin.exe".into()];
        let mut list = pick(vec![app("admin.exe", 1, false), app("admin.exe", 2, true), app("A.exe", 3, false), app("b.exe", 4, false)], &saved);
        assert!(list[1].checked);
        for row in &mut list {
            row.toggle();
        }
        assert!(!list[0].checked);
        assert_eq!(saved.len(), 3);
        assert!(remember(&mut saved, &list));
        assert!(!remember(&mut saved, &list));
        assert_eq!(saved, ["gone.exe", "admin.exe", "b.exe"]);
        assert!(pick(vec![app("B.exe", 5, false)], &saved)[0].checked);
    }
    #[test]
    fn memory_follows_the_snapshot_and_matches_whole_paths() {
        let list = pick(vec![app(r"D:\Editor.exe", 1, false), app(r"C:\Editor.exe", 2, false), app(r"D:\Árbol.exe", 3, false)], &[]);
        let targets = Targets::new(&list);
        let matches = |s: &str| targets.may_match(&mut s.encode_utf16().chain([0, 0]).collect::<Vec<_>>());
        assert!(!matches("other.exe"));
        assert!(matches("EDITOR.EXE"));
        assert!(matches("árbol.exe"));
        let mut totals = targets.totals();
        for (path, bytes) in [(r"D:\editor.EXE", 12), (r"D:\Editor.exe", 7), (r"E:\Editor.exe", 99), (r"D:\ÁRBOL.EXE", 2)] {
            if let Some(i) = targets.index(path.into()) {
                *totals[i].get_or_insert(0) += bytes;
            }
        }
        assert_eq!(totals, [Some(19), None, Some(2)]);
    }

    #[test]
    fn warnings_and_small_differences() {
        for name in ["chrome.exe", "pwsh.exe", "winword.exe", "steam.exe"] {
            assert!(!pick(vec![app(name, 1, false)], &[])[0].note().is_empty());
        }
        let mut p = pick(vec![app("unknown.exe", 1, false)], &[]).remove(0);
        assert!(p.note().is_empty());
        p.elsewhere = true;
        assert_eq!(p.note(), tr("Also on another desktop"));
        p.game = true;
        assert!(p.note().starts_with(tr("Unsaved progress will be lost")) && p.note().ends_with(tr("Also on another desktop")));
        p.elsewhere = false;
        assert_eq!(p.note(), tr("Unsaved progress will be lost"));
        let title = |n| result(100, n, |v| v.to_string()).0;
        assert_eq!(title(0), title(100 + (50 << 20) - 1));
        assert!(title(100 + (50 << 20)).contains("52428800"));
    }
    #[test]
    fn older_settings_have_no_selection() {
        let mut cfg = crate::config::Config::parse("[general]\nname='David'");
        assert!(cfg.basics.is_empty());
        cfg.basics.push("code.exe".into());
        assert_eq!(crate::config::Config::parse(&toml::to_string(&cfg).unwrap()).basics, cfg.basics);
    }
}
