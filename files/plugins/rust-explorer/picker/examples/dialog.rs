//! The dialog of Windows as other programs open it, to try the picker with.
//!
//!     dialog <kind> <folder> [--dump] [--name x] [--times n]
//!
//! `kind`: open, many, save, folder, link (a filter whose name has no mask) or old (`GetOpenFileNameW`). `folder` may be `shell:Downloads`.
//! Run it on a desktop nobody sees (`crates/platform/examples/desk`, `on`).
use std::time::{Duration, Instant};
use windows::Win32::{Foundation::*, System::{Com::*, Threading::GetCurrentThreadId}, UI::{Controls::Dialogs::*, Shell::{Common::COMDLG_FILTERSPEC, *}, WindowsAndMessaging::*}};
use windows::core::*;

const CLIENT: GUID = GUID::from_u128(0x6d0c1a52_5f0e_4f0e_9b5a_5e11e6c0d1a9);

fn text(h: HWND) -> String {
    let mut b = [0u16; 1024];
    let n = unsafe { SendMessageW(h, WM_GETTEXT, Some(WPARAM(1024)), Some(LPARAM(b.as_mut_ptr() as isize))) }.0 as usize;
    String::from_utf16_lossy(&b[..n.min(1024)])
}
fn class(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) } as usize;
    String::from_utf16_lossy(&b[..n])
}
unsafe extern "system" fn child(h: HWND, _: LPARAM) -> BOOL {
    unsafe {
        let mut depth = 0;
        let mut p = h;
        while class(GetAncestor(p, GA_PARENT)) != "#32769" && depth < 20 { depth += 1; p = GetAncestor(p, GA_PARENT); }
        println!("{}{} id {:#x} {:?} visible {} enabled {} style {:#x}", "  ".repeat(depth), class(h), GetDlgCtrlID(h), text(h), IsWindowVisible(h).as_bool(), (GetWindowLongW(h, GWL_STYLE) as u32 & WS_DISABLED.0) == 0, GetWindowLongW(h, GWL_STYLE));
    }
    true.into()
}

unsafe fn several(h: HWND) {
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let t = Instant::now();
        let u: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
        println!("uia {:?}", t.elapsed());
        for turn in 0..3 {
            let t = Instant::now();
            let mut view = HWND::default();
            unsafe extern "system" fn find(h: HWND, l: LPARAM) -> BOOL { unsafe { if class(h) == "SHELLDLL_DefView" { *(l.0 as *mut HWND) = h; return false.into(); } true.into() } }
            let _ = EnumChildWindows(Some(h), Some(find), LPARAM(&mut view as *mut _ as isize));
            let r = (|| {
                let e = u.ElementFromHandle(view)?;
                let c = u.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::Win32::System::Variant::VARIANT::from(UIA_ListControlTypeId.0))?;
                let l = e.FindFirst(TreeScope_Descendants, &c)?;
                let p: IUIAutomationSelectionPattern = l.GetCurrentPatternAs(UIA_SelectionPatternId)?;
                p.CurrentCanSelectMultiple()
            })();
            println!("uia {turn} many {r:?} {:?}", t.elapsed());
            let t = Instant::now();
            let duid = FindWindowExW(Some(view), None, w!("DirectUIHWND"), None).unwrap_or_default();
            let mut p = std::ptr::null_mut();
            if AccessibleObjectFromWindow(duid, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut p).is_ok() {
                let a = IAccessible::from_raw(p);
                walk(&a, 0);
            }
            println!("msaa {turn} {:?}", t.elapsed());
        }
    }
}
unsafe fn walk(a: &windows::Win32::UI::Accessibility::IAccessible, d: usize) {
    use windows::Win32::System::Variant::*;
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        let me = VARIANT::from(0i32);
        println!("{}role {:?} state {:?} name {:?}", " ".repeat(d), a.get_accRole(&me).map(|v| i32::try_from(&v).unwrap_or(-1)), a.get_accState(&me).map(|v| i32::try_from(&v).unwrap_or(-1)), a.get_accName(&me));
        let n = a.accChildCount().unwrap_or(0).clamp(0, 6);
        let (mut v, mut got) = (vec![VARIANT::default(); n as usize], 0);
        if n == 0 || d > 5 { return; }
        let _ = AccessibleChildren(a, 0, &mut v, &mut got);
        for v in &v { if let Ok(c) = windows::Win32::System::Com::IDispatch::try_from(v).and_then(|d| d.cast::<IAccessible>()) { walk(&c, d + 1); } }
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let (kind, folder, dump) = (args[0].clone(), args[1].clone(), args.iter().any(|a| a == "--dump"));
    let times = after("--times").and_then(|n| n.parse().ok()).unwrap_or(1);
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let me = GetCurrentThreadId();
        if dump {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(2500));
                unsafe extern "system" fn top(h: HWND, _: LPARAM) -> BOOL {
                    if class(h) == "#32770" {
                        println!("DIALOG {:?} visible {}", text(h), unsafe { IsWindowVisible(h) }.as_bool());
                        unsafe { let _ = EnumChildWindows(Some(h), Some(child), LPARAM(0)); }
                        unsafe { several(h) };
                        unsafe { let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(2), LPARAM(0)); }
                    }
                    true.into()
                }
                let _ = EnumThreadWindows(me, Some(top), LPARAM(0));
            });
        }
        for _ in 0..times {
            let begun = Instant::now();
            let out = if kind == "old" { old(&folder) } else { new(&kind, &folder, after("--name")) };
            println!("{kind}: {} after {} ms", out.unwrap_or_else(|e| format!("nothing ({:#x})", e.code().0)), begun.elapsed().as_millis());
        }
    }
    Ok(())
}

