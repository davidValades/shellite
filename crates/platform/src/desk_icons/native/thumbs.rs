//! Small pictures of what is in a file, like Windows shows them. The worker makes them after the icons are there, a few at a time.
use crate::image::{self, Pixels};
use crate::util;
use std::collections::BTreeMap;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Shell::*;

/// Whoever adds icons meanwhile waits no longer than this, and the last picture.
const TURN: Duration = Duration::from_millis(400);
/// WTS_E_EXTRACTIONPENDING: Windows makes it, and tells when it is there.
const LATER: HRESULT = HRESULT(0x8004_B205_u32 as i32);

/// What a picture was made of. Another one is made once this is different.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    time: Option<SystemTime>,
    size: u64,
    /// The content is only in the cloud. To read it would be to fetch it.
    away: bool,
    px: i32,
}
fn stamp(file: &Path, px: i32) -> Option<Stamp> {
    const AWAY: u32 = 0x1000 | 0x4_0000 | 0x40_0000; // OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS
    let m = file.symlink_metadata().ok().filter(|m| m.is_file())?;
    Some(Stamp { time: m.modified().ok(), size: m.len(), away: m.file_attributes() & AWAY != 0, px })
}

#[derive(Default)]
pub(super) struct Thumbs {
    made: BTreeMap<String, (Stamp, Option<Arc<Pixels>>)>,
    missing: Vec<(String, Stamp)>,
    /// Whether anybody makes pictures of files with this end.
    kinds: BTreeMap<String, bool>,
    off: bool,
}
impl Thumbs {
    /// The icons are read again.
    pub fn begin(&mut self) {
        // Windows Server shows no pictures unless told to, and the tests are to see them there as well.
        self.off = unwanted() && !cfg!(test);
        self.missing.clear();
        self.kinds.clear();
    }
    /// The picture of this one if it is known. If not, it is made later.
    pub fn of(&mut self, key: &str, px: i32) -> Option<Arc<Pixels>> {
        let file = Path::new(key);
        let end = file.extension()?.to_string_lossy().to_lowercase();
        if self.off || !*self.kinds.entry(end).or_insert_with_key(|e| has_maker(e)) {
            return None;
        }
        let now = stamp(file, px)?;
        match self.made.get(key) {
            Some((then, picture)) if *then == now => return picture.clone(),
            _ => self.missing.push((key.into(), now)),
        }
        // Until the new one is there, the old one is better than none. Not in another size.
        self.made.get(key).filter(|(then, _)| then.px == px).and_then(|m| m.1.clone())
    }
    pub fn end(&mut self, there: impl Fn(&str) -> bool) {
        self.made.retain(|key, _| there(key));
    }
    /// Make those that are missing, for a short while. `true`: there is something new to show or more to make.
    pub fn make(&mut self, stop: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        let mut new = false;
        while let Some((key, stamp)) = self.missing.pop() {
            match unsafe { picture(&key, stamp.px, stamp.away) } {
                Err(e) if e.code() == LATER => {}
                r => {
                    let r = r.ok().flatten().map(Arc::new);
                    new |= r.is_some() || self.made.get(&key).is_some_and(|m| m.1.is_some());
                    self.made.insert(key, (stamp, r));
                }
            }
            if stop() || (start.elapsed() > TURN && !self.missing.is_empty()) {
                return true;
            }
        }
        new
    }
    pub fn any(&self) -> bool {
        !self.made.is_empty()
    }
    /// Somebody has written to a file that there is a picture of.
    pub fn stale(&self) -> bool {
        self.made.iter().any(|(key, (then, _))| stamp(Path::new(key), then.px).is_some_and(|now| now != *then))
    }
}

/// The user wants icons only, or whoever looks after this computer does.
pub(super) fn unwanted() -> bool {
    const USER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    util::reg_u32(HKEY_CURRENT_USER, USER, "IconsOnly") == Some(1) || [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].iter().any(|k| util::reg_u32(*k, POLICY, "DisableThumbnails") == Some(1))
}
/// Windows knows that from the end of the name, without a look at the file. Shortcuts keep the icon of what they lead to.
fn has_maker(end: &str) -> bool {
    !["lnk", "url", "exe"].contains(&end)
        && [w!("{E357FCCD-A995-4576-B01F-234630154E96}"), w!("{BB2E617C-0920-11D1-9A0B-00C04FC2D6C1}")].into_iter().any(|kind| {
            let mut n = 0;
            unsafe { AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_SHELLEXTENSION, &HSTRING::from(format!(".{end}")), kind, None, &mut n) }.is_ok() && n > 1
        })
}

pub(super) unsafe fn picture(key: &str, px: i32, away: bool) -> Result<Option<Pixels>> {
    unsafe {
        let maker: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(key), None)?;
        let how = SIIGBF_THUMBNAILONLY | if away { SIIGBF_INCACHEONLY } else { SIIGBF(0) };
        let bitmap = Owned::new(maker.GetImage(SIZE { cx: px, cy: px }, how)?);
        Ok(image::from_hbitmap(*bitmap).and_then(|p| framed(p, px as u32)))
    }
}
/// In the middle of a square, with nothing around it.
fn framed(mut p: Pixels, px: u32) -> Option<Pixels> {
    if p.w == 0 || p.h == 0 || p.w > px || p.h > px {
        return None;
    }
    // Most pictures say nothing about what shows through.
    if p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 0) {
        p.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q[3] = 255);
    }
    let (left, top) = ((px - p.w) / 2, (px - p.h) / 2);
    let mut bgra = vec![0; (px * px * 4) as usize];
    for (y, line) in p.bgra.chunks_exact((p.w * 4) as usize).enumerate() {
        let at = ((top + y as u32) * px + left) as usize * 4;
        bgra[at..at + line.len()].copy_from_slice(line);
    }
    Some(Pixels { w: px, h: px, bgra })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_picture_stands_in_the_middle() {
        let p = framed(Pixels { w: 4, h: 2, bgra: [[1, 2, 3, 0]; 8].concat() }, 4).unwrap();
        let rows: Vec<_> = p.bgra.as_chunks::<16>().0.iter().map(|r| r[3]).collect();
        assert_eq!((p.w, p.h, rows), (4, 4, vec![0, 255, 255, 0]));
        assert!(framed(Pixels { w: 5, h: 2, bgra: vec![0; 40] }, 4).is_none());
    }
    #[test]
    fn only_some_kinds_have_pictures() {
        assert!(has_maker("png") && has_maker("jpg"));
        assert!(!has_maker("lnk") && !has_maker("exe") && !has_maker("no-such-kind"));
    }
}
