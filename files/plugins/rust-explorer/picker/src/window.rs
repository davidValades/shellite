//! The window and what is in it. The parts are those of Windows and only draw themselves, so the keyboard and screen readers
//! work as everywhere else.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use shellite_look::menu;
use windows::Win32::{Foundation::{LPARAM, WPARAM}, UI::WindowsAndMessaging::HMENU};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use winrust_common::tf;

pub(crate) unsafe fn text(h: HWND) -> String {
    let mut b = vec![0u16; (GetWindowTextLengthW(h) + 1).clamp(1, 32768) as usize];
    let n = GetWindowTextW(h, b.as_mut_ptr(), b.len() as i32);
    String::from_utf16_lossy(&b[..n as usize])
}
pub(crate) unsafe fn status(h: HWND, s: &str) { SetDlgItemTextW(h, STATUS, w(s).as_ptr()); }
pub(crate) fn save_text() -> &'static str {
    t!("Сохранить", "Save", ar: "حفظ", ja: "保存", pt: "Salvar", zh: "保存", cs: "Uložit", es: "Guardar", fr: "Enregistrer", tr: "Kaydet", tw: "儲存", ko: "저장", uk: "Зберегти", de: "Speichern", pl: "Zapisz")
}
pub(crate) fn open_text() -> &'static str {
    t!("Открыть", "Open", ar: "فتح", ja: "開く", pt: "Abrir", zh: "打开", es: "Abrir", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기", uk: "Відкрити", de: "Öffnen", pl: "Otwórz")
}

pub(crate) unsafe extern "system" fn wnd(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    let state = GetWindowLongPtrW(h, GWLP_USERDATA) as *const View;
    if state.is_null() { return DefWindowProcW(h, msg, wp, lp); }
    let v = &*state;
    // First: the lines of the menu ask with the same messages as the buttons.
    if let Some(r) = menu::message(msg, WPARAM(wp), LPARAM(lp)) { return r.0; }
    match msg {
        icons::LOADED => { v.icons.loaded(h); return 0; }
        WM_NCDESTROY => { SetWindowLongPtrW(h, GWLP_USERDATA, 0); }
        SEVERAL if !v.saving && !v.many.get() => { several(h, v); return 0; }
        WM_ACTIVATE => {
            if !winrust_common::style::high_contrast() { InvalidateRect(GetDlgItem(h, LIST), null(), 0); } // what is chosen is paler without the window
            if wp & 0xffff == WA_INACTIVE as usize {
                let f = GetFocus();
                if IsChild(h, f) != 0 { v.focus.set(f); }
            } else if wp >> 16 == 0 { SetFocus(v.focus.get()); }
            return 0;
        }
        WM_CLOSE => { PostMessageW(h, ACTION, IDCANCEL as _, 0); return 0; }
        WM_COMMAND => {
            // The line around what is typed shows where the keyboard is.
            if matches!((wp >> 16) as u32, EN_SETFOCUS | EN_KILLFOCUS) && matches!((wp & 0xffff) as i32, LOCATION | QUERY | NAME) { InvalidateRect(h, null(), 0); }
            PostMessageW(h, ACTION, wp, 0);
            return 0;
        }
        winrust_common::fg::WM_FORCE => { winrust_common::fg::take_foreground(h); return 0; }
        WM_SIZE if wp != SIZE_MINIMIZED as usize => { layout(h, v); InvalidateRect(h, null(), 0); return 0; }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            paint::window(h, v, dc);
            EndPaint(h, &ps);
            return 0;
        }
        WM_INITMENUPOPUP => { menu::opened(HMENU(wp as _), paint::look(), v.face, |_| None); return 0; }
        WM_EXITMENULOOP => menu::closed(),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let (back, brush) = match GetDlgCtrlID(lp as _) {
                LIST => (paint::list(), v.surface),
                STATUS => (pal().bg, GetStockObject(DC_BRUSH) as HBRUSH),
                _ => (paint::pill(), v.sunk),
            };
            SetTextColor(wp as _, if GetDlgCtrlID(lp as _) == STATUS { pal().dim } else { pal().text });
            SetBkColor(wp as _, back);
            SetDCBrushColor(wp as _, back);
            return brush as _;
        }
        WM_DRAWITEM if lp != 0 => { paint::draw(v, &*(lp as *const DRAWITEMSTRUCT)); return 1; }
        WM_GETMINMAXINFO if lp != 0 => {
            (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: v.px(700), y: v.px(440) };
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, wp, lp)
}

