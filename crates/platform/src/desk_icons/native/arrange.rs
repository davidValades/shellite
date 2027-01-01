//! What Windows does with the icons in its own view: size, grid, order and the menus for it.
use super::*;
use smooth_core::i18n::tr;
use smooth_core::icons::{By, Grid, Look, Size, Way};
use std::collections::HashSet;
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;

const SIZE: u32 = 0x9600;
const AUTO: u32 = 0x9610;
const GRID: u32 = 0x9611;
const SORT: u32 = 0x9620;
const REFRESH: u32 = 0x9630;
const PASTE: u32 = 0x9631;
const UNDO: u32 = 0x9632;
const REDO: u32 = 0x9633;

pub(super) fn dpi() -> i32 {
    // Like Windows: one size for all screens, that of the main one.
    util::monitors().iter().find(|m| m.primary).map_or(96, |m| (m.scale * 96.0).round() as i32)
}

impl List {
    pub(super) fn points(&self) -> Vec<(i32, i32)> {
        (0..self.entries.borrow().len()).map(|n| self.position(n as _).map(|p| (p.x, p.y)).unwrap_or_default()).collect()
    }
    /// The rows that stand somewhere else now.
    fn put_all(&self, to: &[(i32, i32)]) -> Vec<usize> {
        let mut moved = vec![];
        for (n, (now, to)) in self.points().into_iter().zip(to).enumerate() {
            if now != *to {
                let p = POINT { x: to.0, y: to.1 };
                self.send(LVM_SETITEMPOSITION32, n as _, &raw const p as isize);
                unsafe { NotifyWinEvent(EVENT_OBJECT_LOCATIONCHANGE, self.list, OBJID_CLIENT.0, n as i32 + 1) };
                moved.push(n);
            }
        }
        moved
    }

    /// The size of the pictures and of the places for them has changed.
    pub(super) fn measure(&self) {
        let (look, dpi) = (self.look.get(), self.dpi.get());
        let scaled = |v: i32| (v * dpi + 48) / 96;
        let px = scaled(look.size.pixels());
        let metric = |m| unsafe { GetSystemMetricsForDpi(m, dpi as u32) };
        // What is left below a picture of Windows is for the name.
        let cell = ((px + scaled(28)).max(metric(SM_CXICONSPACING)), px + (metric(SM_CYICONSPACING) - scaled(32)).max(scaled(34)));
        self.send(LVM_SETICONSPACING, 0, (cell.1 << 16 | cell.0) as isize);
        self.icon.set((px, cell.1));
        self.cell.set(cell);
        self.lay();
        // Pictures of what is in the files are in the old size.
        if self.work.px.swap(px, Ordering::AcqRel) != px {
            self.work.again();
        }
        if let Some(images) = art::of_windows(px) {
            self.work.art.store(0, Ordering::Release);
            self.images.replace(images);
            self.undress();
        } else if self.work.art.swap(px, Ordering::AcqRel) != px {
            self.work.again();
        }
    }
    pub(super) fn picture(&self, n: usize, image: i32) {
        let item = LVITEMW { mask: LVIF_IMAGE, iItem: n as i32, iImage: image, ..Default::default() };
        self.send(LVM_SETITEMW, 0, &raw const item as isize);
    }
    /// Those of Windows.
    fn undress(&self) {
        self.send(LVM_SETIMAGELIST, LVSIL_NORMAL as _, self.images.borrow().as_raw() as _);
        for (n, (_, e)) in self.entries.borrow().iter().enumerate() {
            self.picture(n, e.image);
        }
        self.own.take();
    }
    /// Pictures of our own, once they are all there.
    pub(super) fn dress(&self) {
        let (px, art) = (self.icon.get().0, self.work.art.load(Ordering::Acquire));
        let entries = self.entries.borrow();
        if art != 0 && entries.iter().any(|(_, e)| e.asked != art) {
            return;
        }
        if art == 0 && entries.iter().all(|(_, e)| e.thumb_at(px).is_none()) {
            drop(entries);
            if self.own.borrow().is_some() {
                self.undress();
            }
            return;
        }
        let Some(own) = art::list(px, entries.iter().map(|(_, e)| e), &self.images.borrow()) else { return };
        self.send(LVM_SETIMAGELIST, LVSIL_NORMAL as _, own.0 .0);
        for n in 0..entries.len() {
            self.picture(n, n as i32);
        }
        // Not before the list has let go of it.
        self.own.replace(Some(own));
    }
    pub(super) fn lay(&self) {
        let (cell, px) = (self.cell.get(), self.icon.get().0);
        self.grid.replace(Grid::new(&self.areas.borrow(), cell, ((cell.0 - px) / 2, (2 * self.dpi.get() + 48) / 96)));
    }
    fn lined(&self) -> bool {
        let l = self.look.get();
        (l.grid || l.auto) && !crate::desk_widgets::active()
    }

