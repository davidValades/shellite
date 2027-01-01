//! What Windows does with the icons in its own view: size, grid, order and the menus for it.
use super::*;
use smooth_core::i18n::tr;
use smooth_core::icons::{By, Grid, Look, Size, Way};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Gdi::ClientToScreen;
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

/// Where everything stands while these are dragged, and the places of those that stay.
pub(super) struct Standing {
    now: Vec<(i32, i32)>,
    moved: Vec<usize>,
    others: Vec<bool>,
}

/// A file on its way here.
pub(super) struct Coming {
    place: (i32, i32),
    /// When something was last heard of this drop. All of its files share it.
    pub(super) heard: Rc<Cell<Instant>>,
}
/// A copy that Windows makes on its own does not say when it was stopped. Having brought nothing for so long, it brings nothing more.
pub(super) const PATIENCE: Duration = Duration::from_secs(60);

fn drop_name(path: &Path) -> Option<String> {
    path.file_name().map(|f| f.to_string_lossy().to_lowercase())
}

impl List {
    pub(super) fn points(&self) -> Vec<(i32, i32)> {
        (0..self.entries.borrow().len()).map(|n| self.position(n as _).map(|p| (p.x, p.y)).unwrap_or_default()).collect()
    }
    /// The rows that stand somewhere else now.
    pub(super) fn put_all(&self, to: &[(i32, i32)]) -> Vec<usize> {
        let mut moved = vec![];
        for (n, (now, to)) in self.points().into_iter().zip(to).enumerate() {
            if now != *to {
                self.place_at(n, *to);
                moved.push(n);
            }
        }
        moved
    }
    pub(super) fn place_at(&self, n: usize, to: (i32, i32)) {
        if self.position(n as _).is_ok_and(|p| (p.x, p.y) == to) {
            return;
        }
        self.standing.take();
        let p = POINT { x: to.0, y: to.1 };
        self.send(LVM_SETITEMPOSITION32, n as _, &raw const p as isize);
        unsafe { NotifyWinEvent(EVENT_OBJECT_LOCATIONCHANGE, self.list, OBJID_CLIENT.0, n as i32 + 1) };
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
        self.standing.take();
        self.grid.replace(Grid::new(&self.areas.borrow(), self.cell.get(), self.inset()));
    }
    /// From the corner of a place to that of the picture in it.
    fn inset(&self) -> (i32, i32) {
        ((self.cell.get().0 - self.icon.get().0) / 2, (2 * self.dpi.get() + 48) / 96)
    }
    fn lined(&self) -> bool {
        let l = self.look.get();
        (l.grid || l.auto) && !crate::desk_widgets::active()
    }

