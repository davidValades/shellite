//! How the window looks: the colours and shapes of the folders, drawn with the brushes of `shellite_look`.
use super::*;
use winrust_common::file_icons as art;
use shellite_look::{Look, glass::{self, Joined, Light, Sheet}, paint as brush};
use windows::Win32::{Foundation::RECT as Rect, Graphics::Gdi as gdi};
use winrust_common::{files::{date_text, size_text}, style::{card, followed, high_contrast, mix}};

pub(crate) const HEAD: i32 = 30;
pub(crate) const ROW: i32 = 34;
const RADIUS: f32 = 10.0;

/// The steps from the window to what lies in it, as in `ui/mod.rs` of the folders.
pub(crate) fn list() -> u32 { if style().light() { card() } else { mix(pal().bg, 0, 0.22) } }
pub(crate) fn pill() -> u32 { if style().light() { mix(pal().bg, pal().text, 0.06) } else { mix(pal().bg, 0, 0.35) } }
pub(crate) fn look() -> Look {
    let p = pal();
    Look { light: style().light(), bg: p.bg, line: p.line, hover: p.hover, active: p.active, accent: p.accent, text: p.text, dim: p.dim }
}

fn rect(r: &RECT) -> Rect { Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom } }
unsafe fn fill(dc: HDC, r: &RECT, c: u32) { brush::fill(gdi::HDC(dc), &rect(r), c) }
unsafe fn round(v: &View, dc: HDC, r: &RECT, radius: f32, c: u32, back: u32, ring: Option<(u32, f32)>) {
    let k = v.dpi as f32 / 96.0;
    brush::round(gdi::HDC(dc), rect(r), radius * k, c, back, ring.map(|(c, w)| (c, w * k)));
}
unsafe fn text(dc: HDC, s: &str, r: &RECT, f: HFONT, c: u32, align: u32) {
    brush::text(gdi::HDC(dc), s, rect(r), gdi::HFONT(f), c, gdi::DRAW_TEXT_FORMAT(align | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX));
}

/// All at once, or it would flicker under the pointer. `f` gets a place that begins at 0, 0.
pub(crate) unsafe fn whole(dc: HDC, r: &RECT, f: impl FnOnce(HDC, RECT)) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w <= 0 || h <= 0 { return; }
    let (to, bmp) = (CreateCompatibleDC(dc), CreateCompatibleBitmap(dc, w, h));
    let old = SelectObject(to, bmp);
    f(to, RECT { left: 0, top: 0, right: w, bottom: h });
    BitBlt(dc, r.left, r.top, w, h, to, 0, 0, SRCCOPY);
    SelectObject(to, old);
    DeleteObject(bmp);
    DeleteDC(to);
}

/// The window itself: what lies behind the list and around what is typed.
pub(crate) unsafe fn window(h: HWND, v: &View, dc: HDC) {
    let mut all = RECT::default();
    GetClientRect(h, &mut all);
    let l = lay(v, &all);
    let focus = GetFocus();
    whole(dc, &all, |dc, all| {
        let p = pal();
        fill(dc, &all, p.bg);
        round(v, dc, &l.list, RADIUS, list(), p.bg, None);
        for (r, id) in [(&l.address, LOCATION), (&l.search, QUERY), (&l.name, NAME)] {
            let on = !focus.is_null() && GetDlgItem(h, id) == focus;
            round(v, dc, r, RADIUS, pill(), p.bg, on.then_some((p.accent, 1.5)));
        }
        let folder = RECT { left: l.address.left + v.px(10), right: l.address.left + v.px(38), ..l.address };
        text(dc, art::FOLDER, &folder, v.glyphs, if GetDlgItem(h, LOCATION) == focus { p.accent } else { p.dim }, DT_CENTER);
        let glass = RECT { right: l.search.left + v.px(38), ..l.search };
        text(dc, art::SEARCH, &glass, v.glyphs, p.dim, DT_CENTER);
        let line = RECT { left: l.list.left, top: l.list.top + v.px(HEAD), right: l.list.right, bottom: l.list.top + v.px(HEAD) + 1 };
        fill(dc, &line, p.line);
    });
}

/// System image lists belong to the shell. Centre their native size in the same slot as the glyph.
unsafe fn picture(dc: HDC, icon: Option<(isize, i32)>, slot: &RECT) -> bool {
    let Some((list, at)) = icon.filter(|&(list, at)| list != 0 && at >= 0) else { return false };
    let (mut width, mut height) = (0, 0);
    ImageList_GetIconSize(list as _, &mut width, &mut height) != 0
        && ImageList_Draw(list as _, at, dc, (slot.left + slot.right - width) / 2, (slot.top + slot.bottom - height) / 2, ILD_TRANSPARENT) != 0
}

