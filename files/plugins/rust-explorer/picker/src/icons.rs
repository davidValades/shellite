//! Only visible rows ask for artwork. A single worker owns shell lookups, including shortcut
//! targets and customised folders. A closed window never waits for a slow shell extension.
use super::*;
use std::{collections::HashMap, sync::{Arc, atomic::{AtomicUsize, Ordering::Relaxed}, mpsc}};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use winrust_common::file_icons as art;

pub(super) const LOADED: u32 = WM_APP + 5;
type Sidebar = fn(&Path) -> i32;
static SIDEBAR: OnceLock<fn() -> Option<Sidebar>> = OnceLock::new();

/// The file manager supplies the same optional coloured icons it uses for its own sidebar.
pub fn sidebar_icons(provider: fn() -> Option<Sidebar>) { let _ = SIDEBAR.set(provider); }

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Key {
    Place(usize, PathBuf),
    Folder,
    Type(String),
    Item(PathBuf, bool),
}

impl Key {
    fn row(folder: &Path, row: &listing::Row) -> Self {
        if row.dir && !row.custom { return Self::Folder; }
        if !row.dir {
            let ext = row.name.rsplit_once('.').map_or(String::new(), |(_, s)| s.to_lowercase());
            if !art::own_icon_type(&ext) { return Self::Type(ext); }
        }
        Self::Item(folder.join(&row.name), row.dir)
    }

    fn read(&self, sidebar: Option<Sidebar>) -> i32 {
        match self {
            Self::Place(_, path) => sidebar.map_or(-1, |get| get(path)),
            Self::Folder => art::general_icon("x", true),
            Self::Type(ext) if ext.is_empty() => art::general_icon("x", false),
            Self::Type(ext) => art::general_icon(&format!("x.{ext}"), false),
            Self::Item(path, dir) => art::item_icon(path, *dir),
        }
    }
}

type Icon = (isize, i32);
pub(super) struct Cache {
    known: RefCell<HashMap<Key, Option<Icon>>>,
    generation: Arc<AtomicUsize>,
    ask: mpsc::SyncSender<(usize, Key)>,
    ready: mpsc::Receiver<(usize, Key, Icon)>,
    coloured: bool,
}

impl Cache {
    pub fn new(window: HWND) -> Self {
        let window = window as isize;
        let (ask, requests) = mpsc::sync_channel::<(usize, Key)>(128);
        let (send, ready) = mpsc::sync_channel(128);
        let generation = Arc::new(AtomicUsize::new(0));
        let current = generation.clone();
        let sidebar = SIDEBAR.get().and_then(|get| get());
        let _ = std::thread::Builder::new().spawn(move || {
            let com = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } >= 0;
            for (age, key) in requests {
                if age != current.load(Relaxed) { continue; }
                let index = key.read(sidebar);
                let icon = (art::small_icons(), index);
                if send.send((age, key, icon)).is_err() { break; }
                unsafe { PostMessageW(window as HWND, LOADED, 0, 0); }
            }
            if com { unsafe { CoUninitialize(); } }
        });
        Self { known: RefCell::default(), generation, ask, ready, coloured: sidebar.is_some() }
    }

    pub fn reset(&self) {
        self.generation.fetch_add(1, Relaxed);
        self.known.borrow_mut().retain(|key, v| matches!(key, Key::Place(..)) && v.is_some());
    }

    fn get(&self, key: Key) -> Option<Icon> {
        let mut known = self.known.borrow_mut();
        if let Some(icon) = known.get(&key) { return *icon; }
        // Keep the cache small even when paging through thousands of programs.
        if known.len() >= 512 { known.retain(|key, v| matches!(key, Key::Place(..)) || v.is_none()); }
        if self.ask.try_send((self.generation.load(Relaxed), key.clone())).is_ok() { known.insert(key, None); }
        None
    }

    pub fn row(&self, dir: &Path, row: &listing::Row) -> Option<Icon> { self.get(Key::row(dir, row)) }
    pub fn place(&self, i: usize, path: &Path) -> Option<Icon> {
        if !self.coloured { return None; }
        self.get(Key::Place(i, path.into()))
    }

    pub fn loaded(&self, window: HWND) {
        let mut rows = false;
        for (age, key, icon) in self.ready.try_iter() {
            // The old folder may have filled the queue before navigation. Give the
            // visible rows another chance to request their icons as it drains.
            if age != self.generation.load(Relaxed) { rows = true; continue; }
            let id = match key { Key::Place(i, _) => Some(PLACE + i as i32), _ => None };
            self.known.borrow_mut().insert(key, Some(icon));
            if let Some(id) = id { redraw(window, id); } else { rows = true; }
        }
        if rows { redraw(window, LIST); }
    }
}

impl Drop for Cache {
    fn drop(&mut self) { self.generation.fetch_add(1, Relaxed); }
}

fn redraw(window: HWND, id: i32) {
    unsafe {
        let h = GetDlgItem(window, id);
        if !h.is_null() { InvalidateRect(h, null(), 0); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_types_share_an_icon_but_programs_and_custom_folders_do_not() {
        let key = |name: &str, dir, custom| Key::row(Path::new(r"C:\demo"), &listing::Row { name: name.into(), dir, custom, size: 0, time: 0 });
        assert_eq!(key("a.TXT", false, false), key("b.txt", false, false));
        assert_eq!(key("one", true, false), Key::Folder);
        assert_ne!(key("one", true, true), key("two", true, true));
        for ext in ["exe", "ICO", "lnk", "url", "scr"] {
            assert_ne!(key(&format!("a.{ext}"), false, false), key(&format!("b.{ext}"), false, false));
        }
    }
}
