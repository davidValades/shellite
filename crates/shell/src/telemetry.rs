//! No endpoint in ordinary builds. No polling, startup I/O or persistent worker.
use serde_json::json;
use smooth_core::{config::General, store};
use smooth_platform::{stats, util, web};
use std::sync::{
    atomic::{AtomicUsize, Ordering::SeqCst},
    Mutex,
};
use std::time::{SystemTime, UNIX_EPOCH};

const HOST: Option<&str> = option_env!("SHELLITE_STATS_HOST");
pub const AVAILABLE: bool = match HOST {
    Some(host) => !host.is_empty(),
    None => false,
};
static SERIAL: Mutex<()> = Mutex::new(());
static GENERATION: AtomicUsize = AtomicUsize::new(0);

pub fn enabled(g: &General) -> bool {
    AVAILABLE && g.statistics
}

pub fn changed(old: &General, new: &General) -> bool {
    if !AVAILABLE || (old.statistics == new.statistics && old.performance_reports == new.performance_reports && old.error_reports == new.error_reports) {
        return false;
    }
    GENERATION.fetch_add(1, SeqCst);
    if old.statistics && !new.statistics {
        util::thread("withdraw", || {
            let Ok(_lock) = SERIAL.lock() else { return };
            let path = crate::app::file("statistics.json");
            let state: serde_json::Value = store::load(&path);
            if let Some(key) = state["key"].as_str() {
                let _ = web::submit_statistics(HOST.unwrap(), json!({"key": key, "erase": true}).to_string().as_bytes());
                let _ = std::fs::remove_file(path);
            }
        });
    }
    true
}

fn due(now: u64, last: u64) -> bool {
    now.saturating_sub(last) >= 86400
}

fn payload(g: &General, key: &str, last: u64) -> serde_json::Value {
    let mut body = json!({"key":key, "version":env!("CARGO_PKG_VERSION"), "taskbar":g.replace_taskbar, "widgets":g.desktop_widgets, "dialogs":g.file_dialogs});
    if g.performance_reports {
        if let Some((cpu, ram)) = stats::own_usage() {
            body["win11"] = json!(util::win11());
            body["cpu"] = json!(cpu);
            body["ram"] = json!(ram);
        }
    }
    if g.error_reports && last != 0 {
        let crash = std::fs::metadata(crate::app::file("crash.txt")).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).is_some_and(|t| t.as_secs() > last);
        body["crash"] = json!(crash);
    }
    body
}

pub fn report(g: &General, link: crate::jobs::Link) {
    if !enabled(g) {
        return;
    }
    let generation = GENERATION.load(SeqCst);
    let g = g.clone();
    util::thread("statistics", move || {
        let Ok(_lock) = SERIAL.lock() else { return };
        let path = crate::app::file("statistics.json");
        let state: serde_json::Value = store::load(&path);
        let last = state["last"].as_u64().unwrap_or(0);
        let Ok(time) = SystemTime::now().duration_since(UNIX_EPOCH) else { return };
        let now = time.as_secs();
        if generation != GENERATION.load(SeqCst) {
            return;
        }
        if !due(now, last) {
            link.send(crate::jobs::Msg::StatisticsDue(86400 - now.saturating_sub(last)));
            return;
        }
        let key = match state["key"].as_str() {
            Some(k) => k.to_owned(),
            None => {
                let Ok(id) = (unsafe { windows::Win32::System::Com::CoCreateGuid() }) else { return };
                format!("{id:?}").to_ascii_lowercase()
            }
        };
        let body = payload(&g, &key, last).to_string();
        if store::save(&path, &json!({"key":key,"last":now})).is_ok() && generation == GENERATION.load(SeqCst) {
            let _ = web::submit_statistics(HOST.unwrap(), body.as_bytes());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_by_default() {
        let g = smooth_core::config::Config::parse("[general]\nupdates = true").general;
        assert!(!g.statistics && !g.performance_reports && !g.error_reports && !enabled(&g));
        assert_eq!(payload(&g, "sample", 0), json!({"key":"sample","version":env!("CARGO_PKG_VERSION"),"taskbar":g.replace_taskbar,"widgets":g.desktop_widgets,"dialogs":g.file_dialogs}));
        assert!(!due(86400, 1) && due(86401, 1) && !due(1, 2));
    }
}
