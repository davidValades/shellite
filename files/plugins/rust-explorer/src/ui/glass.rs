//! What is chosen, what the pointer is on and what the keys act on, in the glass the folders share with the bar. What touches
//! is one piece: rows from top to bottom, the cells of a grid from side to side.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use shellite_look::glass::{self as glass, Light, Sheet};
pub(crate) use shellite_look::glass::Joined;
use winrust_common::style::{Style, followed, high_contrast, style};

thread_local! {
    static PLAIN: Cell<(u64, bool)> = const { Cell::new((0, false)) };
    static KEYS: Cell<bool> = const { Cell::new(false) };
    static TIGHT: Cell<bool> = const { Cell::new(false) }; // the picture touches the edge of the card: small corners only
    static ALIKE: Cell<Option<u32>> = const { Cell::new(None) }; // a grid is being drawn, on this colour
    static RUN: RefCell<Option<Run>> = const { RefCell::new(None) };
}

/// Not with a contrast theme, whose colours are the user's, nor in the looks of an older Windows. Asked at most once a second.
pub(crate) fn on() -> bool {
    let (at, plain) = PLAIN.get();
    let t = now();
    if at != 0 && t.saturating_sub(at) < 1000 { return !plain; }
    let plain = high_contrast() || matches!(style(), Style::Win98 | Style::Win7 | Style::Win7Dark);
    PLAIN.set((t.max(1), plain));
    !plain
}

fn light() -> Light {
    let p = pal();
    Light { light: style().light(), accent: p.accent, text: p.text, strength: glass::strength_of(followed()) }
}
fn to(r: RECT) -> windows::Win32::Foundation::RECT { windows::Win32::Foundation::RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom } }
unsafe fn piece(dc: HDC, mut sheet: Sheet, r: RECT, joined: Joined, opacity: f32) {
    if TIGHT.get() { sheet.corner = 5.0; }
    let dc = windows::Win32::Graphics::Gdi::HDC(dc);
    match ALIKE.get() {
        Some(ground) if ground as isize == CLR_NONE => glass::draw_card(dc, sheet, to(r), joined, scale()),
        Some(ground) => glass::draw_card_on(dc, sheet, to(r), joined, scale(), ground),
        None => glass::draw(dc, sheet, to(r), joined, scale(), opacity),
    }
}

