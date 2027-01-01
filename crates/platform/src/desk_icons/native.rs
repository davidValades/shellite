//! Shellite owns the list and its lifetime. Only namespace items and operations come from the shell.
mod arrange;
mod art;
mod pieces;
mod thumbs;
mod tip;
mod watch;
use super::*;
use crate::image::Pixels;
use crate::{desk_menu, desktop, util};
use smooth_core::icons::{order, By, Detail, Grid, Look};
use smooth_core::session::Places;
use smooth_core::widgets::Area;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Graphics::Gdi::{InvalidateRect, HDC};
use windows::Win32::System::SystemServices::SS_NOTIFY;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const READY: u32 = WM_APP + 73;
/// The shell has something new about one of the files.
const TOLD: u32 = WM_APP + 74;
/// What the pointer rests on has been looked at.
const TIP: u32 = WM_APP + 75;
/// The kept places could only be read now.
const PLACES_READ: u32 = WM_APP + 0x5f1;

struct Entry {
    // Relative PIDLs are packed byte strings. Never pass an apartment-bound interface to the UI.
    pidl: Vec<u8>,
    label: String,
    image: i32,
    /// The sign on top of it, such as the arrow of a shortcut.
    sign: i32,
    folder: bool,
    /// For a size that Windows has no list of: which one, and the picture if there is one.
    asked: i32,
    art: Option<Arc<Pixels>>,
    /// What is in the file.
    thumb: Option<Arc<Pixels>>,
}
impl Entry {
    fn thumb_at(&self, px: i32) -> Option<&Arc<Pixels>> {
        self.thumb.as_ref().filter(|p| p.w as i32 == px)
    }
    fn looks_like(&self, o: &Entry) -> bool {
        self.label == o.label && self.image == o.image && self.sign == o.sign
    }
}
/// From the last time: the number of the icon, the size, and the picture.
type Pictures = BTreeMap<String, (i32, i32, Option<Arc<Pixels>>)>;
#[derive(Default)]
struct Ready {
    entries: Entries,
    created: Option<PathBuf>,
    order: Option<Vec<String>>,
    look: Option<Look>,
}
type Entries = BTreeMap<String, Entry>;

fn new_folder(dir: &Path) -> std::io::Result<PathBuf> {
    let base = smooth_core::i18n::tr("Folder");
    let mut path = dir.join(base);
    for n in 2..=1000 {
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => path.set_file_name(format!("{base} ({n})")),
            Err(e) => return Err(e),
        }
    }
    std::fs::create_dir(&path)?;
    Ok(path)
}

/// The end of a name that shows, where somebody would not change it.
fn stem(label: &str, key: &str, folder: bool) -> usize {
    let end = Path::new(key).extension().filter(|_| !folder).map(|e| format!(".{}", e.to_string_lossy()));
    let cut = end.and_then(|e| label.strip_suffix(e.as_str())).filter(|s| !s.is_empty());
    cut.unwrap_or(label).encode_utf16().count()
}

unsafe fn detail(key: &str, label: &str, folder: bool, item: *const ITEMIDLIST) -> Detail {
    let system = key.starts_with("::");
    let about = (!system).then(|| std::fs::symlink_metadata(key).ok()).flatten();
    let mut info = SHFILEINFOW::default();
    unsafe { SHGetFileInfoW(PCWSTR(item.cast()), Default::default(), Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_TYPENAME) };
    let date = about.as_ref().and_then(|m| m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    Detail { system, folder, name: label.into(), size: about.filter(|_| !folder).map_or(0, |m| m.len()), kind: util::text(&info.szTypeName), date }
}

fn scan(path: Option<&Path>, host: Option<&Host>, work: &Work, sort: Option<(By, bool)>, pictures: &mut Pictures, thumbs: &mut thumbs::Thumbs) -> Result<(Entries, Option<Vec<String>>)> {
    unsafe {
        let folder = folder(path)?;
        let mut flags = SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0;
        if util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "Hidden") == Some(1) {
            flags |= SHCONTF_INCLUDEHIDDEN.0;
        }
        let mut enumeration = None;
        folder.EnumObjects(HWND::default(), flags as u32, &mut enumeration).ok()?;
        let mut entries = Entries::new();
        let mut details = vec![];
        let signs = folder.cast::<IShellIconOverlay>().ok();
        let (px, size) = (work.art.load(Ordering::Acquire), work.px.load(Ordering::Acquire));
        thumbs.begin();
        let mut old = std::mem::take(pictures);
        if let Some(items) = enumeration {
            // Desktop children already have absolute IDs.
            let parent = if path.is_some() { Some(Item(SHGetIDListFromObject(&folder)?)) } else { None };
            loop {
                if work.stop.load(Ordering::Relaxed) || work.hidden.load(Ordering::Relaxed) {
                    return Err(E_ABORT.into());
                }
                let mut raw = [std::ptr::null_mut()];
                let next = items.Next(&mut raw, None);
                next.ok()?;
                if next == S_FALSE || raw[0].is_null() {
                    break;
                }
                let child = Item(raw[0]);
                let full = parent.as_ref().map(|p| Item(ILCombine(Some(p.0), Some(child.0))));
                let absolute = full.as_ref().unwrap_or(&child);
                if absolute.0.is_null() {
                    return Err(E_OUTOFMEMORY.into());
                }
                let Ok(key) = SHGetNameFromIDList(absolute.0, SIGDN_DESKTOPABSOLUTEPARSING).map(util::take) else { continue };
                if host.is_some_and(|h| h.include(&key).is_err()) {
                    continue;
                }
                let label = SHGetNameFromIDList(absolute.0, SIGDN_NORMALDISPLAY).map(util::take).unwrap_or_else(|_| key.clone());
                let image = SHMapPIDLToSystemImageListIndex(&folder, child.0, None);
                let pidl = std::slice::from_raw_parts(child.0.cast(), ILGetSize(Some(child.0)) as usize).to_vec();
                let mut kind = (FOLDER | STREAM).0;
                let of_folder = folder.GetAttributesOf(&[child.0], &mut kind).is_ok() && kind & (FOLDER | STREAM).0 == FOLDER.0;
                let mut sign = 0;
                if signs.as_ref().is_none_or(|s| s.GetOverlayIndex(child.0, &mut sign).is_err()) {
                    sign = 0;
                }
                let mut art = None;
                if px != 0 {
                    art = match old.remove(&key) {
                        Some((i, p, art)) if (i, p) == (image, px) => art,
                        _ => art::picture(absolute.0, px),
                    };
                    pictures.insert(key.clone(), (image, px, art.clone()));
                }
                if sort.is_some() {
                    details.push((key.clone(), detail(&key, &label, of_folder, absolute.0)));
                }
                let thumb = if of_folder || size == 0 { None } else { thumbs.of(&key, size) };
                entries.insert(key, Entry { pidl, label, image, sign, folder: of_folder, asked: px, art, thumb });
            }
        }
        thumbs.end(|key| entries.contains_key(key));
        let order = sort.map(|(by, back)| {
            let (keys, details): (Vec<_>, Vec<_>) = details.into_iter().unzip();
            let names = |a: &str, b: &str| StrCmpLogicalW(&HSTRING::from(a), &HSTRING::from(b)).cmp(&0);
            order(&details, by, back, names).into_iter().map(|n| keys[n].clone()).collect()
        });
        Ok((entries, order))
    }
}

fn flush_pending(save: &Mutex<BTreeMap<String, Arc<Places>>>, mut write: impl FnMut(String, &Places) -> bool) -> usize {
    let pending = std::mem::take(&mut *save.lock().unwrap());
    let mut failed = 0;
    for (key, places) in pending {
        if !write(key.clone(), &places) {
            failed += 1;
            // Re-queue only if no newer layout arrived for this monitor key while saving.
            save.lock().unwrap().entry(key).or_insert(places);
        }
    }
    failed
}

/// Without what was deleted for certain, or it would be kept for ever.
fn without_gone(places: &Places) -> Places {
    places.iter().filter(|(name, _)| !desktop::gone(Path::new(name))).map(|(name, at)| (name.clone(), *at)).collect()
}
fn save_known(key: String, places: &Places) -> bool {
    desktop::save_places(&desktop::arrangements(), key, &without_gone(places)).is_some()
}

/// When to try again to write down what a busy file did not take. Not for ever, or a disk that is full would keep this awake;
/// then the next change tries again.
#[derive(Default)]
struct Retry(u32);
impl Retry {
    /// For how long to sleep, in milliseconds.
    fn wait(&mut self, done: bool) -> u32 {
        if done || self.0 > 8 {
            self.0 = 0;
            return INFINITE;
        }
        self.0 += 1;
        500 << self.0
    }
}

