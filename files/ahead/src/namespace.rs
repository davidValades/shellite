//! Both Explorer window watchers must wait for actual navigation, not process creation.
use super::*;
use std::{process::{Child, Command}, time::{Duration, Instant}};

pub fn address(s: &str) -> bool {
    s.starts_with("::{") || s.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("shell:")) || search(s)
}

/// A search that another program asks for: a link with the words and the place.
pub fn search(s: &str) -> bool {
    ["search-ms:", "search:"].iter().any(|start| s.get(..start.len()).is_some_and(|p| p.eq_ignore_ascii_case(start)))
}

pub struct Transfer(Child, Instant);

impl Transfer {
    pub fn start(exe: &Path, folder: &str, chosen: Option<&str>) -> Option<Self> {
        if !address(folder) { return None; }
        // What is chosen among the results lies in a folder of its own, not in the search.
        let chosen = chosen.filter(|_| !search(folder));
        let child = Command::new(exe).args(["--namespace-guest", folder]).args(chosen).spawn().ok()?;
        Some(Self(child, Instant::now()))
    }

    /// Called only on the existing, short-lived guest timer.
    pub fn ready(&mut self) -> Option<bool> {
        if !matches!(self.0.try_wait(), Ok(None)) { return Some(false); }
        let mut after = None;
        unsafe {
            while let Ok(h) = FindWindowExW(None, after, w!("ShelliteNamespace"), None) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == self.0.id() && IsWindowVisible(h).as_bool() { return Some(true); }
                after = Some(h);
            }
        }
        (self.1.elapsed() >= Duration::from_secs(5)).then_some(false)
    }
}