/// A row or a cell of a grid. `r`: its card, on a joined side as far as its neighbour. Nothing if it is neither chosen nor
/// pointed at.
pub(crate) unsafe fn card(dc: HDC, r: RECT, sel: bool, hot: bool, focus: bool, joined: Joined) {
    if !on() {
        let bg = card_bg(sel, hot, focus);
        if bg != listbg() { fill(dc, r, bg, sc(10)); }
        if sel { fill(dc, rc(r.left, r.top + sc(8), r.left + sc(3), r.bottom - sc(8)), if focus { pal().accent } else { pal().dim }, sc(3)); }
        return;
    }
    let l = light();
    let sheet = match (sel, focus) {
        (true, true) => Sheet::chosen(l),
        (true, false) => Sheet::quiet(l),
        _ if hot => return piece(dc, Sheet::pointed(l), r, Joined::default(), 1.0),
        _ => return,
    };
    piece(dc, if hot { sheet.lit() } else { sheet }, r, joined, 1.0);
}
/// The colour of what is written small on a card: what is dim elsewhere would be lost there.
pub(crate) fn note(sel: bool, hot: bool) -> u32 {
    if sel { pal().text } else if hot { mix(pal().dim, pal().text, 0.45) } else { pal().dim }
}
/// An unselected item can still be under the box (Ctrl-drag). Give just that part the same ink as a name.
/// The clip follows the dirty strip so no changed letters are left behind when the box shrinks.
pub(crate) fn detail(list: HWND, sel: bool, hot: bool) -> (u32, Option<RECT>) {
    let band = if sel { None } else { marquee_rect_for(list).filter(|_| on()) };
    (note(sel, hot), band)
}
pub(crate) unsafe fn detail_text(dc: HDC, s: &str, r: RECT, (dim, band): (u32, Option<RECT>), flags: u32) {
    let Some(b) = band.filter(|b| b.left < r.right && b.top < r.bottom && b.right > r.left && b.bottom > r.top) else {
        return text(dc, s, r, dim, flags);
    };
    if b.left <= r.left && b.right >= r.right && b.top <= r.top && b.bottom >= r.bottom {
        return text(dc, s, r, pal().text, flags);
    }
    let saved = SaveDC(dc);
    ExcludeClipRect(dc, b.left, b.top, b.right, b.bottom);
    text(dc, s, r, dim, flags);
    RestoreDC(dc, saved);
    let saved = SaveDC(dc);
    IntersectClipRect(dc, b.left, b.top, b.right, b.bottom);
    text(dc, s, r, pal().text, flags);
    RestoreDC(dc, saved);
}
/// A place in the panel on the left: `here` and `hot` from 0 to 1, as they come and go.
pub(crate) unsafe fn place(dc: HDC, r: RECT, here: f32, hot: f32) {
    let l = light();
    piece(dc, Sheet::quiet(l), r, Joined::default(), here);
    piece(dc, Sheet::pointed(l), r, Joined::default(), hot);
}
/// Around what the keys act on.
pub(crate) unsafe fn ring(dc: HDC, r: RECT) {
    piece(dc, Sheet::ring(light()), r, Joined::default(), 1.0);
}
/// An icon on the wallpaper: white letters, whatever lies below. `name`: where that begins. Cut off at `clip`.
pub(crate) unsafe fn on_wallpaper(dc: HDC, r: RECT, name: i32, clip: RECT, sel: bool, hot: bool) {
    if !sel && !hot { return; }
    let l = Light { light: false, text: 0xFF_FFFF, ..light() };
    let sheet = match (sel, hot) { (true, true) => Sheet::chosen(l).lit(), (true, _) => Sheet::chosen(l), _ => Sheet::pointed(l) };
    let saved = SaveDC(dc);
    IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
    glass::draw_on_wallpaper(windows::Win32::Graphics::Gdi::HDC(dc), sheet, to(r), name, scale());
    RestoreDC(dc, saved);
}
/// A chosen icon or line of a group on the desktop. `dark`: what the group is painted with.
pub(crate) unsafe fn in_group(dc: HDC, r: RECT, dark: bool, text: u32, joined: Joined, opacity: f32) {
    let sheet = Sheet::chosen(Light { light: !dark, text, ..light() });
    piece(dc, if dark { sheet.over_wallpaper() } else { sheet }, r, joined, opacity);
}
/// The rectangle that chooses.
pub(crate) unsafe fn lasso(dc: HDC, r: RECT) {
    piece(dc, Sheet::lasso(light()), r, Joined::default(), 1.0);
}
/// How far the rectangle reaches past its edge, and how far into it there is more than its plain middle.
pub(crate) fn lasso_reach() -> i32 { sc(14) + 2 }

/// The keys or the mouse were used last: only after the keys does a ring show what they act on.
pub(crate) unsafe fn by_keys(list: HWND, keys: bool) {
    if KEYS.replace(keys) == keys { return; }
    redraw_item(list, SendMessageW(list, LVM_GETNEXTITEM, usize::MAX, LVNI_FOCUSED as isize));
}
/// Whether item `i` of `list` has that ring.
pub(crate) unsafe fn ringed(list: HWND, i: usize, focus: bool) -> bool {
    focus && KEYS.get() && SendMessageW(list, LVM_GETITEMSTATE, i, LVIS_FOCUSED as isize) != 0
}

