#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use ui::{fill, text, mix, kept_font, ui_face};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TRACKMOUSEEVENT, TME_LEAVE, TrackMouseEvent};

fn header(w: i32) -> i32 { sc(if w < sc(440) { 98 } else { 68 }) }
fn search_box(w: i32) -> RECT {
    let y = if w < sc(440) { sc(50) } else { sc(17) };
    rc(if w < sc(440) { sc(14) } else { w - sc(18) - (w / 2).min(sc(310)) }, y, w - sc(18), y + sc(34))
}
unsafe fn client(h: HWND) -> RECT {
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    r
}
/// What is pending says more, so it gets two lines.
fn height(p: &Page, line: Line) -> i32 {
    sc(match line { Line::Title(..) => 34, Line::Project(i) if p.grouped && !p.pending[p.shown[i]] => 40, Line::Project(_) => 54 })
}
/// How many lines there is room for from `top` on; at least one.
fn fits(p: &Page, r: RECT, top: usize) -> usize {
    let mut room = r.bottom - header(r.right);
    p.lines[top.min(p.lines.len())..].iter().take_while(|&&l| { room -= height(p, l); room >= 0 }).count().max(1)
}
/// The last line that can be the first one in sight.
fn last_top(p: &Page, r: RECT) -> usize {
    let mut room = r.bottom - header(r.right);
    p.lines.len() - p.lines.iter().rev().take_while(|&&l| { room -= height(p, l); room >= 0 }).count()
}

pub(super) unsafe fn create(h: HWND) -> HWND {
    let inst = GetModuleHandleW(ptr::null());
    let class = w("ShelliteRepositories");
    RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW), ..Default::default() });
    let panel = CreateWindowExW(0, class.as_ptr(), w(title()).as_ptr(), WS_CHILD | WS_CLIPCHILDREN | WS_VSCROLL,
        0, 0, 0, 0, h, ptr::null_mut(), inst, ptr::null());
    if panel.is_null() { return panel; }
    let light = winrust_common::style::style().light();
    SetWindowTheme(panel, w(if light { "Explorer" } else { "DarkMode_Explorer" }).as_ptr(), ptr::null());
    let edit = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
        0, 0, 0, 0, panel, ptr::null_mut(), inst, ptr::null());
    EDIT.set(edit);
    hint();
    let query = PAGE.with_borrow(|p| p.query.clone());
    if !query.is_empty() { SetWindowTextW(edit, w(&query).as_ptr()); }
    panel
}

pub(super) fn hint() {
    let edit = EDIT.get();
    let hint = t!("Поиск по проекту или ветке", "Find a project or branch", es: "Buscar proyecto o rama", cs: "Najít projekt nebo větev", ja: "プロジェクトまたはブランチを検索", pt: "Buscar projeto ou branch", zh: "查找项目或分支", de: "Projekt oder Branch suchen", fr: "Chercher un projet ou une branche", tr: "Proje veya dal ara", tw: "尋找專案或分支", ko: "프로젝트 또는 브랜치 찾기", uk: "Знайти проєкт або гілку", ar: "البحث عن مشروع أو فرع", pl: "Znajdź projekt lub gałąź");
    if !edit.is_null() { unsafe { SendMessageW(edit, 0x1501, 1, w(hint).as_ptr() as isize); } }
}

pub(super) unsafe fn sync(panel: HWND) {
    let r = client(panel);
    let bar = PAGE.with_borrow_mut(|p| {
        let last = last_top(p, r);
        p.top = p.top.min(last);
        let page = p.lines.len() - last;
        SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_POS | SIF_PAGE,
            nMax: p.lines.len().saturating_sub(1) as i32, nPage: page as u32, nPos: p.top as i32, ..Default::default() }
    });
    SetScrollInfo(panel, SB_VERT, &bar, 1);
    InvalidateRect(panel, ptr::null(), 0);
}

