//! The menus of Windows, drawn by us. They stay what they are: the keyboard, the submenus, what other programs add to them and
//! what happens when one of the lines is chosen do not change.
//!
//! The window that owns the menu passes its messages on to `message`, and calls `opened` for `WM_INITMENUPOPUP` once Windows
//! has filled the menu in. `closed` belongs to `WM_EXITMENULOOP`.
use crate::{Look, ask::symbols, paint::*};
use std::cell::{Cell, RefCell};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::Threading::GetCurrentThreadId,
        UI::{Controls::*, HiDpi::*, WindowsAndMessaging::*},
    },
    core::*,
};

const ROW: f32 = 34.0;
const EDGE: f32 = 14.0;
const ICON: f32 = 28.0;
const PAD: f32 = 6.0;

struct Line {
    label: Vec<u16>,
    glyph: Option<char>,
    bitmap: HBITMAP,
    marks: [HBITMAP; 2], // not ticked, ticked
    break_: bool,
    sub: bool,
    strong: bool,
    /// What somebody else keeps with this line, which stays there, and what Windows calls the line then. The desktop does so.
    theirs: Option<(usize, u32)>,
    /// Not a line at all: the room that the frame of Windows is cut away from.
    room: bool,
}
struct Menus {
    look: Look,
    face: String,
    scale: f32,
    #[allow(clippy::vec_box)] // the menu keeps their addresses
    lines: Vec<Box<Line>>,
    brush: HBRUSH,
}
impl Drop for Menus {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.brush.into()) };
    }
}
thread_local! {
    static MENUS: RefCell<Option<Menus>> = const { RefCell::new(None) };
    static SHAPED: Cell<[(isize, i32, i32); 8]> = const { Cell::new([(0, 0, 0); 8]) };
}

/// What is cut away on every side: the light frame of Windows is three pixels wide, whatever the scale.
fn frame(k: f32) -> i32 { ((2.0 * k).round() as i32).max(3) }

/// The symbol for what the shell calls its commands. Those of other programs have none, or bring a picture.
pub fn glyph(verb: &str) -> Option<char> {
    Some(match verb.to_ascii_lowercase().as_str() {
        "open" | "explore" | "opennewwindow" => '\u{E8E5}',
        "runas" | "runasuser" => '\u{E7EF}',
        "openas" | "openwith" => '\u{E7AC}',
        "edit" => '\u{E70F}',
        "cut" => '\u{E8C6}',
        "copy" => '\u{E8C8}',
        "paste" => '\u{E77F}',
        "pastelink" | "link" => '\u{E71B}',
        "copyaspath" => '\u{E71B}',
        "delete" | "empty" => '\u{E74D}',
        "undelete" | "undo" => '\u{E7A7}',
        "redo" => '\u{E7A6}',
        "rename" => '\u{E8AC}',
        "properties" => '\u{E946}',
        "refresh" => '\u{E72C}',
        "print" => '\u{E749}',
        "windows.modernshare" | "windows.share" => '\u{E72D}',
        "pintohome" | "pintostartscreen" | "pintohomefile" => '\u{E718}',
        "unpinfromhome" => '\u{E77A}',
        "opencontaining" => '\u{E838}',
        "setdesktopwallpaper" | "personalize" => '\u{E771}',
        "display" => '\u{E7F4}',
        _ => return None,
    })
}

