//! Processor, memory, disks, network traffic. Read only while something shows them.
use crate::util::{image_path, query_process};
use smooth_core::basics::Targets;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

pub mod monitor;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
    /// How much of the time the drive it is on was at work, 0–1.
    pub busy: f32,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stats {
    /// 0–1.
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<Disk>,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub exe: String,
    pub cpu: f32,
    pub memory: u64,
}

#[derive(Default)]
pub struct Sampler {
    cpu: (u64, u64),
    net: Option<(u64, u64, Instant)>,
    /// Idle time and clock of each drive, by its number.
    drives: HashMap<u32, (i64, i64)>,
    /// `(creation_time, kernel + user)` per PID for `top()`.
    per_process: HashMap<u32, (u64, u64)>,
    process_total: u64,
    top_at: Option<Instant>,
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    // Kernel time includes idle time.
    (ft(i), ft(k) + ft(u))
}

pub fn available() -> Option<u64> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        GlobalMemoryStatusEx(&mut m).ok()?;
    }
    Some(m.ullAvailPhys)
}

impl Sampler {
    pub fn sample(&mut self, disks: bool, disk_activity: bool) -> Stats {
        self.sample_visible(disks, disk_activity, true)
    }

    pub fn sample_visible(&mut self, disks: bool, disk_activity: bool, network: bool) -> Stats {
        let (idle, total) = cpu_times();
        let (di, dt) = (idle.saturating_sub(self.cpu.0), total.saturating_sub(self.cpu.1));
        let first = self.cpu.1 == 0;
        self.cpu = (idle, total);
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut m);
        }
        let (down, up) = self.rates(network.then(traffic));
        let mut list = if disks { self::disks() } else { vec![] };
        if disk_activity && !list.is_empty() {
            self.activity(&mut list);
        } else {
            self.drives.clear();
        }
        Stats { cpu: if first || dt == 0 { 0.0 } else { 1.0 - di as f32 / dt as f32 }, mem_used: m.ullTotalPhys - m.ullAvailPhys, mem_total: m.ullTotalPhys, disks: list, down, up }
    }

    fn rates(&mut self, counters: Option<(u64, u64)>) -> (f64, f64) {
        let previous = self.net.take();
        let Some((rx, tx)) = counters else { return (0.0, 0.0) };
        let now = Instant::now();
        self.net = Some((rx, tx, now));
        let Some((r0, t0, at)) = previous else { return (0.0, 0.0) };
        let s = (now - at).as_secs_f64().max(0.001);
        (rx.saturating_sub(r0) as f64 / s, tx.saturating_sub(t0) as f64 / s)
    }

    /// Partitions of one drive share its activity, as in Task Manager.
    fn activity(&mut self, disks: &mut [Disk]) {
        let mut seen = std::collections::HashMap::new();
        for d in disks {
            let Some(n) = drive(d.letter) else { continue };
            let Some(now) = seen.get(&n).copied().or_else(|| drive_times(n)) else { continue };
            seen.insert(n, now);
            d.busy = self.drives.get(&n).map_or(0.0, |was| busy(*was, now));
        }
        self.drives = seen;
    }

    /// Drop cached per-process timings so reopening the widget starts fresh.
    pub fn clear_top(&mut self) {
        self.per_process.clear();
        self.process_total = 0;
        self.top_at = None;
    }

    /// The hungriest programs, processes of one program added together.
    pub fn top(&mut self, n: usize, by_memory: bool) -> Vec<Process> {
        let now = Instant::now();
        // A memory view needs neither process times nor a history of CPU deltas.
        if by_memory || self.top_at.is_some_and(|t| now.saturating_duration_since(t) > Duration::from_secs(5)) {
            self.clear_top();
        }
        let mut by_exe: HashMap<String, (f32, u64)> = HashMap::new();
        let mut seen = HashMap::with_capacity(self.per_process.len());
        let total = if by_memory { 0 } else { cpu_times().1 };
        let dt = total.saturating_sub(self.process_total).max(1);
        processes(None, |pid, p, exe| {
            let entry = by_exe.entry(exe).or_default();
            entry.1 += private_bytes(p).unwrap_or_default();
            if !by_memory {
                let (mut a, mut b, mut k, mut u) = Default::default();
                if unsafe { GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u) }.is_ok() {
                    let (created, used) = (ft(a), ft(k) + ft(u));
                    entry.0 += process_cpu(self.per_process.get(&pid).copied(), created, used, dt);
                    seen.insert(pid, (created, used));
                }
            }
        });
        self.per_process = seen;
        self.process_total = total;
        self.top_at = (!by_memory).then_some(now);
        let out = by_exe.into_iter().map(|(exe, (cpu, memory))| Process { exe, cpu, memory }).collect();
        leaders(out, n, by_memory)
    }
}