fn chosen_look() -> PathBuf {
    util::data_dir().join("desktop-view.json")
}

// One worker sleeps on directory handles and one event. New requests replace obsolete work.
struct Work {
    event: isize,
    stop: AtomicBool,
    hidden: AtomicBool,
    refresh: AtomicBool,
    layouts: Mutex<BTreeMap<String, Arc<Places>>>,
    /// Somebody else had the file open. What the icons show is then not what was kept, and must not be written over it.
    /// Only changed while `layouts` is locked.
    unread: AtomicBool,
    /// They are known, but the list does not show them yet. Changed like `unread`.
    unseen: AtomicBool,
    /// Held while flushing so `flush_now()` waits for any write the worker already popped from `save`.
    /// Lock order: `flushing` -> `save` -> `SAVE_LOCK`.
    flushing: Mutex<()>,
    save: Mutex<BTreeMap<String, Arc<Places>>>,
    ready: Mutex<Option<Ready>>,
    create_folder: AtomicBool,
    /// Look again, although nothing has changed.
    again: AtomicBool,
    sort: Mutex<Option<(By, bool)>>,
    /// Pixels of the pictures to make. 0: Windows has them.
    art: AtomicI32,
    /// Pixels of an icon, whoever has the pictures.
    px: AtomicI32,
    look: Mutex<Option<Look>>,
    /// What the pointer rests on, and what there is to say about it.
    asked: Mutex<Option<tip::Asked>>,
    tip: Mutex<Option<tip::Tip>>,
}
impl Work {
    fn refresh(&self) {
        self.refresh.store(true, Ordering::Release);
        self.wake();
    }
    fn again(&self) {
        self.again.store(true, Ordering::Release);
        self.wake();
    }
    fn wake(&self) {
        unsafe {
            let _ = SetEvent(HANDLE(self.event as _));
        }
    }
    /// Whether the kept places are known. Reads them if they are not yet.
    fn know(&self, window: isize, read: impl FnOnce() -> std::io::Result<smooth_core::session::Arrangements>) -> bool {
        if !self.unread.load(Ordering::Acquire) {
            return true;
        }
        let Ok(kept) = read() else { return false };
        let mut layouts = self.layouts.lock().unwrap();
        *layouts = kept.into_iter().map(|(key, places)| (key, Arc::new(places))).collect();
        // Until now only what the user has moved was queued. The rest is as it was kept.
        for (key, places) in self.save.lock().unwrap().iter_mut() {
            let moved: Vec<_> = places.iter().map(|(name, at)| (name.clone(), *at)).collect();
            *places = Arc::new(smooth_core::session::remember(&moved, layouts.get(key).map(Arc::as_ref)));
            layouts.insert(key.clone(), Arc::clone(places));
        }
        self.unseen.store(true, Ordering::Release);
        self.unread.store(false, Ordering::Release);
        drop(layouts);
        unsafe {
            let _ = PostMessageW(Some(util::hwnd(window)), PLACES_READ, WPARAM(0), LPARAM(0));
        }
        true
    }
    /// Write down what is queued. False: a file was busy, and it is queued still.
    fn settle(
        &self,
        window: isize,
        read: impl FnOnce() -> std::io::Result<smooth_core::session::Arrangements>,
        write: impl FnMut(String, &Places) -> bool,
        write_look: impl FnOnce(&Look) -> bool,
    ) -> bool {
        let _guard = self.flushing.lock().unwrap_or_else(|e| e.into_inner());
        let chosen = self.look.lock().unwrap().take();
        let look = chosen.is_none_or(|look| {
            let ok = write_look(&look);
            if !ok {
                // Unless another one was chosen meanwhile.
                self.look.lock().unwrap().get_or_insert(look);
            }
            ok
        });
        self.know(window, read) && flush_pending(&self.save, write) == 0 && look
    }
    fn run(&self, window: isize, path: Option<PathBuf>) {
        let mut watches = watch::Watches::new(HANDLE(self.event as _));
        let mut look = None;
        let mut pictures = Pictures::new();
        let mut thumbs = thumbs::Thumbs::default();
        // When to see whose picture is old.
        let mut due: Option<std::time::Instant> = None;
        if path.is_none() {
            look = Some(smooth_core::store::load(&chosen_look()));
            // Not for ever, or there would be no icons. Every later move tries again.
            let _ = (0..4).any(|_| self.know(window, desktop::layouts));
        }
        let flush = || {
            if path.is_none() {
                return self.settle(window, desktop::layouts, save_known, |look| smooth_core::store::save(&chosen_look(), look).is_ok());
            }
            let _guard = self.flushing.lock().unwrap_or_else(|e| e.into_inner());
            self.look.lock().unwrap().take();
            self.save.lock().unwrap().clear();
            true
        };
        let mut retry = Retry::default();
        let mut loaded = false;
        let mut change = watch::Change::Wake;
        while !self.stop.load(Ordering::Acquire) {
            let sleep = retry.wait(flush());
            let hidden = self.hidden.load(Ordering::Acquire);
            let refresh = !hidden && self.refresh.swap(false, Ordering::AcqRel);
            if refresh || (!hidden && change == watch::Change::Roots) {
                watches.reset(path.as_deref());
            }
            let asked = self.asked.lock().unwrap().take();
            if let Some(tip) = asked.filter(|_| !hidden).and_then(tip::Asked::answer) {
                *self.tip.lock().unwrap() = Some(tip);
                unsafe {
                    let _ = PostMessageW(Some(util::hwnd(window)), TIP, WPARAM(0), LPARAM(0));
                }
            }
            let create = self.create_folder.swap(false, Ordering::AcqRel);
            let mut created = None;
            if create {
                let dir = path.clone().or_else(|| crate::apps::known_dir(&FOLDERID_Desktop));
                match dir.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound)).and_then(|dir| new_folder(&dir)) {
                    Ok(folder) => {
                        crate::desk_undo::add(crate::desk_undo::Action::Made(vec![folder.clone()]));
                        created = Some(folder);
                    }
                    Err(e) => util::thread("desktop error", move || desk_menu::tell(&e.to_string(), true)),
                }
            }
            if change == watch::Change::Written {
                due = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
            }
            let mut old = false;
            if !hidden && due.is_some_and(|d| d <= std::time::Instant::now()) {
                due = None;
                // First, or what is written meanwhile would be missed.
                watches.written(true);
                old = thumbs.stale();
            }
            let again = !hidden && self.again.swap(false, Ordering::AcqRel) | old;
            let sort = if again { self.sort.lock().unwrap().take() } else { None };
            if matches!(change, watch::Change::Files) {
                crate::desk_undo::look();
            }
            if refresh || (!hidden && (create || again || matches!(change, watch::Change::Files | watch::Change::Roots))) {
                if let Ok((entries, order)) = scan(path.as_deref(), watches.host.as_ref(), self, sort, &mut pictures, &mut thumbs) {
                    loaded = true;
                    if self.stop.load(Ordering::Acquire) {
                        break;
                    }
                    let notify = {
                        let mut ready = self.ready.lock().unwrap();
                        // A second notification may arrive before the list consumes the first.
                        let previous = ready.take();
                        let notify = previous.is_none();
                        let previous = previous.unwrap_or_default();
                        *ready = Some(Ready { entries, created: created.or(previous.created), order: order.or(previous.order), look: look.take().or(previous.look) });
                        notify
                    };
                    if notify && unsafe { PostMessageW(Some(util::hwnd(window)), READY, WPARAM(0), LPARAM(0)) }.is_err() {
                        break;
                    }
                } else if refresh && !loaded && !self.stop.load(Ordering::Acquire) && !self.hidden.load(Ordering::Acquire) {
                    unsafe {
                        let _ = PostMessageW(Some(util::hwnd(window)), desktop::FILES_FAILED, WPARAM(0), LPARAM(0));
                    }
                }
            }
            // The icons are on their way. Now what takes longer.
            if !hidden && thumbs.make(|| self.stop.load(Ordering::Relaxed) || self.hidden.load(Ordering::Relaxed)) {
                self.again();
            }
            if due.is_none() {
                watches.written(thumbs.any());
            }
            let sleep = due.filter(|_| !hidden).map_or(sleep, |d| sleep.min(d.saturating_duration_since(std::time::Instant::now()).as_millis() as u32 + 1));
            let Some(next) = watches.wait(hidden, sleep) else { break };
            change = next;
        }
        // A move may have been queued while the last directory scan was running.
        flush();
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.event as _));
        }
    }
}

