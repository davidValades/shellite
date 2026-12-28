//! Only the separate task manager asks for a full process list.
use super::*;
use crate::{util, wins};
use smooth_core::basics::Window;
use smooth_core::monitor::{rates, Counters, Id, Row};

#[derive(Default)]
pub struct Monitor {
    system: Sampler,
    previous: HashMap<Id, Counters>,
    at: Option<Instant>,
    total: u64,
    names: HashMap<String, String>,
}

#[derive(Default)]
pub struct Sample {
    pub stats: Stats,
    pub disk: Option<f32>,
    pub rows: Vec<Row>,
    pub ready: bool,
    pub failed: bool,
    pub listed: bool,
}

impl Monitor {
    pub fn sample(&mut self, list: bool) -> Sample {
        let now = Instant::now();
        let elapsed = self.at.map_or(0., |at| now.duration_since(at).as_secs_f64());
        if elapsed >= 3. {
            self.system = Sampler::default();
        }
        let ready = self.system.cpu.1 != 0;
        let old = std::mem::take(&mut self.system.drives);
        let mut stats = self.system.sample(false, false);
        let mut disk: Option<f32> = None;
        // Don't read every volume's directory or name to measure drive activity.
        for letter in fixed() {
            let Some(number) = drive(letter) else { continue };
            if self.system.drives.contains_key(&number) {
                continue;
            }
            let Some(times) = drive_times(number) else { continue };
            self.system.drives.insert(number, times);
            if let Some(previous) = old.get(&number) {
                let value = busy(*previous, times);
                disk = Some(disk.unwrap_or_default().max(value));
                stats.disks.push(Disk { letter, busy: value, ..Disk::default() });
            }
        }
        let mut out = Sample { stats, disk, ready, listed: list, ..Sample::default() };
        if list {
            out.failed = self.list(elapsed, &mut out.rows).is_err();
        } else {
            self.previous.clear();
        }
        self.at = Some(now);
        self.total = self.system.cpu.1;
        out
    }

    fn list(&mut self, elapsed: f64, rows: &mut Vec<Row>) -> Result<()> {
        let mut windows = HashMap::<u32, Vec<isize>>::new();
        for w in wins::Lister::default().list() {
            if w.pid != std::process::id() {
                windows.entry(w.pid).or_default().push(w.hwnd);
            }
        }
        let mut next = HashMap::new();
        let ticks = self.system.cpu.1.saturating_sub(self.total);
        let mut names = HashMap::new();
        unsafe {
            let snapshot = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            Process32FirstW(*snapshot, &mut e)?;
            loop {
                let pid = e.th32ProcessID;
                let file = util::text(&e.szExeFile);
                let mut row = Row { id: Id { pid, started: 0 }, name: file, count: 1, ..Row::default() };
                if let Some(p) = util::query_process(pid) {
                    let (mut created, mut exit, mut kernel, mut user) = Default::default();
                    row.exe = image_path(*p).unwrap_or_default();
                    row.values[1] = private_bytes(*p).map(|v| v as f64);
                    if GetProcessTimes(*p, &mut created, &mut exit, &mut kernel, &mut user).is_ok() {
                        row.id.started = ft(created);
                        let mut io = IO_COUNTERS::default();
                        let io = GetProcessIoCounters(*p, &mut io).ok().map(|_| [io.ReadTransferCount, io.WriteTransferCount]);
                        let counters = Counters { used: ft(kernel) + ft(user), io };
                        let [cpu, read, write] = rates(counters, self.previous.get(&row.id).copied(), ticks, elapsed);
                        next.insert(row.id, counters);
                        row.values = [cpu, row.values[1], read, write];
                        if !row.exe.is_empty() {
                            if let Some(handles) = windows.remove(&pid) {
                                row.windows = handles.into_iter().map(|hwnd| Window { hwnd, pid, started: row.id.started }).collect();
                                row.name = names.entry(row.exe.clone()).or_insert_with(|| self.names.remove(&row.exe).unwrap_or_else(|| wins::describe(&row.exe))).clone();
                            }
                        }
                    }
                }
                rows.push(row);
                if Process32NextW(*snapshot, &mut e).is_err() {
                    break;
                }
            }
        }
        self.names = names;
        self.previous = next;
        Ok(())
    }
}

pub fn windows_dir() -> String {
    let mut path = [0u16; 260];
    let len = unsafe { GetWindowsDirectoryW(Some(&mut path)) } as usize;
    path.get(..len).map(String::from_utf16_lossy).unwrap_or_default()
}

/// Reopen and verify the selected instance on the very handle used for termination.
/// Never force-close by executable name or by a PID taken from a refreshed list.
pub fn end(row: &Row) -> bool {
    let pid = row.id.pid;
    if !row.can_end(&windows_dir()) || pid == std::process::id() || wins::is_shell(pid) {
        return false;
    }
    unsafe {
        let Ok(raw) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, pid) else { return false };
        let p = Owned::new(raw);
        let (mut created, mut exit, mut kernel, mut user) = Default::default();
        let mut critical = BOOL::default();
        GetProcessTimes(*p, &mut created, &mut exit, &mut kernel, &mut user).is_ok()
            && ft(created) == row.id.started
            && image_path(*p).as_ref() == Some(&row.exe)
            && !wins::token_elevated(*p)
            && IsProcessCritical(*p, &mut critical).is_ok()
            && !critical.as_bool()
            && TerminateProcess(*p, 1).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_current_pid_and_leave_no_process_cache_in_charts() {
        let mut m = Monitor::default();
        let first = m.sample(true);
        assert!(!first.failed);
        let me = first.rows.iter().find(|r| r.id.pid == std::process::id()).unwrap();
        assert_ne!(me.id.started, 0);
        assert!(me.values[1].is_some_and(|bytes| bytes > 0.));
        assert_eq!(me.values[0], None);
        assert!(!end(me));
        std::thread::sleep(Duration::from_millis(25));
        let next = m.sample(true);
        assert!(next.rows.iter().find(|r| r.id == me.id).unwrap().values[0].is_some());
        assert!(m.sample(false).rows.is_empty());
        assert!(m.previous.is_empty());
    }
}
