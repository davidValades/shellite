//! Desktop files. Both views use the same shell namespace and file operations.
#[cfg(test)]
pub(crate) mod native;
#[cfg(not(test))]
mod native;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Com::IStream;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::SystemServices::{SFGAO_CANRENAME as CAN_RENAME, SFGAO_FILESYSTEM as FILE_SYSTEM, SFGAO_FOLDER as FOLDER, SFGAO_LINK as LINK, SFGAO_STREAM as STREAM};
use windows::Win32::UI::Controls::{LVM_SETWORKAREAS, TBBUTTON};
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Who the view lives with. There are no menus or bars, so nearly every wish is turned down.
#[implement(IShellBrowser, ICommDlgBrowser)]
struct Host {
    window: HWND,
    folders: [String; 2],
    home: String,
    /// Not the desktop: everything in it is shown.
    all: bool,
}
fn no<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}
#[allow(non_snake_case)]
impl IOleWindow_Impl for Host_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.window)
    }
    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        no()
    }
}
#[allow(non_snake_case)]
impl IShellBrowser_Impl for Host_Impl {
    fn InsertMenusSB(&self, _: HMENU, _: *mut OLEMENUGROUPWIDTHS) -> Result<()> {
        no()
    }
    fn SetMenuSB(&self, _: HMENU, _: isize, _: HWND) -> Result<()> {
        no()
    }
    fn RemoveMenusSB(&self, _: HMENU) -> Result<()> {
        no()
    }
    fn SetStatusTextSB(&self, _: &PCWSTR) -> Result<()> {
        no()
    }
    fn EnableModelessSB(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn TranslateAcceleratorSB(&self, _: *const MSG, _: u16) -> Result<()> {
        no()
    }
    fn BrowseObject(&self, _: *const ITEMIDLIST, _: u32) -> Result<()> {
        no()
    }
    fn GetViewStateStream(&self, _: u32) -> Result<IStream> {
        no()
    }
    fn GetControlWindow(&self, _: u32) -> Result<HWND> {
        no()
    }
    fn SendControlMsg(&self, _: u32, _: u32, _: WPARAM, _: LPARAM, _: *mut LRESULT) -> Result<()> {
        no()
    }
    fn QueryActiveShellView(&self) -> Result<IShellView> {
        no()
    }
    fn OnViewWindowActive(&self, _: Ref<IShellView>) -> Result<()> {
        Ok(())
    }
    fn SetToolbarItems(&self, _: *const TBBUTTON, _: u32, _: u32) -> Result<()> {
        no()
    }
}

#[allow(non_snake_case)]
impl ICommDlgBrowser_Impl for Host_Impl {
    fn OnDefaultCommand(&self, view: Ref<IShellView>) -> Result<()> {
        // It knows what a double click means, but for folders it would call Explorer.
        let folders = view.as_ref().and_then(|v| unsafe { chosen_folders(v).ok() }).unwrap_or_default();
        if open_all(folders) {
            Ok(())
        } else {
            Err(S_FALSE.into())
        }
    }
    fn OnStateChange(&self, _: Ref<IShellView>, _: u32) -> Result<()> {
        if !self.all {
            crate::desktop::icons_changed();
        }
        Ok(())
    }
    fn IncludeObject(&self, _: Ref<IShellView>, item: *const ITEMIDLIST) -> Result<()> {
        if self.all {
            return Ok(());
        }
        let Ok(name) = (unsafe { SHGetNameFromIDList(item, SIGDN_DESKTOPABSOLUTEPARSING) }).map(crate::util::take) else { return Ok(()) };
        self.include(&name)
    }
}
impl Host {
    fn new(window: HWND, all: bool) -> Self {
        // Keep the configured path even when a redirected folder is temporarily missing.
        let at = |id| unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) }.map(crate::util::take).unwrap_or_default();
        Self { window, folders: [at(&FOLDERID_Desktop), at(&FOLDERID_PublicDesktop)], home: at(&FOLDERID_Profile), all }
    }
    fn include(&self, name: &str) -> Result<()> {
        const HIDDEN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel";
        let hidden = |id: &str| [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].iter().find_map(|root| crate::util::reg_u32(*root, HIDDEN, id));
        if smooth_core::session::on_desktop(name, &self.folders, &self.home, hidden) {
            Ok(())
        } else {
            Err(S_FALSE.into())
        }
    }
}

