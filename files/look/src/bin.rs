//! Would the recycle bin take this? Windows deletes for good what is larger than the bin of its drive, and what lies on a drive
//! without one. The shell can only ask about it in its own words, so it is found out before.
use std::{
    fs,
    path::{Component, Path, Prefix},
};
use windows::{
    Win32::{Storage::FileSystem::*, System::Registry::*, System::WindowsProgramming::DRIVE_FIXED},
    core::*,
};

const BINS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

/// `false`: it would be gone. `true` may be wrong in rare cases, so the shell has to go on warning (`FOF_WANTNUKEWARNING`).
pub fn takes(p: &Path) -> bool {
    let share = |c| matches!(c, Component::Prefix(p) if matches!(p.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)));
    if p.components().next().is_some_and(share) { return false; }
    let wide = HSTRING::from(p);
    let mut root = [0u16; 512];
    if unsafe { GetVolumePathNameW(&wide, &mut root) }.is_err() { return true; }
    let root = PCWSTR(root.as_ptr());
    if unsafe { GetDriveTypeW(root) } != DRIVE_FIXED || policy() { return false; }
    let mut name = [0u16; 64];
    if unsafe { GetVolumeNameForVolumeMountPointW(root, &mut name) }.is_err() { return true; }
    let name = String::from_utf16_lossy(&name);
    // \\?\Volume{…}\
    let Some(id) = name.find('{').zip(name.find('}')).map(|(a, b)| &name[a..=b]) else { return true };
    let of = |value: &str| number(HKEY_CURRENT_USER, &format!(r"{BINS}\{id}"), value);
    if of("NukeOnDelete") == Some(1) { return false; }
    // Without a number the bin has never been used, and nobody has made it small.
    let Some(room) = of("MaxCapacity").map(|mb| u64::from(mb) << 20) else { return true };
    let Ok(m) = fs::symlink_metadata(p) else { return true };
    if !m.is_dir() { return m.len() <= room; }
    let (mut all, mut free) = (0, 0);
    let used = unsafe { GetDiskFreeSpaceExW(root, None, Some(&mut all), Some(&mut free)) }.map_or(u64::MAX, |()| all.saturating_sub(free));
    // Counting everything in a folder takes time, and most drives hold less than their bin or the folder far less.
    used <= room || fits(p, &mut { room })
}
/// All of it, without following links.
fn fits(dir: &Path, room: &mut u64) -> bool {
    let Ok(list) = fs::read_dir(dir) else { return true };
    list.flatten().all(|e| match e.metadata() {
        Ok(m) if m.is_symlink() => true,
        Ok(m) if m.is_dir() => fits(&e.path(), room),
        Ok(m) => match room.checked_sub(m.len()) {
            Some(left) => { *room = left; true }
            None => false,
        },
        Err(_) => true,
    })
}
fn policy() -> bool {
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].iter().any(|k| number(*k, POLICY, "NoRecycleFiles") == Some(1))
}
fn number(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let (mut n, mut size) = (0u32, 4u32);
    unsafe { RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_DWORD, None, Some((&raw mut n).cast()), Some(&mut size)) }.ok().ok()?;
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_counts_with_all_that_is_in_it() {
        let d = std::env::temp_dir().join(format!("shellite-bin-{}", std::process::id()));
        fs::create_dir_all(d.join("in")).unwrap();
        fs::write(d.join("a"), [0; 600]).unwrap();
        fs::write(d.join("in").join("b"), [0; 500]).unwrap();
        assert!(fits(&d, &mut 1100) && !fits(&d, &mut 1099));
        fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_share_has_no_bin() {
        assert!(!takes(Path::new(r"\\localhost\nowhere\a.txt")));
    }
}