/// Item `i` is chosen, or something is being dragged over it. A date heading never is.
pub(crate) unsafe fn chosen(list: HWND, i: isize) -> bool {
    i >= 0 && SendMessageW(list, LVM_GETITEMSTATE, i as usize, (LVIS_SELECTED | LVIS_DROPHILITED) as isize) != 0
        && !ST.with(|c| c.try_borrow().is_ok_and(|s| (s.main_list == list || s.glist == list) && s.rows.get(i as usize).is_some_and(|r| r.hdr)))
}
/// With which of its neighbours a chosen row is one piece. The card then reaches the edges of the row itself.
pub(crate) unsafe fn join_row(list: HWND, i: usize, row: RECT, card: &mut RECT) -> Joined {
    let joined = Joined { top: on() && chosen(list, i as isize - 1), bottom: on() && chosen(list, i as isize + 1), ..Default::default() };
    if joined.top { card.top = row.top; }
    if joined.bottom { card.bottom = row.bottom; }
    joined
}

/// The cell of item `i` in the icon views: as wide and high as all of them, however short its name is.
pub(crate) unsafe fn cell(list: HWND, i: isize) -> Option<RECT> {
    let view = SendMessageW(list, LVM_GETVIEW, 0, 0) as u32;
    cell_of(list, i, view, SendMessageW(list, LVM_GETITEMSPACING, small_view(view) as usize, 0))
}
fn small_view(view: u32) -> bool { view == LV_VIEW_SMALLICON || view == LV_VIEW_LIST }
/// `all`: how far the cells are from each other, as the list says it.
unsafe fn cell_of(list: HWND, i: isize, view: u32, all: isize) -> Option<RECT> {
    let small = small_view(view);
    let mut r = RECT { left: if small { LVIR_BOUNDS } else { LVIR_ICON } as i32, ..std::mem::zeroed() };
    if i < 0 || SendMessageW(list, LVM_GETITEMRECT, i as usize, &mut r as *mut _ as isize) == 0 || r.right <= r.left { return None; }
    let (w, h) = ((all & 0xFFFF) as i32, (all >> 16 & 0xFFFF) as i32);
    let left = if small { r.left } else { (r.left + r.right - w) / 2 };
    Some(rc(left, r.top, left + w, r.top + h))
}
/// The neighbour goes on where this cell ends: beside it, or in the columns of "List" below it.
fn touch(a: RECT, b: RECT) -> Option<bool> {
    let near = |x: i32, y: i32| (x - y).abs() <= 2;
    if near(a.top, b.top) && near(a.right, b.left) { Some(true) } else if near(a.left, b.left) && near(a.bottom, b.top) { Some(false) } else { None }
}
/// The card of a cell, and with which of its neighbours it is one piece.
unsafe fn join_cell(list: HWND, i: isize, cell_r: RECT, card: &mut RECT, view: u32, all: isize) -> Joined {
    let (columns, mut joined) = (view == LV_VIEW_LIST, Joined::default());
    let next = |k: isize| if chosen(list, k) { cell_of(list, k, view, all) } else { None };
    match next(i - 1).and_then(|n| touch(n, cell_r)) {
        Some(true) => (joined.left, card.left) = (true, cell_r.left),
        Some(false) if columns => (joined.top, card.top) = (true, cell_r.top),
        _ => {}
    }
    match next(i + 1).and_then(|n| touch(cell_r, n).map(|side| (side, n))) {
        Some((true, n)) => (joined.right, card.right) = (true, n.left),
        Some((false, n)) if columns => (joined.bottom, card.bottom) = (true, n.top),
        _ => {}
    }
    joined
}