pub(super) unsafe fn step(h: HWND, vk: u32) {
    let r = client(h);
    PAGE.with_borrow_mut(|p| {
        let last = p.shown.len().saturating_sub(1);
        let page = fits(p, r, p.top).saturating_sub(1).max(1);
        p.selected = match vk {
            0x24 => 0, 0x23 => last,
            0x21 => p.selected.saturating_sub(page), 0x22 => (p.selected + page).min(last),
            0x26 => p.selected.saturating_sub(1), _ => (p.selected + 1).min(last),
        };
        p.touched = true;
        p.hot = None;
        let Some(line) = p.lines.iter().position(|&l| l == Line::Project(p.selected)) else { return };
        // Its heading comes along, so the first one can be reached again.
        let first = if line > 0 && matches!(p.lines[line - 1], Line::Title(..)) { line - 1 } else { line };
        p.top = p.top.min(first);
        while p.top < line && p.top + fits(p, r, p.top) <= line { p.top += 1; }
    });
    sync(h);
    side::soon();
}

// A Git answer for another page or a filtered project changes no visible pixels.
pub(super) unsafe fn status_changed(h: HWND, p: &Page, index: usize) {
    if p.shown.get(p.selected) == Some(&index) { side::dirty(); }
    let r = client(h);
    let mut y = header(r.right);
    for &line in p.lines.iter().skip(p.top) {
        if y >= r.bottom { break; }
        let next = y + height(p, line);
        if matches!(line, Line::Project(i) if p.shown[i] == index) {
            InvalidateRect(h, &rc(0, y, r.right, next), 0);
            break;
        }
        y = next;
    }
}

fn hit(r: RECT, x: i32, y: i32) -> Option<usize> {
    let mut y = y - header(r.right);
    if x < sc(8) || x >= r.right - sc(8) || y < 0 { return None; }
    PAGE.with_borrow(|p| p.lines[p.top.min(p.lines.len())..].iter().find_map(|&line| {
        let inside = y < height(p, line);
        y -= height(p, line);
        inside.then_some(match line { Line::Project(i) => Some(i), Line::Title(..) => None })
    })?)
}

