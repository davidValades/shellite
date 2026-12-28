#![allow(unsafe_op_in_unsafe_fn)]
//! The three sections of the left pane — Quick access, Drives and Network: each heading folds its rows on a click.
//! The folded state lasts while the window is open (no file is written).
use super::*;
use super::nav_pins::NAV;
use std::cell::Cell;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section { Quick, Drives, Network }

thread_local! { static FOLDED: Cell<u8> = const { Cell::new(0) }; }

fn bit(s: Section) -> u8 { 1 << s as u8 }

/// Whether this window shows section `s` folded.
pub fn section_folded(s: Section) -> bool { FOLDED.get() & bit(s) != 0 }

/// Folds or unfolds section `s`; the caller lays the pane out again (`nav_refresh`).
pub fn set_section_folded(s: Section, folded: bool) {
    let b = bit(s);
    FOLDED.set(if folded { FOLDED.get() | b } else { FOLDED.get() & !b });
}

fn drives_label() -> &'static str { t!("Диски", "Drives", ar: "محركات الأقراص", ja: "ドライブ", pt: "Unidades", zh: "磁盘分区", cs: "Disky", es: "Unidades", de: "Laufwerke", fr: "Lecteurs", tr: "Sürücüler", tw: "磁碟分區", ko: "드라이브", uk: "Диски", pl: "Dyski") }
pub(crate) fn network_label() -> &'static str { t!("Сеть", "Network", ar: "الشبكة", ja: "ネットワーク", pt: "Rede", zh: "网络", cs: "Síť", es: "Red", de: "Netzwerk", fr: "Réseau", tr: "Ağ", tw: "網路", ko: "네트워크", uk: "Мережа", pl: "Sieć") }

fn head(sec: Section, title: &str) -> NavItem {
    NavItem { title: title.into(), path: PathBuf::new(), glyph: "", cap: None, sec: Some(sec) }
}

fn drive_item(d: &Drive) -> NavItem {
    NavItem {
        title: d.title.clone(), path: PathBuf::from(&d.root), glyph: if d.icon == SIID_DRIVENET { "\u{E8CE}" } else { "\u{EDA2}" },
        cap: d.cap, sec: None,
    }
}

/// Paints a section heading: hover/drop tint, the hairline above it (not above the first), its title and fold chevron.
pub(crate) unsafe fn paint_heading(dc: HDC, it: &NavItem, i: usize, y: i32, right: i32, hot: i32, pin_hot: bool, f_head: HFONT, f_glyph: HFONT) {
    let drop = pin_hot && i == 0; // the Quick access heading is the drop target for pinning
    let hud = hot == i as i32;
    if drop || hud { fill(dc, rc(sc(8), y, right, y + sc(compact::cur().nav_head)), pal().hover, sc(8)); }
    if i > 0 { fill(dc, rc(sc(16), y, right - sc(8), y + sc(1).max(1)), pal().line, 0); } // hairline above each section but the first
    let ink = if drop { pal().accent } else if hud { pal().text } else { pal().dim };
    SelectObject(dc, f_head);
    text(dc, &it.title, rc(sc(18), y + sc(6), right - sc(22), y + sc(compact::cur().nav_head)), ink, DT_LEFT);
    // a chevron at the right: a click on the heading folds or unfolds its section
    SelectObject(dc, f_glyph);
    let chevron = if it.sec.is_some_and(section_folded) { "\u{E76C}" } else { "\u{E70D}" };
    text(dc, chevron, rc(right - sc(22), y + sc(6), right - sc(2), y + sc(compact::cur().nav_head)), ink, DT_CENTER);
}