/// The lines of this menu become ours, but for those that somebody else draws. `glyph`: the symbol for a command, if any.
pub fn opened(m: HMENU, look: Look, face: &str, glyph: impl Fn(u32) -> Option<char>) {
    let look = look.raised();
    unsafe {
        MENUS.with_borrow_mut(|all| {
            let all = all.get_or_insert_with(|| {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                Menus { look, face: face.into(), scale: dx as f32 / 96.0, lines: vec![], brush: CreateSolidBrush(COLORREF(look.bg)) }
            });
            let info = MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_BACKGROUND, hbrBack: all.brush, ..Default::default() };
            let _ = SetMenuInfo(m, &info);
            let mut had = false;
            for pos in 0..GetMenuItemCount(Some(m)).max(0) as u32 {
                let mut i = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_ID | MIIM_DATA | MIIM_STATE | MIIM_SUBMENU | MIIM_STRING | MIIM_BITMAP | MIIM_CHECKMARKS,
                    ..Default::default()
                };
                if GetMenuItemInfoW(m, pos, true, &mut i).is_err() { continue; }
                had |= all.lines.iter().any(|l| l.room && std::ptr::from_ref(&**l) as usize == i.dwItemData);
                // Whoever draws a line themselves goes on doing so.
                if i.fType.0 & (MFT_OWNERDRAW.0 | MFT_BITMAP.0) != 0 { continue; }
                // These few are not pictures but numbers that stand for one.
                if [i.hbmpItem, i.hbmpChecked, i.hbmpUnchecked].iter().any(|b| !b.0.is_null() && picture(*b).is_none()) { continue; }
                let break_ = i.fType.0 & MFT_SEPARATOR.0 != 0;
                let mut label = vec![0u16; i.cch as usize + 1];
                if !break_ && (i.cch == 0 || GetMenuStringW(m, pos, Some(&mut label), MF_BYPOSITION) == 0) { continue; }
                label.pop();
                let l = Box::new(Line {
                    label, glyph: glyph(i.wID).filter(|_| !break_), bitmap: i.hbmpItem, marks: [i.hbmpUnchecked, i.hbmpChecked], break_,
                    sub: !i.hSubMenu.0.is_null(), strong: i.fState.0 & MFS_DEFAULT.0 != 0, room: false,
                    theirs: (i.dwItemData != 0).then_some((i.dwItemData, if i.hSubMenu.0.is_null() { i.wID } else { i.hSubMenu.0 as usize as u32 })),
                });
                i.fMask = MIIM_FTYPE | MIIM_DATA | MIIM_BITMAP;
                i.fType.0 |= MFT_OWNERDRAW.0;
                if l.theirs.is_none() { i.dwItemData = std::ptr::from_ref(&*l) as usize; }
                i.hbmpItem = HBITMAP::default(); // or Windows would draw it a second time
                if SetMenuItemInfoW(m, pos, true, &i).is_ok() { all.lines.push(l); }
            }
            if had { return; }
            for pos in [0, u32::MAX] {
                let l = Box::new(Line { label: vec![], glyph: None, bitmap: HBITMAP::default(), marks: [HBITMAP::default(); 2], break_: false, sub: false, strong: false, theirs: None, room: true });
                let i = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_FTYPE | MIIM_ID | MIIM_DATA | MIIM_STATE, fType: MFT_OWNERDRAW | MFT_SEPARATOR, fState: MFS_DISABLED, // the arrow keys pass over a separator only
                    dwItemData: std::ptr::from_ref(&*l) as usize, ..Default::default()
                };
                if InsertMenuItemW(m, pos, true, &i).is_ok() { all.lines.push(l); }
            }
        });
    }
}
/// Nothing is left of the menus that were open.
pub fn closed() {
    MENUS.set(None);
    SHAPED.set([(0, 0, 0); 8]);
}

/// The answer to a message about a line of ours; none about any other.
pub fn message(m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    MENUS.with_borrow(|all| unsafe {
        let all = all.as_ref()?;
        let ours = |data: usize, id: Option<u32>| all.lines.iter().find(|x| std::ptr::from_ref(&***x) as usize == data || x.theirs.is_some_and(|(d, i)| d == data && id.is_none_or(|id| id == i)));
        match m {
            WM_MEASUREITEM => {
                let i = &mut *(l.0 as *mut MEASUREITEMSTRUCT);
                if i.CtlType != ODT_MENU { return None; }
                let line = ours(i.itemData, Some(i.itemID))?;
                (i.itemWidth, i.itemHeight) = all.size(line);
                Some(LRESULT(1))
            }
            WM_DRAWITEM => {
                let d = &*(l.0 as *const DRAWITEMSTRUCT);
                if d.CtlType != ODT_MENU { return None; }
                shape(frame(all.scale), (16.0 * all.scale) as i32); // also those with lines of others
                all.draw(ours(d.itemData, Some(d.itemID))?, d);
                Some(LRESULT(1))
            }
            WM_MENUCHAR => letter(HMENU(l.0 as _), (w.0 & 0xFFFF) as u16, |data| ours(data, None).map(|l| l.label.clone())),
            _ => None,
        }
    })
}