    /// Rows from here on are new. Each goes where it was, where it was dropped, or to the first free place.
    pub(super) fn settle(&self, start: usize) {
        if crate::desk_widgets::active() || start >= self.entries.borrow().len() {
            return;
        }
        let saved = self.work.layouts.lock().unwrap().get(&*self.layout.borrow()).cloned();
        let names: Vec<_> = self.places_from(start).into_iter().map(|(n, _)| (n, (-1, -1))).collect();
        let mut known: BTreeMap<usize, (i32, i32)> = saved.iter().flat_map(|s| smooth_core::session::put_back(&names, s, self.size())).map(|(n, p)| (n, self.fit(p.0, p.1))).collect();
        let grid = self.grid.borrow();
        let mut to = self.points();
        let mut expected = self.expected.borrow_mut();
        let mut taken: HashSet<_> = to[..start].iter().chain(known.values()).map(|p| grid.nearest(*p)).collect();
        let mut fresh = vec![];
        for (n, (name, _)) in names.iter().enumerate() {
            let file = Path::new(name).file_name().map(|f| f.to_string_lossy().to_lowercase());
            if let Some(at) = expected.iter().position(|(e, _)| Some(e) == file.as_ref()) {
                let p = expected.swap_remove(at).1;
                known.insert(n, if self.lined() { grid.free(p, &taken) } else { self.fit(p.0, p.1) });
                fresh.push(start + n);
            }
            let p = known.get(&n).copied().or_else(|| {
                fresh.push(start + n);
                grid.next(&taken)
            });
            if let Some(p) = p {
                taken.insert(grid.nearest(p));
                to[start + n] = p;
            }
        }
        drop((grid, expected));
        self.put_all(&to);
        // Without an arrangement to add to, it is not certain that there is none.
        if !fresh.is_empty() && saved.is_some() {
            self.keep(&fresh);
        }
    }
    /// These files are about to arrive here.
    pub(crate) fn expect(&self, files: &[PathBuf], at: POINT) {
        let half = self.icon.get().0 / 2;
        let one = |p: &PathBuf| p.file_name().map(|n| (n.to_string_lossy().to_lowercase(), (at.x - half, at.y - half)));
        self.expected.replace(files.iter().filter_map(one).collect());
    }

    pub(super) fn close_gaps(&self) {
        if self.look.get().auto && !crate::desk_widgets::active() {
            let now = self.points();
            let to = self.grid.borrow().close(&now);
            if to.len() == now.len() && to != now {
                self.keep(&self.put_all(&to));
            }
        }
    }
    /// Put them in this order. Those that have come since are the last.
    pub(super) fn seat(&self, order: &[String]) {
        let mut rows: Vec<usize> = (0..self.entries.borrow().len()).collect();
        let place: BTreeMap<&str, usize> = order.iter().enumerate().map(|(n, k)| (k.as_str(), n)).collect();
        rows.sort_by_key(|n| place.get(self.entries.borrow()[*n].0.as_str()).copied().unwrap_or(usize::MAX));
        let to = self.grid.borrow().seat(&rows);
        self.put_all(&to);
        self.keep(&rows);
    }
    /// `true` when the grid has decided where they go.
    pub(super) fn drop_lined(&self, from: POINT, to: POINT) -> bool {
        if !self.lined() {
            return false;
        }
        let (moved, now) = (self.selected().collect::<Vec<_>>(), self.points());
        let half = self.icon.get().0 / 2;
        if from != to {
            let to = {
                let grid = self.grid.borrow();
                if self.look.get().auto {
                    grid.inserted(&now, &moved, (to.x - half, to.y - half))
                } else {
                    grid.dropped(&now, &moved, (to.x - from.x, to.y - from.y))
                }
            };
            if to.len() == now.len() {
                self.put_all(&to);
            }
        }
        true
    }
    pub(super) fn step(&self, way: Way) {
        let moved: Vec<_> = self.selected().collect();
        if moved.is_empty() || crate::desk_widgets::active() {
            return;
        }
        if self.lined() {
            let to = self.grid.borrow().step(&self.points(), &moved, way);
            let Some(to) = to else { return };
            self.keep(&self.put_all(&to));
        } else {
            let (w, h) = self.cell.get();
            let (x, y) = match way {
                Way::Left => (-w / 4, 0),
                Way::Right => (w / 4, 0),
                Way::Up => (0, -h / 4),
                Way::Down => (0, h / 4),
            };
            let mut to = self.points();
            for n in moved {
                to[n] = self.fit(to[n].0 + x, to[n].1 + y);
            }
            self.keep(&self.put_all(&to));
        }
        self.close_gaps();
    }

    pub(crate) fn set_look(&self, look: Look) {
        let old = self.look.replace(look);
        if old == look {
            return;
        }
        *self.work.look.lock().unwrap() = Some(look);
        self.work.wake();
        self.send(WM_SETREDRAW, 0, 0);
        if old.size != look.size {
            self.measure();
        }
        self.line_up();
        self.send(WM_SETREDRAW, 1, 0);
        unsafe {
            let _ = InvalidateRect(Some(self.list), None, true);
        }
    }
    pub(super) fn line_up(&self) {
        if self.look.get().auto {
            self.close_gaps();
        } else if self.lined() {
            let now = self.points();
            let to = self.grid.borrow().align(&now);
            if to != now {
                self.keep(&self.put_all(&to));
            }
        }
    }
    pub(crate) fn sort(&self, by: By) {
        // Once more is the other way round.
        let back = self.sorted.get() == Some((by, false));
        self.sorted.set(Some((by, back)));
        *self.work.sort.lock().unwrap() = Some((by, back));
        self.work.again();
    }