    /// Rows from here on are new. Each goes where it was, where it was dropped, or to the first free place.
    pub(super) fn settle(&self, start: usize) {
        self.forget_overdue();
        let widgets = crate::desk_widgets::active();
        if start >= self.entries.borrow().len() || widgets && self.expected.borrow().is_empty() {
            return;
        }
        // Widgets restore their own layout. Only place the files we were just asked to put here.
        let saved = if widgets { None } else { self.work.layouts.lock().unwrap().get(&*self.layout.borrow()).cloned() };
        let names: Vec<_> = self.places_from(start).into_iter().map(|(n, _)| (n, (-1, -1))).collect();
        let mut known: BTreeMap<usize, (i32, i32)> = saved.iter().flat_map(|s| smooth_core::session::put_back(&names, s, self.size())).map(|(n, p)| (n, self.fit(p.0, p.1))).collect();
        let grid = self.grid.borrow();
        let mut to = self.points();
        let mut expected = self.expected.borrow_mut();
        let mut taken: HashSet<_> = to[..start].iter().chain(known.values()).map(|p| grid.nearest(*p)).collect();
        let mut fresh = vec![];
        for (n, (name, _)) in names.iter().enumerate() {
            if let Some(c) = drop_name(Path::new(name)).and_then(|file| expected.remove(&file)) {
                c.heard.set(Instant::now());
                known.insert(n, self.place_new(&grid, c.place, &taken));
                fresh.push(start + n);
            } else if widgets {
                continue;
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
        if widgets && !fresh.is_empty() {
            crate::desk_widgets::dropped(fresh.iter().map(|n| names[*n - start].0.clone()));
        } else if !fresh.is_empty() && saved.is_some() {
            self.keep(&fresh);
        }
    }
    /// Where something goes that arrives here.
    fn place_new(&self, grid: &Grid, p: (i32, i32), taken: &HashSet<(i32, i32)>) -> (i32, i32) {
        if self.lined() || taken.contains(&grid.nearest(p)) {
            grid.free(p, taken)
        } else {
            self.fit(p.0, p.1)
        }
    }
    /// Nothing is dragged any more.
    pub(crate) fn forget_standing(&self) {
        self.standing.take();
    }
    fn dropped_at(&self, at: POINT) -> (i32, i32) {
        let half = self.icon.get().0 / 2;
        (at.x - half, at.y - half)
    }
    /// So many that are not here yet are dropped here: where `settle` is going to put them.
    pub(crate) fn arriving(&self, count: usize, at: POINT) -> Vec<(i32, i32)> {
        let (grid, mut all) = (self.grid.borrow(), self.points());
        let old = all.len();
        let mut taken: HashSet<_> = all.iter().map(|p| grid.nearest(*p)).collect();
        for _ in 0..count {
            let p = self.place_new(&grid, self.dropped_at(at), &taken);
            taken.insert(grid.nearest(p));
            all.push(p);
        }
        if self.look.get().auto && !crate::desk_widgets::active() {
            all = grid.close(&all);
        }
        all.split_off(old.min(all.len()))
    }
    /// These places, as they are shown while something is dragged.
    pub(crate) fn shown(&self, places: Vec<(i32, i32)>, onto: bool) -> crate::desk_landing::Landing {
        let inset = self.inset();
        let mut origin = POINT::default();
        unsafe {
            let _ = ClientToScreen(self.list, &mut origin);
            let desktop = util::id(GetAncestor(self.list, GA_ROOT));
            let places = places.into_iter().map(|p| (p.0 - inset.0 + origin.x, p.1 - inset.1 + origin.y)).collect();
            crate::desk_landing::Landing { places, size: self.cell.get(), onto, desktop }
        }
    }
    /// An arrival and an unrelated deletion in one refresh are not a rename.
    pub(super) fn expects(&self, key: &str) -> bool {
        self.forget_overdue();
        drop_name(Path::new(key)).is_some_and(|file| self.expected.borrow().contains_key(&file))
    }
    /// Several drops can precede one refresh. Only a second drop of the same name replaces its place.
    pub(crate) fn expect(&self, files: &[PathBuf], at: POINT) {
        self.forget_overdue();
        let (place, heard) = (self.dropped_at(at), Rc::new(Cell::new(Instant::now())));
        self.expected.borrow_mut().extend(files.iter().filter_map(|f| Some((drop_name(f)?, Coming { place, heard: heard.clone() }))));
    }
    /// This drop is over, done or not. What is not in the folder by now was stopped, skipped or went wrong.
    pub(crate) fn expect_no_more(&self, files: &[PathBuf], dir: &Path) {
        let mut expected = self.expected.borrow_mut();
        for f in files {
            let there = f.file_name().is_some_and(|n| dir.join(n).symlink_metadata().is_ok());
            if let Some(name) = drop_name(f).filter(|_| !there) {
                expected.remove(&name);
            }
        }
    }
    fn forget_overdue(&self) {
        self.expected.borrow_mut().retain(|_, c| c.heard.get().elapsed() < PATIENCE);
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
    /// Where they stand once what is selected has been dragged from here to there: each row that may have another place then. This
    /// is shown while it is dragged, and done when it is dropped.
    pub(super) fn landing(&self, moved: &[usize], from: POINT, to: POINT) -> Vec<(usize, (i32, i32))> {
        let by = (to.x - from.x, to.y - from.y);
        if !self.lined() {
            let one = |n: usize| self.position(n as _).ok().map(|p| (n, self.fit(p.x + by.0, p.y + by.1)));
            return moved.iter().copied().filter_map(one).collect();
        }
        let grid = self.grid.borrow();
        let mut standing = self.standing.borrow_mut();
        let s = match &mut *standing {
            Some(s) if s.moved == moved => s,
            old => {
                let now = self.points();
                old.insert(Standing { others: grid.others(&now, moved), now, moved: moved.to_vec() })
            }
        };
        let out = if from == to {
            vec![]
        } else if self.look.get().auto {
            grid.inserted(&s.now, &s.moved, self.dropped_at(to))
        } else {
            grid.dropped_among(&s.now, &s.moved, by, s.others.clone())
        };
        (if out.len() == s.now.len() { out } else { s.now.clone() }).into_iter().enumerate().collect()
    }
    /// The same for those that are dragged.
    pub(crate) fn landing_of_selected(&self, from: POINT, to: POINT) -> Vec<(i32, i32)> {
        let moved: Vec<usize> = self.selected().collect();
        // Both are in the order of the rows.
        self.landing(&moved, from, to).into_iter().filter(|(n, _)| moved.binary_search(n).is_ok()).map(|(_, p)| p).collect()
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