pub(crate) struct List {
    list: HWND,
    images: RefCell<IImageList>,
    own: RefCell<Option<art::Own>>,
    look: Cell<Look>,
    dpi: Cell<i32>,
    /// Of one place in the grid.
    cell: Cell<(i32, i32)>,
    grid: RefCell<Grid>,
    /// Where everything stands, while something is dragged. Asking for it again at every movement would take a millisecond.
    standing: RefCell<Option<arrange::Standing>>,
    sorted: Cell<Option<(By, bool)>>,
    /// Files on their way here, by name, and where they were dropped.
    expected: RefCell<BTreeMap<String, arrange::Coming>>,
    /// What was called so until a moment ago.
    renaming: RefCell<Option<PathBuf>>,
    /// Something new was asked for, and its name comes next.
    fresh: Cell<Option<std::time::Instant>>,
    entries: RefCell<Vec<(String, Entry)>>,
    cancelling: Cell<bool>,
    receiving: Cell<bool>,
    layout: RefCell<String>,
    areas: RefCell<Vec<Area>>,
    icon: Cell<(i32, i32)>,
    /// What was cut, by name, until something else is on the clipboard.
    faint: RefCell<Vec<String>>,
    /// The number under which the shell tells us about the files here.
    told: u32,
    work: Arc<Work>,
}
impl Drop for List {
    fn drop(&mut self) {
        if self.told != 0 {
            let _ = unsafe { SHChangeNotifyDeregister(self.told) };
        }
        self.work.stop.store(true, Ordering::Release);
        self.work.wake();
    }
}

pub(super) fn create(parent: HWND, path: Option<&Path>) -> Result<Icons> {
    unsafe {
        let mut r = RECT::default();
        GetClientRect(parent, &mut r)?;
        let style = WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN;
        let window = CreateWindowExW(Default::default(), w!("STATIC"), None, style | WINDOW_STYLE(SS_NOTIFY.0), 0, 0, r.right, r.bottom, Some(parent), None, None, None)?;
        let make = || -> Result<Icons> {
            let flags = LVS_ICON | LVS_ALIGNLEFT | LVS_SHAREIMAGELISTS | LVS_EDITLABELS | LVS_SHOWSELALWAYS;
            let title = HSTRING::from(smooth_core::i18n::tr("Desktop"));
            let list = CreateWindowExW(Default::default(), WC_LISTVIEWW, &title, style | WINDOW_STYLE(flags) | WS_TABSTOP, 0, 0, r.right, r.bottom, Some(window), None, None, None)?;
            let ext = LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP | LVS_EX_INFOTIP | LVS_EX_TRANSPARENTBKGND | LVS_EX_TRANSPARENTSHADOWTEXT;
            SendMessageW(list, LVM_SETUNICODEFORMAT, Some(WPARAM(1)), None);
            SendMessageW(list, LVM_SETBKCOLOR, None, Some(LPARAM(CLR_NONE as _)));
            SendMessageW(list, LVM_SETEXTENDEDLISTVIEWSTYLE, Some(WPARAM(ext as _)), Some(LPARAM(ext as _)));
            tip::always(list);
            label_colors(list);
            let work = Arc::new(Work {
                event: CreateEventW(None, false, false, None)?.0 as isize,
                stop: AtomicBool::new(false),
                hidden: AtomicBool::new(false),
                refresh: AtomicBool::new(true),
                layouts: Mutex::default(),
                unread: AtomicBool::new(path.is_none()),
                unseen: AtomicBool::new(false),
                flushing: Mutex::default(),
                save: Mutex::default(),
                ready: Mutex::new(None),
                create_folder: AtomicBool::new(false),
                again: AtomicBool::new(false),
                sort: Mutex::default(),
                art: AtomicI32::new(0),
                px: AtomicI32::new(0),
                look: Mutex::default(),
                asked: Mutex::default(),
                tip: Mutex::default(),
            });
            let images = art::windows_list(SHIL_EXTRALARGE)?;
            SendMessageW(list, LVM_SETIMAGELIST, None, Some(LPARAM(images.as_raw() as _)));
            let native = Rc::new(List {
                list,
                images: RefCell::new(images),
                own: RefCell::default(),
                look: Cell::default(),
                dpi: Cell::new(arrange::dpi()),
                cell: Cell::default(),
                grid: RefCell::default(),
                sorted: Cell::new(None),
                standing: RefCell::default(),
                expected: RefCell::default(),
                renaming: RefCell::default(),
                fresh: Cell::new(None),
                entries: RefCell::default(),
                cancelling: Cell::new(false),
                receiving: Cell::new(false),
                layout: RefCell::default(),
                areas: RefCell::new(vec![Area { w: r.right, h: r.bottom, ..Default::default() }]),
                icon: Cell::new((48, 70)),
                faint: RefCell::default(),
                told: listen(window, path),
                work: work.clone(),
            });
            native.measure();
            let view = View::Native(native);
            let instead = path.map(Path::to_owned);
            let dir = instead.clone();
            let id = util::id(window);
            std::thread::Builder::new()
                .name("desktop files".into())
                .spawn(move || {
                    if OleInitialize(None).is_ok() {
                        work.run(id, dir);
                        OleUninitialize();
                    } else {
                        let _ = PostMessageW(Some(util::hwnd(id)), desktop::FILES_FAILED, WPARAM(0), LPARAM(0));
                    }
                })
                .map_err(|_| Error::from(E_FAIL))?;
            Ok(Icons { view, window, instead })
        };
        make().inspect_err(|_| {
            let _ = DestroyWindow(window);
        })
    }
}

/// A sync client and the maker of pictures tell the shell about a file when nothing in its folder has changed.
/// What the message carries is not looked at: it comes from other programs.
unsafe fn listen(window: HWND, path: Option<&Path>) -> u32 {
    unsafe {
        let Ok(pidl) = folder(path).and_then(|f| SHGetIDListFromObject(&f)).map(Item) else { return 0 };
        let what = SHChangeNotifyEntry { pidl: pidl.0, fRecursive: false.into() };
        SHChangeNotifyRegister(window, SHCNRF_ShellLevel, SHCNE_UPDATEITEM.0 as i32, TOLD, 1, &what)
    }
}

#[cfg(test)]
pub(crate) fn create_for_test(parent: HWND, path: &Path) -> Result<Icons> {
    create(parent, Some(path))
}

fn label_colors(list: HWND) {
    use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_WINDOW, COLOR_WINDOWTEXT};
    unsafe {
        let (fg, bg) = if crate::desk_widgets::high_contrast() { (GetSysColor(COLOR_WINDOWTEXT) as isize, GetSysColor(COLOR_WINDOW) as isize) } else { (0xffffff, 0x39271f) };
        SendMessageW(list, LVM_SETTEXTCOLOR, None, Some(LPARAM(fg)));
        SendMessageW(list, LVM_SETTEXTBKCOLOR, None, Some(LPARAM(bg)));
    }
}

impl List {
    fn send(&self, msg: u32, w: isize, l: isize) -> isize {
        unsafe { SendMessageW(self.list, msg, Some(WPARAM(w as usize)), Some(LPARAM(l))).0 }
    }

    // OLE keeps the hovered item's index, even for a drag from another process.
    pub(crate) fn receiving(&self, active: bool) {
        self.receiving.set(active);
        if !active {
            self.update();
        }
    }

