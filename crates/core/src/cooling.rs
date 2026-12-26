//! Temperatures and the fan, as MiniMonitor shares them, and what is asked of it in return.
use serde::Deserialize;

/// Older than this, and whoever writes it is gone.
const FRESH_MS: i64 = 10_000;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Turbo {
    pub label: String,
    /// Why it is the way it is.
    pub note: String,
    pub enabled: bool,
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Cooling {
    /// When it was written, in milliseconds.
    pub at: i64,
    /// °C. What could not be read just now is missing; it is never made up.
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
    /// Turns a minute.
    pub fan: Option<f32>,
    pub turbo: Turbo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heat {
    Fine,
    Warm,
    Hot,
}

impl Cooling {
    /// `now` in milliseconds. A clock that was set back counts as old, too.
    pub fn read(text: &str, now: i64) -> Option<Cooling> {
        let c: Cooling = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        (now.saturating_sub(c.at).saturating_abs() <= FRESH_MS).then_some(c)
    }
    /// The limits are those of the warnings in MiniMonitor.
    pub fn cpu_heat(&self) -> Heat {
        heat(self.cpu, 90.0)
    }
    pub fn gpu_heat(&self) -> Heat {
        heat(self.gpu, 85.0)
    }
}

fn heat(t: Option<f32>, limit: f32) -> Heat {
    match t {
        Some(t) if t >= limit => Heat::Hot,
        Some(t) if t >= limit - 10.0 => Heat::Warm,
        _ => Heat::Fine,
    }
}

/// What to ask for. It says which of the two is meant, so a click that comes late cannot do the opposite.
pub fn request(start: bool, now: i64) -> String {
    format!(r#"{{"action":"{}","at":{now}}}"#, if start { "start" } else { "cancel" })
}

pub fn heat_text(t: Option<f32>) -> String {
    t.map_or("—".into(), |t| format!("{t:.0}°"))
}
pub fn turns(f: Option<f32>) -> String {
    f.map_or("—".into(), |f| format!("{f:.0}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    const TEXT: &str = r#"{"v":1,"at":100000,"cpu":62.4,"gpu":null,"fan":1850,"turbo":{"label":"Turbo · 5 min","note":"n","enabled":true,"active":false}}"#;

    #[test]
    fn reads_what_is_fresh() {
        let c = Cooling::read(TEXT, 101_000).unwrap();
        assert_eq!((heat_text(c.cpu), heat_text(c.gpu), turns(c.fan)), ("62°".into(), "—".into(), "1850".into()));
        assert!(c.turbo.enabled && !c.turbo.active);
        assert!(Cooling::read(TEXT, 110_001).is_none());
        assert!(Cooling::read(TEXT, 89_999).is_none());
        assert!(Cooling::read(TEXT, i64::MIN).is_none());
    }
    #[test]
    fn garbage_is_nothing() {
        for t in ["", "[]", "7", "{", r#"{"at":"x"}"#, r#"{"at":1000000,"cpu":"hot"}"#] {
            assert!(Cooling::read(t, 1_000_000).is_none(), "{t}");
        }
    }
    #[test]
    fn warns_where_minimonitor_does() {
        let c = |cpu, gpu| Cooling { cpu: Some(cpu), gpu: Some(gpu), ..Default::default() };
        assert_eq!((c(79.9, 74.9).cpu_heat(), c(79.9, 74.9).gpu_heat()), (Heat::Fine, Heat::Fine));
        assert_eq!((c(80.0, 75.0).cpu_heat(), c(80.0, 75.0).gpu_heat()), (Heat::Warm, Heat::Warm));
        assert_eq!((c(90.0, 85.0).cpu_heat(), c(90.0, 85.0).gpu_heat()), (Heat::Hot, Heat::Hot));
        assert_eq!(Cooling::default().cpu_heat(), Heat::Fine);
    }
    #[test]
    fn requests_say_what_they_mean() {
        assert_eq!(request(true, 5), r#"{"action":"start","at":5}"#);
        assert_eq!(request(false, 5), r#"{"action":"cancel","at":5}"#);
    }
}
