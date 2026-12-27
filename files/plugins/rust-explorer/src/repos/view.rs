#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use ui::{fill, text, mix, kept_font, ui_face};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TRACKMOUSEEVENT, TME_LEAVE, TrackMouseEvent};

fn row_h() -> i32 { sc(64) }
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
fn visible(r: RECT) -> usize { ((r.bottom - header(r.right)) / row_h()).max(1) as usize }

pub(super) unsafe fn create(h: HWND) -> HWND {
    let inst = GetModuleHandleW(ptr::null());
    let class = w("ShelliteRepositories");
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW), ..Default::default() });
    let panel = CreateWindowExW(0, class.as_ptr(), w(title()).as_ptr(), WS_CHILD | WS_CLIPCHILDREN | WS_VSCROLL,
        0, 0, 0, 0, h, ptr::null_mut(), inst, ptr::null());
    if panel.is_null() { return panel; }
    let edit = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
        0, 0, 0, 0, panel, ptr::null_mut(), inst, ptr::null());
    EDIT.set(edit);
    let hint = t!("Поиск по проекту или ветке", "Find a project or branch", es: "Buscar proyecto o rama");
    SendMessageW(edit, 0x1501, 1, w(hint).as_ptr() as isize);
    let query = PAGE.with_borrow(|p| p.query.clone());
    if !query.is_empty() { SetWindowTextW(edit, w(&query).as_ptr()); }
    panel
}

pub(super) unsafe fn sync(panel: HWND) {
    let r = client(panel);
    let vis = visible(r);
    let (len, top) = PAGE.with_borrow_mut(|p| {
        p.top = p.top.min(p.shown.len().saturating_sub(vis));
        (p.shown.len(), p.top)
    });
    let bar = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_POS | SIF_PAGE,
        nMax: len.saturating_sub(1) as i32, nPage: vis as u32, nPos: top as i32, ..Default::default() };
    SetScrollInfo(panel, SB_VERT, &bar, 1);
    InvalidateRect(panel, ptr::null(), 0);
}

pub(super) unsafe fn step(h: HWND, vk: u32) {
    let vis = visible(client(h));
    PAGE.with_borrow_mut(|p| {
        let last = p.shown.len().saturating_sub(1);
        p.selected = match vk {
            0x24 => 0, 0x23 => last,
            0x21 => p.selected.saturating_sub(vis), 0x22 => (p.selected + vis).min(last),
            0x26 => p.selected.saturating_sub(1), _ => (p.selected + 1).min(last),
        };
        p.top = p.top.clamp((p.selected + 1).saturating_sub(vis), p.selected);
        p.hot = None;
    });
    sync(h);
}