/// The letter after `&`, which chooses the line.
fn key(label: &[u16]) -> Option<char> {
    let mut c = char::decode_utf16(label.iter().copied()).map(|c| c.unwrap_or(' '));
    while let Some(x) = c.next() {
        if x == '&' {
            match c.next()? {
                '&' => {}
                k => return k.to_lowercase().next(),
            }
        }
    }
    None
}
unsafe fn letter(m: HMENU, pressed: u16, label: impl Fn(usize) -> Option<Vec<u16>>) -> Option<LRESULT> {
    unsafe {
        let want = char::from_u32(pressed as u32)?.to_lowercase().next()?;
        let (mut here, mut hits) = (None, vec![]);
        for pos in 0..GetMenuItemCount(Some(m)).max(0) as u32 {
            let mut i = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_DATA | MIIM_STATE, ..Default::default() };
            if GetMenuItemInfoW(m, pos, true, &mut i).is_err() { continue; }
            if i.fState.0 & MFS_HILITE.0 != 0 { here = Some(pos); }
            if i.fState.0 & MFS_DISABLED.0 == 0 && label(i.dwItemData).is_some_and(|l| key(&l) == Some(want)) { hits.push(pos); }
        }
        let (pos, how) = match hits[..] {
            [] => return None,
            [one] => (one, MNC_EXECUTE),
            _ => (*hits.iter().find(|p| here.is_none_or(|h| **p > h)).unwrap_or(&hits[0]), MNC_SELECT),
        };
        Some(LRESULT((pos | how << 16) as isize))
    }
}

unsafe fn picture(b: HBITMAP) -> Option<BITMAP> {
    let mut i = BITMAP::default();
    (unsafe { GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some((&mut i as *mut BITMAP).cast())) } != 0).then_some(i)
}