/// Knows what is under the pointer.
unsafe extern "system" fn over(h: HWND, m: u32, wp: usize, lp: isize, _: usize, state: usize) -> isize {
    let v = &*(state as *const View);
    let id = GetDlgCtrlID(h);
    let set = |to: (i32, i32)| {
        let was = v.over.replace(to);
        if was == to { return; }
        if id != LIST { InvalidateRect(h, null(), 0); return; }
        for i in [was, to].iter().filter(|o| o.0 == LIST && o.1 >= 0) {
            let mut r = RECT::default();
            if SendMessageW(h, LB_GETITEMRECT, i.1 as usize, &mut r as *mut _ as isize) >= 0 { InvalidateRect(h, &r, 0); }
        }
    };
    match m {
        WM_MOUSEMOVE => {
            let line = if id == LIST { SendMessageW(h, LB_ITEMFROMPOINT, 0, lp) } else { -1 };
            set((id, if line >> 16 & 1 != 0 { -1 } else { line as i32 }));
            TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
        }
        WM_MOUSELEAVE => set((0, -1)),
        WM_MOUSEWHEEL | WM_VSCROLL if id == LIST => set((0, -1)),
        WM_ERASEBKGND if id != LIST => return 1,
        _ => {}
    }
    DefSubclassProc(h, m, wp, lp)
}

/// Where the parts are that the window draws by itself, in pixels.
pub(crate) struct Lay { pub address: RECT, pub search: RECT, pub list: RECT, pub name: RECT }
pub(crate) fn lay(v: &View, all: &RECT) -> Lay {
    let (w, h) = (all.right * 96 / v.dpi, all.bottom * 96 / v.dpi);
    let at = |x: i32, y: i32, r: i32, b: i32| RECT { left: v.px(x), top: v.px(y), right: v.px(r), bottom: v.px(b) };
    Lay { address: at(100, 10, w - 246, 46), search: at(w - 236, 10, w - 16, 46), list: at(188, 58, w - 16, h - 108), name: at(188, h - 98, w - 246, h - 62) }
}

pub(crate) unsafe fn layout(h: HWND, v: &View) {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let l = lay(v, &r);
    let (width, height) = (r.right * 96 / v.dpi, r.bottom * 96 / v.dpi);
    let put = |id, x, y, w, hgt| {
        let c = GetDlgItem(h, id);
        if !c.is_null() { MoveWindow(c, x, y, w, hgt, 1); }
    };
    let place = |id, x, y, w, hgt| put(id, v.px(x), v.px(y), v.px(w), v.px(hgt));
    // What is typed is as high as its letters and in the middle of its place.
    let line = v.px(20);
    let inside = |id, r: &RECT, left: i32| put(id, r.left + v.px(left), (r.top + r.bottom - line) / 2, r.right - r.left - v.px(left + 12), line);
    place(BACK, 16, 10, 36, 36);
    place(UP, 56, 10, 36, 36);
    inside(LOCATION, &l.address, 42);
    inside(QUERY, &l.search, 38);
    inside(NAME, &l.name, 14);
    // The drives keep a little distance. What finds no room is left out; the address leads there, too.
    let bottom = height - if v.saving { 108 } else { 62 };
    for (i, p) in v.places.iter().enumerate() {
        let y = 58 + i as i32 * 36 + if p.0.parent().is_none() { 12 } else { 0 };
        place(PLACE + i as i32, 12, y, 164, 34);
        ShowWindow(GetDlgItem(h, PLACE + i as i32), if y + 34 <= bottom { SW_SHOWNA } else { SW_HIDE });
    }
    let (head, edge) = (v.px(paint::HEAD), v.px(4));
    let (left, right) = (l.list.left + edge, l.list.right - edge);
    for (i, (a, b)) in paint::columns(v, right - left - v.px(16)).into_iter().enumerate() { put(SORT + i as i32, left + a, l.list.top + v.px(3), b - a, head - v.px(4)); }
    put(LIST, left, l.list.top + head + 1 + v.px(3), right - left, l.list.bottom - l.list.top - head - 1 - v.px(9));
    if v.saving { place(NEW_FOLDER, 12, height - 98, 164, 36); }
    place(TYPES, width - 236, height - 98, 220, 36);
    place(NATIVE, 12, height - 48, 164, 34);
    place(STATUS, 202, height - 41, width - 460, 20);
    place(IDOK, width - 126, height - 50, 110, 36);
    place(IDCANCEL, width - 246, height - 50, 110, 36);
}

