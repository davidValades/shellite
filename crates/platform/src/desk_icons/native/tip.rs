//! What a file is, when the pointer rests on it. Nothing is read before that, and never by the thread of the list.
use super::*;
use smooth_core::i18n::tr;
use std::os::windows::fs::MetadataExt;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};

/// The file, and its name if that is cut off below the icon.
pub(super) struct Asked {
    key: String,
    name: Option<String>,
}
pub(super) struct Tip {
    key: String,
    text: String,
}

fn when(time: u64) -> Option<String> {
    let t = FILETIME { dwLowDateTime: time as u32, dwHighDateTime: (time >> 32) as u32 };
    let mut b = [0u16; 128];
    let n = unsafe { SHFormatDateTimeW(&t, None, &mut b) };
    // Marks for the direction of writing would be boxes in some fonts.
    (time != 0 && n > 0).then(|| util::text(&b).replace(['\u{200e}', '\u{200f}'], ""))
}
/// Its kind, its size and when it was last written. Does not open it, so nothing is fetched from a cloud.
fn about(path: &Path) -> Option<String> {
    let m = path.symlink_metadata().ok()?;
    let folder = m.is_dir();
    let mut info = SHFILEINFOW::default();
    let attributes = if folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    unsafe { SHGetFileInfoW(&HSTRING::from(path), attributes, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_USEFILEATTRIBUTES | SHGFI_TYPENAME) };
    let kind = Some(util::text(&info.szTypeName)).filter(|k| !k.is_empty());
    let size = (!folder).then(|| crate::desk_files::size(m.len()));
    let lines = [(tr("Item type"), kind), (tr("Size"), size), (tr("Date modified"), when(m.last_write_time()))];
    Some(lines.into_iter().filter_map(|(what, is)| Some(format!("{what}: {}", is?))).collect::<Vec<_>>().join("\n"))
}
/// The same choice as in Windows: whether files are described at all.
fn wanted() -> bool {
    util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "ShowInfoTip") != Some(0)
}
impl Asked {
    #[cfg(test)]
    pub(super) fn of(path: &Path) -> Asked {
        Asked { key: path.to_string_lossy().into(), name: None }
    }
    /// On the thread for files.
    pub(super) fn answer(self) -> Option<Tip> {
        let about = wanted().then(|| about(Path::new(&self.key))).flatten();
        let text = self.name.into_iter().chain(about).collect::<Vec<_>>().join("\n");
        (!text.is_empty()).then_some(Tip { key: self.key, text })
    }
}

/// The desktop is hardly ever the active window. Without this it would show nothing then.
pub(super) unsafe fn always(list: HWND) {
    unsafe {
        let tips = HWND(SendMessageW(list, LVM_GETTOOLTIPS, None, None).0 as _);
        if !tips.is_invalid() {
            SetWindowLongW(tips, GWL_STYLE, GetWindowLongW(tips, GWL_STYLE) | TTS_ALWAYSTIP as i32);
        }
    }
}
impl List {
    /// The pointer rests on an icon. The list gets nothing to show yet.
    pub(super) unsafe fn ask(&self, l: LPARAM) {
        unsafe {
            let t = &mut *(l.0 as *mut NMLVGETINFOTIPW);
            let entries = self.entries.borrow();
            let Some((key, e)) = entries.get(t.iItem as usize).filter(|(key, _)| !key.starts_with("::")) else { return };
            let name = (t.dwFlags != LVGIT_UNFOLDED).then(|| e.label.clone());
            if t.cchTextMax > 0 {
                t.pszText.0.write(0);
            }
            *self.work.asked.lock().unwrap() = Some(Asked { key: key.clone(), name });
            self.work.wake();
        }
    }
    /// Now it is known. The list only shows it if the pointer is still there.
    pub(super) fn tell(&self) {
        let Some(tip) = self.work.tip.lock().unwrap().take() else { return };
        let Some(n) = self.entries.borrow().iter().position(|(key, _)| *key == tip.key) else { return };
        let text = HSTRING::from(tip.text);
        let t = LVSETINFOTIP { cbSize: size_of::<LVSETINFOTIP>() as u32, pszText: PWSTR(text.as_ptr().cast_mut()), iItem: n as i32, ..Default::default() };
        self.send(LVM_SETINFOTIP, 0, &raw const t as isize);
    }
}
