//! Best effort, only on recovery. Never include a path, command line or window title.
use crate::util;
use std::io::{self, Write};
use std::path::Path;

pub fn record(reason: &'static str, action: &'static str, exit: Option<u32>) {
    let code = exit.map_or_else(|| "-".into(), |c| format!("0x{c:08X}"));
    let line = format!("{} {reason} {action} {code}\n", util::now());
    let _ = append(&util::data_dir(), line.as_bytes());
}

fn append(dir: &Path, line: &[u8]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("recovery.log");
    if path.metadata().is_ok_and(|m| m.len() + line.len() as u64 > 65536) {
        std::fs::rename(&path, dir.join("recovery.previous.log"))?;
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_previous_full_log_and_the_current_one() {
        let dir = std::env::temp_dir().join(format!("shellite-recovery-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let log = dir.join("recovery.log");
        let previous = dir.join("recovery.previous.log");
        std::fs::write(&previous, "obsolete").unwrap();
        append(&dir, &[b'a'; 65536]).unwrap();
        append(&dir, b"one\n").unwrap();
        append(&dir, b"two\n").unwrap();
        assert_eq!(std::fs::metadata(previous).unwrap().len(), 65536);
        assert_eq!(std::fs::read(&log).unwrap(), b"one\ntwo\n");
        assert!(append(&log, b"blocked").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
