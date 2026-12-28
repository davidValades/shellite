//! Actions are bound to an immutable object ID, even if a refresh runs inside the popup.
use super::*;
use crate::menu;

struct Naming { edit: HWND, root: PathBuf, hash: String, tag: bool }
thread_local! {
    static NAMING: RefCell<Option<Naming>> = const { RefCell::new(None) };
    static BASE: RefCell<Option<(PathBuf, String)>> = const { RefCell::new(None) };
}

pub(super) fn label(tag: bool) -> &'static str {
    if tag { t!("Создать метку", "Create tag", es: "Crear etiqueta", cs: "Vytvořit značku", ja: "タグを作成", pt: "Criar etiqueta", zh: "创建标签", de: "Tag erstellen", fr: "Créer une étiquette", tr: "Etiket oluştur", tw: "建立標籤", ko: "태그 만들기", uk: "Створити тег", ar: "إنشاء وسم", pl: "Utwórz tag") }
    else { t!("Создать ветку", "Create branch", es: "Crear rama", cs: "Vytvořit větev", ja: "ブランチを作成", pt: "Criar ramo", zh: "创建分支", de: "Branch erstellen", fr: "Créer une branche", tr: "Dal oluştur", tw: "建立分支", ko: "브랜치 만들기", uk: "Створити гілку", ar: "إنشاء فرع", pl: "Utwórz gałąź") }
}

pub(in crate::repos) fn marked(root: &Path) -> Option<String> {
    BASE.with_borrow(|pair| pair.as_ref().filter(|(dir, _)| dir == root).map(|(_, hash)| hash.clone()))
}

pub(super) fn show(root: &Path, i: usize, target: &str, base: Option<String>) {
    if PROJECT.with_borrow_mut(|p| {
        if p.root != root || !view::has_bar(p) || p.loading { return false; }
        if !matches!(p.rows.get(i), Some(Item::Commit { hash, .. }) if hash == target) { return false; }
        p.compare = base;
        true
    }) { open(i); }
}

enum Choice { Open(Option<String>), Name(bool) }

unsafe fn mark(h: HWND, root: &Path, hash: &str) {
    let same = marked(root).as_deref() == Some(hash);
    BASE.set((!same).then(|| (root.into(), hash.into())));
    if !window().is_null() { InvalidateRect(window(), ptr::null(), 0); }
    side::dirty();
    ui::status_dirty(h);
}

unsafe fn popup(h: HWND, root: &Path, hash: &str, at: Option<POINT>, history: bool) -> Option<Choice> {
    let m = CreatePopupMenu();
    if m.is_null() { return None; }
    let base = marked(root);
    let same = base.as_deref() == Some(hash);
    let copy = t!("Копировать SHA", "Copy SHA", es: "Copiar SHA", cs: "Kopírovat SHA", ja: "SHA をコピー", pt: "Copiar SHA", zh: "复制 SHA", de: "SHA kopieren", fr: "Copier le SHA", tr: "SHA kopyala", tw: "複製 SHA", ko: "SHA 복사", uk: "Копіювати SHA", ar: "نسخ SHA", pl: "Kopiuj SHA");
    let mark_label = t!("Выбрать для сравнения", "Select for comparison", es: "Marcar para comparar", cs: "Vybrat k porovnání", ja: "比較元に設定", pt: "Marcar para comparar", zh: "选择以比较", de: "Zum Vergleich markieren", fr: "Marquer pour comparer", tr: "Karşılaştırmak için seç", tw: "選取以比較", ko: "비교 대상으로 선택", uk: "Вибрати для порівняння", ar: "تحديد للمقارنة", pl: "Zaznacz do porównania");
    menu::item(m, 1, "\u{E8A5}", &format!("Diff  ·  {:.8}", hash), false);
    menu::item(m, 2, "\u{E8C8}", copy, false);
    menu::sep(m);
    menu::item(m, 3, "\u{E718}", mark_label, same);
    if let Some(from) = base.as_ref().filter(|_| !same) {
        menu::item(m, 4, "\u{E8A9}", &format!("Diff  ·  {from:.8} → {hash:.8}"), false);
    }
    if history && !local::busy() && remote::busy().is_none() {
        menu::sep(m);
        menu::item(m, 5, "\u{E8AD}", label(false), false);
        menu::item(m, 6, "\u{E8EC}", label(true), false);
    }
    match menu::track_at(h, m, at) {
        1 => Some(Choice::Open(None)),
        2 => { let _ = sh::clip_text(h, hash); None }
        3 => { mark(h, root, hash); None }
        4 => Some(Choice::Open(base)),
        id @ (5 | 6) => Some(Choice::Name(id == 6)),
        _ => None,
    }
}