    /// The lines that the shell only has for a view of its own. `paste`: that one is missing, too.
    pub(crate) fn extend(&self, m: HMENU, paste: bool, signs: &mut Vec<(u32, char)>) {
        unsafe {
            let look = self.look.get();
            let mark = |on| MF_STRING | if on { MF_CHECKED } else { Default::default() };
            let add = |m, flags, id: u32, text: &str| {
                let _ = AppendMenuW(m, flags, id as usize, &HSTRING::from(text));
            };
            let mut at = 0;
            let mut put = |flags, id: usize, text: &str| {
                let _ = InsertMenuW(m, at, MF_BYPOSITION | flags, id, &HSTRING::from(text));
                at += 1;
            };
            // With widgets among them the places are up to those.
            if !crate::desk_widgets::active() {
                if let (Ok(view), Ok(sort)) = (CreatePopupMenu(), CreatePopupMenu()) {
                    for (n, s) in Size::ALL.into_iter().enumerate() {
                        let text = [tr("Large"), tr("Medium"), tr("Small")][n];
                        add(view, mark(s == look.size), SIZE + n as u32, text);
                    }
                    let _ = AppendMenuW(view, MF_SEPARATOR, 0, None);
                    add(view, mark(look.auto), AUTO, tr("Auto arrange icons"));
                    add(view, mark(look.grid), GRID, tr("Align icons to grid"));
                    for (n, by) in By::ALL.into_iter().enumerate() {
                        let text = [tr("Name"), tr("Size"), tr("Item type"), tr("Date modified")][n];
                        add(sort, mark(self.sorted.get().is_some_and(|s| s.0 == by)), SORT + n as u32, text);
                    }
                    put(MF_POPUP, view.0 as _, tr("View"));
                    put(MF_POPUP, sort.0 as _, tr("Sort by"));
                }
            }
            put(MF_STRING, REFRESH as _, tr("Refresh"));
            if paste {
                let some = windows::Win32::System::DataExchange::IsClipboardFormatAvailable(windows::Win32::System::Ole::CF_HDROP.0 as u32).is_ok();
                put(MF_STRING | if some { Default::default() } else { MF_GRAYED }, PASTE as _, tr("Paste"));
            }
            let (undo, redo) = crate::desk_undo::ready();
            if undo {
                put(MF_STRING, UNDO as _, &format!("{}\tCtrl+Z", tr("Undo")));
            }
            if redo {
                put(MF_STRING, REDO as _, &format!("{}\tCtrl+Y", tr("Redo")));
            }
            put(MF_SEPARATOR, 0, "");
            signs.extend([(REFRESH, '\u{E72C}'), (PASTE, '\u{E77F}'), (UNDO, '\u{E7A7}'), (REDO, '\u{E7A6}')]);
        }
    }
    pub(crate) fn command(&self, i: &Icons, id: u32) -> bool {
        let look = self.look.get();
        match id {
            SIZE..AUTO => {
                if let Some(size) = Size::ALL.get((id - SIZE) as usize) {
                    self.set_look(Look { size: *size, ..look });
                }
            }
            AUTO => self.set_look(Look { auto: !look.auto, ..look }),
            GRID => self.set_look(Look { grid: !look.grid, ..look }),
            SORT..REFRESH => {
                if let Some(by) = By::ALL.get((id - SORT) as usize) {
                    self.sort(*by);
                }
            }
            REFRESH => self.work.refresh(),
            PASTE => {
                crate::desk_files::paste(i);
            }
            UNDO | REDO => crate::desk_undo::go(id == REDO),
            _ => return false,
        }
        true
    }

    /// Alt with an arrow moves what is selected, Alt and Enter shows what it is, and Ctrl with the wheel changes the size.
    pub(super) fn held_keys(&self, i: &Icons, m: &MSG) -> bool {
        if m.message == WM_MOUSEWHEEL && m.wParam.0 as u16 & 8 != 0 {
            let look = self.look.get();
            if !crate::desk_widgets::active() {
                self.set_look(Look { size: look.size.step((m.wParam.0 >> 16) as i16 > 0), ..look });
            }
            return true;
        }
        if m.message != WM_SYSKEYDOWN {
            return false;
        }
        match VIRTUAL_KEY(m.wParam.0 as _) {
            VK_LEFT => self.step(Way::Left),
            VK_RIGHT => self.step(Way::Right),
            VK_UP => self.step(Way::Up),
            VK_DOWN => self.step(Way::Down),
            VK_RETURN => {
                let _ = self.invoke(i, s!("properties"));
            }
            _ => return false,
        }
        true
    }
}