fn hit(r: RECT, x: i32, y: i32) -> Option<usize> {
    let y = y - header(r.right);
    if x < sc(8) || x >= r.right - sc(8) || y < 0 { return None; }
    PAGE.with_borrow(|p| {
        let i = p.top + (y / row_h()) as usize;
        (i < p.shown.len()).then_some(i)
    })
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => paint(h),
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
        WM_COMMAND if wp >> 16 == 0x0300 => {
            let mut input = [0u16; 512];
            let n = GetWindowTextW(lp as HWND, input.as_mut_ptr(), input.len() as i32).max(0) as usize;
            PAGE.with_borrow_mut(|p| { p.query = String::from_utf16_lossy(&input[..n]); p.filter(true); });
            sync(h);
            ui::status_dirty(GetParent(h));
        }
        WM_MOUSEWHEEL | WM_VSCROLL => {
            let vis = visible(client(h)) as i32;
            PAGE.with_borrow_mut(|p| {
                let top = p.top as i32;
                let next = if m == WM_MOUSEWHEEL {
                    let (steps, rest) = wheel_steps(p.wheel, (wp >> 16) as i16 as i32 * 3);
                    p.wheel = rest;
                    top - steps
                } else {
                    match wp as u16 as i32 {
                        SB_LINEUP => top - 1, SB_LINEDOWN => top + 1,
                        SB_PAGEUP => top - vis, SB_PAGEDOWN => top + vis,
                        SB_THUMBTRACK | SB_THUMBPOSITION => (wp >> 16) as i32,
                        SB_TOP => 0, SB_BOTTOM => p.shown.len() as i32, _ => top,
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
        WM_LBUTTONUP | WM_MBUTTONUP => {
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            let r = client(h);
            if ui::inside(&search_box(r.right), x, y) { focus_search(None); return 0; }
            if let Some(i) = hit(r, x, y) {
                let path = PAGE.with_borrow_mut(|p| { p.selected = i; p.path(i) });
                if let Some(path) = path {
                    if m == WM_MBUTTONUP { tab_open(path); } else { go(GetParent(h), path); }
                }
            } else { SetFocus(h); }
        }
        WM_CHAR if wp >= 32 && wp < 0x10000 => {
            let edit = EDIT.get();
            SetFocus(edit);
            SendMessageW(edit, WM_CHAR, wp, lp);
        }
        WM_XBUTTONUP => nav(GetParent(h), wp >> 16 == 1),
        WM_DESTROY => PAGE.with_borrow(|p| p.cancel.store(true, Ordering::Relaxed)),
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

unsafe fn paint(h: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let wdc = BeginPaint(h, &mut ps);
    let r = client(h);
    thread_local!(static FRAME: winrust_common::backbuf::BackBuffer = const { winrust_common::backbuf::BackBuffer::new() });
    let dc = FRAME.with(|f| f.get(wdc, r.right, r.bottom));
    if !dc.is_null() {
        PAGE.with_borrow(|p| draw(dc, r, p));
        FRAME.with(|f| f.show(wdc, &r));
    }
    EndPaint(h, &ps);
}

unsafe fn draw(dc: HDC, r: RECT, p: &Page) {
    let bg = ui::listbg();
    fill(dc, r, bg, 0);
    SetBkMode(dc, TRANSPARENT as i32);
    let old = SelectObject(dc, kept_font(18, 600, ui_face()) as _);
    let first = header(r.right);
    let search = search_box(r.right);
    let end = if r.right < sc(440) { r.right - sc(12) } else { search.left - sc(10) };
    let mid = if r.right < sc(440) { sc(25) } else { first / 2 };
    let mut width = RECT::default();
    DrawTextW(dc, w(title()).as_ptr(), -1, &mut width, DT_CALCRECT | DT_SINGLELINE);
    let after = (sc(20) + width.right).min(end - sc(50));
    text(dc, title(), rc(sc(18), 0, after, mid * 2), pal().text, DT_LEFT);
    if let Some(cat) = &p.catalog {
        let n = format!("{}{}", p.shown.len(), if cat.partial { "+" } else { "" });
        SelectObject(dc, kept_font(12, 600, ui_face()) as _);
        let tag = rc(after + sc(8), mid - sc(10), after + sc(49), mid + sc(10));
        fill(dc, tag, pal().active, sc(10));
        text(dc, &n, tag, pal().text, DT_CENTER);
    }
    fill(dc, search, pal().line, sc(8));
    fill(dc, rc(search.left + 1, search.top + 1, search.right - 1, search.bottom - 1), ui::pill(), sc(7));
    SelectObject(dc, kept_font(14, 400, winrust_common::style::icon_face()) as _);
    text(dc, ui::toolbar_glyph(ui::SEARCH, false), rc(search.left, search.top, search.left + sc(34), search.bottom), pal().dim, DT_CENTER);
    fill(dc, rc(sc(18), first - 1, r.right - sc(18), first), pal().line, 0);
    if p.shown.is_empty() {
        SelectObject(dc, kept_font(14, 400, ui_face()) as _);
        let msg = p.catalog.as_ref().map_or_else(|| t!("Загрузка…", "Loading…", es: "Buscando repositorios…"), catalog::Catalog::empty_message);
        text(dc, msg, rc(0, first, r.right, first + sc(90)), pal().dim, DT_CENTER);
    }
    if let Some(cat) = &p.catalog {
        for (k, &index) in p.shown.iter().skip(p.top).take(visible(r) + 1).enumerate() {
            let y = first + k as i32 * row_h();
            let b = rc(sc(10), y, r.right - sc(10), y + row_h());
            let i = p.top + k;
            if p.hot == Some(i) || i == p.selected {
                let selected = i == p.selected;
                fill(dc, rc(b.left, y + sc(2), b.right, b.bottom - sc(2)), if selected { mix(bg, pal().accent, 0.11) } else { pal().hover }, sc(8));
                if selected { fill(dc, rc(b.left, y + sc(15), b.left + sc(3), b.bottom - sc(15)), pal().accent, sc(2)); }
            }
            draw_row(dc, b, &cat.rows[index], p.checks[index]);
        }
    }
    SelectObject(dc, old);
}

unsafe fn draw_row(dc: HDC, r: RECT, row: &catalog::Repo, check: Check) {
    let (y, right) = ((r.top + r.bottom) / 2, r.right - sc(12));
    let full = right > sc(535);
    let light = winrust_common::style::style().light();
    let link = mix(pal().text, pal().accent, if light { 0.65 } else { 0.55 });
    let left = r.left + sc(if full { 46 } else { 12 });
    if full {
        SelectObject(dc, kept_font(17, 400, winrust_common::style::icon_face()) as _);
        text(dc, ui::REPO_GLYPH, rc(r.left, r.top, left, r.bottom), pal().dim, DT_CENTER);
    }
    let (label, color) = match check {
        Check::Waiting => (t!("Проверка…", "Checking…", es: "Revisando…").to_string(), pal().dim),
        Check::Failed => (t!("Нет данных", "Unavailable", es: "Sin datos").to_string(), pal().dim),
        Check::Done(s) if s.conflicts > 0 => (format!("{} {}", s.conflicts, t!("конфл.", "conflicts", es: "en conflicto")), ui::error_red()),
        Check::Done(s) if s.changed > 0 => {
            let word = if s.changed == 1 { t!("изменение", "change", es: "cambio") } else { t!("изменений", "changes", es: "cambios") };
            (format!("{} {word}", s.changed), if light { 0x005987 } else { 0x53BFE3 })
        }
        Check::Done(_) => (t!("Чисто", "Clean", es: "Sin cambios").to_string(), if light { 0x337219 } else { 0x71C051 }),
    };
    let chip = rc(right - sc(114), y - sc(12), right, y + sc(12));
    fill(dc, chip, mix(ui::listbg(), color, 0.13), sc(12));
    SelectObject(dc, kept_font(12, 600, ui_face()) as _);
    text(dc, &label, chip, color, DT_CENTER);
    let mut branch = row.branch.clone();
    if let Check::Done(s) = check {
        if s.ahead > 0 { branch.push_str(&format!("  ↑{}", s.ahead)); }
        if s.behind > 0 { branch.push_str(&format!("  ↓{}", s.behind)); }
    }
    let end = chip.left - sc(12);
    let x = if full { end - ((end - left) / 3).min(sc(215)) } else { end };
    SelectObject(dc, kept_font(15, 600, ui_face()) as _);
    text(dc, &row.name, rc(left, y - sc(22), x - sc(8), y), link, DT_LEFT);
    SelectObject(dc, kept_font(12, 400, ui_face()) as _);
    if full {
        text(dc, &row.parent, rc(left, y, x - sc(8), y + sc(21)), pal().dim, DT_LEFT);
        let ink = pal().dim;
        fill(dc, rc(x, y - sc(5), x + sc(1), y + sc(6)), ink, 0);
        fill(dc, rc(x, y, x + sc(8), y + sc(1)), ink, 0);
        fill(dc, rc(x + sc(7), y - sc(5), x + sc(8), y), ink, 0);
        for (dx, dy) in [(0, -5), (0, 5), (7, -5)] {
            let (cx, cy) = (x + sc(dx), y + sc(dy));
            fill(dc, rc(cx - sc(2), cy - sc(2), cx + sc(2), cy + sc(2)), ink, sc(2));
        }
        text(dc, &branch, rc(x + sc(17), r.top, end, r.bottom), pal().text, DT_LEFT);
    } else {
        text(dc, &branch, rc(left, y, end, y + sc(21)), pal().dim, DT_LEFT);
    }
    fill(dc, rc(r.left + sc(8), r.bottom - 1, right, r.bottom), pal().line, 0);
}