    pub(crate) fn update(&self) {
        if self.receiving.get() || crate::desk_drop::busy() || self.send(LVM_GETEDITCONTROL, 0, 0) != 0 {
            return;
        }
        let Some(ready) = self.work.ready.lock().unwrap().take() else { return };
        let Ready { entries: mut next, created, order, look } = ready;
        let look = look.filter(|l| self.look.replace(*l) != *l);
        if look.is_some() {
            self.measure();
        }
        self.send(WM_SETREDRAW, 0, 0);
        // Keep surviving rows in place, including keyboard focus, selection and drag positions.
        let mut rows = self.entries.take();
        // One gone and one new in the same folder: it has another name, and keeps its place.
        let gone: Vec<usize> = (0..rows.len()).filter(|n| !next.contains_key(&rows[*n].0)).take(2).collect();
        let new: Vec<&String> = next.keys().filter(|k| rows.iter().all(|(old, _)| old != *k)).take(2).collect();
        let mut renamed = None;
        if let (&[n], &[key], None) = (&gone[..], &new[..], &created) {
            if Path::new(&rows[n].0).parent() == Path::new(key).parent() && !self.expects(key) {
                // Whoever deletes something must not find the next one selected.
                if self.renaming.borrow().as_deref() != Some(Path::new(&rows[n].0)) {
                    let state = LVITEMW { stateMask: LVIS_SELECTED, ..Default::default() };
                    self.send(LVM_SETITEMSTATE, n as _, &raw const state as isize);
                }
                rows[n].0.clone_from(key);
                renamed = Some(n);
            }
        }
        if !gone.is_empty() {
            self.renaming.take();
        }
        for n in (0..rows.len()).rev() {
            if !next.contains_key(&rows[n].0) {
                self.send(LVM_DELETEITEM, n as _, 0);
                rows.remove(n);
            }
        }
        let show = |n: usize, entry: &Entry, msg| {
            let label = HSTRING::from(&entry.label);
            let item = LVITEMW {
                mask: LVIF_TEXT | LVIF_IMAGE | LVIF_STATE,
                iItem: n as i32,
                pszText: PWSTR(label.as_ptr().cast_mut()),
                iImage: entry.image,
                stateMask: LVIS_OVERLAYMASK,
                state: LIST_VIEW_ITEM_STATE_FLAGS((entry.sign as u32 & 15) << 8),
                ..Default::default()
            };
            self.send(msg, 0, &raw const item as isize)
        };
        for (n, (key, entry)) in rows.iter_mut().enumerate() {
            if let Some(new) = next.remove(key) {
                if !entry.looks_like(&new) {
                    show(n, &new, LVM_SETITEMW);
                }
                *entry = new;
            }
        }
        let first_new = rows.len();
        for (key, entry) in next {
            if show(rows.len(), &entry, LVM_INSERTITEMW) >= 0 {
                rows.push((key, entry));
            }
        }
        self.entries.replace(rows);
        self.standing.take();
        self.faint();
        self.dress();
        self.settle(first_new);
        if let Some(n) = renamed {
            self.keep(&[n]);
        }
        if let Some(order) = order {
            self.seat(&order);
        }
        self.close_gaps();
        self.send(WM_SETREDRAW, 1, 0);
        unsafe {
            let _ = InvalidateRect(Some(self.list), None, true);
        }
        let fresh = if self.entries.borrow().len() > first_new { self.fresh.take().filter(|t| t.elapsed().as_secs() < 5) } else { None };
        let created = created.or_else(|| fresh.and_then(|_| self.entries.borrow().get(first_new).map(|(key, _)| key.into())));
        if let Some(path) = created.filter(|_| unsafe { GetFocus() } == self.list) {
            let row = self.entries.borrow().iter().position(|(key, _)| Path::new(key) == path);
            if fresh.is_some() {
                crate::desk_undo::add(crate::desk_undo::Action::Made(vec![path.clone()]));
            }
            if row.is_some_and(|n| self.choose(n as i32).is_ok()) {
                let _ = self.edit();
            }
        }
    }

    /// Whatever comes next was made with the menu, and wants a name.
    pub(crate) fn name_next(&self) {
        self.fresh.set(Some(std::time::Instant::now()));
    }
    pub(crate) fn renaming(&self, from: &Path) {
        self.renaming.replace(Some(from.into()));
    }

    pub(crate) fn create_folder(&self) {
        self.work.create_folder.store(true, Ordering::Release);
        self.work.wake();
    }