// Only the stretch currently being painted. Asking an owner-data list for a rectangle can fetch and measure
// the label again. Keep each pair just for this paint, never across scrolling, renames or a change of scale.
struct Run {
    list: HWND,
    first: usize,
    cells: Vec<(RECT, RECT)>,
    bottom: i32,
}
// What is the same for every item of one paint.
#[derive(Clone, Copy)]
struct Frame { view: u32, all: isize, ground: u32, images: isize, w: i32, h: i32, font: isize, line: i32 }
thread_local!(static FRAME: Cell<Option<Frame>> = const { Cell::new(None) });
pub(crate) unsafe fn begin_grid(cd: &NMLVCUSTOMDRAW) -> LRESULT {
    let (dc, list) = (cd.nmcd.hdc, cd.nmcd.hdr.hwndFrom);
    let ask = |msg: u32, which: usize| SendMessageW(list, msg, which, 0);
    let view = ask(LVM_GETVIEW, 0) as u32;
    let images = ask(LVM_GETIMAGELIST, if view == LV_VIEW_ICON { LVSIL_NORMAL } else { LVSIL_SMALL } as usize);
    let (mut w, mut h) = (0, 0);
    if images != 0 && ImageList_GetIconSize(images as _, &mut w, &mut h) == 0 { (w, h) = (0, 0); }
    let font = ask(WM_GETFONT, 0);
    let old = SelectObject(dc, font as HGDIOBJ);
    let mut m: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(dc, &mut m);
    SelectObject(dc, old);
    FRAME.set(Some(Frame { view, all: ask(LVM_GETITEMSPACING, small_view(view) as usize), ground: ask(LVM_GETBKCOLOR, 0) as u32, images, w, h, font, line: m.tmHeight }));
    RUN.set(None);
    (CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT) as isize
}
impl Run {
    fn get(&self, list: HWND, i: usize) -> Option<(RECT, RECT, i32, Joined)> {
        let k = i.checked_sub(self.first)?;
        let &(icon, label) = self.cells.get(k)?;
        (self.list == list).then_some((icon, label, self.bottom, Joined { left: k > 0, right: k + 1 < self.cells.len(), ..Default::default() }))
    }
}
unsafe fn grid_run(list: HWND, i: usize, sel: bool) -> Option<(RECT, RECT, i32, Joined)> {
    if sel && let Some(hit) = RUN.with_borrow(|r| r.as_ref()?.get(list, i)) { return Some(hit); }
    let at = |k: usize, part: u32| {
        let mut r = RECT { left: part as i32, ..std::mem::zeroed() };
        (SendMessageW(list, LVM_GETITEMRECT, k, &mut r as *mut _ as isize) != 0).then_some(r)
    };
    let (icon, label) = (at(i, LVIR_ICON)?, at(i, LVIR_LABEL)?);
    if !sel { return Some((icon, label, label.bottom, Joined::default())); }
    let mut run = Run { list, first: i, cells: vec![(icon, label)], bottom: label.bottom };
    for step in [-1, 1] {
        let (mut k, mut last) = (i as isize + step, icon);
        while chosen(list, k) {
            let Some(next) = at(k as usize, LVIR_ICON) else { break };
            if (if step < 0 { touch(next, last) } else { touch(last, next) }) != Some(true) { break; }
            let Some(name) = at(k as usize, LVIR_LABEL) else { break };
            run.bottom = run.bottom.max(name.bottom);
            run.cells.push((next, name));
            last = next;
            k += step;
        }
        if step < 0 { run.cells.reverse(); run.first = (k + 1) as usize; }
    }
    let result = run.get(list, i);
    RUN.set(Some(run));
    result
}