/// Where the date and the size begin and end in a line of this width.
pub(crate) fn columns(v: &View, width: i32) -> [(i32, i32); 3] {
    let size = width - v.px(104);
    let date = size - v.px(140);
    [(0, date), (date, size), (size, width)]
}

pub(crate) unsafe fn draw(v: &View, item: &DRAWITEMSTRUCT) {
    let id = item.CtlID as i32;
    whole(item.hDC, &item.rcItem, |dc, r| if id == LIST { row(v, item, dc, r) } else { button(v, item, dc, r) });
}

/// Whether line `i` of the list is chosen, and where it is.
unsafe fn beside(list: HWND, i: i32) -> Option<RECT> {
    let mut r = RECT::default();
    (i >= 0 && SendMessageW(list, LB_GETSEL, i as usize, 0) > 0 && SendMessageW(list, LB_GETITEMRECT, i as usize, (&raw mut r) as isize) != LB_ERR as isize).then_some(r)
}

/// What is chosen and pointed at, as in the folders: lines that touch are one piece of glass.
unsafe fn plate(v: &View, item: &DRAWITEMSTRUCT, dc: HDC, r: &RECT, chosen: bool, over: bool) {
    let (above, below) = (beside(item.hwndItem, item.itemID as i32 - 1), beside(item.hwndItem, item.itemID as i32 + 1));
    if item.itemAction & ODA_SELECT != 0 {
        // They have lost or got a neighbour, and with it the edge between them.
        for near in [&above, &below].into_iter().flatten() { InvalidateRect(item.hwndItem, near, 0); }
    }
    if !chosen && !over { return; }
    let joined = Joined { top: chosen && above.is_some(), bottom: chosen && below.is_some(), ..Default::default() };
    let inner = RECT { left: v.px(4), top: if joined.top { r.top } else { v.px(1) }, right: r.right - v.px(4), bottom: if joined.bottom { r.bottom } else { r.bottom - v.px(1) } };
    // The list keeps its colour while a name is typed: it is what will be opened. Without the window it does not.
    let sheet = match chosen { true if GetActiveWindow().is_null() => Sheet::quiet(light()), true => Sheet::chosen(light()), false => Sheet::pointed(light()) };
    piece(v, dc, &inner, if chosen && over { sheet.lit() } else { sheet }, joined);
}
fn light() -> Light { Light { light: style().light(), accent: pal().accent, text: pal().text, strength: glass::strength_of(followed()) } }
unsafe fn piece(v: &View, dc: HDC, r: &RECT, sheet: Sheet, joined: Joined) { glass::draw(gdi::HDC(dc), sheet, rect(r), joined, v.dpi as f32 / 96.0, 1.0) }

unsafe fn row(v: &View, item: &DRAWITEMSTRUCT, dc: HDC, r: RECT) {
    let p = pal();
    fill(dc, &r, list());
    let Some(&i) = v.visible.borrow().get(item.itemID as usize) else { return };
    let rows = v.rows.borrow();
    let one = &rows[i];
    let (chosen, over) = (item.itemState & ODS_SELECTED != 0, v.over.get() == (LIST, item.itemID as i32));
    let plain = high_contrast();
    if !plain && (chosen || over || item.itemAction & ODA_SELECT != 0) {
        plate(v, item, dc, &r, chosen, over);
    } else if chosen || over {
        let inner = RECT { left: v.px(4), top: v.px(1), right: r.right - v.px(4), bottom: r.bottom - v.px(1) };
        round(v, dc, &inner, 6.0, if chosen { mix(list(), p.accent, 0.2) } else { mix(list(), p.text, 0.05) }, list(), None);
        if chosen { round(v, dc, &RECT { left: v.px(4), top: v.px(9), right: v.px(7), bottom: r.bottom - v.px(9) }, 1.5, p.accent, list(), None); }
    }
    if !plain && item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0 {
        piece(v, dc, &RECT { left: v.px(4), top: v.px(1), right: r.right - v.px(4), bottom: r.bottom - v.px(1) }, Sheet::ring(light()), Joined::default());
    }
    let slot = RECT { left: v.px(12), right: v.px(36), ..r };
    if !picture(dc, v.icons.row(&v.current.borrow(), one), &slot) {
        text(dc, if one.dir { art::FOLDER } else { art::DOCUMENT }, &slot, v.glyphs, p.dim, DT_CENTER);
    }
    // Below their heads, whether there is a bar to scroll with or not.
    let mut whole = RECT::default();
    GetWindowRect(item.hwndItem, &mut whole);
    let [name, date, size] = columns(v, whole.right - whole.left - v.px(16));
    text(dc, &one.name, &RECT { left: v.px(44), right: name.1 - v.px(8), ..r }, v.font, p.text, DT_LEFT);
    let note = if chosen { p.text } else if over { mix(p.dim, p.text, 0.45) } else { p.dim };
    text(dc, &date_text(one.time), &RECT { left: date.0, right: date.1, ..r }, v.font, note, DT_LEFT);
    if !one.dir { text(dc, &size_text(one.size), &RECT { left: size.0, right: size.1 - v.px(14), ..r }, v.font, note, DT_RIGHT); }
}