    pub(super) fn place(&self, areas: &[RECT], layout: String) {
        if areas.is_empty() {
            return;
        }
        self.areas.replace(areas.iter().map(|r| Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, ..Default::default() }).collect());
        self.layout.replace(layout);
        if self.dpi.replace(arrange::dpi()) != self.dpi.get() {
            self.measure();
        }
        self.lay();
        self.restore_layout(0);
        let lined = self.look.get().grid && !crate::desk_widgets::active();
        let mut taken: std::collections::HashSet<_> = self.points().into_iter().filter(|p| self.fit(p.0, p.1) == *p).map(|p| self.grid.borrow().nearest(p)).collect();
        for n in 0..self.send(LVM_GETITEMCOUNT, 0, 0) {
            if let Ok(p) = self.position(n) {
                let at = self.fit(p.x, p.y);
                if at != (p.x, p.y) {
                    // Several may come from a screen that is gone. They do not end up on top of each other.
                    let at = if lined { self.grid.borrow().free(at, &taken) } else { at };
                    taken.insert(at);
                    self.put(n as _, at.0, at.1);
                }
            }
        }
        self.close_gaps();
    }

    fn fit(&self, x: i32, y: i32) -> (i32, i32) {
        smooth_core::session::fit_icon(&self.areas.borrow(), (x, y), self.icon.get())
    }

    fn restore_layout(&self, start: usize) {
        if !crate::desk_widgets::active() {
            let saved = self.work.layouts.lock().unwrap().get(&*self.layout.borrow()).cloned();
            if let Some(saved) = saved {
                self.restore(&saved, self.size(), start);
            }
        }
    }

    fn size(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.list, &mut r);
        }
        (r.right, r.bottom)
    }

    pub(crate) fn position(&self, n: isize) -> Result<POINT> {
        let mut p = POINT::default();
        if n < 0 || self.send(LVM_GETITEMPOSITION, n, &raw mut p as isize) == 0 {
            return Err(E_INVALIDARG.into());
        }
        Ok(p)
    }
    pub(crate) fn focused_position(&self) -> Result<POINT> {
        self.position(self.send(LVM_GETNEXTITEM, -1, LVNI_FOCUSED as _))
    }
    pub(crate) fn places(&self) -> Vec<(String, (i32, i32))> {
        self.places_from(0)
    }
    fn places_from(&self, start: usize) -> Vec<(String, (i32, i32))> {
        self.entries
            .borrow()
            .iter()
            .enumerate()
            .skip(start)
            .filter_map(|(n, (key, _))| {
                let p = self.position(n as _).ok()?;
                Some((key.clone(), (p.x, p.y)))
            })
            .collect()
    }
    fn put(&self, n: usize, x: i32, y: i32) {
        let (x, y) = self.fit(x, y);
        let p = POINT { x, y };
        self.standing.take();
        self.send(LVM_SETITEMPOSITION32, n as _, &raw const p as isize);
    }
    pub(crate) fn restore(&self, saved: &Places, size: (i32, i32), start: usize) {
        for (n, (x, y)) in smooth_core::session::put_back(&self.places_from(start), saved, size) {
            self.put(start + n, x, y);
        }
    }
    pub(crate) fn chosen(&self) -> i32 {
        self.send(LVM_GETSELECTEDCOUNT, 0, 0) as i32
    }
    fn selected(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(-1isize), |n| {
            let next = self.send(LVM_GETNEXTITEM, *n, LVNI_SELECTED as _);
            (next >= 0).then_some(next)
        })
        .skip(1)
        .map(|n| n as usize)
    }
    pub(crate) fn choose(&self, n: i32) -> Result<()> {
        if n < 0 || n as usize >= self.entries.borrow().len() {
            return Err(E_INVALIDARG.into());
        }
        let mut item = LVITEMW { stateMask: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0), ..Default::default() };
        self.send(LVM_SETITEMSTATE, -1, &raw const item as isize);
        item.state = item.stateMask;
        self.send(LVM_SETITEMSTATE, n as _, &raw const item as isize);
        Ok(())
    }
    /// The window that hears that the kept places are known.
    fn teller(&self) -> isize {
        util::id(unsafe { GetParent(self.list) }.unwrap_or_default())
    }
    pub(crate) fn flush_now(&self) {
        if !crate::desk_widgets::active() {
            let _guard = self.work.flushing.lock().unwrap_or_else(|e| e.into_inner());
            // Before what was kept is known, only a move is worth waiting for a busy file.
            if self.work.unread.load(Ordering::Acquire) && (self.work.save.lock().unwrap().is_empty() || !self.work.know(self.teller(), desktop::layouts)) {
                return;
            }
            flush_pending(&self.work.save, save_known);
        }
    }

    pub(crate) fn move_selected(&self, from: POINT, to: POINT) -> Result<()> {
        self.standing.take();
        let moved: Vec<usize> = self.selected().collect();
        for (n, p) in self.landing(&moved, from, to) {
            self.place_at(n, p);
        }
        self.keep(&moved);
        Ok(())
    }
    /// Write down where they are now. `moved`: the rows that somebody has given another place.
    fn keep(&self, moved: &[usize]) {
        if !crate::desk_widgets::active() {
            let key = self.layout.borrow().clone();
            let now = self.places();
            let mut layouts = self.work.layouts.lock().unwrap();
            if self.work.unread.load(Ordering::Acquire) {
                let moved: Vec<_> = moved.iter().filter_map(|n| now.get(*n).cloned()).collect();
                if moved.is_empty() {
                    return;
                }
                let mut save = self.work.save.lock().unwrap();
                let queued = Arc::new(smooth_core::session::remember(&moved, save.get(&key).map(Arc::as_ref)));
                save.insert(key, queued);
                drop(save);
                self.work.wake();
                return;
            }
            // The others may still stand where the list has put them, and not where they were kept.
            let now = if self.work.unseen.load(Ordering::Acquire) { moved.iter().filter_map(|n| now.get(*n).cloned()).collect() } else { now };
            // Files of a folder that is away for now keep their places.
            let places = Arc::new(smooth_core::session::remember(&now, layouts.get(&key).map(Arc::as_ref)));
            layouts.insert(key.clone(), Arc::clone(&places));
            drop(layouts);
            self.work.save.lock().unwrap().insert(key, places);
            self.work.wake();
        }
    }

    fn id(&self, n: usize) -> Result<Vec<u8>> {
        self.entries.borrow().get(n).map(|(_, entry)| entry.pidl.clone()).ok_or_else(|| E_INVALIDARG.into())
    }
    pub(crate) fn selection<T: Interface>(&self, i: &Icons) -> Result<T> {
        let ids = self.selected().map(|n| self.id(n)).collect::<Result<Vec<_>>>()?;
        if ids.is_empty() {
            return Err(E_FAIL.into());
        }
        let raw: Vec<_> = ids.iter().map(|id| id.as_ptr().cast()).collect();
        unsafe { i.folder()?.GetUIObjectOf(i.window, &raw, None) }
    }
    pub(crate) fn item(&self, i: &Icons, n: i32) -> Result<IShellItem> {
        let id = self.id(n as _)?;
        unsafe { SHCreateItemWithParent(None, &i.folder()?, id.as_ptr().cast()) }
    }
    pub(crate) fn folder(&self, n: i32) -> bool {
        self.entries.borrow().get(n as usize).is_some_and(|(_, e)| e.folder)
    }
    pub(crate) fn target(&self, i: &Icons, n: i32) -> Result<IDropTarget> {
        let id = self.id(n as _)?;
        unsafe { i.folder()?.GetUIObjectOf(i.window, &[id.as_ptr().cast()], None) }
    }
    pub(crate) fn edit(&self) -> Result<()> {
        let n = self.send(LVM_GETNEXTITEM, -1, LVNI_FOCUSED as _);
        if n < 0 || self.send(LVM_EDITLABELW, n, 0) == 0 {
            return Err(E_FAIL.into());
        }
        Ok(())
    }

    pub(crate) fn open_folders(&self, i: &Icons) -> bool {
        unsafe {
            let Ok(items) = i.data().and_then(|d| SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(&d)) else { return false };
            open_all(folders_in(&items).unwrap_or_default())
        }
    }
    fn invoke(&self, i: &Icons, verb: PCSTR) -> Result<()> {
        let menu: IContextMenu = self.selection(i)?;
        let command = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as _, hwnd: i.window, lpVerb: verb, nShow: SW_SHOWNORMAL.0, ..Default::default() };
        unsafe { menu.InvokeCommand(&command) }
    }
    /// What is selected was cut. It looks faint until it is pasted or something else is copied.
    pub(crate) fn cut(&self, i: &Icons) {
        let keys = {
            let entries = self.entries.borrow();
            self.selected().filter_map(|n| entries.get(n).map(|e| e.0.clone())).collect()
        };
        if self.faint.replace(keys).is_empty() {
            let _ = unsafe { windows::Win32::System::DataExchange::AddClipboardFormatListener(i.window) };
        }
        self.faint();
    }
    fn faint(&self) {
        let keys = self.faint.borrow();
        for (n, (key, _)) in self.entries.borrow().iter().enumerate() {
            let on = keys.contains(key);
            if on != (self.send(LVM_GETITEMSTATE, n as _, LVIS_CUT.0 as _) != 0) {
                let state = LVITEMW { state: if on { LVIS_CUT } else { Default::default() }, stateMask: LVIS_CUT, ..Default::default() };
                self.send(LVM_SETITEMSTATE, n as _, &raw const state as isize);
            }
        }
    }
    /// The clipboard has something else, or the same told once more.
    fn clipboard(&self, i: &Icons, on_it: Option<Vec<PathBuf>>) {
        let keys = self.faint.borrow();
        if keys.is_empty() || on_it.is_some_and(|files| files.len() == keys.len() && files.iter().all(|f| keys.iter().any(|k| Path::new(k) == f))) {
            return;
        }
        drop(keys);
        self.faint.take();
        let _ = unsafe { windows::Win32::System::DataExchange::RemoveClipboardFormatListener(i.window) };
        self.faint();
    }
    /// Another name for this computer or the bin.
    pub(crate) fn name_system(&self, i: &Icons, n: i32, name: &str) -> Result<()> {
        if !name.trim().is_empty() {
            let id = self.id(n as _)?;
            unsafe { i.folder()?.SetNameOf(Some(i.window), id.as_ptr().cast(), &HSTRING::from(name.trim()), SHGDN_INFOLDER, None)? };
            self.work.refresh();
        }
        Ok(())
    }
    fn can_rename(&self, i: &Icons, n: usize) -> bool {
        let mut can = CAN_RENAME.0;
        self.id(n).and_then(|id| unsafe { i.folder()?.GetAttributesOf(&[id.as_ptr().cast()], &mut can) }).is_ok() && can & CAN_RENAME.0 != 0
    }
    fn open(&self, i: &Icons) {
        if !self.open_folders(i) {
            let _ = self.invoke(i, s!("open"));
        }
    }
    pub(crate) fn takes(&self, i: &Icons, m: &MSG) -> bool {
        if m.message != WM_KEYDOWN {
            return m.hwnd == self.list && self.held_keys(i, m);
        }
        let key = VIRTUAL_KEY(m.wParam.0 as _);
        if m.hwnd != self.list {
            if !matches!(key, VK_ESCAPE | VK_RETURN) || m.hwnd.is_invalid() || self.send(LVM_GETEDITCONTROL, 0, 0) != util::id(m.hwnd) {
                return false;
            }
            // Losing focus submits the edit, even when some versions of the control
            // are asked to cancel it. Discard that notification before it can queue I/O.
            self.cancelling.set(key == VK_ESCAPE);
            unsafe {
                let _ = SetFocus(Some(self.list));
            }
            return true;
        }
        match key {
            VK_F2 => {
                let _ = self.edit();
            }
            VK_F5 => self.work.refresh(),
            VK_N if desk_menu::held(VK_CONTROL) && desk_menu::held(VK_SHIFT) => {
                if m.lParam.0 & (1 << 30) == 0 {
                    self.create_folder();
                }
            }
            VK_RETURN => self.open(i),
            VK_A if desk_menu::held(VK_CONTROL) => {
                let state = LVITEMW { state: LVIS_SELECTED, stateMask: LVIS_SELECTED, ..Default::default() };
                self.send(LVM_SETITEMSTATE, -1, &raw const state as isize);
            }
            VK_C | VK_X if desk_menu::held(VK_CONTROL) => {
                let cut = key == VK_X;
                if self.invoke(i, if cut { s!("cut") } else { s!("copy") }).is_ok() && cut {
                    self.cut(i);
                }
            }
            VK_Z | VK_Y if desk_menu::held(VK_CONTROL) && !desk_menu::held(VK_SHIFT) => {
                if m.lParam.0 & (1 << 30) == 0 {
                    crate::desk_undo::go(key == VK_Y);
                }
            }
            _ => return false,
        }
        true
    }
    pub(crate) fn message(&self, i: &Icons, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        unsafe {
            match m {
                READY => self.update(),
                TOLD => self.work.again(),
                TIP => self.tell(),
                WM_CLIPBOARDUPDATE => {
                    let on_it = OleGetClipboard().ok().filter(crate::desk_files::cut).and_then(|o| crate::desk_files::dropped(&o));
                    self.clipboard(i, on_it);
                }
                PLACES_READ => {
                    self.work.unseen.store(false, Ordering::Release);
                    self.settle(0);
                    self.close_gaps();
                }
                WM_NOTIFYFORMAT => return Some(LRESULT(NFR_UNICODE as _)),
                WM_SETFOCUS => {
                    let _ = SetFocus(Some(self.list));
                }
                WM_SIZE => {
                    let _ = SetWindowPos(self.list, None, 0, 0, l.0 as u16 as i32, (l.0 >> 16) as u16 as i32, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                WM_SHOWWINDOW => {
                    self.work.hidden.store(w.0 == 0, Ordering::Release);
                    self.work.refresh();
                    return None;
                }
                WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                    label_colors(self.list);
                    self.work.refresh();
                }
                WM_ERASEBKGND | WM_PRINTCLIENT => {
                    desktop::draw(HDC(w.0 as _));
                    return Some(LRESULT(1));
                }
                WM_NOTIFY => {
                    let hdr = (l.0 as *const NMHDR).as_ref()?;
                    if hdr.hwndFrom != self.list {
                        return None;
                    }
                    match hdr.code {
                        LVN_ITEMACTIVATE => self.open(i),
                        LVN_GETINFOTIPW => self.ask(l),
                        LVN_BEGINLABELEDITW => {
                            self.cancelling.set(false);
                            let n = (*(l.0 as *const NMLVDISPINFOW)).item.iItem as usize;
                            let edit = HWND(self.send(LVM_GETEDITCONTROL, 0, 0) as _);
                            let entries = self.entries.borrow();
                            let Some((key, e)) = entries.get(n).filter(|(key, _)| !key.starts_with("::") || self.can_rename(i, n)) else { return Some(LRESULT(1)) };
                            // Posted: the list selects all of it once it is back.
                            let _ = PostMessageW(Some(edit), EM_SETSEL, WPARAM(0), LPARAM(stem(&e.label, key, e.folder) as _));
                            return None;
                        }
                        LVN_ENDLABELEDITW => {
                            let _ = PostMessageW(Some(i.window), READY, WPARAM(0), LPARAM(0));
                            if self.cancelling.replace(false) {
                                return Some(LRESULT(0));
                            }
                            return None;
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            }
            Some(LRESULT(0))
        }
    }
}

#[cfg(test)]
mod tests {
    mod arranging;
    mod contents;
    mod dragging;
    mod transfers;

    use super::*;
    use std::{
        fs,
        time::{Duration, Instant},
    };
    use windows::Win32::System::StationsAndDesktops::*;

    #[test]
    fn flush_now_waits_for_in_flight_worker_save() {
        let flushing = Arc::new(Mutex::new(()));
        let save = Arc::new(Mutex::new(BTreeMap::new()));
        let finished = Arc::new(AtomicBool::new(false));
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();

        let (f1, s1, done1) = (Arc::clone(&flushing), Arc::clone(&save), Arc::clone(&finished));
        let worker = std::thread::spawn(move || {
            let _guard = f1.lock().unwrap();
            let _ = started_tx.send(());
            release_rx.recv().unwrap();
            done1.store(true, Ordering::Release);
            drop(s1.lock().unwrap());
        });
        started_rx.recv().unwrap();

        let (f2, s2, done2) = (Arc::clone(&flushing), Arc::clone(&save), Arc::clone(&finished));
        let (flushed_tx, flushed_rx) = std::sync::mpsc::channel();
        let waiter = std::thread::spawn(move || {
            let _guard = f2.lock().unwrap();
            assert!(done2.load(Ordering::Acquire), "flush_now returned before worker save finished");
            let _ = flush_pending(&s2, |_, _| true);
            let _ = flushed_tx.send(());
        });
        // Waiter must still be blocked while worker holds `flushing`.
        assert!(flushed_rx.recv_timeout(Duration::from_millis(80)).is_err());
        release_tx.send(()).unwrap();
        flushed_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        worker.join().unwrap();
        waiter.join().unwrap();
    }

    #[test]
    fn failed_save_is_retained_until_next_flush_without_clobbering_newer_layout() {
        let save = Mutex::new(BTreeMap::new());
        let first = Arc::new(Places::from([("a".into(), (1, 2))]));
        let second = Arc::new(Places::from([("a".into(), (9, 9))]));
        save.lock().unwrap().insert("m1".into(), Arc::clone(&first));
        let mut attempts = 0;
        let failed = flush_pending(&save, |_, places| {
            attempts += 1;
            assert_eq!(places, &*first);
            // Simulate a newer move arriving while the disk write failed.
            save.lock().unwrap().insert("m1".into(), Arc::clone(&second));
            false
        });
        assert_eq!((failed, attempts), (1, 1));
        assert_eq!(save.lock().unwrap().get("m1"), Some(&second));
        let failed = flush_pending(&save, |key, places| {
            attempts += 1;
            assert_eq!(key, "m1");
            assert_eq!(places, &*second);
            true
        });
        assert_eq!((failed, attempts), (0, 2));
        assert!(save.lock().unwrap().is_empty());
    }

    #[test]
    fn a_busy_file_is_tried_again_but_not_for_ever() {
        let mut retry = Retry::default();
        assert_eq!(retry.wait(true), INFINITE);
        let waits: Vec<_> = std::iter::from_fn(|| Some(retry.wait(false)).filter(|w| *w != INFINITE)).collect();
        assert_eq!((waits.len(), waits[0], waits[8]), (9, 1000, 256_000));
        assert_eq!(retry.wait(false), 1000, "the next change begins again");
        assert_eq!((retry.wait(true), retry.wait(false)), (INFINITE, 1000));

        let work = Work {
            event: unsafe { CreateEventW(None, false, false, None) }.unwrap().0 as isize,
            stop: Default::default(),
            hidden: Default::default(),
            refresh: Default::default(),
            layouts: Mutex::default(),
            unread: AtomicBool::new(true),
            unseen: Default::default(),
            flushing: Mutex::default(),
            save: Mutex::new([("screen".into(), Arc::new(Places::from([("moved".into(), (5, 6))])))].into()),
            ready: Mutex::default(),
            create_folder: Default::default(),
            again: Default::default(),
            sort: Mutex::default(),
            art: Default::default(),
            px: Default::default(),
            look: Mutex::new(Some(Look::default())),
            asked: Mutex::default(),
            tip: Mutex::default(),
        };
        let busy = || Err(std::io::ErrorKind::PermissionDenied.into());
        let kept = || Ok([("screen".into(), Places::from([("moved".into(), (1, 2)), ("other".into(), (3, 4))]))].into());
        assert!(!work.settle(0, busy, |_, _| unreachable!("what was kept is not known"), |_| false));
        assert!(!work.settle(0, kept, |_, _| false, |_| true), "it could be read, but not written");
        let mut written = vec![];
        let write = |key, places: &Places| {
            written.push((key, places.clone()));
            true
        };
        assert!(work.settle(0, || unreachable!("known by now"), write, |_| unreachable!("written before")));
        assert_eq!(written, [("screen".into(), Places::from([("moved".into(), (5, 6)), ("other".into(), (3, 4))]))]);
        assert!(work.save.lock().unwrap().is_empty() && work.look.lock().unwrap().is_none());
    }

    #[track_caller]
    fn until(mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(8), "missing desktop update");
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn accessible_items(desk: HDESK, list: &List) {
        use windows::Win32::System::{Com::*, Variant::VARIANT};
        use windows::Win32::UI::Accessibility::*;
        let desktop = desk.0 as usize;
        let hwnd = util::id(list.list);
        let labels: Vec<_> = list.entries.borrow().iter().map(|(_, item)| item.label.clone()).collect();
        let reader = std::thread::spawn(move || unsafe {
            SetThreadDesktop(HDESK(desktop as _)).unwrap();
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            {
                let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
                let root = uia.ElementFromHandle(util::hwnd(hwnd)).unwrap();
                let items = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0)).unwrap();
                let rows = root.FindAll(TreeScope_Children, &items).unwrap();
                assert_eq!(rows.Length().unwrap(), 2);
                for (n, label) in labels.iter().enumerate() {
                    let row = rows.GetElement(n as _).unwrap();
                    assert_eq!(row.CurrentName().unwrap().to_string(), *label);
                    let r = row.CurrentBoundingRectangle().unwrap();
                    assert!(r.right > r.left && r.bottom > r.top);
                    let selection: IUIAutomationSelectionItemPattern = row.GetCurrentPatternAs(UIA_SelectionItemPatternId).unwrap();
                    assert_eq!(selection.CurrentIsSelected().unwrap().as_bool(), n == 0);
                }
            }
            CoUninitialize();
        });
        until(|| reader.is_finished());
        reader.join().unwrap();
    }

    fn paste_files(icons: &Icons, folder: &Path) {
        use windows::Win32::System::{Com::*, DataExchange::RegisterClipboardFormatW, Memory::*};
        let dir = icons.dir().unwrap();
        let file = folder.join("paste.txt");
        let pasted = dir.join("paste.txt");
        fs::write(&file, b"paste").unwrap();
        let data: IDataObject = unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file.as_path()), None).unwrap();
            item.BindToHandler(None, &BHID_DataObject).unwrap()
        };
        let paths = unsafe { crate::desk_files::dropped(&data).unwrap() };
        for effect in [DROPEFFECT_COPY, DROPEFFECT_MOVE] {
            unsafe {
                let format =
                    FORMATETC { cfFormat: RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) as _, dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as _, ..Default::default() };
                let g = GlobalAlloc(GMEM_MOVEABLE, size_of::<u32>()).unwrap();
                let p = GlobalLock(g).cast::<u32>();
                assert!(!p.is_null());
                p.write(effect.0);
                let _ = GlobalUnlock(g);
                let medium = STGMEDIUM { tymed: format.tymed, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() };
                data.SetData(&format, &medium, true).unwrap();
            }
            let cut = crate::desk_files::cut(&data);
            assert_eq!(cut, effect == DROPEFFECT_MOVE);
            assert!(crate::desk_files::paste_into(&dir, &paths, cut).unwrap());
            until(|| icons.places().len() == 3);
            assert_eq!(fs::read(&pasted).unwrap(), b"paste");
            assert_eq!(file.exists(), !cut);
            let same = std::slice::from_ref(&pasted);
            assert!(!crate::desk_files::paste_into(&dir, same, true).unwrap());
            if !cut {
                assert!(crate::desk_files::paste_into(&dir, same, false).unwrap());
                let duplicate = dir.join("paste (2).txt");
                assert_eq!(fs::read(&duplicate).unwrap(), b"paste");
                assert_eq!(fs::read(&pasted).unwrap(), b"paste");
                fs::remove_file(duplicate).unwrap();
            }
            fs::remove_file(&pasted).unwrap();
            until(|| icons.places().len() == 2);
        }
    }

    fn drop_on_folder(icons: &Icons, folder: &Path) {
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON};

        let list = icons.native().unwrap();
        let data = icons.data().unwrap();
        crate::desk_drop::shut(icons.window);
        let door = crate::desk_drop::door(icons).unwrap();
        let mut pt = list.position(1).unwrap();
        pt.x += 12;
        pt.y += 12;
        unsafe {
            assert!(ClientToScreen(list.list, &mut pt).as_bool());
            let at = POINTL { x: pt.x, y: pt.y };
            let enter = || {
                let mut effect = DROPEFFECT_COPY;
                door.DragEnter(&data, MK_LBUTTON | MK_CONTROL, at, &mut effect).unwrap();
                assert_eq!(effect, DROPEFFECT_COPY);
                assert_eq!(crate::desk_glass::target_now(), 1);
            };
            enter();
            let pending = folder.with_file_name("incoming.txt");
            fs::write(&pending, b"incoming").unwrap();
            until(|| list.work.ready.lock().unwrap().is_some());
            list.update();
            assert_eq!(icons.places().len(), 2);
            door.DragLeave().unwrap();
            assert_eq!(crate::desk_glass::target_now(), -1);
            until(|| icons.places().len() == 3);
            enter();
            fs::remove_file(pending).unwrap();
            until(|| list.work.ready.lock().unwrap().is_some());
            let mut effect = DROPEFFECT_COPY;
            door.Drop(&data, MK_CONTROL, at, &mut effect).unwrap();
            let copy = folder.join("alpha.txt");
            until(|| copy.exists() && icons.places().len() == 2);
            assert_eq!(fs::read(&copy).unwrap(), b"fixture");
            assert!(folder.with_file_name("alpha.txt").exists());
            fs::remove_file(copy).unwrap();
        }
    }

    /// The worker has read what was kept, and the user drops an icon before the list shows it.
    #[test]
    fn a_move_before_the_kept_places_show_loses_no_other() {
        if !crate::away::away("a_move_before_the_kept_places_show_loses_no_other") {
            return;
        }
        let dir = crate::util::long_temp().join(format!("ShelliteKept-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.clone();
        let result = std::thread::spawn(move || unsafe {
            OleInitialize(None).unwrap();
            crate::away::newer_controls();
            let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 1100, 800, None, None, None, None).unwrap();
            let [a, b] = ["a.txt", "b.txt"].map(|n| path.join(n).to_string_lossy().into_owned());
            [&a, &b].into_iter().for_each(|p| fs::write(p, "x").unwrap());
            let icons = create(root, Some(&path)).unwrap();
            desk_menu::begin(&icons);
            let list = icons.native().unwrap();
            list.set_look(Look { grid: false, ..Default::default() });
            until(|| icons.places().len() == 2);
            let queue = list.work.flushing.lock().unwrap(); // the worker of a test folder throws away what is queued
            let kept = || Ok([(String::new(), Places::from([(a.clone(), (500, 400)), (b.clone(), (600, 500))]))].into());
            let at = |key: &String| icons.places().iter().find(|p| p.0 == *key).unwrap().1;
            // Whoever reads it says so to the window of the view. At the end of Shellite that is not the worker.
            for window in [util::id(icons.window), list.teller()] {
                list.work.layouts.lock().unwrap().clear();
                list.work.save.lock().unwrap().clear();
                list.work.unread.store(true, Ordering::Release);
                list.put(0, 20, 20);
                list.put(1, 20, 200);
                assert!(list.work.know(window, kept));
                let row = icons.places().iter().position(|p| p.0 == a).unwrap();
                icons.choose(row as i32).unwrap();
                list.move_selected(POINT { x: 0, y: 0 }, POINT { x: 60, y: 60 }).unwrap();
                let moved = at(&a);
                let wanted = Places::from([(a.clone(), moved), (b.clone(), (600, 500))]);
                assert_eq!(*list.work.save.lock().unwrap()[""], wanted, "the place of the other one is lost");
                until(|| at(&b) == (600, 500));
                assert_eq!(at(&a), moved);
                // From now on all of them are where they belong.
                list.move_selected(POINT { x: 0, y: 0 }, POINT { x: 30, y: 30 }).unwrap();
                assert_eq!(*list.work.save.lock().unwrap()[""], Places::from([(a.clone(), at(&a)), (b.clone(), (600, 500))]));
            }
            drop(queue);
            DestroyWindow(root).unwrap();
            drop(icons);
            OleUninitialize();
        })
        .join();
        fs::remove_dir_all(dir).unwrap();
        result.unwrap();
    }

    #[test]
    fn native_files_on_private_desktop() {
        let name = format!("ShelliteFiles-{}", std::process::id());
        let dir = crate::util::long_temp().join(&name);
        fs::create_dir(&dir).unwrap();
        let path = dir.clone();
        let result = std::thread::spawn(move || unsafe {
            let desk = CreateDesktopW(&HSTRING::from(name), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            assert!(GetShellWindow().is_invalid());
            OleInitialize(None).unwrap();
            let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 1100, 800, None, None, None, None).unwrap();
            let file = path.join("alpha.txt");
            fs::write(&file, b"fixture").unwrap();
            let icons = create(root, Some(&path)).unwrap();
            assert!(icons.view().is_err());
            desk_menu::begin(&icons);
            let list = icons.native().unwrap();
            // Any place will do here. The grid has a test of its own.
            list.set_look(Look { grid: false, ..Default::default() });
            until(|| icons.places().len() == 1);
            let key = file.to_string_lossy().to_string();
            assert_eq!(icons.places()[0].0, key);
            assert_ne!(list.send(LVM_GETIMAGELIST, 0, 0), 0);
            icons.choose(0).unwrap();
            assert_eq!(list.chosen(), 1);
            let item = icons.item(0).unwrap();
            assert_eq!(util::take(item.GetDisplayName(SIGDN_FILESYSPATH).unwrap()), key);
            assert_eq!(crate::desk_files::dropped(&icons.data().unwrap()).unwrap(), std::slice::from_ref(&file));
            let _: IContextMenu = list.selection(&icons).unwrap();
            let _ = SetFocus(Some(list.list));
            let key_down = |hwnd, key: VIRTUAL_KEY| icons.takes(&MSG { hwnd, message: WM_KEYDOWN, wParam: WPARAM(key.0 as _), ..Default::default() });
            assert!(key_down(list.list, VK_F2));
            let edit = HWND(list.send(LVM_GETEDITCONTROL, 0, 0) as _);
            assert!(!edit.is_invalid());
            SetWindowTextW(edit, w!("cancelled.txt")).unwrap();
            let pending = path.join("pending.txt");
            fs::write(&pending, b"pending").unwrap();
            until(|| list.work.ready.lock().unwrap().is_some());
            assert_eq!(icons.places().len(), 1);
            assert!(key_down(edit, VK_ESCAPE));
            assert_eq!(list.send(LVM_GETEDITCONTROL, 0, 0), 0);
            assert!(!list.cancelling.get());
            until(|| icons.places().len() == 2);
            assert!(file.exists() && !path.join("cancelled.txt").exists());
            fs::remove_file(pending).unwrap();
            until(|| icons.places().len() == 1);
            let original = Arc::new(Places::from([(key.clone(), (310, 240))]));
            list.work.layouts.lock().unwrap().insert(String::new(), original);
            list.restore_layout(0);
            assert_eq!(icons.places()[0].1, (310, 240));
            // A directory scan started before the drag must not undo the move.
            list.receiving(true);
            list.work.refresh();
            until(|| list.work.ready.lock().unwrap().is_some());
            list.move_selected(POINT { x: 10, y: 15 }, POINT { x: 55, y: 65 }).unwrap();
            list.receiving(false);
            assert_eq!(icons.places()[0].1, (355, 290));
            // The rest of a synced folder has not come yet, and one file was deleted. Moving another must not lose the first.
            let place = |n: &str| list.work.layouts.lock().unwrap()[""].get(&path.join(n).to_string_lossy().into_owned()).copied();
            let late = Places::from(["away\\late.txt", "deleted.txt"].map(|n| (path.join(n).to_string_lossy().into_owned(), (70, 80))));
            list.work.layouts.lock().unwrap().insert(String::new(), Arc::new(late));
            list.move_selected(POINT { x: 0, y: 0 }, POINT { x: 0, y: 0 }).unwrap();
            assert_eq!((place("alpha.txt"), place("away\\late.txt")), (Some((355, 290)), Some((70, 80))));
            let written = without_gone(&list.work.layouts.lock().unwrap()[""].clone());
            assert_eq!(written.len(), 2, "only the deleted one is dropped: {written:?}");
            // Busy at the start: nothing is written over what was kept, and once it can be read only what was moved is new.
            let queue = list.work.flushing.lock().unwrap(); // the worker of a test folder throws away what is queued
            let window = util::id(icons.window);
            let other = path.join("away\\late.txt").to_string_lossy().into_owned();
            let busy = || {
                list.work.layouts.lock().unwrap().clear();
                list.work.save.lock().unwrap().clear();
                list.work.unread.store(true, Ordering::Release);
            };
            let kept = |at| Ok([(String::new(), Places::from([(key.clone(), at), (other.clone(), (70, 80))]))].into());
            busy();
            list.put(0, 20, 20);
            assert!(!list.work.know(window, || Err(std::io::ErrorKind::PermissionDenied.into())));
            assert!(list.work.know(window, || kept((355, 290))) && list.work.save.lock().unwrap().is_empty());
            until(|| icons.places()[0].1 == (355, 290));
            busy();
            list.move_selected(POINT { x: 0, y: 0 }, POINT { x: 40, y: 0 }).unwrap();
            assert!(list.work.layouts.lock().unwrap().is_empty());
            assert!(list.work.know(window, || kept((200, 150))));
            let both = Places::from([(key.clone(), (395, 290)), (other.clone(), (70, 80))]);
            assert_eq!((&*list.work.layouts.lock().unwrap()[""], &*list.work.save.lock().unwrap()[""]), (&both, &both));
            until(|| icons.places()[0].1 == (395, 290));
            drop(queue);
            list.move_selected(POINT { x: 40, y: 0 }, POINT { x: 0, y: 0 }).unwrap();
            let folder = path.join("Unterlagen");
            fs::create_dir(&folder).unwrap();
            until(|| icons.places().len() == 2);
            assert!(list.target(&icons, 1).is_ok());
            if let Some(output) = std::env::var_os("SHELLITE_NATIVE_PREVIEW") {
                use windows::Win32::Graphics::Gdi::*;
                let src = GetDC(Some(list.list));
                let dc = CreateCompatibleDC(Some(src));
                let bitmap = CreateCompatibleBitmap(src, 520, 430);
                let output = Path::new(&output);
                for (file, color) in [(output.to_owned(), 0x39271f), (output.with_extension("light.png"), 0xfaf8f5)] {
                    let old = SelectObject(dc, bitmap.into());
                    let brush = CreateSolidBrush(COLORREF(color));
                    FillRect(dc, &RECT { left: 0, top: 0, right: 520, bottom: 430 }, brush);
                    let _ = DeleteObject(brush.into());
                    SendMessageW(list.list, WM_PRINTCLIENT, Some(WPARAM(dc.0 as _)), Some(LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as _)));
                    SelectObject(dc, old);
                    let mut image = crate::image::from_hbitmap(bitmap).unwrap();
                    for pixel in image.bgra.as_chunks_mut::<4>().0 {
                        pixel[3] = 255;
                    }
                    crate::image::save_png(&file, &image).unwrap();
                }
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(dc);
                ReleaseDC(Some(list.list), src);
            }
            assert_eq!(list.chosen(), 1);
            assert_eq!(icons.places()[0], (key.clone(), (355, 290)));
            drop_on_folder(&icons, &folder);
            paste_files(&icons, &folder);
            accessible_items(desk, list);
            let left = RECT { left: 0, top: 0, right: 560, bottom: 740 };
            let right = RECT { left: 560, top: 320, right: 1100, bottom: 740 };
            icons.place(&[left, right]);
            list.move_selected(list.position(0).unwrap(), POINT { x: 830, y: 220 }).unwrap();
            assert_eq!(icons.places()[0].1, (830, 320));
            list.move_selected(list.position(0).unwrap(), POINT { x: 830, y: 780 }).unwrap();
            let pair = icons.places()[0].1;
            assert!(pair.1 <= 740 - 48);
            list.place(&[left], String::new());
            assert_eq!(icons.places()[0].1, (355, 290));
            icons.place(&[left, right]);
            assert_eq!(icons.places()[0].1, pair);
            let _ = ShowWindow(icons.window, SW_HIDE);
            assert!(list.work.hidden.load(Ordering::Acquire));
            let other = path.join("renamed.txt");
            fs::rename(&file, &other).unwrap();
            let _ = ShowWindow(icons.window, SW_SHOWNOACTIVATE);
            assert!(!list.work.hidden.load(Ordering::Acquire));
            until(|| icons.places().iter().any(|(k, _)| k == other.to_str().unwrap()));
            assert_eq!(list.chosen(), 0);
            fs::remove_file(other).unwrap();
            fs::remove_dir(folder).unwrap();
            until(|| icons.places().is_empty());
            let base = path.join(smooth_core::i18n::tr("Folder"));
            fs::write(&base, b"keep").unwrap();
            let _ = SetFocus(Some(list.list));
            list.create_folder();
            until(|| list.send(LVM_GETEDITCONTROL, 0, 0) != 0);
            let edit = HWND(list.send(LVM_GETEDITCONTROL, 0, 0) as _);
            SetWindowTextW(edit, w!("Notes")).unwrap();
            assert!(key_down(edit, VK_RETURN));
            until(|| icons.places().iter().any(|(key, _)| key.ends_with("Notes")));
            assert!(path.join("Notes").is_dir());
            assert_eq!(fs::read(&base).unwrap(), b"keep");
            assert!(new_folder(&base).is_err());
            let work = Arc::downgrade(&list.work);
            drop(item);
            DestroyWindow(icons.window).unwrap();
            drop(icons);
            until(|| work.upgrade().is_none());
            // If neither view can open the folder, F5 must still be able to recover.
            let missing = path.join("missing");
            let broken = create(root, Some(&missing)).unwrap();
            desk_menu::begin(&broken);
            let start = Instant::now();
            while !PeekMessageW(&mut MSG::default(), Some(broken.window), desktop::FILES_FAILED, desktop::FILES_FAILED, PM_REMOVE).as_bool() {
                assert!(start.elapsed() < Duration::from_secs(8), "missing fallback request");
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(broken.fallback(root, broken.window).is_none());
            assert!(IsWindow(Some(broken.window)).as_bool());
            fs::create_dir(&missing).unwrap();
            fs::write(missing.join("back.txt"), b"back").unwrap();
            assert!(broken.takes(&MSG { hwnd: broken.native().unwrap().list, message: WM_KEYDOWN, wParam: WPARAM(VK_F5.0 as _), ..Default::default() }));
            until(|| broken.places().len() == 1);
            fs::write(missing.join("watched.txt"), b"watched").unwrap();
            until(|| broken.places().len() == 2);
            // A sync provider can swap the whole folder without touching its contents.
            let replacement = path.join("replacement");
            fs::create_dir(&replacement).unwrap();
            fs::write(replacement.join("new.txt"), b"new").unwrap();
            fs::rename(&missing, path.join("previous")).unwrap();
            fs::rename(&replacement, &missing).unwrap();
            until(|| matches!(broken.places().as_slice(), [(key, _)] if key.ends_with("new.txt")));
            fs::write(missing.join("later.txt"), b"later").unwrap();
            until(|| broken.places().len() == 2);
            assert!(broken.fallback(root, root).is_none());
            let windows = broken.fallback(root, broken.window).unwrap();
            assert!(!IsWindow(Some(broken.window)).as_bool());
            drop(broken);
            desk_menu::begin(&windows);
            until(|| windows.places().len() == 2);
            windows.choose(0).unwrap();
            assert_eq!(crate::desk_files::dropped(&windows.data().unwrap()).unwrap().len(), 1);
            windows.view().unwrap().DestroyViewWindow().unwrap();
            drop(windows);
            DestroyWindow(root).unwrap();
            OleUninitialize();
            desk.0 as usize
        })
        .join();
        fs::remove_dir_all(dir).unwrap();
        // Animations of Windows can hold it a little longer. It goes with this process.
        let _ = unsafe { CloseDesktop(HDESK(result.unwrap() as _)) };
    }
}
