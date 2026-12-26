//! The icons on the desktop when Smooth is the shell. Windows has the view for it, the one Explorer uses itself:
//! names, menus, dragging and the recycle bin come with it. It only asks for somebody to live with.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::IStream;
use windows::Win32::System::Ole::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Controls::{LVM_SETWORKAREAS, TBBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Who the view lives with. There are no menus or bars, so nearly every wish is turned down.
#[implement(IShellBrowser, ICommDlgBrowser)]
struct Host {
    window: HWND,
    folders: [String; 2],
    home: String,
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
    fn OnDefaultCommand(&self, _: Ref<IShellView>) -> Result<()> {
        // It knows what a double click means.
        Err(S_FALSE.into())
    }
    fn OnStateChange(&self, _: Ref<IShellView>, _: u32) -> Result<()> {
        Ok(())
    }
    fn IncludeObject(&self, _: Ref<IShellView>, item: *const ITEMIDLIST) -> Result<()> {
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

#[derive(Clone)]
pub struct Icons {
    view: IShellView,
    pub window: HWND,
}
impl Icons {
    /// Put them into this window. `None` when they are switched off, or when Windows has no view to give.
    /// The thread must be a single-threaded apartment and go on handling messages.
    pub fn new(window: HWND) -> Option<Icons> {
        if crate::util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "HideIcons") == Some(1) {
            return None;
        }
        unsafe {
            let host: IShellBrowser = {
                let at = |id| SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map(crate::util::take).unwrap_or_default();
                Host { window, folders: [at(&FOLDERID_Desktop), at(&FOLDERID_PublicDesktop)], home: at(&FOLDERID_Profile) }.into()
            };
            let view: IShellView = SHGetDesktopFolder().ok()?.CreateViewObject(window).ok()?;
            let mut r = RECT::default();
            GetClientRect(window, &mut r).ok()?;
            let how = FOLDERSETTINGS { ViewMode: FVM_ICON.0 as u32, fFlags: (FWF_DESKTOP.0 | FWF_TRANSPARENT.0 | FWF_NOCLIENTEDGE.0 | FWF_NOSCROLL.0) as u32 };
            let h = view.CreateViewWindow(None, &how, &host, &r).ok()?;
            let _ = view.UIActivate(SVUIA_ACTIVATE_NOFOCUS.0 as u32);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            Some(Icons { view, window: h })
        }
    }
    /// Where icons may stand: the visible part of each screen, the main one first. Coordinates are those of the window.
    pub fn place(&self, areas: &[RECT]) {
        unsafe {
            if let Ok(list) = FindWindowExW(Some(self.window), None, w!("SysListView32"), None) {
                SendMessageW(list, LVM_SETWORKAREAS, Some(WPARAM(areas.len())), Some(LPARAM(areas.as_ptr() as isize)));
            }
        }
    }
    /// F2, Delete and the like. `true` when the message has been used up.
    pub fn takes(&self, m: &MSG) -> bool {
        // S_FALSE means no, although it is not a failure.
        unsafe { self.view.TranslateAccelerator(m) == S_OK }
    }
}