/// The name the shell has for something, given back when it is no longer needed.
struct Item(*mut ITEMIDLIST);
impl Drop for Item {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(self.0 as _)) };
    }
}

/// `false` only when there was no folder: then it is up to Windows. One that did not open is not.
fn open_all(folders: Vec<shellite_ahead::route::Route>) -> bool {
    let any = !folders.is_empty();
    let attempt = crate::desktop::Attempt::new();
    for f in folders {
        crate::desktop::route_as(f, &attempt);
    }
    any
}

/// The folders that are selected, also behind shortcuts, if there is nothing else among it.
unsafe fn chosen_folders(view: &IShellView) -> Result<Vec<shellite_ahead::route::Route>> {
    unsafe {
        let items: IShellItemArray = view.cast::<IFolderView>()?.Items(SVGIO_SELECTION)?;
        folders_in(&items)
    }
}
unsafe fn folders_in(items: &IShellItemArray) -> Result<Vec<shellite_ahead::route::Route>> {
    unsafe {
        // An archive is a folder, too, and a file at the same time.
        let ask = FOLDER | FILE_SYSTEM | STREAM | LINK;
        let mut out = vec![];
        for i in 0..items.GetCount()? {
            let mut item = items.GetItemAt(i)?;
            if item.GetAttributes(ask).unwrap_or_default().contains(LINK) {
                let target: IShellItem = item.BindToHandler(None, &BHID_LinkTargetItem)?;
                if items.GetCount()? == 1 && crate::desktop::alone() {
                    let name = crate::util::take(target.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?);
                    if shellite_ahead::route::command(&name, "").is_some() {
                        let shortcut = crate::util::take(item.GetDisplayName(SIGDN_FILESYSPATH)?);
                        if let Some(route) = crate::apps::shortcut_route(std::path::Path::new(&shortcut)) {
                            return Ok(vec![route]);
                        }
                    }
                }
                item = target;
            }
            // Virtual folders have parsing names but no filesystem path. Leave streams and app verbs alone.
            let name = crate::util::take(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?);
            let attributes = item.GetAttributes(ask).unwrap_or_default() & ask;
            if [crate::desktop::COMPUTER, crate::desktop::BIN].contains(&name.as_str()) || (attributes == FOLDER && shellite_ahead::route::location(&name)) {
                out.push(shellite_ahead::route::Route::Folder(name));
                continue;
            }
            let archive = || attributes.contains(FILE_SYSTEM | STREAM) && crate::apps::explorers_archive(std::path::Path::new(&name));
            if attributes != FOLDER | FILE_SYSTEM && !archive() {
                return Ok(vec![]);
            }
            out.push(shellite_ahead::route::Route::Folder(crate::util::take(item.GetDisplayName(SIGDN_FILESYSPATH)?)));
        }
        Ok(out)
    }
}