pub fn nav_init(h: HWND) {
    NAVWND.set(h as isize);
    NAVPINHOT.set(false);
    let home = PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default());
    let mut v = vec![head(Section::Quick, pins::heading())];
    let mut pin_count = 0;
    if !section_folded(Section::Quick) {
        v.push(NavItem { title: t!("Главная", "Home", ar: "الرئيسية", ja: "ホーム", pt: "Início", zh: "主页", es: "Inicio", de: "Start", fr: "Accueil", tr: "Ana sayfa", tw: "首頁", ko: "홈", uk: "Головна", pl: "Strona główna").into(), path: home, glyph: "\u{E80F}", cap: None, sec: None });
        v.push(NavItem { title: crate::repos::title().into(), path: REPOS.into(), glyph: REPO_GLYPH, cap: None, sec: None });
        let rows = pin_rows();
        pin_count = rows.len();
        v.extend(rows);
        if let Some(p) = onedrive().filter(|_| !onedrive_hidden()) {
            v.push(NavItem { title: "OneDrive".into(), path: p, glyph: ONEDRIVE_GLYPH, cap: None, sec: None });
        }
        if recent_allowed() { v.push(NavItem { title: recent_label().into(), path: RECENT.into(), glyph: "\u{E823}", cap: None, sec: None }); }
        let favorites = labels::folders();
        if !favorites.is_empty() {
            let folded = labels::folded();
            v.push(NavItem { title: labels::favorites_label().into(), path: FAVORITES.into(), glyph: if folded { "\u{E76C}" } else { "\u{E70D}" }, cap: None, sec: None });
            if !folded { v.extend(favorites.into_iter().map(|p| NavItem { title: label(&p), path: p, glyph: FAVORITE_GLYPH, cap: None, sec: None })); }
        }
        v.push(NavItem { title: t!("Корзина", "Recycle Bin", ar: "سلة المحذوفات", ja: "ごみ箱", pt: "Lixeira", zh: "回收站", es: "Papelera de reciclaje", de: "Papierkorb", fr: "Corbeille", tr: "Geri Dönüşüm Kutusu", tw: "資源回收筒", ko: "휴지통", uk: "Кошик", pl: "Kosz").into(), path: PathBuf::from(crate::BIN), glyph: "\u{E74D}", cap: None, sec: None });
        v.push(NavItem { title: pc_label().into(), path: THIS_PC.into(), glyph: "\u{E7F4}", cap: None, sec: None });
    }
    let drives = drive_inventory();
    v.push(head(Section::Drives, drives_label()));
    if !section_folded(Section::Drives) {
        v.extend(drives.iter().filter(|d| d.icon != SIID_DRIVENET).map(drive_item));
    }
    v.push(head(Section::Network, network_label()));
    if !section_folded(Section::Network) {
        v.push(NavItem { title: t!("Компьютеры в сети", "Network computers", ar: "أجهزة الشبكة", ja: "ネットワークのコンピューター", pt: "Computadores da rede", zh: "网络计算机", cs: "Počítače v síti", es: "Equipos de la red", de: "Netzwerkcomputer", fr: "Ordinateurs du réseau", tr: "Ağdaki bilgisayarlar", tw: "網路電腦", ko: "네트워크 컴퓨터", uk: "Комп'ютери в мережі", pl: "Komputery w sieci").into(), path: crate::NETWORK.into(), glyph: "\u{E968}", cap: None, sec: None });
        v.extend(drives.iter().filter(|d| d.icon == SIID_DRIVENET).map(drive_item));
        for d in wsl_distros() {
            v.push(NavItem { path: PathBuf::from(format!(r"\\wsl.localhost\{d}\")), title: d, glyph: "\u{E756}", cap: None, sec: None });
        }
        if HAS_PORTABLE.get() { v.push(portable_row()); }
        scan_portable(h);
        v.push(NavItem { title: t!("Подключить сетевой диск…", "Map network drive…", ar: "تعيين محرك أقراص الشبكة…", ja: "ネットワーク ドライブの割り当て…", pt: "Mapear unidade de rede…", zh: "映射网络驱动器…", es: "Conectar a unidad de red…", fr: "Connecter un lecteur réseau…", ko: "네트워크 드라이브 연결…", tw: "連線網路磁碟機…", uk: "Підключити мережевий диск…", de: "Netzlaufwerk verbinden…", pl: "Mapuj dysk sieciowy…").into(), path: PathBuf::from(MAPDRIVE), glyph: "\u{E710}", cap: None, sec: None });
    }
    set_drives(drives);
    nav_icons::ask_again();
    PIN_COUNT.set(pin_count);
    NAV.with_borrow_mut(|n| *n = v);
}

fn portable_row() -> NavItem {
    NavItem { title: crate::sh::PORTABLE.into(), path: PathBuf::from(crate::sh::PORTABLE), glyph: "\u{E8EA}", cap: None, sec: None }
}

// Keep the previous answer during refresh. Several device notifications during one
// scan need only one more pass, and an obsolete answer must not move any rows.
thread_local! {
    static HAS_PORTABLE: Cell<bool> = const { Cell::new(false) };
    static SCANNING: Cell<bool> = const { Cell::new(false) };
    static RESCAN: Cell<bool> = const { Cell::new(false) };
}

fn scan_portable(h: HWND) {
    if SCANNING.replace(true) { RESCAN.set(true); return; }
    let pane = h as isize;
    if std::thread::Builder::new().spawn(move || {
        let found = crate::sh::has_portable_devices();
        unsafe { PostMessageW(pane as HWND, crate::wm::WM_PORTABLE_READY, found as usize, 0); }
    }).is_err() { SCANNING.set(false); }
}

pub(super) fn portable_ready(h: HWND, found: bool) {
    if !SCANNING.replace(false) { return; }
    let again = RESCAN.replace(false);
    if section_folded(Section::Network) { return; }
    if again { return scan_portable(h); }
    if HAS_PORTABLE.replace(found) == found { return; }
    cancel_nav_drag();
    NAVHOT.set(-1);
    NAV.with_borrow_mut(|rows| {
        if found {
            if let Some(i) = rows.iter().position(|r| r.path.as_os_str() == MAPDRIVE) { rows.insert(i, portable_row()); }
        } else {
            rows.retain(|r| r.path.as_os_str() != crate::sh::PORTABLE);
        }
    });
    nav_dirty();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_result_only_updates_an_expanded_network_section() {
        let mut map = portable_row();
        map.path = MAPDRIVE.into();
        NAV.set(vec![map]);
        let h = ptr::null_mut();
        SCANNING.set(true);
        set_section_folded(Section::Network, true);
        portable_ready(h, true);
        assert!(!SCANNING.get() && !HAS_PORTABLE.get());
        set_section_folded(Section::Network, false);
        for _ in 0..2 {
            SCANNING.set(true);
            portable_ready(h, true);
            NAV.with_borrow(|rows| {
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].path.as_os_str(), crate::sh::PORTABLE);
                assert_eq!(rows[1].path.as_os_str(), MAPDRIVE);
            });
        }
        SCANNING.set(true);
        portable_ready(h, false);
        NAV.with_borrow(|rows| assert_eq!(rows.len(), 1));
        NAV.take();
    }

    #[test]
    fn device_notifications_coalesce_while_a_probe_is_running() {
        SCANNING.set(true);
        for _ in 0..10 { scan_portable(ptr::null_mut()); }
        assert!(SCANNING.get() && RESCAN.get());
        set_section_folded(Section::Network, true);
        portable_ready(ptr::null_mut(), true);
        assert!(!SCANNING.get() && !RESCAN.get());
        set_section_folded(Section::Network, false);
    }

    #[test]
    fn sections_fold_independently() {
        set_section_folded(Section::Drives, true);
        assert!(section_folded(Section::Drives));
        assert!(!section_folded(Section::Quick) && !section_folded(Section::Network));
        set_section_folded(Section::Quick, true);
        set_section_folded(Section::Drives, false);
        assert!(section_folded(Section::Quick) && !section_folded(Section::Drives) && !section_folded(Section::Network));
        set_section_folded(Section::Network, true);
        assert!(section_folded(Section::Quick) && section_folded(Section::Network));
        set_section_folded(Section::Quick, false);
        set_section_folded(Section::Network, false);
        assert!(!section_folded(Section::Quick) && !section_folded(Section::Drives) && !section_folded(Section::Network));
    }
}
