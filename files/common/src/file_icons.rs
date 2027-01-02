//! Quick access and toolbar artwork shared by the folder window and the Open / Save As picker.
use crate::t;
use std::{cell::Cell, path::PathBuf};
use windows_sys::{core::GUID, Win32::{System::Com::CoTaskMemFree, UI::Shell::*}};

pub const DOCUMENT: &str = "\u{E8A5}";
pub const HOME: &str = "\u{E80F}";
pub const DRIVE: &str = "\u{EDA2}";
pub const BACK: &str = "\u{E72B}";
pub const UP: &str = "\u{E74A}";
pub const NEW: &str = "\u{E710}";
pub const SEARCH: &str = "\u{E721}";
pub const FOLDER: &str = "\u{E838}";
pub const DOWN: &str = "\u{E70D}";

pub fn home_label() -> &'static str { t!("Главная", "Home", ar: "الرئيسية", ja: "ホーム", pt: "Início", zh: "主页", es: "Inicio", de: "Start", fr: "Accueil", tr: "Ana sayfa", tw: "首頁", ko: "홈", uk: "Головна", pl: "Strona główna") }

fn shortcuts() -> [(GUID, &'static str, &'static str); 6] {
    [
        (FOLDERID_Desktop, t!("Рабочий стол", "Desktop", ar: "سطح المكتب", ja: "デスクトップ", pt: "Área de Trabalho", zh: "桌面", es: "Escritorio", fr: "Bureau", tr: "Masaüstü", tw: "桌面", ko: "바탕 화면", uk: "Робочий стіл", de: "Desktop", pl: "Pulpit"), "\u{E7F4}"),
        (FOLDERID_Downloads, t!("Загрузки", "Downloads", ar: "التنزيلات", ja: "ダウンロード", pt: "Downloads", zh: "下载", es: "Descargas", fr: "Téléchargements", tr: "İndirilenler", tw: "下載", ko: "다운로드", uk: "Завантаження", de: "Downloads", pl: "Pobrane"), "\u{E896}"),
        (FOLDERID_Documents, t!("Документы", "Documents", ar: "المستندات", ja: "ドキュメント", pt: "Documentos", zh: "文档", es: "Documentos", de: "Dokumente", fr: "Documents", tr: "Belgeler", tw: "文件", ko: "문서", uk: "Документи", pl: "Dokumenty"), DOCUMENT),
        (FOLDERID_Pictures, t!("Изображения", "Pictures", ar: "الصور", ja: "ピクチャ", pt: "Imagens", zh: "图片", es: "Imágenes", de: "Bilder", fr: "Images", tr: "Resimler", tw: "圖片", ko: "사진", uk: "Зображення", pl: "Obrazy"), "\u{E91B}"),
        (FOLDERID_Music, t!("Музыка", "Music", ar: "الموسيقى", ja: "ミュージック", pt: "Música", zh: "音乐", es: "Música", de: "Musik", fr: "Musique", tr: "Müzik", tw: "音樂", ko: "음악", uk: "Музика", pl: "Muzyka"), "\u{E8D6}"),
        (FOLDERID_Videos, t!("Видео", "Videos", ar: "مقاطع الفيديو", ja: "ビデオ", pt: "Vídeos", zh: "视频", es: "Vídeos", fr: "Vidéos", tr: "Videolar", tw: "影片", ko: "동영상", uk: "Відео", de: "Videos", pl: "Wideo"), "\u{E714}"),
    ]
}

/// The picker uses KF_FLAG_DONT_VERIFY so that a redirected folder cannot delay opening the dialog.
pub fn known_folder(id: &GUID, flags: u32) -> Option<PathBuf> {
    unsafe {
        let mut path = std::ptr::null_mut();
        if SHGetKnownFolderPath(id, flags, std::ptr::null_mut(), &mut path) < 0 || path.is_null() { return None; }
        let mut n = 0;
        while *path.add(n) != 0 { n += 1; }
        let text = String::from_utf16(std::slice::from_raw_parts(path, n));
        CoTaskMemFree(path as _);
        text.ok().map(PathBuf::from)
    }
}

pub fn folders(flags: u32) -> impl Iterator<Item = (PathBuf, &'static str, &'static str)> {
    shortcuts().into_iter().filter_map(move |(id, name, glyph)| Some((known_folder(&id, flags)?, name, glyph)))
}

/// Match complete path components, including a drive root. Both arguments are in lower case.
pub fn is_inside(dir: &str, root: &str) -> bool {
    dir.strip_prefix(root).is_some_and(|rest| rest.is_empty() || root.ends_with('\\') || rest.starts_with('\\'))
}

fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

/// Files of these types carry their own icon.
pub fn own_icon_type(ext: &str) -> bool { matches!(ext, "exe" | "lnk" | "ico" | "url" | "scr") }

/// What the shell knows from the name alone: (the system's small image list, the icon's place in it).
fn by_name(name: &str, attr: u32) -> (isize, i32) {
    let mut fi: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let list = unsafe { SHGetFileInfoW(w(name).as_ptr(), attr, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES) };
    (list as isize, fi.iIcon)
}

/// The first question of a process makes Windows build its image lists, which takes about 10 ms. Whoever asks from another
/// thread in that time gets no list and icon -1 instead of an answer, and the details view kept that for good. So all
/// others wait here for the first one, once per process.
fn lists_built() {
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| { by_name("x", 0x10); });
}

/// The icon of a type of file, or of a plain folder: only the name is looked at.
pub fn general_icon(name: &str, dir: bool) -> i32 {
    lists_built();
    by_name(name, if dir { 0x10 } else { 0x80 }).1 // DIRECTORY / NORMAL
}

/// Programs, shortcuts and customised folders need their own picture. Run this on a worker.
pub fn item_icon(p: &std::path::Path, dir: bool) -> i32 {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // a folder customized by desktop.ini is marked read-only or system: only those need the disk (#629)
    let custom = dir && {
        let a = unsafe { windows_sys::Win32::Storage::FileSystem::GetFileAttributesW(w(&p.to_string_lossy()).as_ptr()) };
        a != u32::MAX && a & 0x5 != 0 // READONLY | SYSTEM
    };
    let path = p.to_string_lossy();
    if custom || (!dir && own_icon_type(&ext)) {
        lists_built();
        let mut fi: SHFILEINFOW = unsafe { std::mem::zeroed() };
        // it fails for what is not on the disk as a file (an entry of a ZIP): the general icon then
        if unsafe { SHGetFileInfoW(w(&path).as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON) } != 0 { return fi.iIcon; }
    }
    general_icon(&path, dir)
}

/// The system image list's small icons (the same list the file list draws from).
pub fn small_icons() -> isize {
    thread_local! { static IL: Cell<isize> = const { Cell::new(0) }; }
    if IL.get() == 0 {
        lists_built();
        // Ask for the image list of a generic folder without resolving a drive or its custom icon.
        IL.set(by_name("x", 0x10).0);
    }
    IL.get()
}

#[test]
fn generic_folder_returns_the_same_small_image_list_as_an_existing_folder() {
    let dir = std::env::temp_dir();
    let mut fi: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let list = unsafe { SHGetFileInfoW(w(&dir.to_string_lossy()).as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON) };
    assert_ne!(list, 0);
    assert_eq!(small_icons(), list as isize);
}
