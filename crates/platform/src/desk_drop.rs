//! Dropping something on the desktop. The view with the icons takes nothing by itself: in Explorer that is the work of the window
//! around it. What becomes of the files is up to the folder or the program behind the icon, and to the shell for the desktop.
use crate::desk_files;
use crate::desk_icons::Icons;
use crate::desk_landing;
use crate::desk_menu::{list, track};
use crate::desk_undo;
use crate::util;
use smooth_core::i18n::tr;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    /// Where an icon was taken hold of, while it is dragged.
    static HELD: Cell<Option<POINT>> = const { Cell::new(None) };
    // A programme can report LINK for opening a file. Only a folder accepts a file transfer.
    static SPECIAL: Cell<bool> = const { Cell::new(false) };
}
/// The view tells that a drag begins, and comes back from it when it has ended.
pub(crate) unsafe fn dragging(l: LPARAM) -> bool {
    unsafe {
        let Some(header) = (l.0 as *const NMHDR).as_ref() else { return false };
        let begins = [LVN_BEGINDRAG, LVN_BEGINRDRAG].contains(&header.code);
        if begins {
            HELD.set(Some((*(l.0 as *const NMLISTVIEW)).ptAction));
        }
        begins
    }
}
pub(crate) fn dragged() {
    HELD.set(None);
    SPECIAL.set(false);
}
pub(crate) fn special_target() -> bool {
    SPECIAL.get()
}
pub(crate) fn busy() -> bool {
    HELD.get().is_some()
}

/// From now on something can be dropped on these icons and between them.
pub fn door(i: &Icons) -> Option<IDropTarget> {
    door_to(i, unsafe { i.folder().ok()?.CreateViewObject(i.window).ok()? })
}
/// `desktop` takes what is dropped between the icons.
pub(crate) fn door_to(i: &Icons, desktop: IDropTarget) -> Option<IDropTarget> {
    unsafe {
        let door = Door {
            icons: i.clone(),
            desktop,
            picture: CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok(),
            data: RefCell::default(),
            right: Cell::new(false),
            over: RefCell::new(Over { n: -1, target: None, bin: false }),
            new: Cell::new(None),
        };
        let door: IDropTarget = door.into();
        // Should Windows take care of it one day, it is left to it.
        RegisterDragDrop(i.window, &door).ok().map(|()| door)
    }
}
pub(crate) fn shut(view: HWND) {
    let _ = unsafe { RevokeDragDrop(view) };
}

/// The icon below the pointer. -1: the desktop itself.
struct Over {
    n: i32,
    target: Option<IDropTarget>,
    bin: bool,
}
// Icons, the shell's drop targets and the drag state belong to the desktop STA.
#[implement(IDropTarget, Agile = false)]
struct Door {
    icons: Icons,
    desktop: IDropTarget,
    /// Draws what is dragged below the pointer.
    picture: Option<IDropTargetHelper>,
    data: RefCell<Option<IDataObject>>,
    right: Cell<bool>,
    over: RefCell<Over>,
    /// How many new icons this would become. 0: something has one of their names already. None: nobody has looked yet.
    new: Cell<Option<usize>>,
}
const LEFT: MODIFIERKEYS_FLAGS = MK_LBUTTON;
fn plain(k: MODIFIERKEYS_FLAGS) -> bool {
    !k.contains(MK_CONTROL) && !k.contains(MK_SHIFT) && !k.contains(MK_ALT)
}
const MK_ALT: MODIFIERKEYS_FLAGS = MODIFIERKEYS_FLAGS(0x20);

