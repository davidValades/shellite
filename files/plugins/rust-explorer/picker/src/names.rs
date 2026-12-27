//! Folders that Windows calls by a name instead of a path.
use super::*;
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
    unsafe {
        let mut path = null_mut();
        if SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut path) < 0 || path.is_null() { return None; }
        Some(PathBuf::from(taken(path)))
    }
}

pub(crate) fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\"))
}

/// The left side: the folders of the user, then the drives of this computer. Not those of the network, which may be asleep.
pub(crate) fn places() -> Vec<(PathBuf, String, &'static str)> {
    let mut all: Vec<(PathBuf, String, &'static str)> = vec![(home(), t!("Главная", "Home", ar: "الرئيسية", ja: "ホーム", pt: "Início", zh: "主页", es: "Inicio", fr: "Accueil", tw: "首頁", uk: "Головна", de: "Start", pl: "Strona główna").into(), "\u{E80F}")];
    let names = [
        (FOLDERID_Desktop, t!("Рабочий стол", "Desktop", ar: "سطح المكتب", ja: "デスクトップ", pt: "Área de trabalho", zh: "桌面", es: "Escritorio", fr: "Bureau", tw: "桌面", uk: "Робочий стіл", de: "Desktop", pl: "Pulpit"), "\u{E7F4}"),
        (FOLDERID_Downloads, t!("Загрузки", "Downloads", ar: "التنزيلات", ja: "ダウンロード", pt: "Downloads", zh: "下载", es: "Descargas", fr: "Téléchargements", tw: "下載", uk: "Завантаження", de: "Downloads", pl: "Pobrane"), "\u{E896}"),
        (FOLDERID_Documents, t!("Документы", "Documents", ar: "المستندات", ja: "ドキュメント", pt: "Documentos", zh: "文档", es: "Documentos", fr: "Documents", tw: "文件", uk: "Документи", de: "Dokumente", pl: "Dokumenty"), "\u{E8A5}"),
        (FOLDERID_Pictures, t!("Изображения", "Pictures", ar: "الصور", ja: "画像", pt: "Imagens", zh: "图片", es: "Imágenes", fr: "Images", tw: "圖片", uk: "Зображення", de: "Bilder", pl: "Obrazy"), "\u{E8B9}"),
        (FOLDERID_Music, t!("Музыка", "Music", ar: "الموسيقى", ja: "ミュージック", pt: "Música", zh: "音乐", es: "Música", de: "Musik", fr: "Musique", tr: "Müzik", tw: "音樂", ko: "음악", uk: "Музика", pl: "Muzyka"), "\u{E8D6}"),
        (FOLDERID_Videos, t!("Видео", "Videos", ar: "مقاطع الفيديو", ja: "ビデオ", pt: "Vídeos", zh: "视频", es: "Vídeos", fr: "Vidéos", tr: "Videolar", tw: "影片", ko: "동영상", uk: "Відео", de: "Videos", pl: "Wideo"), "\u{E714}"),
    ];
    all.extend(names.into_iter().filter_map(|(id, name, glyph)| Some((known_folder(&id)?, name.into(), glyph))));
    let drives = unsafe { GetLogicalDrives() };
    for c in (0..26).filter(|i| drives >> i & 1 != 0).map(|i| (b'A' + i as u8) as char) {
        let root = format!("{c}:\\");
        if matches!(unsafe { GetDriveTypeW(w(&root).as_ptr()) }, 2 | 3) { all.push((root.into(), format!("{c}:"), "\u{EDA2}")); }
    }
    all.truncate((PLACES - PLACE) as usize);
    all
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
    fn the_places_exist_and_have_names() {
        let all = places();
        assert!(all.len() > 2 && all.iter().all(|p| p.0.is_absolute() && !p.1.is_empty()));
    }
}