/// The files behind the selected shortcuts, each to be shown in its folder. None of them if there is one that Windows has to
/// explain, such as a shortcut to something that is gone.
unsafe fn targets_in(items: &IShellItemArray) -> Result<Vec<shellite_ahead::route::Route>> {
    unsafe {
        let mut out = vec![];
        for i in 0..items.GetCount()? {
            // Only what the shortcut says. Asking for the item behind it makes Windows look for a lost one, with a dialog.
            let (path, _) = crate::apps::behind(&crate::util::take(items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?));
            if !std::path::Path::new(&path).try_exists().unwrap_or(false) {
                return Ok(vec![]);
            }
            out.push(shellite_ahead::route::Route::Select(path));
        }
        Ok(out)
    }
}
#[test]
fn a_shortcut_shows_its_file_in_the_folder() {
    use shellite_ahead::route::Route;
    unsafe { OleInitialize(None).unwrap() };
    let dir = crate::util::long_temp().join(format!("shellite-target-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, gone) = (dir.join("a, b.txt"), dir.join("gone.txt"));
    for f in [&file, &gone] {
        std::fs::write(f, b"").unwrap();
    }
    let link = |name: &str, to: &std::path::Path| unsafe {
        let at = dir.join(name);
        crate::apps::write_link(&at, to.to_str().unwrap(), "", "").unwrap();
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(at.as_path()), None).unwrap();
        SHCreateShellItemArrayFromShellItem::<_, IShellItemArray>(&item).unwrap()
    };
    let (alive, dead) = (link("alive.lnk", &file), link("dead.lnk", &gone));
    let path = file.to_str().unwrap().to_owned();
    assert_eq!(unsafe { targets_in(&alive) }.unwrap(), [Route::Select(path)]);
    std::fs::remove_file(&gone).unwrap();
    assert!(unsafe { targets_in(&dead) }.unwrap_or_default().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

unsafe fn folder(instead: Option<&std::path::Path>) -> Result<IShellFolder> {
    unsafe {
        match instead {
            None => SHGetDesktopFolder(),
            Some(d) => SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(d), None)?.BindToHandler(None, &BHID_SFObject),
        }
    }
}

#[derive(Clone)]
enum View {
    Windows(IShellView),
    Native(Rc<native::List>),
}
#[derive(Clone)]
pub struct Icons {
    view: View,
    /// A folder that stands in for the desktop, to try things out.
    instead: Option<std::path::PathBuf>,
    pub window: HWND,
}
/// Explicit, read-only snapshot while Explorer still owns its desktop. Never request a new shell.
pub fn snapshot() -> Result<()> {
    use smooth_core::{session::Arrangements, store};
    use windows::Win32::System::{Com::*, Variant::VARIANT};
    if crate::desktop::testing() || !crate::desktop::explorer_is_shell() {
        return Err(E_FAIL.into());
    }
    unsafe {
        OleInitialize(None)?;
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let empty = VARIANT::default();
        let service: IServiceProvider = all.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?.cast()?;
        let browser: IShellBrowser = service.QueryService(&SID_STopLevelBrowser)?;
        let icons = Icons { view: View::Windows(browser.QueryActiveShellView()?), window: HWND::default(), instead: None };
        let key = crate::desktop::layout_key();
        // Empty also when one of them could not be read: half an arrangement is worse than the one before.
        let places = icons.places();
        if places.is_empty() || crate::desktop::layout_key() != key {
            return Err(E_FAIL.into());
        }
        let path = crate::util::data_dir().join("desktop-explorer-v1.json");
        let mut data = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Arrangements>(&bytes).map_err(|_| Error::from(E_FAIL))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Arrangements::new(),
            _ => return Err(E_FAIL.into()),
        };
        data.insert(key, places.into_iter().collect());
        store::save(&path, &data).map_err(|_| Error::from(E_FAIL))
    }
}
/// `snapshot` for whoever is about to do without Explorer. One that does not answer must not hold that up.
pub fn import(wait: std::time::Duration) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let made = std::thread::Builder::new().name("explorer icons".into()).spawn(move || tx.send(snapshot().is_ok()));
    made.is_ok() && rx.recv_timeout(wait).unwrap_or(false)
}
/// Read-only list of icon rectangles on Explorer's desktop so companion widgets avoid them.
/// Requires COM/OLE to be initialised on the calling thread and never injects into Explorer.
pub(crate) fn explorer_occupied() -> Vec<smooth_core::widgets::Area> {
    use windows::Win32::System::{Com::*, Variant::VARIANT};
    if !crate::desktop::explorer_is_shell() {
        return vec![];
    }
    unsafe {
        let Ok(all): Result<IShellWindows> = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) else { return vec![] };
        let empty = VARIANT::default();
        let Ok(service): Result<IServiceProvider> = all.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH).and_then(|d| d.cast()) else {
            return vec![];
        };
        let Ok(browser): Result<IShellBrowser> = service.QueryService(&SID_STopLevelBrowser) else { return vec![] };
        let Ok(view) = browser.QueryActiveShellView() else { return vec![] };
        let Ok(fv): Result<IFolderView> = view.cast() else { return vec![] };
        let count = fv.ItemCount(SVGIO_ALLVIEW).unwrap_or(0).max(0);
        let mut out = Vec::with_capacity(count as usize);
        for index in 0..count {
            if let Ok(item) = fv.Item(index) {
                if let Ok(p) = fv.GetItemPosition(item) {
                    out.push(smooth_core::widgets::Area { x: p.x, y: p.y, w: 96, h: 94, dpi: 96 });
                }
                CoTaskMemFree(Some(item as _));
            }
        }
        out
    }
}
impl Icons {
    /// Our own. That of Windows only if ours cannot be made, or with `SHELLITE_NATIVE_FILES=0`.
    pub(crate) fn desktop(window: HWND) -> Option<Self> {
        if std::env::var("SHELLITE_NATIVE_FILES").as_deref() != Ok("0") && !hidden() {
            if let Ok(icons) = native::create(window, None) {
                return Some(icons);
            }
            let windows = Self::new(window);
            crate::recovery::record("files-create", if windows.is_some() { "windows-view" } else { "view-failed" }, None);
            return windows;
        }
        Self::new(window)
    }