impl Door {
    fn finish(&self) {
        SPECIAL.set(false);
        desk_landing::show(None);
        self.new.set(None);
        self.data.take();
        if let Some(list) = self.icons.native() {
            list.receiving(false);
            list.forget_standing();
        }
    }
    fn data(&self) -> Option<IDataObject> {
        self.data.borrow().clone()
    }
    fn paths(&self) -> Vec<PathBuf> {
        self.data().and_then(|o| unsafe { desk_files::dropped(&o) }).unwrap_or_default()
    }
    /// The icon that would take it, and none that is dragged itself.
    fn below(&self, at: &POINTL) -> i32 {
        unsafe {
            let Some(l) = list(self.icons.window) else { return -1 };
            let mut hit = LVHITTESTINFO { pt: POINT { x: at.x, y: at.y }, ..Default::default() };
            let _ = ScreenToClient(l, &mut hit.pt);
            let n = SendMessageW(l, LVM_HITTEST, None, Some(LPARAM(&raw mut hit as isize))).0 as i32;
            let chosen = n >= 0 && SendMessageW(l, LVM_GETITEMSTATE, Some(WPARAM(n as usize)), Some(LPARAM(LVIS_SELECTED.0 as isize))).0 != 0;
            if chosen && HELD.get().is_some() {
                -1
            } else {
                n
            }
        }
    }
    fn light(&self, n: i32, on: bool) {
        let Some(l) = list(self.icons.window).filter(|_| n >= 0) else { return };
        if self.icons.native().is_some() && crate::desk_glass::target(l, n, on) {
            return;
        }
        let i = LVITEMW { stateMask: LVIS_DROPHILITED, state: if on { LVIS_DROPHILITED } else { Default::default() }, ..Default::default() };
        unsafe { SendMessageW(l, LVM_SETITEMSTATE, Some(WPARAM(n as usize)), Some(LPARAM(&raw const i as isize))) };
    }
    /// What the pointer is over has changed, or not.
    unsafe fn look(&self, k: MODIFIERKEYS_FLAGS, at: &POINTL, allowed: DROPEFFECT) {
        let n = self.below(at);
        if n == self.over.borrow().n {
            return;
        }
        unsafe { self.leave() };
        let find = || -> Result<(IDropTarget, bool)> {
            unsafe {
                let item = self.icons.item(n)?;
                let bin = util::take(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?) == crate::desktop::BIN;
                if let Some(list) = self.icons.native() {
                    return Ok((list.target(&self.icons, n)?, bin));
                }
                let v: IFolderView = self.icons.view()?.cast()?;
                let id = v.Item(n)?;
                let target = v.GetFolder::<IShellFolder>().and_then(|f| f.GetUIObjectOf(self.icons.window, &[id as *const ITEMIDLIST], None));
                CoTaskMemFree(Some(id as _));
                Ok((target?, bin))
            }
        };
        let mut over = Over { n, target: None, bin: false };
        if let Some((t, bin)) = (n >= 0).then(find).and_then(Result::ok) {
            let mut e = allowed;
            // Most files are none that something can be dropped on. There it is as if there were no icon.
            if unsafe { t.DragEnter(self.data().as_ref(), k, *at, &mut e) }.is_ok() {
                if e == DROPEFFECT_NONE {
                    let _ = unsafe { t.DragLeave() };
                } else {
                    (over.target, over.bin) = (Some(t), bin);
                    SPECIAL.set(bin || self.icons.native().is_some_and(|list| !list.folder(n)));
                    self.light(n, true);
                }
            }
        }
        self.over.replace(over);
    }
    unsafe fn leave(&self) {
        SPECIAL.set(false);
        let old = self.over.replace(Over { n: -1, target: None, bin: false });
        if let Some(t) = old.target {
            self.light(old.n, false);
            let _ = unsafe { t.DragLeave() };
        }
    }
    unsafe fn offer(&self, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: *mut DROPEFFECT) {
        unsafe {
            let allowed = *e;
            self.look(k, at, allowed);
            let target = self.over.borrow().target.clone();
            if target.is_none() && HELD.get().is_some() && plain(k) {
                *e = DROPEFFECT_MOVE; // only to another place
                return;
            }
            if target.unwrap_or_else(|| self.desktop.clone()).DragOver(k, *at, &mut *e).is_err() {
                *e = DROPEFFECT_NONE;
            }
        }
    }
    /// Show where it would go if it were let go now, or nothing where that is not certain.
    fn show(&self, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: DROPEFFECT) {
        desk_landing::show(self.landing(k, at, e));
    }
    fn landing(&self, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: DROPEFFECT) -> Option<desk_landing::Landing> {
        let (native, l) = (self.icons.native()?, list(self.icons.window)?);
        if e == DROPEFFECT_NONE {
            return None;
        }
        let over = self.over.borrow();
        if over.target.is_some() {
            let p = native.position(over.n as isize).ok()?;
            return Some(native.shown(vec![(p.x, p.y)], true));
        }
        let mut to = POINT { x: at.x, y: at.y };
        let _ = unsafe { ScreenToClient(l, &mut to) };
        let places = match HELD.get() {
            Some(from) if plain(k) => native.landing_of_selected(from, to),
            // What the menu of the right button will say is not known, and a shortcut gets another name.
            _ if self.right.get() || e & (DROPEFFECT_COPY | DROPEFFECT_MOVE) == DROPEFFECT_NONE => vec![],
            _ => {
                if self.new.get().is_none() {
                    let (paths, dir) = (self.paths(), self.icons.dir()?);
                    let free = |p: &PathBuf| p.file_name().is_some_and(|n| dir.join(n).symlink_metadata().is_err());
                    self.new.set(Some(if paths.iter().all(free) { paths.len() } else { 0 }));
                }
                native.arriving(self.new.get().unwrap_or(0), to)
            }
        };
        (!places.is_empty()).then(|| native.shown(places, false))
    }
    /// The icons that are dragged go along with the pointer.
    fn put(&self, from: POINT, at: &POINTL) -> Result<()> {
        unsafe {
            let l = list(self.icons.window).ok_or(E_FAIL)?;
            let mut to = POINT { x: at.x, y: at.y };
            let _ = ScreenToClient(l, &mut to);
            if let Some(list) = self.icons.native() {
                return list.move_selected(from, to);
            }
            let v: IFolderView = self.icons.view()?.cast()?;
            let all = self.icons.places();
            let (mut ids, mut places, mut names) = (vec![], vec![], vec![]);
            for n in 0..v.ItemCount(SVGIO_ALLVIEW)? {
                if SendMessageW(l, LVM_GETITEMSTATE, Some(WPARAM(n as usize)), Some(LPARAM(LVIS_SELECTED.0 as isize))).0 == 0 {
                    continue;
                }
                let id = v.Item(n)?;
                let p = v.GetItemPosition(id).unwrap_or_default();
                names.extend(all.get(n as usize).map(|i| i.0.clone()));
                ids.push(id as *const ITEMIDLIST);
                places.push(POINT { x: p.x + to.x - from.x, y: p.y + to.y - from.y });
            }
            let r = if ids.is_empty() { Ok(()) } else { v.SelectAndPositionItems(ids.len() as u32, ids.as_ptr(), Some(places.as_ptr()), SVSI_POSITIONITEM.0 as u32) };
            ids.iter().for_each(|id| CoTaskMemFree(Some(*id as _)));
            if r.is_ok() {
                crate::desktop::icons_moved(&names);
            }
            r
        }
    }
    /// The folder behind this icon.
    fn folder_at(&self, n: i32) -> Option<PathBuf> {
        let path = self.icons.item(n).and_then(|i| unsafe { i.GetDisplayName(SIGDN_FILESYSPATH) }).ok()?;
        Some(PathBuf::from(util::take(path))).filter(|p| p.is_dir())
    }
    /// What dropping them there will have done, for Ctrl+Z. Windows may still be at it when the drop is over.
    fn expected(&self, dir: &std::path::Path, will: DROPEFFECT) -> Option<desk_undo::Action> {
        let cut = will & DROPEFFECT_MOVE != DROPEFFECT_NONE;
        if self.right.get() && HELD.get().is_none() || !(cut || will & DROPEFFECT_COPY != DROPEFFECT_NONE) {
            return None;
        }
        desk_undo::expected(&self.paths(), dir, cut)
    }
    /// What a drag with the right button does.
    fn choose(&self, at: &POINTL) -> u32 {
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return MORE };
            let lines = [
                (COPY, '\u{E8C8}', tr("Copy here")),
                (MOVE, '\u{E8DE}', tr("Move here")),
                (LINK, '\u{E71B}', tr("Create shortcuts here")),
                (0, ' ', ""),
                (MORE, '\u{E712}', tr("More options…")),
                (NOTHING, '\u{E711}', tr("Cancel")),
            ];
            for (id, _, text) in &lines {
                let _ = AppendMenuW(m, if *id == 0 { MF_SEPARATOR } else { MF_STRING }, *id as usize, &HSTRING::from(*text));
            }
            let id = track(m, lines.iter().map(|l| (l.0, l.1)).collect(), POINT { x: at.x, y: at.y });
            let _ = DestroyMenu(m);
            id
        }
    }
    unsafe fn drop(&self, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let allowed = *e;
            *e = DROPEFFECT_NONE;
            let o = self.data();
            let over = self.over.replace(Over { n: -1, target: None, bin: false });
            self.light(over.n, false);
            if over.target.is_some() {
                let _ = self.desktop.DragLeave();
            }
            if over.bin {
                if allowed & DROPEFFECT_MOVE == DROPEFFECT_NONE {
                    let _ = over.target.map(|t| t.DragLeave());
                    return Ok(());
                }
                let paths = self.paths();
                if !paths.is_empty() {
                    let _ = over.target.map(|t| t.DragLeave());
                    desk_files::discard(paths, false);
                    return Ok(());
                }
            }
            if let Some(t) = over.target {
                let native = self.icons.native().is_some();
                let dir = native.then(|| self.folder_at(over.n)).flatten();
                let mut will = allowed;
                let known = dir.filter(|_| t.DragOver(if self.right.get() { k } else { k | LEFT }, *at, &mut will).is_ok()).map(|dir| self.expected(&dir, will));
                *e = allowed;
                let r = t.Drop(o.as_ref(), k, *at, &mut *e);
                if let Some(known) = known.filter(|_| r.is_ok()) {
                    desk_undo::dropped(known, goes_on(o.as_ref()));
                }
                return r;
            }
            let held = HELD.get();
            let mut k = k;
            if self.right.get() {
                k = LEFT;
                match self.choose(at) {
                    COPY => k |= MK_CONTROL,
                    MOVE if held.is_some() => {}
                    MOVE => k |= MK_SHIFT,
                    LINK => k |= MK_CONTROL | MK_SHIFT,
                    MORE => k = MK_RBUTTON,
                    _ => return self.desktop.DragLeave(),
                }
            }
            if let Some(from) = held.filter(|_| plain(k) && !k.contains(MK_RBUTTON)) {
                let _ = self.desktop.DragLeave();
                return self.put(from, at);
            }
            // The target goes by the keys that it was told last.
            let k = if k.contains(MK_RBUTTON) { k } else { k | LEFT };
            let mut will = allowed;
            self.desktop.DragOver(k, *at, &mut will)?;
            let cut = will & DROPEFFECT_MOVE != DROPEFFECT_NONE;
            let transfer = !k.contains(MK_RBUTTON) && (cut || will & DROPEFFECT_COPY != DROPEFFECT_NONE);
            let paths = if transfer { self.paths() } else { vec![] };
            if transfer && desk_files::arrive(&self.icons, &paths, cut, || {}) {
                if self.icons.native().is_none() {
                    crate::desktop::icons_changed();
                }
                // Whoever it comes from has nothing left to do.
                return self.desktop.DragLeave();
            }
            let known = if k.contains(MK_RBUTTON) { None } else { self.icons.dir().and_then(|dir| self.expected(&dir, will)) };
            // A shortcut or a copy with a name conflict cannot promise the source name.
            let coming = self.icons.native().filter(|_| !paths.is_empty() && self.new.get() != Some(0));
            if let (Some(native), Some(l)) = (coming, list(self.icons.window)) {
                let mut to = POINT { x: at.x, y: at.y };
                let _ = ScreenToClient(l, &mut to);
                native.expect(&paths, to);
            }
            *e = allowed;
            let r = self.desktop.Drop(o.as_ref(), k, *at, &mut *e);
            if let (Some(native), Some(dir)) = (coming, self.icons.dir()) {
                if r.is_err() || !goes_on(o.as_ref()) {
                    native.expect_no_more(&paths, &dir);
                }
            }
            if r.is_ok() {
                if self.icons.native().is_none() {
                    crate::desktop::icons_changed();
                } else {
                    desk_undo::dropped(known, goes_on(o.as_ref()));
                }
            }
            r
        }
    }
}
/// Whether Windows is still at it on another thread. It is when the source allows that, as the file manager of Windows does.
unsafe fn goes_on(o: Option<&IDataObject>) -> bool {
    o.and_then(|o| o.cast::<IDataObjectAsyncCapability>().ok()).is_some_and(|a| unsafe { a.InOperation() }.is_ok_and(|on| on.as_bool()))
}
const COPY: u32 = 1;
const MOVE: u32 = 2;
const LINK: u32 = 3;
const MORE: u32 = 4;
const NOTHING: u32 = 5;