unsafe fn menu(h: HWND, at: Option<POINT>) {
    let Some(path) = PAGE.with_borrow(|p| p.path(p.selected)) else { return };
    let editor = PAGE.with_borrow(|p| p.editors.get(p.editor).map(|e| e.name.clone()));
    let m = CreatePopupMenu();
    use crate::menu::{item, sep, track_at};
    item(m, 1, "\u{E838}", t!("Открыть", "Open", es: "Abrir", cs: "Otevřít", ja: "開く", pt: "Abrir", zh: "打开", de: "Öffnen", fr: "Ouvrir", tr: "Aç", tw: "開啟", ko: "열기", uk: "Відкрити", ar: "فتح", pl: "Otwórz"), false);
    item(m, 2, "\u{E8A7}", t!("Открыть в новой вкладке", "Open in a new tab", es: "Abrir en otra pestaña", cs: "Otevřít na nové kartě", ja: "新しいタブで開く", pt: "Abrir em nova guia", zh: "在新标签页中打开", de: "In neuem Tab öffnen", fr: "Ouvrir dans un nouvel onglet", tr: "Yeni sekmede aç", tw: "在新分頁中開啟", ko: "새 탭에서 열기", uk: "Відкрити в новій вкладці", ar: "فتح في علامة تبويب جديدة", pl: "Otwórz w nowej karcie"), false);
    sep(m);
    if let Some(name) = &editor { item(m, 3, "\u{E943}", &winrust_common::tf!("Открыть в {}", "Open in {}", es: "Abrir en {}", cs: "Otevřít v {}", ja: "{} で開く", pt: "Abrir no {}", zh: "在 {} 中打开", de: "In {} öffnen", fr: "Ouvrir dans {}", tr: "{} ile aç", tw: "在 {} 中開啟", ko: "{}에서 열기", uk: "Відкрити в {}", ar: "فتح في {}", pl: "Otwórz w {}", name), false); }
    item(m, 4, "\u{E70F}", t!("Выбрать редактор…", "Choose the editor…", es: "Elegir editor…", cs: "Vybrat editor…", ja: "エディターを選択…", pt: "Escolher o editor…", zh: "选择编辑器…", de: "Editor auswählen…", fr: "Choisir l’éditeur…", tr: "Düzenleyici seç…", tw: "選擇編輯器…", ko: "편집기 선택…", uk: "Вибрати редактор…", ar: "اختيار المحرر…", pl: "Wybierz edytor…"), false);
    item(m, 5, "\u{E756}", editors::terminal_name(), false);
    match track_at(h, m, at) {
        1 => go(h, path),
        2 => tab_open(path),
        3 => side::act_editor(h, false),
        4 => side::act_editor(h, true),
        5 => side::act_terminal(h),
        _ => {}
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => paint_frame(h, |dc, r| PAGE.with_borrow(|p| draw(h, dc, r, p))),
        WM_TIMER if wp == toolbar::TIMER => toolbar::tick(h),
        WM_LBUTTONDOWN => {
            PAGE.with_borrow(|p| p.icons.restart());
            InvalidateRect(h, ptr::null(), 0);
        }
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            let r = search_box(client(h).right);
            let edit = EDIT.get();
            if !edit.is_null() {
                SendMessageW(edit, WM_SETFONT, kept_font(13, 400, ui_face()) as usize, 1);
                MoveWindow(edit, r.left + sc(34), r.top + sc(8), (r.right - r.left - sc(45)).max(0), sc(19), 1);
            }
            sync(h);
        }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            SetTextColor(dc, pal().text);
            SetBkColor(dc, ui::pill());
            SetDCBrushColor(dc, ui::pill());
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_COMMAND if wp >> 16 == 0x0300 && PANEL.get() == h => {
            let mut input = [0u16; 512];
            let n = GetWindowTextW(lp as HWND, input.as_mut_ptr(), input.len() as i32).max(0) as usize;
            PAGE.with_borrow_mut(|p| { p.query = String::from_utf16_lossy(&input[..n]); p.touched = true; p.filter(true); });
            sync(h);
            side::soon();
            ui::status_dirty(GetParent(h));
        }
        WM_MOUSEWHEEL | WM_VSCROLL => {
            let r = client(h);
            PAGE.with_borrow_mut(|p| {
                let page = fits(p, r, p.top) as i32;
                let top = p.top as i32;
                let next = if m == WM_MOUSEWHEEL {
                    let (steps, rest) = wheel_steps(p.wheel, (wp >> 16) as i16 as i32 * 3);
                    p.wheel = rest;
                    top - steps
                } else {
                    match wp as u16 as i32 {
                        SB_LINEUP => top - 1, SB_LINEDOWN => top + 1,
                        SB_PAGEUP => top - page, SB_PAGEDOWN => top + page,
                        SB_THUMBTRACK | SB_THUMBPOSITION => (wp >> 16) as i32,
                        SB_TOP => 0, SB_BOTTOM => p.lines.len() as i32, _ => top,
                    }
                };
                p.top = next.max(0) as usize;
                p.hot = None;
            });
            sync(h);
        }
        WM_MOUSEMOVE | ui::WM_MOUSELEAVE => {
            let row = if m == WM_MOUSEMOVE {
                TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
                hit(client(h), lp as i16 as i32, (lp >> 16) as i16 as i32)
            } else { None };
            if PAGE.with_borrow_mut(|p| std::mem::replace(&mut p.hot, row)) != row { InvalidateRect(h, ptr::null(), 0); }
        }
        WM_LBUTTONUP | WM_MBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONUP => {
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            let r = client(h);
            if ui::inside(&search_box(r.right), x, y) { focus_search(None); return 0; }
            SetFocus(h);
            let Some(i) = hit(r, x, y) else { return 0 };
            let path = PAGE.with_borrow_mut(|p| { p.selected = i; p.touched = true; p.path(i) });
            InvalidateRect(h, ptr::null(), 0);
            let Some(path) = path else { return 0 };
            match m {
                WM_MBUTTONUP => tab_open(path),
                WM_LBUTTONDBLCLK => go(GetParent(h), path),
                // With the graph beside it a click shows that; without, there is nothing else to do than to go in.
                WM_LBUTTONUP if !side::shown() => go(GetParent(h), path),
                _ => {
                    side::load(false);
                    if m == WM_RBUTTONUP { menu(GetParent(h), None); }
                }
            }
        }
        WM_CONTEXTMENU if lp == -1 => {
            let mut at = POINT { x: sc(60), y: header(client(h).right) + sc(30) };
            ClientToScreen(h, &mut at);
            menu(GetParent(h), Some(at));
        }
        WM_CHAR if (32..0x10000).contains(&wp) => {
            let edit = EDIT.get();
            SetFocus(edit);
            SendMessageW(edit, WM_CHAR, wp, lp);
        }
        WM_XBUTTONUP => nav(GetParent(h), wp >> 16 == 1),
        WM_DESTROY => {
            PAGE.with_borrow(|p| p.cancel.store(true, Ordering::Relaxed));
            release_frame();
        }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

unsafe fn draw(h: HWND, dc: HDC, r: RECT, p: &Page) {
    let mut icons = ui::icon_motion::Frame::for_panel(&p.icons, p.hot.map_or(-1, |i| i as i32));
    let bg = ui::listbg();
    fill(dc, r, bg, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let old = SelectObject(dc, kept_font(18, 600, ui_face()) as _);
    let first = header(r.right);
    let search = search_box(r.right);
    let end = if r.right < sc(440) { r.right - sc(12) } else { search.left - sc(10) };
    let mid = if r.right < sc(440) { sc(25) } else { first / 2 };
    let after = (sc(20) + project::measure(dc, title())).min(end - sc(50));
    text(dc, title(), rc(sc(20), 0, after + sc(4), mid * 2), pal().text, DT_LEFT);
    if let Some(cat) = &p.catalog {
        SelectObject(dc, kept_font(13, 400, ui_face()) as _);
        text(dc, &format!("{}{}", p.shown.len(), if cat.partial { "+" } else { "" }), rc(after + sc(10), sc(3), end, mid * 2), pal().dim, DT_LEFT);
    }
    fill(dc, search, pal().line, sc(8));
    fill(dc, rc(search.left + 1, search.top + 1, search.right - 1, search.bottom - 1), ui::pill(), sc(7));
    SelectObject(dc, kept_font(14, 400, winrust_common::style::icon_face()) as _);
    text(dc, ui::toolbar_glyph(ui::SEARCH, false), rc(search.left, search.top, search.left + sc(34), search.bottom), pal().dim, DT_CENTER);
    if p.shown.is_empty() {
        SelectObject(dc, kept_font(14, 400, ui_face()) as _);
        let msg = p.catalog.as_ref().map_or_else(|| t!("Загрузка…", "Loading…", es: "Buscando repositorios…", cs: "Načítání…", ja: "読み込み中…", pt: "Carregando…", zh: "正在加载…", de: "Wird geladen…", fr: "Chargement…", tr: "Yükleniyor…", tw: "載入中…", ko: "불러오는 중…", uk: "Завантаження…", ar: "جارٍ التحميل…", pl: "Wczytywanie…"), catalog::Catalog::empty_message);
        text(dc, msg, rc(0, first, r.right, first + sc(90)), pal().dim, DT_CENTER);
    }
    if let Some(cat) = &p.catalog {
        let now = now();
        let mut y = first;
        for &line in p.lines.iter().skip(p.top) {
            if y >= r.bottom { break; }
            let b = rc(sc(10), y, r.right - sc(10), y + height(p, line));
            y = b.bottom;
            match line {
                Line::Title(pending, n) => {
                    SelectObject(dc, kept_font(13, 400, ui_face()) as _);
                    let name = if pending { t!("Требует внимания", "Something pending", es: "Con algo pendiente", cs: "Čeká na vyřízení", ja: "未処理あり", pt: "Com pendências", zh: "有待处理", de: "Etwas offen", fr: "En attente", tr: "Bekleyenler", tw: "有待處理", ko: "처리할 항목", uk: "Потребують уваги", ar: "بانتظار الإجراء", pl: "Do zrobienia") } else { t!("В порядке", "Up to date", es: "Al día", cs: "Aktuální", ja: "最新", pt: "Em dia", zh: "已是最新", de: "Aktuell", fr: "À jour", tr: "Güncel", tw: "已是最新", ko: "최신 상태", uk: "Актуальні", ar: "محدّث", pl: "Aktualne") };
                    text(dc, &format!("{name}   {n}"), rc(b.left + sc(12), b.top + sc(6), b.right, b.bottom), pal().dim, DT_LEFT);
                }
                Line::Project(i) => {
                    if p.hot == Some(i) || i == p.selected {
                        let color = if i == p.selected { mix(bg, pal().accent, 0.17) } else { pal().hover };
                        fill(dc, rc(b.left, b.top + 1, b.right, b.bottom - 1), color, sc(16));
                    }
                    let index = p.shown[i];
                    draw_row(dc, b, &cat.rows[index], p.checks[index], now, &mut icons, i as i32);
                }
            }
        }
    }
    if icons.finish_panel(&p.icons) { SetTimer(h, toolbar::TIMER, 16, None); }
    SelectObject(dc, old);
}

/// What there is to say about a project, and in which colour. In the list one thing, `all` beside the graph.
pub(super) fn state(check: Check, all: bool) -> (String, u32) {
    let light = winrust_common::style::style().light();
    let (amber, green) = if light { (0x00_5987, 0x33_7219) } else { (0x53_BFE3, 0x71_C051) };
    let s = match check {
        Check::Waiting => return (t!("Проверка…", "Checking…", es: "Revisando…", cs: "Kontroluje se…", ja: "確認中…", pt: "Verificando…", zh: "正在检查…", de: "Wird geprüft…", fr: "Vérification…", tr: "Denetleniyor…", tw: "檢查中…", ko: "확인 중…", uk: "Перевірка…", ar: "جارٍ الفحص…", pl: "Sprawdzanie…").into(), pal().dim),
        Check::Failed => return (t!("Нет данных", "Unavailable", es: "Sin datos", cs: "Nedostupné", ja: "データなし", pt: "Indisponível", zh: "不可用", de: "Nicht verfügbar", fr: "Indisponible", tr: "Kullanılamıyor", tw: "無法取得", ko: "데이터 없음", uk: "Немає даних", ar: "غير متاح", pl: "Brak danych").into(), pal().dim),
        Check::Done(s) => s,
    };
    let mut words = Vec::new();
    if s.conflicts > 0 { words.push(format!("{} {}", s.conflicts, t!("конфл.", "conflicts", es: "en conflicto", cs: "konfliktů", ja: "件の競合", pt: "conflitos", zh: "处冲突", de: "Konflikte", fr: "conflits", tr: "çakışma", tw: "項衝突", ko: "개 충돌", uk: "конфліктів", ar: "تعارضات", pl: "konfliktów"))); }
    else if s.changed > 0 { words.push(format!("{} {}", s.changed, if s.changed == 1 { t!("изменение", "change", es: "cambio", cs: "změna", ja: "件の変更", pt: "alteração", zh: "处更改", de: "Änderung", fr: "modification", tr: "değişiklik", tw: "項變更", ko: "개 변경", uk: "зміна", ar: "تغيير", pl: "zmiana") } else { t!("изменений", "changes", es: "cambios", cs: "změn", ja: "件の変更", pt: "alterações", zh: "处更改", de: "Änderungen", fr: "modifications", tr: "değişiklik", tw: "項變更", ko: "개 변경", uk: "змін", ar: "تغييرات", pl: "zmian") })); }
    if s.ahead > 0 { words.push(format!("{} {}", s.ahead, t!("отправить", "to push", es: "por subir", cs: "k odeslání", ja: "件プッシュ待ち", pt: "a enviar", zh: "待推送", de: "zu pushen", fr: "à envoyer", tr: "gönderilecek", tw: "待推送", ko: "개 푸시 대기", uk: "надіслати", ar: "للرفع", pl: "do wysłania"))); }
    if s.behind > 0 { words.push(format!("{} {}", s.behind, t!("получить", "to pull", es: "por bajar", cs: "ke stažení", ja: "件プル待ち", pt: "a receber", zh: "待拉取", de: "zu pullen", fr: "à récupérer", tr: "alınacak", tw: "待提取", ko: "개 풀 대기", uk: "отримати", ar: "للجلب", pl: "do pobrania"))); }
    if words.is_empty() { return (t!("Чисто", "Clean", es: "Sin cambios", cs: "Beze změn", ja: "変更なし", pt: "Sem alterações", zh: "无更改", de: "Keine Änderungen", fr: "Aucune modification", tr: "Değişiklik yok", tw: "沒有變更", ko: "변경 없음", uk: "Без змін", ar: "بلا تغييرات", pl: "Bez zmian").into(), if all { green } else { pal().dim }); }
    if !all { words.truncate(1); }
    (words.join("  ·  "), if s.conflicts > 0 { ui::error_red() } else if s.changed > 0 { amber } else { project::link() })
}

unsafe fn draw_row(dc: HDC, r: RECT, row: &catalog::Repo, check: Check, now: i64, icons: &mut ui::icon_motion::Frame, key: i32) {
    let y = (r.top + r.bottom) / 2;
    let tall = r.bottom - r.top > sc(48);
    let (left, right) = (r.left + sc(12), r.right - sc(12));
    let when = if row.when > 0 { ago(now - row.when) } else { String::new() };
    let clean = matches!(check, Check::Done(s) if !s.pending());
    let (label, color) = if clean && !tall { (when.clone(), pal().dim) } else { state(check, false) };
    let end = right - sc(108);
    SelectObject(dc, kept_font(13, if clean || matches!(check, Check::Waiting | Check::Failed) { 400 } else { 600 }, ui_face()) as _);
    text(dc, &label, rc(end, r.top, right, r.bottom), color, DT_RIGHT);
    let full = right - left > sc(400);
    let x = if full { end - ((end - left) / 3).min(sc(150)) } else { end };
    if full {
        SelectObject(dc, kept_font(13, 400, ui_face()) as _);
        icons.draw(dc, Some(key), "\u{E943}", rc(x - sc(4), r.top, x + sc(12), r.bottom), pal().dim, 15);
        text(dc, &row.branch, rc(x + sc(16), r.top, end - sc(6), r.bottom), if tall { pal().text } else { pal().dim }, DT_LEFT);
    }
    SelectObject(dc, kept_font(14, if tall { 600 } else { 400 }, ui_face()) as _);
    text(dc, &row.name, rc(left, if tall { y - sc(21) } else { r.top }, x - sc(10), if tall { y + sc(1) } else { r.bottom }), pal().text, DT_LEFT);
    if tall {
        SelectObject(dc, kept_font(12, 400, ui_face()) as _);
        let note = [when.as_str(), row.note.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ·  ");
        text(dc, if note.is_empty() { &row.parent } else { &note }, rc(left, y, x - sc(10), y + sc(20)), pal().dim, DT_LEFT);
    }
}

pub(super) unsafe fn fork(dc: HDC, x: i32, y: i32, ink: u32) {
    if ui::icon_motion::symbol(dc, "\u{E943}", rc(x - sc(4), y - sc(8), x + sc(12), y + sc(8)), ink, sc(15), 0) { return; }
    fill(dc, rc(x, y - sc(5), x + sc(1), y + sc(6)), ink, 0);
    fill(dc, rc(x, y, x + sc(8), y + sc(1)), ink, 0);
    fill(dc, rc(x + sc(7), y - sc(5), x + sc(8), y), ink, 0);
    for (dx, dy) in [(0, -5), (0, 5), (7, -5)] {
        let (cx, cy) = (x + sc(dx), y + sc(dy));
        fill(dc, rc(cx - sc(2), cy - sc(2), cx + sc(2), cy + sc(2)), ink, sc(2));
    }
}