    pub(crate) fn native(&self) -> Option<&native::List> {
        match &self.view {
            View::Native(list) => Some(list),
            _ => None,
        }
    }
    /// Put them into this window. `None` when they are switched off, or when Windows has no view to give.
    /// The thread must be a single-threaded apartment and go on handling messages.
    pub fn new(window: HWND) -> Option<Icons> {
        Icons::of(window, None)
    }
    /// The same with a folder in place of the desktop.
    pub fn of(window: HWND, instead: Option<&std::path::Path>) -> Option<Icons> {
        if instead.is_none() && hidden() {
            return None;
        }
        unsafe {
            let host: IShellBrowser = Host::new(window, instead.is_some()).into();
            let view: IShellView = folder(instead).ok()?.CreateViewObject(window).ok()?;
            let mut r = RECT::default();
            GetClientRect(window, &mut r).ok()?;
            let how = FOLDERSETTINGS { ViewMode: FVM_ICON.0 as u32, fFlags: (FWF_DESKTOP.0 | FWF_TRANSPARENT.0 | FWF_NOCLIENTEDGE.0 | FWF_NOSCROLL.0) as u32 };
            let h = view.CreateViewWindow(None, &how, &host, &r).ok()?;
            if let Ok(v) = view.cast::<IFolderView2>() {
                // Where they stand is up to the user.
                let _ = v.SetCurrentFolderFlags((FWF_AUTOARRANGE.0 | FWF_SNAPTOGRID.0) as u32, FWF_SNAPTOGRID.0 as u32);
            }
            let _ = view.UIActivate(SVUIA_ACTIVATE_NOFOCUS.0 as u32);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            Some(Icons { view: View::Windows(view), instead: instead.map(Into::into), window: h })
        }
    }
    /// Keep the native view and its F5 handler until Windows has a replacement.
    pub(crate) fn fallback(&self, parent: HWND, failed: HWND) -> Option<Icons> {
        if failed != self.window || self.native().is_none() {
            return None;
        }
        let replacement = Self::of(parent, self.instead.as_deref());
        if self.instead.is_none() {
            crate::recovery::record("files-load", if replacement.is_some() { "windows-view" } else { "native-retained" }, None);
        }
        let replacement = replacement?;
        crate::desktop::flush_icons();
        crate::desk_widgets::end(parent);
        let _ = unsafe { DestroyWindow(self.window) };
        Some(replacement)
    }