/// An item of the icon views that is chosen, pointed at or has the keys: Windows would draw that in its own blue. Everything
/// lands on the pixels where Windows puts it. The others are left to Windows: None.
pub(crate) unsafe fn grid_item(cd: &NMLVCUSTOMDRAW) -> Option<LRESULT> {
    let (dc, list, i) = (cd.nmcd.hdc, cd.nmcd.hdr.hwndFrom, cd.nmcd.dwItemSpec);
    let (sel, focus) = (chosen(list, i as isize), GetFocus() == list);
    let hot = cd.nmcd.uItemState & CDIS_HOT != 0 || ROWHOT.get() == i as isize;
    let keys = SendMessageW(list, LVM_GETITEMSTATE, i, LVIS_FOCUSED as isize) != 0;
    if !(sel || hot || keys) || !on() { return None; }
    let at = |part: u32| {
        let mut r = RECT { left: part as i32, ..std::mem::zeroed() };
        SendMessageW(list, LVM_GETITEMRECT, i, &mut r as *mut _ as isize);
        r
    };
    let Frame { view, all, ground, images, w, h, font, line } = FRAME.get()?;
    let large = view == LV_VIEW_ICON;
    let (icon, label, own, card, joined) = if large {
        let (icon, label, bottom, joined) = grid_run(list, i, sel)?;
        let whole = rc(icon.left, icon.top, icon.right, icon.top + (all >> 16 & 0xFFFF) as i32);
        let mut own = cell_card(list, whole, true);
        own.bottom = own.bottom.min(bottom + sc(3));
        let mut card = own;
        if joined.left { card.left = whole.left; }
        if joined.right { card.right = whole.right; }
        (icon, label, own, card, joined)
    } else {
        let whole = cell_of(list, i as isize, view, all)?;
        let own = cell_card(list, whole, false);
        let mut card = own;
        let joined = if sel { join_cell(list, i as isize, whole, &mut card, view, all) } else { Joined::default() };
        (at(LVIR_ICON), at(LVIR_LABEL), own, card, joined)
    };
    TIGHT.set(!large);
    ALIKE.set(Some(ground));
    self::card(dc, card, sel, hot, focus, joined);
    ALIKE.set(None);
    if keys && focus && KEYS.get() { ring(dc, own); } // over the card, so not on a plain colour
    TIGHT.set(false);

    let mut name = [0u16; 512];
    let mut it: LVITEMW = std::mem::zeroed();
    (it.mask, it.iItem, it.stateMask) = (LVIF_TEXT | LVIF_IMAGE | LVIF_STATE, i as i32, LVIS_CUT);
    (it.pszText, it.cchTextMax) = (name.as_mut_ptr(), name.len() as i32);
    SendMessageW(list, LVM_GETITEMW, 0, &mut it as *mut _ as isize);
    if it.iImage >= 0 && w > 0 {
        let (x, y) = ((icon.left + icon.right - w) / 2, if large { icon.top + 2 } else { (icon.top + icon.bottom - h) / 2 });
        if it.state & LVIS_CUT != 0 { draw_dimmed(images, it.iImage, dc, x, y, w, h); } else { ImageList_Draw(images as _, it.iImage, dc, x, y, ILD_TRANSPARENT); }
    }
    if EDIT_ROW.get() != i as isize && !it.pszText.is_null() {
        let font = SelectObject(dc, font as HGDIOBJ);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, pal().text);
        let mut r = rc(label.left + 2, label.top, label.right - 2, label.bottom);
        // Looking for where to break a name takes longer than writing it: only if the list gave it a second line.
        let short = r.bottom - r.top < line * 2;
        let how = DT_NOPREFIX | DT_END_ELLIPSIS | if !large { DT_SINGLELINE | DT_VCENTER } else if short { DT_CENTER | DT_SINGLELINE } else { DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL };
        DrawTextW(dc, it.pszText, -1, &mut r, how);
        SelectObject(dc, font);
    }
    Some(CDRF_SKIPDEFAULT as isize)
}
/// The pictures of the grouped view have an empty strip on top, for the headings.
fn cell_card(list: HWND, cell_r: RECT, large: bool) -> RECT {
    let grouped = ST.with(|c| c.try_borrow().is_ok_and(|s| s.glist == list));
    if !large { return rc(cell_r.left, cell_r.top + 1, cell_r.right - sc(GRID_CARD_X), cell_r.bottom - 1); }
    if grouped { return rc(cell_r.left + 1, cell_r.top + sc(GROUP_HEAD_PAD - 2), cell_r.right - 1, cell_r.bottom - sc(GRID_CARD_BOTTOM)); }
    grid_card_rect(cell_r)
}