pub(crate) unsafe fn controls(h: HWND, v: &View) -> bool {
    let mut ok = true;
    let mut add = |id, class, label: &str, flags| { let c = part(h, v, id, class, label, flags); ok &= !c.is_null(); c };
    let button = WS_TABSTOP | BS_OWNERDRAW as u32;
    let edit = WS_TABSTOP | ES_AUTOHSCROLL as u32;
    let hint = |c: HWND, s: &str| { SendMessageW(c, EM_SETCUEBANNER, 1, w(s).as_ptr() as _); };
    // The names are for those who hear the window instead of seeing it.
    add(BACK, "BUTTON", t!("Назад", "Back", ar: "رجوع", ja: "戻る", pt: "Voltar", zh: "后退", es: "Atrás", fr: "Précédent", tw: "上一頁", uk: "Назад", de: "Zurück", pl: "Wstecz"), button);
    add(UP, "BUTTON", t!("Вверх", "Up", ar: "أعلى", ja: "上へ", pt: "Acima", zh: "向上", es: "Subir", fr: "Monter", tw: "往上", uk: "Вгору", de: "Nach oben", pl: "W górę"), button);
    add(LOCATION, "EDIT", "", edit);
    let query = add(QUERY, "EDIT", "", edit);
    hint(query, t!("Поиск", "Search", ar: "البحث", ja: "検索", pt: "Pesquisar", zh: "搜索", es: "Buscar", fr: "Rechercher", tw: "搜尋", uk: "Пошук", de: "Suchen", pl: "Szukaj"));
    for (i, p) in v.places.iter().enumerate() { add(PLACE + i as i32, "BUTTON", &p.1, button); }
    for (i, label) in [
        t!("Имя", "Name", ar: "الاسم", ja: "名前", pt: "Nome", zh: "名称", es: "Nombre", fr: "Nom", tr: "Ad", tw: "名稱", ko: "이름", uk: "Ім'я", de: "Name", pl: "Nazwa"),
        t!("Дата изменения", "Date modified", ar: "تاريخ التعديل", ja: "更新日時", pt: "Data de modificação", zh: "修改日期", es: "Modificado", de: "Änderungsdatum", fr: "Modifié le", tr: "Değiştirilme tarihi", tw: "修改日期", ko: "수정한 날짜", uk: "Дата змінення", pl: "Data modyfikacji"),
        t!("Размер", "Size", ar: "الحجم", ja: "サイズ", pt: "Tamanho", zh: "大小", es: "Tamaño", de: "Größe", fr: "Taille", tr: "Boyut", tw: "大小", ko: "크기", uk: "Розмір", pl: "Rozmiar"),
    ].into_iter().enumerate() { add(SORT + i as i32, "BUTTON", label, BS_OWNERDRAW as u32); }
    ok &= !files(h, v).is_null();
    let mut add = |id, class, label: &str, flags| { let c = part(h, v, id, class, label, flags); ok &= !c.is_null(); c };
    if v.saving {
        add(NEW_FOLDER, "BUTTON", t!("Новая папка", "New folder", ar: "مجلد جديد", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹", cs: "Nová složka", es: "Nueva carpeta", fr: "Nouveau dossier", tr: "Yeni klasör", tw: "新增資料夾", ko: "새 폴더", uk: "Нова папка", de: "Neuer Ordner", pl: "Nowy folder"), button);
    }
    let name = add(NAME, "EDIT", "", edit);
    SendMessageW(name, EM_LIMITTEXT, 0, 0);
    hint(name, t!("Имя файла", "File name", ar: "اسم الملف", ja: "ファイル名", pt: "Nome do arquivo", zh: "文件名", es: "Nombre de archivo", fr: "Nom du fichier", tw: "檔案名稱", uk: "Ім'я файлу", de: "Dateiname", pl: "Nazwa pliku"));
    add(TYPES, "BUTTON", "", button); // see `offer`
    add(NATIVE, "BUTTON", t!("Диалог Windows", "Windows dialog", ar: "مربع حوار Windows", ja: "Windows ダイアログ", pt: "Diálogo do Windows", zh: "Windows 对话框", es: "Diálogo de Windows", fr: "Dialogue Windows", tw: "Windows 對話方塊", uk: "Діалог Windows", de: "Windows-Dialog", pl: "Okno systemu Windows"), button);
    add(STATUS, "STATIC", "", 0x4000 | 0x80); // SS_ENDELLIPSIS, SS_NOPREFIX
    add(IDCANCEL, "BUTTON", t!("Отмена", "Cancel", ar: "إلغاء الأمر", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", fr: "Annuler", tr: "İptal", tw: "取消", ko: "취소", uk: "Скасувати", de: "Abbrechen", pl: "Anuluj"), button);
    add(IDOK, "BUTTON", if v.saving { save_text() } else { open_text() }, button);
    layout(h, v);
    ok
}
unsafe fn part(h: HWND, v: &View, id: i32, class: &str, label: &str, flags: u32) -> HWND {
    let c = CreateWindowExW(0, w(class).as_ptr(), w(label).as_ptr(), WS_CHILD | WS_VISIBLE | flags, 0, 0, 1, 1, h, id as usize as _, GetModuleHandleW(null()), null());
    if !c.is_null() { SendMessageW(c, WM_SETFONT, v.font as _, 0); }
    if class == "BUTTON" || class == "LISTBOX" { SetWindowSubclass(c, Some(over), 1, v as *const View as usize); }
    c
}
unsafe fn files(h: HWND, v: &View) -> HWND {
    let several = if v.many.get() { LBS_EXTENDEDSEL } else { 0 };
    let list = part(h, v, LIST, "LISTBOX", "", WS_TABSTOP | WS_VSCROLL | (LBS_NODATA | LBS_OWNERDRAWFIXED | LBS_NOINTEGRALHEIGHT | LBS_NOTIFY | several) as u32);
    SendMessageW(list, LB_SETITEMHEIGHT, 0, v.px(paint::ROW) as _);
    if !style().light() { SetWindowTheme(list, windows_sys::core::w!("DarkMode_Explorer"), null()); }
    list
}
/// Windows fixes how many lines a list lets choose when it is made, so there has to be another one.
unsafe fn several(h: HWND, v: &View) {
    let old = GetDlgItem(h, LIST);
    if old.is_null() { v.many.set(true); return; } // the first one will be right
    let (focus, top, was) = (GetFocus() == old, SendMessageW(old, LB_GETTOPINDEX, 0, 0), selected(h, v));
    v.many.set(true);
    SendMessageW(h, WM_SETREDRAW, 0, 0);
    DestroyWindow(old);
    let list = files(h, v);
    SetWindowPos(list, GetDlgItem(h, SORT + 2), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); // Tab goes on in the same order
    layout(h, v);
    refresh(h, v);
    if let Some(line) = was.first().and_then(|r| v.visible.borrow().iter().position(|i| i == r)) { SendMessageW(list, LB_SETSEL, 1, line as isize); }
    SendMessageW(list, LB_SETTOPINDEX, top as usize, 0);
    if v.focus.get() == old { v.focus.set(list); }
    if focus { SetFocus(list); }
    SendMessageW(h, WM_SETREDRAW, 1, 0);
    RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
}

unsafe fn cloak(h: HWND, on: bool) -> bool { DwmSetWindowAttribute(h, 13, &(on as i32) as *const _ as _, 4) >= 0 }
/// Painted, but not seen before `uncover`, or it would be white for a moment. See `ui/frame.rs` of the folders.
pub(crate) unsafe fn paint_covered(h: HWND) -> bool {
    if !cloak(h, true) { return false; }
    ShowWindow(h, SW_SHOWNA); // coming to the front is a matter of its own
    RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN | RDW_UPDATENOW) != 0
}
pub(crate) unsafe fn uncover(h: HWND) -> bool { cloak(h, false) }

/// Shows a folder, whose rows are in order already, and tells which one it was before.
pub(crate) unsafe fn fill(h: HWND, v: &View, folder: PathBuf, rows: Vec<listing::Row>) -> PathBuf {
    let control = |id| GetDlgItem(h, id);
    v.icons.reset();
    v.active_place.set(names::active_place(&v.places, &folder));
    let was = v.current.replace(folder);
    SetWindowTextW(control(LOCATION), w(&v.current.borrow().to_string_lossy()).as_ptr());
    // The end of a long path says more than its beginning.
    SendMessageW(control(LOCATION), EM_SETSEL, 32767, 32767);
    SendMessageW(control(LOCATION), EM_SCROLLCARET, 0, 0);
    if !v.saving { SetWindowTextW(control(NAME), null()); }
    if GetWindowTextLengthW(control(QUERY)) > 0 { SetWindowTextW(control(QUERY), null()); }
    *v.rows.borrow_mut() = rows;
    refresh(h, v);
    EnableWindow(control(UP), v.current.borrow().parent().is_some() as _);
    for i in 0..v.places.len() as i32 { InvalidateRect(control(PLACE + i), null(), 0); }
    was
}

/// Reuse the name box and restore the proposed file name on both Create and Cancel.
unsafe fn browsing(h: HWND, v: &View, on: bool) {
    for id in [BACK, UP, LOCATION, QUERY, LIST, TYPES, NEW_FOLDER].into_iter()
        .chain(SORT..SORT + 3).chain(PLACE..PLACE + v.places.len() as i32) {
        EnableWindow(GetDlgItem(h, id), on as _);
    }
}
pub(crate) unsafe fn begin_folder(h: HWND, v: &View) -> String {
    let name = GetDlgItem(h, NAME);
    let old = text(name);
    browsing(h, v, false);
    SetWindowTextW(name, w(&text(GetDlgItem(h, NEW_FOLDER))).as_ptr());
    SetDlgItemTextW(h, IDOK, w(t!("Создать", "Create", ar: "إنشاء", ja: "作成", pt: "Criar", zh: "创建", cs: "Vytvořit", es: "Crear", fr: "Créer", tr: "Oluştur", tw: "建立", ko: "만들기", uk: "Створити", de: "Erstellen", pl: "Utwórz")).as_ptr());
    status(h, t!("Имя папки", "Folder name", es: "Nombre de carpeta", de: "Ordnername", fr: "Nom du dossier"));
    SetFocus(name);
    SendMessageW(name, EM_SETSEL, 0, -1);
    old
}
pub(crate) unsafe fn finish_folder(h: HWND, v: &View, name: String) {
    browsing(h, v, true);
    SetDlgItemTextW(h, IDOK, w(save_text()).as_ptr());
    SetFocus(GetDlgItem(h, NAME));
    propose(h, &name);
}

/// Lets choose the kind of files. True when it is another one now.
pub(crate) unsafe fn kinds(h: HWND, v: &View) -> bool {
    let (at, m) = (GetDlgItem(h, TYPES), CreatePopupMenu());
    for (i, (name, _)) in v.kinds.borrow().iter().enumerate() { AppendMenuW(m, MF_STRING | if i == v.kind.get() { MF_CHECKED } else { 0 }, i + 1, w(&name.replace('&', "&&")).as_ptr()); }
    let mut r = RECT::default();
    GetWindowRect(at, &mut r);
    let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_LEFTBUTTON, r.right, r.top - v.px(4), 0, h, null()) as usize;
    DestroyMenu(m);
    if n == 0 || n - 1 == v.kind.get() { return false; }
    offer(h, v, n - 1);
    true
}
/// Shows which kind of files is chosen.
pub(crate) unsafe fn offer(h: HWND, v: &View, kind: usize) {
    v.kind.set(kind);
    let at = GetDlgItem(h, TYPES);
    SetWindowTextW(at, w(&v.kinds.borrow()[kind].0).as_ptr());
    InvalidateRect(at, null(), 0);
}
/// The name a program proposes, with what stands before its ending selected.
pub(crate) unsafe fn propose(h: HWND, name: &str) {
    SetDlgItemTextW(h, NAME, w(name).as_ptr());
    SendDlgItemMessageW(h, NAME, EM_SETSEL, 0, save::selection(name));
}

/// The chosen lines, as numbers of `rows`.
pub(crate) unsafe fn selected(h: HWND, v: &View) -> Vec<usize> {
    let list = GetDlgItem(h, LIST);
    let lines: Vec<i32> = if v.many.get() {
        let mut all = vec![0i32; SendMessageW(list, LB_GETSELCOUNT, 0, 0).max(0) as usize];
        let n = SendMessageW(list, LB_GETSELITEMS, all.len(), all.as_mut_ptr() as isize).max(0);
        all.truncate(n as usize);
        all
    } else { vec![SendMessageW(list, LB_GETCURSEL, 0, 0) as i32] };
    let visible = v.visible.borrow();
    lines.iter().filter_map(|i| visible.get(usize::try_from(*i).ok()?).copied()).collect()
}
/// What is chosen in the list, as the name that will be opened.
pub(crate) unsafe fn named(h: HWND, v: &View, all: &[usize]) {
    let rows = v.rows.borrow();
    if v.saving {
        let folder = matches!(all, [i] if rows[*i].dir);
        SetDlgItemTextW(h, IDOK, w(if folder { open_text() } else { save_text() }).as_ptr());
        if folder || all.is_empty() { return; }
    }
    let names: Vec<&str> = match all { [one] => vec![&rows[*one].name], _ => all.iter().filter(|i| !rows[**i].dir).map(|i| rows[*i].name.as_str()).collect() };
    SetDlgItemTextW(h, NAME, w(&if names.is_empty() { String::new() } else { quoted(&names) }).as_ptr());
    count(h, v, all.len());
}
unsafe fn count(h: HWND, v: &View, chosen: usize) {
    let n = v.visible.borrow().len();
    status(h, &if chosen > 1 {
        tf!("Выбрано: {}", "{} items selected", ar: "تم تحديد {} من العناصر", ja: "{} 個の項目を選択", pt: "{} itens selecionados", zh: "已选择 {} 项", es: "{} elementos seleccionados", de: "{} Elemente ausgewählt", fr: "{} éléments sélectionnés", tr: "{} öğe seçildi", tw: "已選取 {} 個項目", ko: "{}개 항목 선택됨", uk: "Вибрано елементів: {}", pl: "Zaznaczone elementy: {}", chosen)
    } else {
        format!("{}: {n}", t!("Элементы", "Items", ar: "العناصر", ja: "項目", pt: "Itens", zh: "项目", es: "Elementos", fr: "Éléments", tw: "項目", uk: "Елементи", de: "Elemente", pl: "Elementy"))
    });
}

pub(crate) unsafe fn refresh(h: HWND, v: &View) {
    if v.saving { SetDlgItemTextW(h, IDOK, w(save_text()).as_ptr()); }
    let query = text(GetDlgItem(h, QUERY)).to_lowercase();
    let kinds = v.kinds.borrow();
    let mask = &kinds[v.kind.get()].1;
    let mut visible = v.visible.borrow_mut();
    visible.clear();
    for (i, row) in v.rows.borrow().iter().enumerate() {
        if (row.dir || listing::matches(&row.name, mask)) && (query.is_empty() || row.name.to_lowercase().contains(&query)) { visible.push(i); }
    }
    let n = visible.len();
    drop(visible);
    let list = GetDlgItem(h, LIST);
    v.over.set((0, -1));
    SendMessageW(list, LB_SETCOUNT, n, 0);
    if v.many.get() { SendMessageW(list, LB_SETSEL, 0, -1); } else { SendMessageW(list, LB_SETCURSEL, usize::MAX, 0); }
    InvalidateRect(list, null(), 1);
    count(h, v, 0);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PickerKey { Up, Refresh, Address, Search }

pub(crate) fn picker_shortcut(table: &winrust_common::shortcuts::Table, vk: u32, mods: u32, on_list: bool) -> Option<PickerKey> {
    use winrust_common::shortcuts::{Action, MOD_ALT, MOD_CONTROL, MOD_WIN};
    let allow_in_edit = mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) != 0 || matches!(vk, 0x70..=0x87);
    if on_list && table[Action::ExplorerParent as usize].matches(mods, vk) {
        return Some(PickerKey::Up);
    }
    [(Action::ExplorerRefresh, PickerKey::Refresh), (Action::ExplorerAddress, PickerKey::Address), (Action::ExplorerSearch, PickerKey::Search)]
        .into_iter().find(|(a, _)| (on_list || allow_in_edit) && table[*a as usize].matches(mods, vk)).map(|(_, k)| k)
}
