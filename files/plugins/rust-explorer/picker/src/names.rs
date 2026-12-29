//! Folders that Windows calls by a name instead of a path.
use super::*;
use winrust_common::file_icons as art;
use windows_sys::{Win32::{Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives}, System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize}, UI::Shell::*}, core::{GUID, PWSTR}};

/// Where a dialog may begin with nothing but the name in its address. The ones of the user come first: some of the public ones
/// are called the same.
const NAMED: [GUID; 20] = [
    FOLDERID_Desktop, FOLDERID_Downloads, FOLDERID_Documents, FOLDERID_Pictures, FOLDERID_Music, FOLDERID_Videos, FOLDERID_Profile,
    FOLDERID_SkyDrive, FOLDERID_Screenshots, FOLDERID_CameraRoll, FOLDERID_SavedPictures, FOLDERID_Playlists, FOLDERID_Contacts, FOLDERID_Links,
    FOLDERID_SavedGames, FOLDERID_Favorites, FOLDERID_PublicDocuments, FOLDERID_PublicDownloads, FOLDERID_PublicPictures, FOLDERID_Public,
];

unsafe fn taken(p: PWSTR) -> String {
    let mut n = 0;
    while *p.add(n) != 0 { n += 1; }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
    CoTaskMemFree(p as _);
    s
}

/// What Windows calls this folder, in its own language.
fn shown_name(id: &GUID) -> Option<String> {
    unsafe {
        let mut list = null_mut();
        if SHGetKnownFolderIDList(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut list) < 0 || list.is_null() { return None; }
        let mut name = null_mut();
        let ok = SHGetNameFromIDList(list, SIGDN_NORMALDISPLAY, &mut name) >= 0 && !name.is_null();
        CoTaskMemFree(list as _);
        ok.then(|| taken(name))
    }
}
/// Windows changes them only when somebody signs in, so asking once will do.
fn all() -> &'static [(String, GUID)] {
    static ALL: OnceLock<Vec<(String, GUID)>> = OnceLock::new();
    ALL.get_or_init(|| unsafe {
        let begun = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let names = NAMED.iter().filter_map(|id| Some((shown_name(id)?, *id))).collect();
        if begun { CoUninitialize(); }
        names
    })
}
/// Asks for the names before the first dialog needs them.
pub(crate) fn learn() { all(); }

/// The folder with this name, if there is one. Never a path, also not one relative to something.
pub fn named_folder(label: &str) -> Option<PathBuf> {
    if label.is_empty() || label.contains(['\\', '/', ':']) { return None; }
    let same = |name: &str| name.to_lowercase() == label.to_lowercase();
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) && profile.file_name().is_some_and(|n| same(&n.to_string_lossy())) {
        return Some(profile);
    }
    all().iter().find(|(name, _)| same(name)).and_then(|(_, id)| known_folder(id))
}

pub(crate) fn known_folder(id: &GUID) -> Option<PathBuf> {
    art::known_folder(id, KF_FLAG_DONT_VERIFY as u32)
}

pub(crate) fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\"))
}

/// The left side: the folders of the user, then the drives of this computer. Not those of the network, which may be asleep.
pub(crate) fn places() -> Vec<(PathBuf, String, &'static str)> {
    let mut all = vec![(home(), art::home_label().into(), art::HOME)];
    all.extend(art::folders(KF_FLAG_DONT_VERIFY as u32).map(|(path, name, glyph)| (path, name.into(), glyph)));
    let drives = unsafe { GetLogicalDrives() };
    for c in (0..26).filter(|i| drives >> i & 1 != 0).map(|i| (b'A' + i as u8) as char) {
        let root = format!("{c}:\\");
        if matches!(unsafe { GetDriveTypeW(w(&root).as_ptr()) }, 2 | 3) { all.push((root.into(), format!("{c}:"), art::DRIVE)); }
    }
    all.truncate((PLACES - PLACE) as usize);
    all
}

/// As in the file manager, highlight the closest parent, e.g. Downloads inside a user's home.
pub(crate) fn active_place(places: &[(PathBuf, String, &'static str)], folder: &Path) -> Option<usize> {
    let path = folder.to_string_lossy().to_lowercase();
    places.iter().enumerate().filter(|(_, p)| art::is_inside(&path, &p.0.to_string_lossy().to_lowercase()))
        .max_by_key(|(_, p)| p.0.as_os_str().len()).map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever language Windows speaks here.
    #[test]
    fn the_folders_are_found_by_what_windows_calls_them() {
        for id in [FOLDERID_Downloads, FOLDERID_Documents, FOLDERID_Pictures] {
            let (name, path) = (all().iter().find(|n| n.1.data1 == id.data1).expect("a name").0.clone(), known_folder(&id).expect("a folder"));
            assert_eq!(named_folder(&name), Some(path.clone()), "{name}");
            assert_eq!(named_folder(&name.to_uppercase()), Some(path));
        }
        for none in ["", "..", r"Desktop\child", "D:foo", "no folder is called this"] { assert_eq!(named_folder(none), None); }
    }
    #[test]
    fn same_shortcuts_and_longest_parent_as_the_file_manager() {
        let items = places();
        assert_eq!(items[0].2, art::HOME);
        for (path, label, glyph) in art::folders(KF_FLAG_DONT_VERIFY as u32) {
            assert!(items.contains(&(path, label.into(), glyph)));
        }
        let nav = vec![(r"C:\Users\Name".into(), String::new(), art::HOME),
            (r"C:\Users\Name\Downloads".into(), String::new(), ""), (r"C:\".into(), String::new(), art::DRIVE)];
        assert_eq!(active_place(&nav, Path::new(r"c:\users\name\DOWNLOADS\pdf")), Some(1));
        assert_eq!(active_place(&nav, Path::new(r"C:\Users\Name\DownloadsOld")), Some(0));
        assert_eq!(active_place(&nav, Path::new(r"C:\Users\Other")), Some(2));
        assert_eq!(active_place(&nav, Path::new(r"D:\Users\Other")), None);
    }
    #[test]
    fn the_places_exist_and_have_names() {
        let all = places();
        assert!(all.len() > 2 && all.iter().all(|p| p.0.is_absolute() && !p.1.is_empty()));
    }
}