/// Repaints item `i` of any view, as far as its glass goes.
pub(crate) unsafe fn redraw_item(list: HWND, i: isize) {
    if i < 0 { return; }
    if SendMessageW(list, LVM_GETVIEW, 0, 0) as u32 == LV_VIEW_DETAILS { return redraw_row(list, i); }
    if let Some(r) = cell(list, i) { InvalidateRect(list, &r, 0); }
}
/// Items `from` to `to` were chosen or are not any more: with the ones beside them they may have become one piece, or several.
pub(crate) unsafe fn changed(list: HWND, from: isize, to: isize) {
    if !on() { return; }
    let view = SendMessageW(list, LVM_GETVIEW, 0, 0) as u32;
    let grid = view != LV_VIEW_DETAILS;
    // -1: all of them. Windows repaints the rows, but of a cell only the picture and the name.
    if from < 0 { if grid { InvalidateRect(list, ptr::null(), 0); } return; }
    if grid {
        // Past what is on the screen nothing has to be painted.
        let (top, page) = (SendMessageW(list, LVM_GETTOPINDEX, 0, 0), SendMessageW(list, LVM_GETCOUNTPERPAGE, 0, 0).max(16) * 2 + 8);
        if view == LV_VIEW_ICON && to - from > page { InvalidateRect(list, ptr::null(), 0); return; }
        let (a, b) = if view == LV_VIEW_LIST { (from.max(top), to.min(top + page)) } else { (from, to.min(from + 2000)) };
        for i in a..=b { redraw_item(list, i); }
        // A two-line name can change the height of the entire piece on either side of it.
        if view == LV_VIEW_ICON {
            for (end, step) in [(from, -1), (to, 1)] {
                let Some(mut last) = cell(list, end) else { continue };
                let mut k = end + step;
                while chosen(list, k) {
                    let Some(next) = cell(list, k) else { break };
                    if (if step < 0 { touch(next, last) } else { touch(last, next) }) != Some(true) { break; }
                    InvalidateRect(list, &next, 0);
                    last = next;
                    k += step;
                }
            }
            return;
        }
    }
    for i in [from - 1, to + 1] { if chosen(list, i) { redraw_item(list, i); } }
}

