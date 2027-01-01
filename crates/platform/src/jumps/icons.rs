//! Pictures for the lines of a jump list. Slow; for a thread of its own.
use super::{store, thing, Jump};
use crate::image::{self, Pixels};
use std::path::Path;
use windows::core::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

/// `id`: the app whose list it is.
pub fn icon(j: &Jump, id: &str, px: i32) -> Option<Pixels> {
    let app = if j.app.is_empty() { id } else { &j.app };
    let given = store::picture(app, &j.icon.0).unwrap_or_else(|| crate::util::expand(&j.icon.0).unwrap_or_default());
    let own = (!given.is_empty() && !far(&given)).then(|| file(&given, j.icon.1, px)).flatten();
    let own = own.or_else(|| if j.app.is_empty() { thing(j).ok().filter(|_| !far(&j.path)).and_then(|t| crate::apps::drawn(&t.cast().ok()?, px)) } else { crate::apps::icon(&j.app, px) });
    // Without a task of its own a program gives the picture of what it starts.
    let own = own.or_else(|| (!j.args.is_empty() && !far(&j.path)).then(|| file(&j.path, 0, px)).flatten());
    own.or_else(|| kind(&j.path, j.folder)).map(image::trim)
}
/// On another computer, which may be switched off. Asking it would hold up all the others.
fn far(path: &str) -> bool {
    const REMOTE: u32 = 4;
    path.starts_with(r"\\") || path.get(..3).is_some_and(|root| root.ends_with(r":\") && unsafe { GetDriveTypeW(&HSTRING::from(root)) } == REMOTE)
}
fn file(path: &str, index: i32, px: i32) -> Option<Pixels> {
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ["png", "jpg", "jpeg", "gif", "bmp", "webp"].contains(&ext.as_str()) {
        return image::load(path, px as u32).ok();
    }
    let mut h = HICON::default();
    unsafe { SHDefExtractIconW(&HSTRING::from(path), index, 0, Some(&mut h), None, px as u32) }.ok().ok()?;
    taken(h)
}
/// The picture of all files with this ending, or of folders. Looks at no file.
fn kind(path: &str, folder: bool) -> Option<Pixels> {
    if path.is_empty() {
        return None;
    }
    let mut i = SHFILEINFOW::default();
    let what = if folder { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let name = Path::new(path).file_name().map(HSTRING::from).unwrap_or_default();
    unsafe { SHGetFileInfoW(&name, what, Some(&mut i), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES) };
    taken(i.hIcon)
}
fn taken(h: HICON) -> Option<Pixels> {
    if h.is_invalid() {
        return None;
    }
    let p = image::from_hicon(h);
    let _ = unsafe { DestroyIcon(h) };
    p
}
