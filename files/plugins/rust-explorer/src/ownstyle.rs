//! rust-explorer: the file manager's own theme (#1426), "Theme" in the View menu. As the bar unless chosen otherwise.

use super::*;
use winrust_common::style::{self, ALL, OwnStyle};

/// Menu ids: `FIRST` as the bar, then as Windows' apps, then the styles.
pub(super) const FIRST: usize = 250;
pub(super) const LAST: usize = FIRST + 1 + ALL.len();

/// The choice, for every window of this user; no file = as the bar.
fn file() -> PathBuf { icons_marker().with_file_name("folder-style.txt") }
fn saved() -> OwnStyle { OwnStyle::parse(&fs::read_to_string(file()).unwrap_or_default()) }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct IconMotion { pub calm: bool, pub enter: u64, pub leave: u64 }
const NORMAL: IconMotion = IconMotion { calm: false, enter: 460, leave: 300 };

fn folder_icons(dir: Option<&Path>) -> Option<IconMotion> {
    let data = dir.and_then(|d| fs::read_to_string(d.join("folder-icons.txt")).ok()).unwrap_or_default();
    if data.trim() == "off" { return None; }
    let mut fields = data.split_whitespace();
    let calm = match fields.next() { Some("calm") => true, Some("normal") => false, _ => return Some(NORMAL) };
    let ms = |s: Option<&str>| s.and_then(|s| s.parse().ok()).filter(|v| (200..=700).contains(v));
    match (ms(fields.next()), ms(fields.next()), fields.next()) {
        (Some(enter), Some(leave), None) => Some(IconMotion { calm, enter, leave }),
        _ => Some(NORMAL),
    }
}

// Icon movement follows Shellite even with an independent theme. Never read a file while painting.
thread_local! {
    static ICONS: std::cell::Cell<Option<IconMotion>> = const { std::cell::Cell::new(Some(NORMAL)) };
    static FACE: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

pub(super) fn reload_icons(dir: Option<&Path>) { ICONS.set(folder_icons(dir)); }
pub(crate) fn icon_motion() -> Option<IconMotion> { ICONS.get() }
pub(crate) fn ui_face() -> &'static str { FACE.get().unwrap_or_else(style::ui_face) }

pub(super) fn font_changed(m: u32) -> bool {
    static MSG: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    m != 0 && m == *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w("ShelliteFolderFontChanged").as_ptr()) })
}

fn folder_face(choice: OwnStyle, dir: &Path) -> Option<&'static str> {
    if choice != OwnStyle::Bar { return None; }
    let file = fs::File::open(dir.join("folder-font.txt")).ok()?;
    let mut name = String::new();
    use std::io::Read;
    file.take(128).read_to_string(&mut name).ok()?;
    style::shared_face(&name)
}

/// The language chosen in Shellite; none while it goes with Windows, which this program can do by itself.
fn folder_language(dir: &Path) -> Option<winrust_common::Lang> {
    let code = fs::read_to_string(dir.join("folder-language.txt")).ok()?;
    (!code.trim().is_empty()).then(|| winrust_common::Lang::parse(&code))
}

/// True: the texts are in another language now.
pub(super) fn load() -> bool {
    let choice = saved();
    style::set_own_style(choice);
    let dir = env::var_os("SMOOTH_HOME").map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Shellite")));
    let other = winrust_common::follow(dir.as_deref().and_then(folder_language));
    let look = dir.as_deref().filter(|_| choice == OwnStyle::Bar).and_then(|d| fs::read_to_string(d.join("folder-look.txt")).ok());
    style::follow_look(look.as_deref());
    reload_icons(dir.as_deref());
    FACE.set(dir.and_then(|d| folder_face(choice, &d)));
    other
}

fn choice(id: usize) -> OwnStyle {
    match id.checked_sub(FIRST) {
        Some(1) => OwnStyle::Windows,
        Some(i @ 2..) => ALL.get(i - 2).map_or(OwnStyle::Bar, |&s| OwnStyle::Fixed(s)),
        _ => OwnStyle::Bar,
    }
}

