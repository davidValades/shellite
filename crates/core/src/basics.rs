//! The memory panel only ever closes windows from a confirmed snapshot.
use crate::i18n::tr;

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
}

fn filename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or("")
}

fn protected(exe: &str, windows: &str) -> bool {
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
            rows.push(Program { checked: !c.elevated && remembered.contains(&exe), game: game(&exe), exe, name: c.name, icon: c.icon, elevated: c.elevated, windows: vec![c.window] });
        }
    }
    rows
}

/// Called on confirmation only. A program absent today keeps its preference.
pub fn remember(saved: &mut Vec<String>, rows: &[Program]) {
    saved.retain(|exe| !rows.iter().any(|r| r.exe == *exe && !r.elevated));
    saved.extend(rows.iter().filter(|r| r.checked && !r.elevated).map(|r| r.exe.clone()));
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

    pub fn note(&self) -> &'static str {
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
        remember(&mut saved, &list);
        assert_eq!(saved, ["gone.exe", "admin.exe", "b.exe"]);
        assert!(pick(vec![app("B.exe", 5, false)], &saved)[0].checked);
    }
    #[test]
    fn warnings_and_small_differences() {
        for name in ["chrome.exe", "pwsh.exe", "winword.exe", "steam.exe"] {
            assert!(!pick(vec![app(name, 1, false)], &[])[0].note().is_empty());
        }
        let mut p = pick(vec![app("unknown.exe", 1, false)], &[]).remove(0);
        assert!(p.note().is_empty());
        p.game = true;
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