impl IDropTarget_Impl for Door_Impl {
    fn DragEnter(&self, o: Ref<IDataObject>, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let data = o.ok()?;
        if let Some(list) = self.icons.native() {
            list.receiving(true);
        }
        self.data.replace(Some(data.clone()));
        self.right.set(k.contains(MK_RBUTTON));
        unsafe {
            let mut all = *e;
            let _ = self.desktop.DragEnter(data, k, *at, &mut all);
            self.offer(k, at, e);
            self.show(k, at, *e);
            if let Some(p) = &self.picture {
                let _ = p.DragEnter(self.icons.window, data, &POINT { x: at.x, y: at.y }, *e);
            }
        }
        Ok(())
    }
    fn DragOver(&self, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            self.offer(k, at, e);
            self.show(k, at, *e);
            if let Some(p) = &self.picture {
                let _ = p.DragOver(&POINT { x: at.x, y: at.y }, *e);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        unsafe {
            self.leave();
            let _ = self.desktop.DragLeave();
            if let Some(p) = &self.picture {
                let _ = p.DragLeave();
            }
        }
        self.finish();
        Ok(())
    }
    fn Drop(&self, o: Ref<IDataObject>, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let Some(previous) = self.data.borrow().as_ref().map(Interface::as_raw) else {
                *e = DROPEFFECT_NONE;
                return Ok(());
            };
            let Some(data) = o.as_ref().filter(|_| *e != DROPEFFECT_NONE) else {
                *e = DROPEFFECT_NONE;
                return self.DragLeave();
            };
            // Shell targets can cache the object from DragEnter. Refresh both
            // targets when the source replaces its preview at drop time.
            let held = k | if self.right.get() { MK_RBUTTON } else { LEFT };
            if previous != data.as_raw() {
                self.leave();
                let _ = self.desktop.DragLeave();
                self.data.replace(Some(data.clone()));
                let mut allowed = *e;
                let _ = self.desktop.DragEnter(data, held, *at, &mut allowed);
            }
            self.look(held, at, *e);
            if let Some(p) = &self.picture {
                let _ = p.Drop(data, &POINT { x: at.x, y: at.y }, *e);
            }
            let r = self.drop(k, at, e);
            self.finish();
            r
        }
    }
}
