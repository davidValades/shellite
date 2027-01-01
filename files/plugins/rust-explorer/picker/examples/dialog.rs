//! The dialog of Windows as other programs open it, to try the picker with.
//!
//!     dialog <kind> <folder> [--dump] [--name x] [--title x] [--busy] [--times n] [--answer text] [--with shellite-files.exe [--say what] [--wait ms] [--into folder] [--expect path]]
//!
//! `kind`: watch (none; answers those of other programs for `--times` seconds), open, many, save, download, folder, link (a filter whose name has no mask) or old (`GetOpenFileNameW`). `folder` may be `shell:Downloads`.
//! `--with` starts the picker for as long as this runs, answers in its window and tells how long everything took. What to
//! say: `accept` for the proposed name, names as in the box for the name (`'a.txt' 'b.txt'`), `cancel`, `windows` or `die` (the picker is ended at once), or `lines 3 5` to choose those and cancel after `--wait`.
//! --busy holds the test application for 600 ms when it shows the first dialog.
//! Run it on a desktop nobody sees (`crates/platform/examples/desk`, `on`).
use std::{cell::Cell, time::{Duration, Instant}};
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

/// Answers in the window of the picker, once for each dialog.
fn drive(picker: std::sync::Arc<std::sync::Mutex<std::process::Child>>, say: String, wait: u64, into: Option<String>) {
    let visible = |c: PCWSTR| unsafe { FindWindowW(c, None).ok().filter(|h| IsWindowVisible(*h).as_bool()) };
    let (dialog, ours) = (w!("#32770"), w!("Shellite.OpenPicker"));
    // On screen and not clear: what somebody at the computer would see.
    let seen = || visible(dialog).is_some_and(|h| unsafe {
        let mut alpha = 255u8;
        GetLayeredWindowAttributes(h, None, Some(&mut alpha), None).is_err() || alpha != 0
    });
    let turn = |limit: u64, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() { if t.elapsed().as_millis() as u64 > limit { return false; } std::thread::sleep(Duration::from_micros(300)); }
        true
    };
    loop {
        turn(u64::MAX, &|| visible(dialog).is_some());
        let shown = Instant::now();
        let glimpse = Cell::new(Duration::ZERO);
        let hidden = turn(3000, &|| { if seen() { glimpse.set(shown.elapsed()); } visible(dialog).is_none() }).then(|| shown.elapsed());
        println!("the dialog of Windows could be seen until {:?}", glimpse.get());
        if !turn(3000, &|| visible(ours).is_some()) {
            println!("ours never came; the dialog of Windows was hidden after {hidden:?}, visible now {}", visible(dialog).is_some());
            std::thread::sleep(Duration::from_millis(wait));
            if let Some(h) = visible(dialog) { unsafe { let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(2), LPARAM(0)); } }
            turn(5000, &|| visible(dialog).is_none());
            continue;
        }
        let up = shown.elapsed();
        let h = visible(ours).unwrap_or_default();
        if std::env::var_os("CALM").is_some() { std::thread::sleep(Duration::from_secs(4)); }
        unsafe {
            let part = |id| GetDlgItem(Some(h), id).unwrap_or_default();
            let filled = turn(3000, &|| !text(part(1001)).is_empty()).then(|| shown.elapsed());
            let several = || GetWindowLongW(part(1003), GWL_STYLE) & LBS_EXTENDEDSEL != 0;
            let press = |id: usize| { let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(id), LPARAM(0)); };
            // For a picture: the lines to choose in the list, which are left alone afterwards.
            if let Some(lines) = say.strip_prefix("lines ") {
                turn(1000, &several);
                for n in lines.split(' ').filter_map(|n| n.parse().ok()) {
                    if several() { SendMessageW(part(1003), LB_SETSEL, Some(WPARAM(1)), Some(LPARAM(n))); } else { SendMessageW(part(1003), LB_SETCURSEL, Some(WPARAM(n as usize)), None); }
                }
                let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(1003 | (LBN_SELCHANGE as usize) << 16), LPARAM(0));
                std::thread::sleep(Duration::from_millis(wait));
                press(2);
                continue;
            }
            let several = turn(wait, &several).then(|| shown.elapsed());
            println!("dialog visible for {hidden:?}, ours after {up:?}, {} lines after {filled:?}, title {:?}, folder {:?}, kind {:?}, several after {several:?}", SendMessageW(part(1003), LB_GETCOUNT, None, None).0,
                text(h), text(part(1001)), text(part(1005)));
            println!("button {:?}, name {:?}", text(part(1)), text(part(1004)));
            if let Some(path) = into.as_ref() {
                let name = text(part(1004));
                // Navigate through the address bar. Loading the folder must preserve the suggestion.
                let _ = SendMessageW(part(1001), WM_SETTEXT, None, Some(LPARAM(HSTRING::from(path.as_str()).as_ptr() as isize)));
                press(1001);
                if !turn(3000, &|| text(part(1001)) == *path && SendMessageW(part(1003), LB_GETCOUNT, None, None).0 == 0)
                    || text(part(1004)) != name {
                    eprintln!("--into needs an empty folder and the original suggestion");
                    press(2);
                    continue;
                }
            }
            let answered = Instant::now();
            match &*say {
                "accept" => press(1),
                "cancel" => press(2),
                "windows" => press(1007),
                "die" => { let _ = picker.lock().unwrap().kill(); }
                names => {
                    SendMessageW(part(1004), WM_SETTEXT, None, Some(LPARAM(HSTRING::from(names.replace('\'', "\"")).as_ptr() as isize)));
                    press(1);
                }
            }
            if !turn(3000, &|| visible(ours).is_none()) {
                println!("ours stays and says {:?}", text(part(1006)));
                press(2);
                turn(3000, &|| visible(ours).is_none());
            }
            let closed = answered.elapsed();
            let back = turn(1200, &|| visible(dialog).is_some());
            println!("said {say:?}: ours gone after {closed:?}, the dialog of Windows {}", if back { "came back" } else { "did not come back" });
            if back {
                std::thread::sleep(Duration::from_millis(wait.max(1200)));
                if let Some(h) = visible(dialog) { let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(2), LPARAM(0)); }
            }
        }
    }
}
const LBS_EXTENDEDSEL: i32 = 0x800;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| matches!(a.as_str(), "--with" | "--answer" | "--picker")) {
        use windows_sys::Win32::System::StationsAndDesktops::*;
        let mut name = [0u16; 64];
        let ok = unsafe { GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()), UOI_NAME, name.as_mut_ptr() as _, size_of_val(&name) as _, std::ptr::null_mut()) };
        let desktop = String::from_utf16_lossy(name.split(|&v| v == 0).next().unwrap_or_default());
        assert!(ok != 0 && desktop == "ShelliteDesk", "run dialog automation with desk on a private desktop");
    }
    if args.first().is_some_and(|a| a == winrust_picker::companion::FLAG) {
        winrust_picker::companion::run(args.into_iter().skip(1));
        return Ok(());
    }
    let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let (kind, folder, dump) = (args[0].clone(), args[1].clone(), args.iter().any(|a| a == "--dump"));
    let times = after("--times").and_then(|n| n.parse().ok()).unwrap_or(1);
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let me = GetCurrentThreadId();
        if args.iter().any(|a| a == "--busy") {
            // Simulate a browser that is still busy setting up the dialog when it first appears.
            use windows_sys::Win32::UI::{Accessibility::*, WindowsAndMessaging::*};
            unsafe extern "system" fn delay(_: HWINEVENTHOOK, _: u32, h: windows_sys::Win32::Foundation::HWND, obj: i32, id: i32, _: u32, _: u32) {
                use std::sync::atomic::{AtomicBool, Ordering};
                static HELD: AtomicBool = AtomicBool::new(false);
                if obj == OBJID_WINDOW && id == 0 && class(HWND(h)) == "#32770" && !HELD.swap(true, Ordering::Relaxed) {
                    println!("Holding the test dialog for 600 ms");
                    std::thread::sleep(Duration::from_millis(600));
                }
            }
            let hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, std::ptr::null_mut(), Some(delay), std::process::id(), me, WINEVENT_OUTOFCONTEXT);
            assert!(!hook.is_null());
        }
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
        if let Some(a) = after("--answer") {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                unsafe extern "system" fn edit(h: HWND, l: LPARAM) -> BOOL {
                    unsafe {
                        if class(h) == "Edit" && IsWindowVisible(h).as_bool() && matches!(GetDlgCtrlID(h), 0x47c | 0x480 | 0x3e9) { *(l.0 as *mut HWND) = h; }
                    }
                    true.into()
                }
                let h = FindWindowW(w!("#32770"), None).unwrap_or_default();
                let mut e = HWND::default();
                let _ = EnumChildWindows(Some(h), Some(edit), LPARAM(&mut e as *mut _ as isize));
                let _ = ShowWindow(h, SW_HIDE);
                SendMessageW(e, WM_SETTEXT, None, Some(LPARAM(HSTRING::from(a.as_str()).as_ptr() as isize)));
                println!("says {:?}", text(e));
                let _ = PostMessageW(GetDlgItem(Some(h), 1).ok(), BM_CLICK, WPARAM(0), LPARAM(0));
                std::thread::sleep(Duration::from_millis(2500));
                if IsWindow(Some(h)).as_bool() {
                    println!("still there, with {:?}", GetWindow(h, GW_ENABLEDPOPUP).map(|p| (class(p), text(p))));
                    std::process::exit(3);
                }
            });
        }
        let with = after("--with").map(|exe| {
            let child = std::process::Command::new(exe).arg("--picker").stdin(std::process::Stdio::piped()).spawn().expect("the picker");
            std::thread::sleep(Duration::from_millis(700));
            let child = std::sync::Arc::new(std::sync::Mutex::new(child));
            let (c, say, wait) = (child.clone(), after("--say").unwrap_or_else(|| "cancel".into()), after("--wait").and_then(|n| n.parse().ok()).unwrap_or(50));
            let into = after("--into");
            std::thread::spawn(move || drive(c, say, wait, into));
            child
        });
        // The dialogs of somebody else, a browser for example.
        if kind == "watch" { std::thread::sleep(Duration::from_secs(times)); }
        for _ in 0..if kind == "watch" { 0 } else { times } {
            let begun = Instant::now();
            let out = if kind == "old" { old(&folder) } else { new(&kind, &folder, after("--name"), after("--title")) };
            if let Some(expected) = after("--expect") {
                assert_eq!(out.as_deref().ok(), Some(expected.as_str()), "the host must receive the selected path");
            }
            println!("{kind}: {} after {} ms", out.unwrap_or_else(|e| format!("nothing ({:#x})", e.code().0)), begun.elapsed().as_millis());
            if with.is_some() { std::thread::sleep(Duration::from_millis(1500)); }
        }
        if let Some(c) = with {
            let mut c = c.lock().unwrap();
            drop(c.stdin.take());
            let t = Instant::now();
            while matches!(c.try_wait(), Ok(None)) && t.elapsed().as_secs() < 5 { std::thread::sleep(Duration::from_millis(5)); }
            println!("the picker ended after {:?}: {:?}", t.elapsed(), c.try_wait());
            let _ = c.kill();
        }
    }
    Ok(())
}