impl Menus {
    fn px(&self, v: f32) -> i32 { (v * self.scale).round() as i32 }
    fn split(l: &Line) -> (String, String) {
        let s = String::from_utf16_lossy(&l.label);
        s.split_once('\t').map_or((s.clone(), String::new()), |(a, b)| (a.into(), b.into()))
    }
    unsafe fn size(&self, l: &Line) -> (u32, u32) {
        unsafe {
            if l.room { return (0, frame(self.scale) as u32); }
            if l.break_ { return (0, self.px(9.0) as u32); }
            let (label, hint) = Self::split(l);
            let dc = GetDC(None);
            let f = font(self.px(13.0), if l.strong { 600 } else { 400 }, &self.face);
            let old = SelectObject(dc, f.into());
            let wide = |s: &str| {
                if s.is_empty() { return 0; }
                let (mut r, mut t) = (RECT::default(), s.encode_utf16().collect::<Vec<u16>>());
                DrawTextW(dc, &mut t, &mut r, DT_CALCRECT | DT_SINGLELINE);
                r.right
            };
            let w = wide(&label) + if hint.is_empty() { 0 } else { wide(&hint) + self.px(24.0) };
            SelectObject(dc, old);
            let _ = DeleteObject(f.into());
            ReleaseDC(None, dc);
            ((w + self.px(EDGE + ICON + ICON + 4.0)) as u32, self.px(ROW) as u32)
        }
    }
    unsafe fn draw(&self, l: &Line, d: &DRAWITEMSTRUCT) {
        unsafe {
            let (dc, r, c) = (d.hDC, d.rcItem, &self.look);
            let saved = SaveDC(dc);
            fill(dc, &r, c.bg);
            if l.break_ {
                let y = (r.top + r.bottom) / 2;
                fill(dc, &RECT { left: r.left + self.px(PAD + 8.0), top: y, right: r.right - self.px(PAD + 8.0), bottom: y + 1 }, c.line);
            } else if !l.room {
                let off = d.itemState.0 & (ODS_GRAYED.0 | ODS_DISABLED.0) != 0;
                if has(d, ODS_SELECTED) && !off { round(dc, RECT { left: r.left + self.px(PAD), right: r.right - self.px(PAD), ..r }, 11.0 * self.scale, c.hover, c.bg, None); }
                let (front, soft) = if off { (mix(c.bg, c.dim, 0.55), mix(c.bg, c.dim, 0.55)) } else { (c.text, c.dim) };
                let signs = font(self.px(14.0), 400, symbols());
                let middle = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
                let at = RECT { left: r.left + self.px(EDGE), right: r.left + self.px(EDGE + 20.0), ..r };
                let end = RECT { left: r.right - self.px(EDGE + 20.0), right: r.right - self.px(EDGE), ..r };
                let ticked = has(d, ODS_CHECKED);
                let mark = l.marks[ticked as usize];
                if !l.bitmap.0.is_null() {
                    self.icon(dc, l.bitmap, at);
                } else if !mark.0.is_null() {
                    self.icon(dc, mark, at);
                } else if ticked {
                    text(dc, "\u{E73E}", at, signs, c.accent, middle | DT_CENTER);
                } else if let Some(g) = l.glyph {
                    text(dc, &g.to_string(), at, signs, soft, middle | DT_CENTER);
                }
                if l.sub { text(dc, "\u{E76C}", end, signs, soft, middle | DT_RIGHT); }
                let _ = DeleteObject(signs.into());

                let f = font(self.px(13.0), if l.strong { 600 } else { 400 }, &self.face);
                let (label, hint) = Self::split(l);
                let place = RECT { left: r.left + self.px(EDGE + ICON), right: if l.sub { end.left } else { end.right }, ..r };
                if !hint.is_empty() { text(dc, &hint, place, f, soft, middle | DT_RIGHT); }
                let under = if has(d, ODS_NOACCEL) { DT_HIDEPREFIX } else { DRAW_TEXT_FORMAT(0) };
                text(dc, &label, place, f, front, DT_SINGLELINE | DT_VCENTER | under);
                let _ = DeleteObject(f.into());
            }
            let _ = RestoreDC(dc, saved);
            // Or Windows would put its own arrow over ours.
            if l.sub { ExcludeClipRect(dc, r.left, r.top, r.right, r.bottom); }
        }
    }
    unsafe fn icon(&self, dc: HDC, b: HBITMAP, r: RECT) {
        unsafe {
            let Some(i) = picture(b) else { return };
            let side = self.px(16.0) as f32;
            let k = (side / i.bmWidth.max(1) as f32).min(side / i.bmHeight.max(1) as f32);
            let (w, h) = (((i.bmWidth as f32 * k).round() as i32).max(1), ((i.bmHeight as f32 * k).round() as i32).max(1));
            let (x, y) = ((r.left + r.right - w) / 2, (r.top + r.bottom - h) / 2);
            let from = CreateCompatibleDC(Some(dc));
            let old = SelectObject(from, b.into());
            if i.bmBitsPixel == 32 {
                let how = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
                let _ = AlphaBlend(dc, x, y, w, h, from, 0, 0, i.bmWidth, i.bmHeight, how);
            } else {
                let _ = StretchBlt(dc, x, y, w, h, Some(from), 0, 0, i.bmWidth, i.bmHeight, SRCCOPY);
            }
            SelectObject(from, old);
            let _ = DeleteDC(from);
        }
    }
}