/// Partition once, then sort and keep only the handful of rows the widget shows.
fn leaders(mut out: Vec<Process>, n: usize, by_memory: bool) -> Vec<Process> {
    let compare = |a: &Process, b: &Process| {
        if by_memory {
            b.memory.cmp(&a.memory)
        } else {
            b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory))
        }
    };
    if out.len() > n {
        out.select_nth_unstable_by(n, compare);
        out.truncate(n);
        out.shrink_to_fit();
    }
    out.sort_unstable_by(compare);
    out
}

fn private_bytes(p: HANDLE) -> Option<u64> {
    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
    unsafe {
        GetProcessMemoryInfo(p, &mut c as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32).ok()?;
    }
    Some(c.PrivateUsage as u64)
}

/// Only the visible programs, including their processes without a window.
pub fn program_memory(targets: &Targets) -> Vec<Option<u64>> {
    let mut totals = targets.totals();
    processes(Some(targets), |_, p, exe| {
        if let Some(i) = targets.index(exe) {
            if let Some(bytes) = private_bytes(p) {
                *totals[i].get_or_insert(0) += bytes;
            }
        }
    });
    totals
}

fn processes(targets: Option<&Targets>, mut visit: impl FnMut(u32, HANDLE, String)) {
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let snapshot = Owned::new(snapshot);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(*snapshot, &mut e).is_ok();
        while more {
            let pid = e.th32ProcessID;
            if pid > 4 && targets.is_none_or(|t| t.may_match(&mut e.szExeFile)) {
                if let Some(p) = query_process(pid) {
                    if let Some(exe) = image_path(*p).filter(|s| !s.is_empty()) {
                        visit(pid, *p, exe);
                    }
                }
            }
            more = Process32NextW(*snapshot, &mut e).is_ok();
        }
    }
}

fn process_cpu(old: Option<(u64, u64)>, created: u64, used: u64, dt: u64) -> f32 {
    match old {
        // Ignore a reused PID so a new process does not inherit an old one's CPU delta.
        Some((old_created, old_used)) if old_created == created && dt > 0 => used.saturating_sub(old_used) as f32 / dt as f32,
        _ => 0.0,
    }
}

fn traffic() -> (u64, u64) {
    unsafe {
        // Only the interface that leads to the internet; virtual ones would count twice.
        let mut i = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut i) != 0 {
            return (0, 0);
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: i, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() {
            return (0, 0);
        }
        (row.InOctets, row.OutOctets)
    }
}

/// The part of the time between two readings of (idle time, clock) that was not idle.
fn busy(was: (i64, i64), now: (i64, i64)) -> f32 {
    let (idle, time) = (now.0 - was.0, now.1 - was.1);
    if time <= 0 {
        return 0.0;
    }
    (1.0 - idle as f64 / time as f64).clamp(0.0, 1.0) as f32
}
/// Ask a drive something that needs no rights and does not wake it up.
fn ask<T: Default>(path: &str, code: u32) -> Option<T> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let (mut out, mut n) = (T::default(), 0u32);
        let done = DeviceIoControl(h, code, None, 0, Some(&mut out as *mut T as _), size_of::<T>() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        done.ok().map(|_| out)
    }
}
/// The number of the drive a letter is on. A volume over several drives has none.
fn drive(letter: char) -> Option<u32> {
    ask::<STORAGE_DEVICE_NUMBER>(&format!(r"\\.\{letter}:"), IOCTL_STORAGE_GET_DEVICE_NUMBER).map(|d| d.DeviceNumber)
}
fn drive_times(n: u32) -> Option<(i64, i64)> {
    ask::<DISK_PERFORMANCE>(&format!(r"\\.\PhysicalDrive{n}"), IOCTL_DISK_PERFORMANCE).map(|p| (p.IdleTime, p.QueryTime))
}