unsafe fn new(kind: &str, folder: &str, name: Option<String>, title: Option<String>) -> Result<String> {
    unsafe {
        let d: IFileDialog = if matches!(kind, "save" | "download") { CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?.cast()? }
            else { CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?.cast()? };
        // Nothing of this stays among what the user has opened.
        d.SetClientGuid(&CLIENT)?;
        let more = match kind { "many" => FOS_ALLOWMULTISELECT, "folder" => FOS_PICKFOLDERS, _ => FILEOPENDIALOGOPTIONS(0) };
        d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT | more)?;
        match kind {
            "folder" => {}
            "download" => {
                d.SetTitle(w!("example.test desea guardar"))?;
                d.SetFileTypes(&[
                    COMDLG_FILTERSPEC { pszName: w!("HTML Document"), pszSpec: w!("*.html;*.htm") },
                    COMDLG_FILTERSPEC { pszName: w!("Text Document"), pszSpec: w!("*.txt") },
                ])?;
                d.SetDefaultExtension(w!("html"))?;
                d.SetOptions(d.GetOptions()? | FOS_OVERWRITEPROMPT)?;
            }
            "link" => d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Archivos personalizados"), pszSpec: w!("*.png;*.txt") }, COMDLG_FILTERSPEC { pszName: w!("Todos los archivos"), pszSpec: w!("*.*") }])?,
            _ => d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Todos los archivos (*.*)"), pszSpec: w!("*.*") }])?,
        }
        if let Some(t) = title { d.SetTitle(&HSTRING::from(t))?; }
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
        if kind == "download" { println!("file type {}", d.GetFileTypeIndex()?); }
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