pub(in crate::repos) unsafe fn side_menu(h: HWND, path: PathBuf, hash: String, folder: bool) {
    if let Some(Choice::Open(base)) = popup(h, &path, &hash, None, false) {
        if side::graph_root().as_ref() != Some(&path) { return; }
        WANTED.set(Some(Destination { root: path.clone(), commit: Some(hash), base }));
        if folder { history(); } else { go(h, path); }
    }
}

pub(super) unsafe fn history_menu(win: HWND, i: usize, key: Option<u32>) {
    let Some((root, hash, row)) = PROJECT.with_borrow(|p| {
        let Item::Commit { hash, .. } = p.rows.get(i)? else { return None };
        Some((p.root.clone(), hash.clone(), i.saturating_sub(p.top)))
    }) else { return };
    SetFocus(win);
    PROJECT.with_borrow_mut(|p| { p.selected = i; p.refs.focused = false; });
    view::sync(win);
    let area = view::client(win);
    let at = key.is_some().then(|| {
        let mut pt = POINT { x: area.right / 2, y: (refs::start() + row as i32 * sc(52) + sc(26)).min(area.bottom) };
        ClientToScreen(win, &mut pt);
        pt
    });
    let choice = match key {
        Some(0x4d) => return mark(GetParent(win), &root, &hash),
        Some(0x43) => marked(&root).filter(|base| *base != hash).map(|base| Choice::Open(Some(base))),
        Some(0x42 | 0x54) => Some(Choice::Name(key == Some(0x54))),
        _ => popup(GetParent(win), &root, &hash, at, true),
    };
    if window() != win || !PROJECT.with_borrow(|p| p.root == root && view::has_bar(p)) { return; }
    match choice {
        Some(Choice::Open(base)) => show(&root, i, &hash, base),
        Some(Choice::Name(tag)) if !local::busy() && remote::busy().is_none() => {
            let suggest = format!("{}-{:.8}", if tag { "tag" } else { "branch" }, hash);
            let edit = CreateWindowExW(0, w("EDIT").as_ptr(), w(&suggest).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32, sc(12), view::header() + sc(7),
                (area.right - sc(24)).max(1), sc(30), win, ptr::null_mut(), GetModuleHandleW(ptr::null()), ptr::null());
            if edit.is_null() { return; }
            NAMING.set(Some(Naming { edit, root, hash, tag }));
            SendMessageW(edit, WM_SETFONT, ui::kept_font(15, 400, ui::ui_face()) as usize, 1);
            SendMessageW(edit, 0x00C5, 200, 0);
            SetFocus(edit);
            SendMessageW(edit, 0x00B1, 0, -1);
        }
        _ => {}
    }
}

pub(super) fn typing(edit: HWND) -> bool { NAMING.with_borrow(|n| n.as_ref().is_some_and(|n| n.edit == edit)) }

pub(super) unsafe fn cancel_name() {
    if let Some(n) = NAMING.take() { DestroyWindow(n.edit); }
}

pub(super) unsafe fn edit_key(win: HWND, msg: &MSG) -> bool {
    if !matches!(msg.wParam, 13 | 27) { return false; }
    let Some(n) = NAMING.take() else { return true };
    let mut buf = [0u16; 201];
    let len = GetWindowTextW(n.edit, buf.as_mut_ptr(), buf.len() as i32);
    let name = String::from_utf16_lossy(&buf[..len.max(0) as usize]);
    SetFocus(win);
    DestroyWindow(n.edit);
    if msg.wParam == 13 && !name.trim().is_empty() {
        local::create_ref(win, n.root, n.hash, n.tag, name);
    }
    true
}