/// `LVN_ITEMCHANGED` or `LVN_ODSTATECHANGED` of a list with such items.
pub(crate) unsafe fn notified(lp: LPARAM) {
    let hdr = &*(lp as *const NMHDR);
    if hdr.code == LVN_ODSTATECHANGED {
        let o = &*(lp as *const NMLVODSTATECHANGE);
        if (o.uNewState ^ o.uOldState) & LVIS_SELECTED != 0 { changed(hdr.hwndFrom, o.iFrom as isize, o.iTo as isize); }
    } else {
        let v = &*(lp as *const NMLISTVIEW);
        if v.uChanged & LVIF_STATE != 0 && (v.uNewState ^ v.uOldState) & (LVIS_SELECTED | LVIS_DROPHILITED | LVIS_FOCUSED) != 0 { changed(hdr.hwndFrom, v.iItem as isize, v.iItem as isize); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_go_on_beside_or_below_each_other() {
        let at = |x: i32, y: i32| rc(x * 100, y * 80, x * 100 + 100, y * 80 + 80);
        assert_eq!(touch(at(0, 0), at(1, 0)), Some(true));
        assert_eq!(touch(at(0, 0), at(0, 1)), Some(false));
        assert_eq!(touch(at(3, 0), at(0, 1)), None, "the end of a row and the beginning of the next");
        assert_eq!(touch(at(0, 0), at(2, 0)), None);
    }

    /// What touches is one piece, without what is chosen in the middle it is two, and the pointer changes only its own cell.
    #[test]
    fn a_grid_joins_what_is_chosen_side_by_side() {
        unsafe extern "system" fn owner(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if m == WM_NOTIFY && (*(lp as *const NMHDR)).code == NM_CUSTOMDRAW { return list_draw(lp); }
            DefWindowProcW(h, m, wp, lp)
        }
        unsafe {
            init_scale();
            let (inst, cls) = (GetModuleHandleW(ptr::null()), w("RustExplorerGlassTest"));
            let wc = WNDCLASSW { lpfnWndProc: Some(owner), hInstance: inst, lpszClassName: cls.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(0, cls.as_ptr(), ptr::null(), WS_POPUP, 0, 0, 900, 400, ptr::null_mut(), ptr::null_mut(), inst, ptr::null());
            let list = CreateWindowExW(0, w("SysListView32").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | LVS_ICON | LVS_AUTOARRANGE, 0, 0, 800, 300, h, ptr::null_mut(), inst, ptr::null());
            let images = ImageList_Create(32, 32, ILC_COLOR32, 4, 4);
            SendMessageW(list, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, images as isize);
            SendMessageW(list, LVM_SETBKCOLOR, 0, listbg() as isize);
            SendMessageW(list, LVM_SETICONSPACING, 0, (120 << 16 | 100) as isize);
            for i in 0..5 {
                let mut name = if i == 2 { w("two\r\nlines") } else { w(&format!("f{i}")) };
                let it = LVITEMW { mask: LVIF_TEXT, iItem: i, pszText: name.as_mut_ptr(), ..std::mem::zeroed() };
                SendMessageW(list, LVM_INSERTITEMW, 0, &it as *const _ as isize);
            }
            ST.with_borrow_mut(|st| (st.thumbs, st.main_list) = (true, list));
            let set = |i: usize, sel: bool| {
                let it = LVITEMW { stateMask: LVIS_SELECTED, state: if sel { LVIS_SELECTED } else { 0 }, ..std::mem::zeroed() };
                SendMessageW(list, LVM_SETITEMSTATE, i, &it as *const _ as isize);
            };
            let screen = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, 800, 300);
            let old = SelectObject(dc, bmp as _);
            // Along a line through the cards above the name, and separately below a one-line name.
            let cells: Vec<RECT> = (0..5).map(|i| cell(list, i).unwrap()).collect();
            let y = cells[0].top + 20;
            let line = || {
                fill_rect_solid(dc, &rc(0, 0, 800, 300), listbg());
                SendMessageW(list, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
                (0..cells[4].right).map(|x| GetPixel(dc, x, y)).collect::<Vec<_>>()
            };
            let plain = line();
            let between = |i: usize| cells[i].right as usize; // where cell i ends and the next begins
            if on() {
                for i in 1..4 { set(i, true); }
                let one = line();
                let label_end = |i| {
                    let mut r = rc(LVIR_LABEL as i32, 0, 0, 0);
                    SendMessageW(list, LVM_GETITEMRECT, i, &mut r as *mut _ as isize);
                    r.bottom
                };
                let low = label_end(1) + sc(6);
                assert!(low < label_end(2));
                let x = cells[1].left + sc(15);
                assert_ne!(GetPixel(dc, x, low), listbg(), "the two-line neighbour makes the whole piece tall");
                let middle = one[((cells[2].left + cells[2].right) / 2) as usize];
                assert_ne!(middle, plain[between(1)]);
                assert!((between(1) - 6..between(2) + 6).all(|x| one[x] == middle), "no seam between the three");
                set(2, false);
                let two = line();
                assert_eq!(GetPixel(dc, x, low), listbg(), "a short name has no empty second line");
                assert_eq!(two[((cells[2].left + cells[2].right) / 2) as usize], listbg(), "the one in the middle is free");
                assert_ne!(two[between(1) - sc(GRID_CARD_X) as usize - 1], middle, "the first has an edge there again");
                ROWHOT.set(2);
                let hot = line();
                ROWHOT.set(-1);
                let differs: Vec<usize> = (0..hot.len()).filter(|&x| hot[x] != two[x]).collect();
                assert!(!differs.is_empty() && differs.iter().all(|&x| x as i32 >= cells[2].left && (x as i32) < cells[2].right), "{differs:?}");
            }
            SelectObject(dc, old);
            DeleteObject(bmp as _);
            DeleteDC(dc);
            ReleaseDC(ptr::null_mut(), screen);
            DestroyWindow(h);
            ImageList_Destroy(images);
        }
    }
}