/// Adds the "Theme" submenu to menu `m`, the choice in use ticked.
pub(super) unsafe fn append(m: HMENU) {
    let now = saved();
    unsafe {
        let sub = CreatePopupMenu();
        for id in FIRST..=LAST {
            let label = match choice(id) {
                OwnStyle::Bar => t!("Как у панели", "Same as the bar", ar: "مثل الشريط", ja: "バーと同じ", pt: "Igual à barra", zh: "与任务栏相同", es: "Igual que la barra", de: "Wie die Leiste", fr: "Comme la barre", tr: "Çubukla aynı", tw: "與工作列相同", ko: "작업 표시줄과 동일", uk: "Як у панелі", pl: "Taki sam jak pasek"),
                OwnStyle::Windows => t!("Как у приложений Windows (светлая или тёмная)", "Like Windows apps (light or dark)", ar: "مثل تطبيقات Windows (فاتح أو داكن)", ja: "Windows のアプリ モードに合わせる (ライト / ダーク)", pt: "Como os aplicativos do Windows (claro ou escuro)", zh: "跟随 Windows 应用模式（浅色或深色）", es: "Como las aplicaciones de Windows (claro u oscuro)", de: "Wie Windows-Apps (hell oder dunkel)", fr: "Comme les applications Windows (clair ou sombre)", tr: "Windows uygulamaları gibi (açık veya koyu)", tw: "跟隨 Windows 應用程式模式（淺色或深色）", ko: "Windows 앱 모드에 맞춤(밝게 또는 어둡게)", uk: "Як у програм Windows (світла або темна)", pl: "Jak aplikacje Windows (jasny lub ciemny)"),
                OwnStyle::Fixed(s) => s.title(),
            };
            if id == FIRST + 2 { menu::sep(sub); }
            menu::item(sub, id, "", label, choice(id) == now);
        }
        menu::submenu(m, "\u{E790}", t!("Тема", "Theme", ar: "السمة", ja: "テーマ", pt: "Tema", zh: "主题", es: "Tema", de: "Design", fr: "Thème", tr: "Tema", tw: "佈景主題", ko: "테마", uk: "Тема", pl: "Motyw"), sub);
    }
}

/// The theme picked as menu id `id`: saved, then every window takes it on the broadcast.
pub(super) fn pick(h: HWND, id: usize) {
    let (f, own) = (file(), choice(id));
    if let Some(d) = f.parent() { let _ = fs::create_dir_all(d); }
    match fs::write(&f, own.name()) {
        Ok(()) => style::broadcast(),
        Err(e) => warn(h, &e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_follow_changes_without_a_restart() {
        let dir = env::temp_dir().join(format!("shellite-icons-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("folder-icons.txt");
        let read = || { reload_icons(Some(&dir)); icon_motion() };
        assert_eq!(read(), Some(NORMAL));
        fs::write(&file, "off").unwrap();
        assert_eq!(read(), None);
        fs::write(&file, "calm 240 200").unwrap();
        assert_eq!(read(), Some(IconMotion { calm: true, enter: 240, leave: 200 }));
        fs::write(&file, "normal 0 999").unwrap();
        assert_eq!(read(), Some(NORMAL));
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn shared_typeface_follows_the_bar_only_and_can_change() {
        let dir = env::temp_dir().join(format!("shellite-font-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("folder-font.txt");
        assert_eq!(folder_face(OwnStyle::Bar, &dir), None);
        for face in ["Segoe UI Variable Text", "Consolas"] {
            fs::write(&file, face).unwrap();
            assert_eq!(folder_face(OwnStyle::Bar, &dir), Some(face));
            assert_eq!(folder_face(OwnStyle::Windows, &dir), None);
            assert_eq!(folder_face(OwnStyle::Fixed(ALL[0]), &dir), None);
        }
        for invalid in ["", "@Vertical", "A\0B", "aa\nbb", &"x".repeat(32), &"🦀".repeat(16)] {
            fs::write(&file, invalid).unwrap();
            assert_eq!(folder_face(OwnStyle::Bar, &dir), None);
        }
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn the_language_is_that_of_the_settings_or_none() {
        let dir = env::temp_dir().join(format!("shellite-language-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(folder_language(&dir).is_none());
        for (text, wanted) in [("", None), ("es", Some("es")), ("pl\n", Some("pl"))] {
            fs::write(dir.join("folder-language.txt"), text).unwrap();
            assert_eq!(folder_language(&dir).map(|l| l as u8), wanted.map(|c| winrust_common::Lang::parse(c) as u8));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_choice_has_one_menu_id() {
        let all: Vec<OwnStyle> = (FIRST..=LAST).map(choice).collect();
        assert_eq!(all[..2], [OwnStyle::Bar, OwnStyle::Windows]);
        assert_eq!(all[2..], ALL.map(OwnStyle::Fixed));
        assert_eq!((choice(FIRST - 1), choice(LAST + 1)), (OwnStyle::Bar, OwnStyle::Bar));
    }
}
