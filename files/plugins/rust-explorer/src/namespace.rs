//! An STA and a top-level window of our own for folders with no disk path.
//! The Shell view owns item identities, verbs, menus, drag/drop and navigation.
//! Never send a folder back through its registered open/explore verb.
#![allow(unsafe_op_in_unsafe_fn)]
use std::{cell::RefCell, path::Path};
use windows::{core::{Interface, PCWSTR, Result, w}, Win32::{
    Foundation::*, System::{Com::*, Ole::{OleInitialize, OleUninitialize}, SystemServices::SFGAO_FOLDER},
    UI::{Shell::{Common::ITEMIDLIST, *}, WindowsAndMessaging::*},
}};

pub use shellite_ahead::namespace::address;

pub fn bin(s: &str) -> bool {
    let name = if s.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("shell:")) { &s[6..] } else { s };
    name.eq_ignore_ascii_case(crate::BIN) || s.eq_ignore_ascii_case("shell:RecycleBinFolder")
}

pub fn launch(name: &str) {
    if let Ok(exe) = std::env::current_exe() { let _ = std::process::Command::new(exe).arg(name).spawn(); }
}

unsafe fn display(item: &IShellItem, kind: SIGDN) -> Option<String> {
    let text = item.GetDisplayName(kind).ok()?;
    let result = text.to_string().ok();
    CoTaskMemFree(Some(text.0.cast()));
    result
}

pub fn shortcut(path: &Path) -> Option<shellite_ahead::route::Route> {
    use shellite_ahead::route::{self, Route};
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(PCWSTR(crate::w(&path.to_string_lossy()).as_ptr()), STGM_READ).ok()?;
        let mut program = vec![0u16; 32768];
        if link.GetPath(&mut program, std::ptr::null_mut(), 0).is_ok() {
            let exe = crate::wstr(program.as_ptr());
            if route::command(&exe, "").is_some() {
                let mut args = vec![0u16; 32768];
                link.GetArguments(&mut args).ok()?;
                return route::command(&exe, &crate::wstr(args.as_ptr()));
            }
        }
        let pidl = link.GetIDList().ok()?;
        if pidl.is_null() { return None; }
        let item: Result<IShellItem> = SHCreateItemFromIDList(pidl);
        CoTaskMemFree(Some(pidl.cast()));
        let item = item.ok()?;
        if !item.GetAttributes(SFGAO_FOLDER).ok()?.contains(SFGAO_FOLDER) { return None; }
        display(&item, SIGDN_DESKTOPABSOLUTEPARSING).filter(|s| route::location(s)).map(Route::Folder)
    }
}

thread_local! { static VIEW: RefCell<Option<IExplorerBrowser>> = const { RefCell::new(None) }; }
thread_local! { static SELECT: RefCell<Option<String>> = const { RefCell::new(None) }; }
const READY: u32 = WM_APP + 1;
const FAILED: u32 = WM_APP + 2;