/// The letters of the disks that are built in, or behave like it.
pub(crate) fn fixed() -> Vec<char> {
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u32).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char);
    letters.filter(|l| unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) == FIXED }).collect()
}
pub fn disks() -> Vec<Disk> {
    fixed()
        .into_iter()
        .filter_map(|letter| unsafe {
            let root = HSTRING::from(format!("{letter}:\\"));
            let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?;
            let mut b = [0u16; 64];
            let _ = GetVolumeInformationW(&root, Some(&mut b), None, None, None, None);
            (total > 0).then(|| Disk { letter, label: crate::util::text(&b), free, total, busy: 0.0 })
        })
        .collect()
}

/// One snapshot, without opening a monitor. CPU is in thousandths of one core since launch.
pub fn own_usage() -> Option<(u64, u64)> {
    use windows::Win32::System::{SystemInformation::GetSystemTimeAsFileTime, Threading::GetCurrentProcess};
    unsafe {
        let p = GetCurrentProcess();
        let (mut birth, mut end, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        GetProcessTimes(p, &mut birth, &mut end, &mut k, &mut u).ok()?;
        let elapsed = ft(GetSystemTimeAsFileTime()).checked_sub(ft(birth))?;
        Some(((ft(k) + ft(u)).saturating_mul(1000).checked_div(elapsed)?, private_bytes(p)? >> 20))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_program_sample_includes_processes_without_a_window() {
        use smooth_core::basics::Program;
        let exe = crate::util::process_path(std::process::id()).unwrap().to_lowercase();
        let rows = [Program { exe, name: String::new(), icon: String::new(), windows: vec![], checked: false, elevated: false, game: false, elsewhere: false }];
        let bytes = program_memory(&Targets::new(&rows));
        assert!(bytes[0].is_some_and(|n| n > 0));
    }

    #[test]
    fn only_the_requested_leaders_survive() {
        let list: Vec<_> = (0..100).map(|i| Process { exe: i.to_string(), memory: i, cpu: (i % 3) as f32 }).collect();
        let ranks = |n, memory| leaders(list.clone(), n, memory).into_iter().map(|p| p.memory).collect::<Vec<_>>();
        assert_eq!(ranks(3, true), [99, 98, 97]);
        assert_eq!(ranks(3, false), [98, 95, 92]);
        assert!(ranks(0, true).is_empty());
        assert_eq!(ranks(150, true).len(), 100);
    }
    #[test]
    fn activity_is_the_time_not_idle() {
        assert_eq!(busy((0, 0), (75, 100)), 0.25);
        assert_eq!(busy((50, 100), (50, 200)), 1.0);
        // The two clocks are not read at the very same moment.
        assert_eq!(busy((0, 0), (101, 100)), 0.0);
        assert_eq!(busy((10, 100), (10, 100)), 0.0);
        // After a drive was taken out and another has its number.
        assert_eq!(busy((500, 900), (1, 2)), 0.0);
    }
    #[test]
    fn process_cpu_ignores_reused_pids_and_clears_state() {
        assert_eq!(process_cpu(None, 10, 50, 100), 0.0);
        assert_eq!(process_cpu(Some((10, 20)), 10, 45, 100), 0.25);
        assert_eq!(process_cpu(Some((10, 20)), 99, 45, 100), 0.0);
        let mut s = Sampler { process_total: 123, top_at: Some(Instant::now()), ..Default::default() };
        s.per_process.insert(42, (10, 20));
        s.clear_top();
        assert!(s.per_process.is_empty());
        assert_eq!(s.process_total, 0);
        assert!(s.top_at.is_none());
    }
    #[test]
    fn network_rates_restart_after_hidden_samples() {
        let mut s = Sampler::default();
        assert_eq!(s.rates(Some((10, 20))), (0.0, 0.0));
        assert!(s.rates(Some((20, 40))).0 > 0.0);
        let hidden = s.sample_visible(false, false, false);
        assert_eq!((hidden.down, hidden.up), (0.0, 0.0));
        assert!(s.net.is_none());
        assert_eq!(s.rates(Some((900, 800))), (0.0, 0.0));
    }
    #[test]
    fn sample_skips_disks_and_clears_drive_history_when_unused() {
        let mut s = Sampler::default();
        s.drives.insert(0, (10, 20));
        let out = s.sample(false, false);
        assert!(out.disks.is_empty());
        assert!(s.drives.is_empty());
    }
}