    pub fn view(&self) -> Result<&IShellView> {
        match &self.view {
            View::Windows(view) => Ok(view),
            _ => no(),
        }
    }
    pub(crate) fn data(&self) -> Result<IDataObject> {
        match &self.view {
            View::Windows(v) => unsafe { v.GetItemObject(SVGIO_SELECTION) },
            View::Native(list) => list.selection(self),
        }
    }
    pub(crate) fn item(&self, n: i32) -> Result<IShellItem> {
        match &self.view {
            View::Windows(v) => unsafe { v.cast::<IFolderView2>()?.GetItem(n) },
            View::Native(list) => list.item(self, n),
        }
    }
    /// Open what is selected if it is nothing but folders. `false`: Windows has to do it.
    pub(crate) fn open_folders(&self) -> bool {
        match &self.view {
            View::Windows(v) => open_all(unsafe { chosen_folders(v) }.unwrap_or_default()),
            View::Native(list) => list.open_folders(self),
        }
    }
    /// "Open file location" of shortcuts. `false`: Windows has to do it.
    pub(crate) fn show_targets(&self) -> bool {
        open_all(self.data().and_then(|d| unsafe { targets_in(&SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(&d)?) }).unwrap_or_default())
    }
    pub(crate) fn folder(&self) -> Result<IShellFolder> {
        unsafe { folder(self.instead.as_deref()) }
    }
    /// Where the files of the user lie.
    pub(crate) fn dir(&self) -> Option<std::path::PathBuf> {
        self.instead.clone().or_else(|| crate::apps::known_dir(&FOLDERID_Desktop))
    }
    /// Where icons may stand: the visible part of each screen, the main one first. Coordinates are those of the window.
    pub fn place(&self, areas: &[RECT]) {
        unsafe {
            if let Ok(list) = FindWindowExW(Some(self.window), None, w!("SysListView32"), None) {
                SendMessageW(list, LVM_SETWORKAREAS, Some(WPARAM(areas.len())), Some(LPARAM(areas.as_ptr() as isize)));
                if let Some(native) = self.native() {
                    native.place(areas, crate::desktop::layout_key());
                }
            }
        }
    }
    /// Where they all are now. Empty until Windows has found them.
    pub fn places(&self) -> Vec<(String, (i32, i32))> {
        if let Some(list) = self.native() {
            return list.places();
        }
        unsafe { self.look().map(|v| v.into_iter().map(|(_, n, p)| (n, p)).collect()).unwrap_or_default() }
    }
    #[allow(clippy::type_complexity)]
    unsafe fn look(&self) -> Result<Vec<(Item, String, (i32, i32))>> {
        unsafe {
            let v: IFolderView = self.view()?.cast()?;
            let folder: IShellFolder = v.GetFolder()?;
            let mut out = vec![];
            for i in 0..v.ItemCount(SVGIO_ALLVIEW)? {
                let item = Item(v.Item(i)?);
                let at = v.GetItemPosition(item.0)?;
                let (mut name, mut text) = (STRRET::default(), PWSTR::null());
                folder.GetDisplayNameOf(item.0, SHGDN_FORPARSING, &mut name)?;
                StrRetToStrW(&mut name, Some(item.0), &mut text)?;
                out.push((item, crate::util::take(text), (at.x, at.y)));
            }
            Ok(out)
        }
    }
    /// Put them where they were. `size` is that of the window.
    pub fn put_back(&self, kept: &smooth_core::session::Places, size: (i32, i32)) {
        unsafe {
            if let Some(list) = self.native() {
                return list.restore(kept, size, 0);
            }
            let (Ok(all), Ok(v)) = (self.look(), self.view().and_then(Interface::cast::<IFolderView>)) else { return };
            let now: Vec<_> = all.iter().map(|(_, n, p)| (n.clone(), *p)).collect();
            let moves = smooth_core::session::put_back(&now, kept, size);
            let items: Vec<_> = moves.iter().map(|(i, _)| all[*i].0 .0 as *const ITEMIDLIST).collect();
            let to: Vec<_> = moves.iter().map(|(_, p)| POINT { x: p.0, y: p.1 }).collect();
            if !items.is_empty() {
                let _ = v.SelectAndPositionItems(items.len() as u32, items.as_ptr(), Some(to.as_ptr()), SVSI_POSITIONITEM.0 as u32);
            }
        }
    }
    /// Select one, by its number.
    pub fn choose(&self, n: i32) -> Result<()> {
        if let Some(list) = self.native() {
            return list.choose(n);
        }
        unsafe { self.view()?.cast::<IFolderView>()?.SelectItem(n, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0) as u32) }
    }
    /// F2, Delete and the like. `true` when the message has been used up.
    pub fn takes(&self, m: &MSG) -> bool {
        if crate::desk_files::takes(self, m) {
            return true;
        }
        // S_FALSE means no, although it is not a failure.
        match &self.view {
            View::Windows(v) => unsafe { v.TranslateAccelerator(m) == S_OK },
            View::Native(list) => list.takes(self, m),
        }
    }
}

fn hidden() -> bool {
    crate::util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideIcons") == Some(1)
}
