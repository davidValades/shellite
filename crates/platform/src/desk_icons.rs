//! The icons on the desktop when Smooth is the shell. Windows has the view for it, the one Explorer uses itself:
//! names, menus, dragging and the recycle bin come with it. It only asks for somebody to live with.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::IStream;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::SystemServices::{SFGAO_FILESYSTEM as FILE_SYSTEM, SFGAO_FOLDER as FOLDER, SFGAO_LINK as LINK, SFGAO_STREAM as STREAM};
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
        if !folders.is_empty() && (folders.iter().all(|f| crate::desktop::folder(f)) || crate::desktop::testing()) {
            return Ok(());
        }
        Err(S_FALSE.into())
    }
    fn OnStateChange(&self, _: Ref<IShellView>, _: u32) -> Result<()> {
        Ok(())
    }
    fn IncludeObject(&self, _: Ref<IShellView>, item: *const ITEMIDLIST) -> Result<()> {
        if self.all {
            return Ok(());
        }
        let Ok(name) = (unsafe { SHGetNameFromIDList(item, SIGDN_DESKTOPABSOLUTEPARSING) }).map(crate::util::take) else { return Ok(()) };
        const HIDDEN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel";
        let hidden = |id: &str| [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].iter().find_map(|root| crate::util::reg_u32(*root, HIDDEN, id));
        if smooth_core::session::on_desktop(&name, &self.folders, &self.home, hidden) {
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

/// The folders that are selected, also behind shortcuts, if there is nothing else among it.
unsafe fn chosen_folders(view: &IShellView) -> Result<Vec<String>> {
    unsafe {
        let items: IShellItemArray = view.cast::<IFolderView>()?.Items(SVGIO_SELECTION)?;
        // An archive is a folder, too, and a file at the same time.
        let ask = FOLDER | FILE_SYSTEM | STREAM | LINK;
        let mut out = vec![];
        for i in 0..items.GetCount()? {
            let mut item = items.GetItemAt(i)?;
            if item.GetAttributes(ask).unwrap_or_default().contains(LINK) {
                item = item.BindToHandler(None, &BHID_LinkTargetItem)?;
            }
            // This computer and the recycle bin are no folders of a disk.
            let name = crate::util::take(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?);
            if [crate::desktop::COMPUTER, crate::desktop::BIN].contains(&name.as_str()) {
                out.push(name);
                continue;
            }
            if item.GetAttributes(ask).unwrap_or_default() & ask != FOLDER | FILE_SYSTEM {
                return Ok(vec![]);
            }
            out.push(crate::util::take(item.GetDisplayName(SIGDN_FILESYSPATH)?));
        }
        Ok(out)
    }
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
pub struct Icons {
    view: IShellView,
    /// A folder that stands in for the desktop, to try things out.
    instead: Option<std::path::PathBuf>,
    pub window: HWND,
}
/// Explicit, read-only snapshot while Explorer still owns its desktop. Never request a new shell.
pub fn snapshot() -> Result<()> {
    use smooth_core::{session::Arrangements, store};
    use windows::Win32::System::{Com::*, Variant::VARIANT};
    if !crate::desktop::explorer_is_shell() {
        return Err(E_FAIL.into());
    }
    unsafe {
        OleInitialize(None)?;
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let empty = VARIANT::default();
        let service: IServiceProvider = all.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?.cast()?;
        let browser: IShellBrowser = service.QueryService(&SID_STopLevelBrowser)?;
        let icons = Icons { view: browser.QueryActiveShellView()?, window: HWND::default(), instead: None };
        let places = icons.places();
        if places.is_empty() {
            return Err(E_FAIL.into());
        }
        let key = crate::util::monitors().iter().map(|m| format!("{}x{}@{},{}", m.w, m.h, m.x, m.y)).collect::<Vec<_>>().join(" ");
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
    /// Put them into this window. `None` when they are switched off, or when Windows has no view to give.
    /// The thread must be a single-threaded apartment and go on handling messages.
    pub fn new(window: HWND) -> Option<Icons> {
        Icons::of(window, None)
    }
    /// The same with a folder in place of the desktop.
    pub fn of(window: HWND, instead: Option<&std::path::Path>) -> Option<Icons> {
        if crate::util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideIcons") == Some(1) {
            return None;
        }
        unsafe {
            let host: IShellBrowser = {
                let at = |id| SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map(crate::util::take).unwrap_or_default();
                Host { window, folders: [at(&FOLDERID_Desktop), at(&FOLDERID_PublicDesktop)], home: at(&FOLDERID_Profile), all: instead.is_some() }.into()
            };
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
            Some(Icons { view, instead: instead.map(Into::into), window: h })
        }
    }
    pub fn view(&self) -> &IShellView {
        &self.view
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
            }
        }
    }
    /// Where they all are now. Empty until Windows has found them.
    pub fn places(&self) -> Vec<(String, (i32, i32))> {
        unsafe { self.look().map(|v| v.into_iter().map(|(_, n, p)| (n, p)).collect()).unwrap_or_default() }
    }
    #[allow(clippy::type_complexity)]
    unsafe fn look(&self) -> Result<Vec<(Item, String, (i32, i32))>> {
        unsafe {
            let v: IFolderView = self.view.cast()?;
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
            let (Ok(all), Ok(v)) = (self.look(), self.view.cast::<IFolderView>()) else { return };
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
        unsafe { self.view.cast::<IFolderView>()?.SelectItem(n, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0) as u32) }
    }
    /// F2, Delete and the like. `true` when the message has been used up.
    pub fn takes(&self, m: &MSG) -> bool {
        if crate::desk_files::takes(self, m) {
            return true;
        }
        // S_FALSE means no, although it is not a failure.
        unsafe { self.view.TranslateAccelerator(m) == S_OK }
    }
}