unsafe fn button(v: &View, item: &DRAWITEMSTRUCT, dc: HDC, r: RECT) {
    let (p, id) = (pal(), item.CtlID as i32);
    let has = |s: u32| item.itemState & s != 0;
    let (off, down, over) = (has(ODS_DISABLED), has(ODS_SELECTED), v.over.get().0 == id);
    let ring = |c: u32| (has(ODS_FOCUS) && !has(ODS_NOFOCUSRECT)).then_some((c, 1.5));
    let step = |c: u32| if down { mix(c, p.bg, 0.25) } else if over { mix(c, p.text, 0.12) } else { c };
    let label = text_of(item.hwndItem);
    match id {
        SORT..PLACE => {
            fill(dc, &r, list());
            let (col, up) = v.order.get();
            let mine = col as i32 == id - SORT;
            let label = if mine { format!("{label}  {}", if up { "↑" } else { "↓" }) } else { label };
            let c = if mine || over { p.text } else { p.dim };
            let r = RECT { left: if id == SORT { v.px(16) } else { 0 }, right: r.right - if id == SORT + 2 { v.px(14) } else { 0 }, ..r };
            text(dc, &label, &r, if mine { v.bold } else { v.font }, c, if id == SORT + 2 { DT_RIGHT } else { DT_LEFT });
        }
        PLACE..PLACES => {
            fill(dc, &r, p.bg);
            let index = (id - PLACE) as usize;
            let Some(place) = v.places.get(index) else { return };
            let here = v.active_place.get() == Some(index);
            let plain = high_contrast();
            if (here || over) && !plain { piece(v, dc, &r, if here { Sheet::quiet(light()) } else { Sheet::pointed(light()) }, Joined::default()); }
            if plain && (here || over) || ring(0).is_some() { round(v, dc, &r, 8.0, if here { p.active } else if over { p.hover } else { p.bg }, p.bg, ring(p.accent)); }
            if here && plain { round(v, dc, &RECT { left: 0, top: v.px(8), right: v.px(3), bottom: r.bottom - v.px(8) }, 1.5, p.accent, p.active, None); }
            let slot = RECT { left: v.px(10), right: v.px(40), ..r };
            if !picture(dc, v.icons.place(index, &place.0), &slot) {
                text(dc, place.2, &slot, v.glyphs, if here { p.accent } else { p.dim }, DT_CENTER);
            }
            text(dc, &label, &RECT { left: v.px(48), right: r.right - v.px(8), ..r }, v.font, if here || over { p.text } else { p.dim }, DT_LEFT);
        }
        BACK | UP => {
            fill(dc, &r, p.bg);
            if !off { round(v, dc, &r, 8.0, if over || down { p.hover } else { p.bg }, p.bg, ring(p.accent)); }
            text(dc, if id == BACK { art::BACK } else { art::UP }, &r, v.glyphs, if off { mix(p.dim, p.bg, 0.45) } else { p.text }, DT_CENTER);
        }
        _ => {
            fill(dc, &r, p.bg);
            let main = id == IDOK;
            let c = if main { p.accent } else if id == NATIVE { p.bg } else { p.hover };
            let c = step(c);
            let front = if main { brush::ink(c) } else if id == NATIVE && !over { p.dim } else { p.text };
            round(v, dc, &r, RADIUS, c, p.bg, ring(if main { p.text } else { p.accent }));
            if id == NEW_FOLDER {
                text(dc, art::NEW, &RECT { left: v.px(10), right: v.px(34), ..r }, v.glyphs, front, DT_CENTER);
                text(dc, &label, &RECT { left: v.px(40), right: r.right - v.px(8), ..r }, v.font, front, DT_LEFT);
            } else if id == TYPES {
                text(dc, &label, &RECT { left: v.px(14), right: r.right - v.px(36), ..r }, v.font, front, DT_LEFT);
                text(dc, art::DOWN, &RECT { left: r.right - v.px(34), right: r.right - v.px(8), ..r }, v.glyphs, p.dim, DT_CENTER);
            } else {
                text(dc, &label, &RECT { left: v.px(8), right: r.right - v.px(8), ..r }, if id == NATIVE { v.font } else { v.bold }, front, DT_CENTER);
            }
        }
    }
}
fn text_of(h: HWND) -> String { unsafe { window::text(h) } }