unsafe fn new(kind: &str, folder: &str, name: Option<String>) -> Result<String> {
    unsafe {
        let d: IFileDialog = if kind == "save" { CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?.cast()? }
            else { CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?.cast()? };
        // Nothing of this stays among what the user has opened.
        d.SetClientGuid(&CLIENT)?;
        let more = match kind { "many" => FOS_ALLOWMULTISELECT, "folder" => FOS_PICKFOLDERS, _ => FILEOPENDIALOGOPTIONS(0) };
        d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT | more)?;
        match kind {
            "folder" => {}
            "link" => d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Archivos personalizados"), pszSpec: w!("*.png;*.txt") }, COMDLG_FILTERSPEC { pszName: w!("Todos los archivos"), pszSpec: w!("*.*") }])?,
            _ => d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Todos los archivos (*.*)"), pszSpec: w!("*.*") }])?,
        }
        if let Some(n) = name { d.SetFileName(&HSTRING::from(n))?; }
        let start: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(folder), None)?;
        d.SetFolder(&start)?;
        let shown = d.Show(None);
        let _ = d.ClearClientData();
        shown?;
        let mut all = vec![];
        if kind == "many" {
            let r = d.cast::<IFileOpenDialog>()?.GetResults()?;
            for i in 0..r.GetCount()? { all.push(r.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?.to_string()?); }
        } else { all.push(d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?.to_string()?); }
        Ok(all.join(" | "))
    }
}
unsafe fn old(folder: &str) -> Result<String> {
    let mut file = [0u16; 1024];
    let dir = HSTRING::from(folder);
    let mut o = OPENFILENAMEW { lStructSize: size_of::<OPENFILENAMEW>() as u32, lpstrFile: PWSTR(file.as_mut_ptr()), nMaxFile: 1024, lpstrInitialDir: PCWSTR(dir.as_ptr()),
        lpstrFilter: w!("Texto (*.txt)\0*.txt\0"), Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_DONTADDTORECENT | OFN_NOCHANGEDIR, ..Default::default() };
    unsafe {
        if !GetOpenFileNameW(&mut o).as_bool() { return Err(ERROR_CANCELLED.to_hresult().into()); }
        Ok(PWSTR(file.as_mut_ptr()).to_string()?)
    }
}