/// Every menu that is open is a window of this thread: cut the frame away and round the corners, once for each size.
unsafe fn shape(cut: i32, corner: i32) {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let mut c = [0u16; 8];
            let n = GetClassNameW(h, &mut c).max(0) as usize;
            if String::from_utf16_lossy(&c[..n]) == "#32768" { (*(l.0 as *mut Vec<HWND>)).push(h); }
        }
        true.into()
    }
    unsafe {
        let mut all: Vec<HWND> = vec![];
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(each), LPARAM(&mut all as *mut _ as isize));
        for h in all {
            let mut r = RECT::default();
            let _ = GetWindowRect(h, &mut r);
            let now = (h.0 as isize, r.right - r.left, r.bottom - r.top);
            let mut had = SHAPED.get();
            if now.1 < 8 || now.2 < 8 || had.contains(&now) { continue; }
            let region = CreateRoundRectRgn(cut, cut, now.1 - cut, now.2 - cut, corner, corner);
            SetWindowRgn(h, Some(region), true); // it belongs to the window now
            had.rotate_left(1);
            had[7] = now;
            SHAPED.set(had);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_letter_of_a_line() {
        let k = |s: &str| key(&s.encode_utf16().collect::<Vec<_>>());
        assert_eq!((k("&Open"), k("Cu&T"), k("Salt && pepper"), k("Bread && &Butter"), k("&"), k("Plain")), (Some('o'), Some('t'), None, Some('b'), None, None));
    }
    #[test]
    fn a_menu_keeps_its_commands() {
        unsafe {
            let (m, sub) = (CreatePopupMenu().unwrap(), CreatePopupMenu().unwrap());
            AppendMenuW(sub, MF_STRING, 7, w!("Folder")).unwrap();
            AppendMenuW(m, MF_STRING, 5, w!("&Rename\tF2")).unwrap();
            AppendMenuW(m, MF_SEPARATOR, 0, None).unwrap();
            AppendMenuW(m, MF_POPUP, sub.0 as usize, w!("New")).unwrap();
            // The desktop keeps something with its lines.
            let kept = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_DATA, dwItemData: 77, ..Default::default() };
            SetMenuItemInfoW(m, 2, true, &kept).unwrap();
            let look = Look::default();
            opened(m, look, "Segoe UI", |id| (id == 5).then_some('x'));
            opened(m, look, "Segoe UI", |_| None); // the same menu again changes nothing
            assert_eq!((GetMenuItemCount(Some(m)), GetMenuItemID(m, 1), GetSubMenu(m, 3)), (5, 5, sub));
            // The first arrow down must not end on the room at the edge, where nothing is to be seen.
            for pos in [0, 4] { assert_ne!(GetMenuState(m, pos, MF_BYPOSITION) & MF_SEPARATOR.0, 0); }
            MENUS.with_borrow(|a| {
                let a = a.as_ref().unwrap();
                assert_eq!((a.lines.len(), a.lines[0].glyph, a.lines[2].sub), (5, Some('x'), true));
                assert_eq!(Menus::split(&a.lines[0]), ("&Rename".into(), "F2".into()));
                assert!(a.size(&a.lines[0]).0 > a.size(&a.lines[2]).0 && a.size(&a.lines[1]).1 < a.size(&a.lines[0]).1);
            });
            let mut size = MEASUREITEMSTRUCT { CtlType: ODT_MENU, itemID: sub.0 as usize as u32, itemData: 77, ..Default::default() };
            assert!(message(WM_MEASUREITEM, WPARAM(0), LPARAM(&mut size as *mut _ as isize)).is_some() && size.itemHeight > 20);
            size.itemID = 5;
            assert!(message(WM_MEASUREITEM, WPARAM(0), LPARAM(&mut size as *mut _ as isize)).is_none());
            let hit = letter(m, 'R' as u16, |d| MENUS.with_borrow(|a| a.as_ref()?.lines.iter().find(|l| std::ptr::from_ref(&***l) as usize == d).map(|l| l.label.clone())));
            assert_eq!(hit, Some(LRESULT((1 | MNC_EXECUTE << 16) as isize)));
            closed();
            DestroyMenu(m).unwrap();
        }
    }
}