#[windows_core::implement(IExplorerBrowserEvents)]
struct Events(isize);
#[allow(non_snake_case)]
impl IExplorerBrowserEvents_Impl for Events_Impl {
    fn OnNavigationPending(&self, _: *const ITEMIDLIST) -> Result<()> { Ok(()) }
    fn OnViewCreated(&self, _: windows_core::Ref<IShellView>) -> Result<()> { Ok(()) }
    fn OnNavigationComplete(&self, pidl: *const ITEMIDLIST) -> Result<()> {
        unsafe {
            let h = HWND(self.0 as _);
            if let Ok(item) = SHCreateItemFromIDList::<IShellItem>(pidl) {
                if let Some(title) = display(&item, SIGDN_NORMALDISPLAY) { let _ = SetWindowTextW(h, PCWSTR(crate::w(&title).as_ptr())); }
            }
            if let Some(selection) = SELECT.take() {
                let mut child = std::ptr::null_mut();
                let mut ok = false;
                if SHParseDisplayName(PCWSTR(crate::w(&selection).as_ptr()), None, &mut child, 0, None).is_ok() {
                    if ILIsParent(pidl, child, true).as_bool() {
                        if let Some(view) = VIEW.with_borrow(Clone::clone).and_then(|b| b.GetCurrentView::<IShellView>().ok()) {
                            ok = view.SelectItem(ILFindLastID(child), (SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0) as u32).is_ok();
                        }
                    }
                    CoTaskMemFree(Some(child.cast()));
                }
                if !ok { return PostMessageW(Some(h), FAILED, WPARAM(0), LPARAM(0)); }
            }
            PostMessageW(Some(h), READY, WPARAM(0), LPARAM(0))
        }
    }
    fn OnNavigationFailed(&self, _: *const ITEMIDLIST) -> Result<()> {
        unsafe { PostMessageW(Some(HWND(self.0 as _)), FAILED, WPARAM(0), LPARAM(0)) }
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_SIZE => {
            if let Some(view) = VIEW.with_borrow(Clone::clone) {
                let mut r = RECT::default();
                if GetClientRect(h, &mut r).is_ok() { let _ = view.SetRect(None, r); }
            }
        }
        #[cfg(test)]
        WM_TIMER => PostQuitMessage(1),
        READY => {
            #[cfg(test)]
            PostQuitMessage(i32::from(!VIEW.with_borrow(|v| v.as_ref().is_some_and(|b| b.GetCurrentView::<IShellView>().is_ok()))));
            if !IsWindowVisible(h).as_bool() { let _ = ShowWindow(h, SW_SHOWNORMAL); }
        }
        FAILED if !IsWindowVisible(h).as_bool() => PostQuitMessage(1),
        WM_CLOSE => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    LRESULT(0)
}

unsafe fn browse(item: &IShellItem) -> Result<()> {
    let browser: IExplorerBrowser = CoCreateInstance(&ExplorerBrowser, None, CLSCTX_INPROC_SERVER)?;
    let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("ShelliteNamespace"), ..Default::default() };
    if RegisterClassW(&class) == 0 { return Err(windows_core::Error::from_thread()); }
    let h = CreateWindowExW(WS_EX_APPWINDOW, class.lpszClassName, w!("Shellite"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT, CW_USEDEFAULT, 940, 640, None, None, None, None)?;
    let result = (|| {
        let mut r = RECT::default();
        GetClientRect(h, &mut r)?;
        browser.SetOptions(EBO_SHOWFRAMES | EBO_NOPERSISTVIEWSTATE)?;
        browser.Initialize(h, &r, None)?;
        VIEW.set(Some(browser.clone()));
        let events: IExplorerBrowserEvents = Events(h.0 as isize).into();
        let cookie = browser.Advise(&events)?;
        #[cfg(test)]
        assert_ne!(SetTimer(Some(h), 1, 15000, None), 0);
        let result = browser.BrowseToObject(item, SBSP_ABSOLUTE).and_then(|_| pump(&browser));
        let _ = browser.Unadvise(cookie);
        result
    })();
    if VIEW.take().is_some() { let _ = browser.Destroy(); }
    let _ = DestroyWindow(h);
    result
}

unsafe fn pump(browser: &IExplorerBrowser) -> Result<()> {
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).0 > 0 {
        if m.message == WM_SYSKEYDOWN {
            let direction = match m.wParam.0 { 0x25 => SBSP_NAVIGATEBACK, 0x27 => SBSP_NAVIGATEFORWARD, 0x26 => SBSP_PARENT, _ => 0 };
            if direction != 0 { let _ = browser.BrowseToIDList(std::ptr::null(), direction); continue; }
        }
        if (WM_KEYFIRST..=WM_KEYLAST).contains(&m.message) {
            if let Ok(view) = browser.GetCurrentView::<IShellView>() {
                if view.TranslateAccelerator(&m) == S_OK { continue; }
            }
        }
        let _ = TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    if m.wParam.0 == 0 { Ok(()) } else { Err(E_FAIL.into()) }
}

unsafe fn open(name: &str, guest: bool) -> Result<()> {
    let mut item: IShellItem = SHCreateItemFromParsingName(PCWSTR(crate::w(name).as_ptr()), None)?;
    if let Some(path) = display(&item, SIGDN_FILESYSPATH).filter(|p| Path::new(p).is_absolute()) {
        if guest { return Err(E_FAIL.into()); }
        let how = if crate::startup::selecting() { shellite_ahead::Open::Select } else { shellite_ahead::Open::Folder };
        return crate::ahead::open(Path::new(&path), how).map_err(|_| E_FAIL.into());
    }
    if !guest && crate::startup::selecting() {
        SELECT.set(Some(name.to_owned()));
        item = item.GetParent()?;
    }
    browse(&item)
}

pub fn run(name: &str, guest: bool, selected: Option<String>) {
    SELECT.set(selected);
    unsafe {
        if let Err(e) = OleInitialize(None).and_then(|_| {
            let result = open(name, guest);
            OleUninitialize();
            result
        }) {
            if guest { return; }
            MessageBoxW(None, PCWSTR(crate::w(&e.to_string()).as_ptr()), PCWSTR(crate::w(name).as_ptr()), MB_ICONERROR);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "real native view, private desktop only"]
    fn control_panel_on_private_desktop() {
        use windows_sys::Win32::System::StationsAndDesktops::*;
        unsafe {
            let name = crate::w(&format!("ShelliteDeskNamespace{}", std::process::id()));
            let desk = CreateDesktopW(name.as_ptr(), std::ptr::null(), std::ptr::null(), 0, 0x01ff, std::ptr::null());
            assert!(!desk.is_null());
            let raw = desk as usize;
            let result = std::thread::spawn(move || {
                assert_ne!(SetThreadDesktop(raw as _), 0);
                OleInitialize(None).unwrap();
                let result = open("shell:ControlPanelFolder", true);
                OleUninitialize();
                result
            }).join();
            CloseDesktop(desk);
            result.unwrap().unwrap();
        }
    }

    #[test]
    fn explorer_shortcut_routes_arguments_without_launching_it() {
        use shellite_ahead::route::Route;
        unsafe {
            OleInitialize(None).unwrap();
            let path = std::env::temp_dir().join(format!("files-link-{}.lnk", std::process::id()));
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let explorer = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe");
            link.SetPath(&windows::core::HSTRING::from(explorer.as_os_str())).unwrap();
            link.SetArguments(w!(r#"/select,"%SystemRoot%\demo, example\file name.txt""#)).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(&windows::core::HSTRING::from(path.as_os_str()), true).unwrap();
            let result = shortcut(&path);
            let _ = std::fs::remove_file(path);
            drop(link);
            OleUninitialize();
            assert_eq!(result, Some(Route::Select(format!(r"{}\demo, example\file name.txt", std::env::var("SystemRoot").unwrap()))));
        }
    }

    #[test]
    fn namespace_arguments_preserve_children_and_commas() {
        let target = |s: &str| crate::startup::namespace_arg([s.to_owned(), "--wr-session-child".into()].into_iter());
        assert_eq!(target(r"/e,/root,shell:Libraries\a,b").as_deref(), Some(r"shell:Libraries\a,b"));
        assert_eq!(target(r"C:\a,shell:AppsFolder"), None);
        assert_eq!(target("/select,::{abc}").as_deref(), Some("::{abc}"));
        assert!(bin(&format!("shell:{}", crate::BIN)));
        assert!(!bin(&format!(r"{}\child", crate::BIN)));
        assert!(!bin("shell:OtherRecycleBinFolder"));
    }
}
