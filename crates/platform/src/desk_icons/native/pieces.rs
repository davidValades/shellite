//! The pictures of what is dragged: each icon with its name where it stands now, or a pile with their number.
use super::*;
use crate::desk_ghost::{self, Piece};
use windows::Win32::Graphics::Gdi::HFONT;

impl List {
    fn scaled(&self, v: i32) -> i32 {
        (v * self.dpi.get() + 48) / 96
    }
    /// The icon of this row as the list draws it, with the sign on top of it.
    pub(super) fn picture_of(&self, n: usize) -> Option<Pixels> {
        let (image, sign) = self.entries.borrow().get(n).map(|(_, e)| (e.image, e.sign))?;
        let image = if self.own.borrow().is_some() { n as i32 } else { image };
        let images = HIMAGELIST(self.send(LVM_GETIMAGELIST, LVSIL_NORMAL as _, 0));
        unsafe {
            let icon = ImageList_GetIcon(images, image, IMAGE_LIST_DRAW_STYLE(ILD_TRANSPARENT.0 | (sign as u32 & 15) << 8));
            if icon.is_invalid() {
                return None;
            }
            let picture = crate::image::from_hicon(icon);
            let _ = DestroyIcon(icon);
            picture
        }
    }
    fn piece(&self, n: usize, from: POINT) -> Option<Piece> {
        let (p, picture) = (self.position(n as _).ok()?, self.picture_of(n)?);
        let mut name = RECT { left: LVIR_LABEL as i32, ..Default::default() };
        self.send(LVM_GETITEMRECT, n as _, &raw mut name as isize);
        let room = self.scaled(6);
        let text = self.entries.borrow().get(n).map(|(_, e)| e.label.clone())?;
        let (font, color) = (HFONT(self.send(WM_GETFONT, 0, 0) as _), self.send(LVM_GETTEXTCOLOR, 0, 0) as u32);
        let size = (name.right - name.left, name.bottom - name.top);
        let label = if size.0 > 0 && size.1 > 0 { unsafe { desk_ghost::name(&text, font, color, size, room) } } else { None };
        let (mut l, mut t, mut r, mut b) = (p.x, p.y, p.x + picture.w as i32, p.y + picture.h as i32);
        if label.is_some() {
            (l, t, r, b) = (l.min(name.left - room), t.min(name.top - room), r.max(name.right + room), b.max(name.bottom + room));
        }
        let mut out = desk_ghost::empty(r - l, b - t);
        if let Some(label) = label {
            desk_ghost::lay(&mut out, &label, name.left - room - l, name.top - room - t);
        }
        desk_ghost::lay(&mut out, &picture, p.x - l, p.y - t);
        Some(Piece { at: (l - from.x, t - from.y), picture: out })
    }
    /// The one that was taken hold of stays below the pointer, and two others look out from behind it.
    fn pile(&self, rows: &[usize], held: usize, from: POINT) -> Option<Piece> {
        let front = self.picture_of(held)?;
        let p = self.position(held as _).ok()?;
        let (step, room) = (self.scaled(7), self.scaled(12));
        let behind: Vec<_> = rows.iter().filter(|n| **n != held).take(2).filter_map(|n| self.picture_of(*n)).collect();
        let (w, h) = (front.w as i32 + step * 2 + room, front.h as i32 + step * 2 + room);
        let mut out = desk_ghost::empty(w, h);
        let top = step * 2 + room;
        for (n, picture) in behind.iter().enumerate().rev() {
            let by = step * (n as i32 + 1);
            desk_ghost::lay(&mut out, picture, by, top - by);
        }
        desk_ghost::lay(&mut out, &front, 0, top);
        let font = HFONT(self.send(WM_GETFONT, 0, 0) as _);
        if let Some(count) = unsafe { desk_ghost::badge(rows.len(), font, desk_menu::dressed().1.accent, self.dpi.get() as f32 / 96.0) } {
            let x = w - count.w as i32;
            desk_ghost::lay(&mut out, &count, x, 0);
        }
        Some(Piece { at: (p.x - from.x, p.y - top - from.y), picture: out })
    }
    /// `held`: the row below the pointer, which is at `from`.
    pub(super) fn pieces(&self, held: usize, from: POINT) -> Vec<Piece> {
        let rows: Vec<usize> = self.selected().collect();
        if rows.len() > desk_ghost::MANY {
            return self.pile(&rows, if rows.contains(&held) { held } else { rows[0] }, from).into_iter().collect();
        }
        rows.into_iter().filter_map(|n| self.piece(n, from)).collect()
    }
    /// What is dragged is faint where it still stands.
    pub(super) fn lifted(&self, on: bool) {
        // The glass around them comes and goes with it, and is larger than what the list would draw again.
        for n in self.selected() {
            let mut r = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
            self.send(LVM_GETITEMRECT, n as _, &raw mut r as isize);
            let _ = unsafe { InvalidateRect(Some(self.list), Some(&r), true) };
        }
        if !on {
            return self.faint();
        }
        let state = LVITEMW { state: LVIS_CUT, stateMask: LVIS_CUT, ..Default::default() };
        for n in self.selected() {
            self.send(LVM_SETITEMSTATE, n as _, &raw const state as isize);
        }
    }
    /// Comes back when what is selected has been dropped, or not.
    pub(crate) unsafe fn drag(&self, i: &Icons, about: &NMLISTVIEW) {
        let Ok(data) = i.data() else { return };
        let pieces = self.pieces(about.iItem.max(0) as usize, about.ptAction);
        self.lifted(true);
        let font = HFONT(self.send(WM_GETFONT, 0, 0) as _);
        unsafe { desk_ghost::drag(&data, pieces, about.hdr.code == LVN_BEGINRDRAG, font, self.dpi.get() as f32 / 96.0) };
        self.lifted(false);
    }
}
