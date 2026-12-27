//! What a right click on the desktop opens, and what is asked before something there is thrown away. The view with the icons
//! has menus for both, with all that other programs add to them. They are asked for here instead of by the view, which would
//! paint them itself and ask its own question before it deletes anything.
use crate::desk_icons::Icons;
use crate::util;
use shellite_look::{ask, menu, Look};
use smooth_core::i18n::{plural, tr};
use std::cell::RefCell;
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::SystemServices::SFGAO_CANDELETE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static DRESS: Mutex<Option<(String, Look)>> = Mutex::new(None);
/// The typeface and the colours, as `Palette::folders` writes them down.
pub fn dress(face: &str, look: Option<&str>) {
    let mut d = DRESS.lock().unwrap_or_else(|e| e.into_inner());
    let look = look.and_then(Look::parse).or(d.as_ref().map(|d| d.1)).unwrap_or_default();
    *d = Some((face.into(), look));
}
pub(crate) fn dressed() -> (String, Look) {
    DRESS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| ("Segoe UI".into(), Look::default()))
}

/// The menu while it is open.
struct Open {
    menu: IContextMenu,
    signs: Vec<(u32, char)>,
}
thread_local! {
    static ICONS: RefCell<Option<Icons>> = const { RefCell::new(None) };
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

/// From now on this view looks like the rest.
pub fn begin(icons: &Icons) {
    unsafe {
        ICONS.set(Some(icons.clone()));
        let _ = SetWindowSubclass(icons.window, Some(view), 1, 0);
        if let Some(l) = list(icons.window) {
            let _ = SetWindowSubclass(l, Some(names), 1, 0);
        }
    }
}
fn list(view: HWND) -> Option<HWND> {
    unsafe { FindWindowExW(Some(view), None, w!("SysListView32"), None) }.ok().filter(|h| !h.is_invalid())
}
fn icons() -> Option<Icons> {
    ICONS.with_borrow(|i| i.clone())
}

unsafe extern "system" fn view(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        match m {
            WM_CONTEXTMENU => {
                // Without one of ours Windows shows its own.
                if icons().is_some_and(|i| show(h, &i, if chosen(&i) > 0 { SVGIO_SELECTION } else { SVGIO_BACKGROUND }, place(&i, l)).is_ok()) {
                    return LRESULT(0);
                }
            }
            WM_INITMENUPOPUP | WM_MEASUREITEM | WM_DRAWITEM | WM_MENUCHAR if OPEN.with_borrow(Option::is_some) => {
                if let Some(r) = menu::message(m, w, l) {
                    return r;
                }
                let r = theirs(m, w, l).unwrap_or_else(|| DefSubclassProc(h, m, w, l));
                if m == WM_INITMENUPOPUP {
                    let (face, look) = dressed();
                    let signs = OPEN.with_borrow(|o| o.as_ref().map(|o| o.signs.clone())).unwrap_or_default();
                    menu::opened(HMENU(w.0 as _), look, &face, |id| signs.iter().find(|s| s.0 == id).map(|s| s.1));
                }
                return r;
            }
            _ => {}
        }
        DefSubclassProc(h, m, w, l)
    }
}
/// The programs that have added to the menu fill in and draw their own lines.
unsafe fn theirs(m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    unsafe {
        let open = OPEN.with_borrow(|o| o.as_ref().map(|o| o.menu.clone()))?;
        let mut r = LRESULT(0);
        if let Ok(c) = open.cast::<IContextMenu3>() {
            c.HandleMenuMsg2(m, w, l, Some(&mut r)).ok()?;
        } else {
            open.cast::<IContextMenu2>().ok()?.HandleMenuMsg(m, w, l).ok()?;
        }
        Some(r)
    }
}
/// The box in which a name is changed.
unsafe extern "system" fn names(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_CTLCOLOREDIT {
            let (dc, look) = (HDC(w.0 as _), dressed().1);
            SetTextColor(dc, COLORREF(look.text));
            SetBkColor(dc, COLORREF(look.bg));
            SetDCBrushColor(dc, COLORREF(look.bg));
            return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
        }
        DefSubclassProc(h, m, w, l)
    }
}

fn chosen(i: &Icons) -> i32 {
    unsafe { i.view().cast::<IFolderView>().and_then(|v| v.ItemCount(SVGIO_SELECTION)) }.unwrap_or(0)
}
/// Where the menu opens: at the pointer, or with the key for menus at the icon.
fn place(i: &Icons, l: LPARAM) -> POINT {
    unsafe {
        if l.0 != -1 {
            return POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
        }
        let at = || -> Result<POINT> {
            let v: IFolderView = i.view().cast()?;
            let item = v.Item(v.GetFocusedItem()?)?;
            let mut p = v.GetItemPosition(item)?;
            CoTaskMemFree(Some(item as _));
            (p.x, p.y) = (p.x + 24, p.y + 24);
            let _ = ClientToScreen(i.window, &mut p);
            Ok(p)
        };
        at().unwrap_or_else(|_| {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            p
        })
    }
}
fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}

unsafe fn show(h: HWND, i: &Icons, of: _SVGIO, at: POINT) -> Result<()> {
    unsafe {
        let shift = held(VK_SHIFT);
        let what: IContextMenu = i.view().GetItemObject(of)?;
        // Only with it are there ways to look at the desktop and to sort it.
        let _ = IUnknown_SetSite(&what, i.view());
        // A double click on the desktop itself does nothing, so no line stands for it.
        let how = if of == SVGIO_SELECTION { CMF_CANRENAME } else { CMF_NODEFAULT } | if shift { CMF_EXTENDEDVERBS } else { CMF_NORMAL };
        let m = CreatePopupMenu()?;
        if let Err(e) = what.QueryContextMenu(m, 0, 1, 0x7FFF, how).ok() {
            let _ = DestroyMenu(m);
            return Err(e);
        }
        let verb = |id: u32| {
            let mut v = [0u16; 128];
            what.GetCommandString(id as usize - 1, GCS_VERBW, None, PSTR(v.as_mut_ptr().cast()), v.len() as u32).ok()?;
            Some(util::text(&v))
        };
        let signs = (0..GetMenuItemCount(Some(m)).max(0)).filter_map(|n| Some(GetMenuItemID(m, n)).filter(|id| (1..=0x7FFF).contains(id)).and_then(|id| Some((id, menu::glyph(&verb(id)?)?))));
        let signs = signs.collect();
        OPEN.set(Some(Open { menu: what.clone(), signs }));
        let _ = SetForegroundWindow(h);
        let id = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, h, None).0 as u32;
        OPEN.set(None);
        menu::closed();
        let verb = (id > 0).then(|| verb(id)).flatten().unwrap_or_default().to_lowercase();
        let _ = DestroyMenu(m);
        if id == 0 {
            return Ok(());
        }
        match verb.as_str() {
            "rename" => return rename(i),
            "empty" => {
                empty();
                return Ok(());
            }
            "delete" if delete(i, shift) => return Ok(()),
            _ => {}
        }
        let mut c = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE | SEE_MASK_ASYNCOK,
            hwnd: h,
            lpVerb: PCSTR((id - 1) as usize as _),
            lpVerbW: PCWSTR((id - 1) as usize as _),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: at,
            ..Default::default()
        };
        if shift {
            c.fMask |= CMIC_MASK_SHIFT_DOWN;
        }
        if held(VK_CONTROL) {
            c.fMask |= CMIC_MASK_CONTROL_DOWN;
        }
        // Whoever cancels it has done so on purpose, and everybody else has said what was wrong.
        let _ = what.InvokeCommand((&c as *const CMINVOKECOMMANDINFOEX).cast());
        Ok(())
    }
}
/// Open the box for a new name at the icon that is chosen.
pub fn rename(i: &Icons) -> Result<()> {
    unsafe {
        let v: IFolderView = i.view().cast()?;
        let item = v.Item(v.GetFocusedItem()?)?;
        let r = i.view().SelectItem(item, (SVSI_EDIT.0 | SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0) as u32);
        CoTaskMemFree(Some(item as _));
        r
    }
}

/// The question for this key, if it is one. `true`: nothing is left to do for the view.
pub(crate) fn takes(i: &Icons, m: &MSG) -> bool {
    m.message == WM_KEYDOWN && m.wParam.0 == VK_DELETE.0 as usize && list(i.window) == Some(m.hwnd) && delete(i, held(VK_SHIFT))
}

/// Windows can be told to ask before something goes to the recycle bin.
fn asks() -> bool {
    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let mut s = SHELLSTATEA::default();
    unsafe { SHGetSetSettings(Some(&mut s), SSF_NOCONFIRMRECYCLE, false) };
    s._bitfield1 & 4 == 0 || [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].iter().any(|k| util::reg_u32(*k, POLICY, "ConfirmFileDelete") == Some(1))
}
/// Delete the chosen icons, after a question if there has to be one. `false`: Windows can do it, and will not ask.
fn delete(i: &Icons, for_good: bool) -> bool {
    if !for_good && !asks() {
        return false;
    }
    let all = || -> Result<(String, Vec<String>)> {
        unsafe {
            let items: IShellItemArray = SHCreateShellItemArrayFromDataObject(&i.view().GetItemObject::<IDataObject>(SVGIO_SELECTION)?)?;
            let n = items.GetCount()?;
            let mut paths = vec![];
            for k in 0..n {
                let item = items.GetItemAt(k)?;
                // This computer, the bin and their like are not files, and Windows knows what to say about them.
                item.GetAttributes(SFGAO_CANDELETE).ok().filter(|a| *a & SFGAO_CANDELETE == SFGAO_CANDELETE).ok_or(E_FAIL)?;
                paths.push(util::take(item.GetDisplayName(SIGDN_FILESYSPATH)?));
            }
            let first = util::take(items.GetItemAt(0)?.GetDisplayName(SIGDN_NORMALDISPLAY)?);
            Ok((if n == 1 { format!("“{first}”") } else { plural(n as u64, "item", "items") }, paths))
        }
    };
    let Ok((name, paths)) = all() else { return false };
    let (head, yes, kind) = if for_good { (tr("Delete {} for good?"), tr("Delete"), ask::Kind::Danger) } else { (tr("Move {} to the Recycle Bin?"), tr("Move"), ask::Kind::Main) };
    if sure(&head.replace("{}", &name), if for_good { tr("This cannot be undone.") } else { "" }, yes, kind) {
        let _ = std::thread::Builder::new().name("delete".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = throw_away(&paths, for_good);
        });
    }
    true
}
unsafe fn throw_away(paths: &[String], for_good: bool) -> Result<()> {
    unsafe {
        let o: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        // It still warns when something is too large for the bin.
        o.SetOperationFlags(if for_good { FOF_NOCONFIRMATION } else { FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOFX_ADDUNDORECORD | FOFX_RECYCLEONDELETE })?;
        for p in paths {
            o.DeleteItem(&SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p.as_str()), None)?, None)?;
        }
        o.PerformOperations()
    }
}
/// Empty the recycle bin, after a question.
pub fn empty() {
    unsafe {
        let mut n = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        if SHQueryRecycleBinW(None, &mut n).is_err() || n.i64NumItems <= 0 {
            return;
        }
        let mut size = [0u16; 32];
        StrFormatByteSizeW(n.i64Size, &mut size);
        let text = format!("{}, {}. {}", plural(n.i64NumItems as u64, "item", "items"), util::text(&size), tr("This cannot be undone."));
        if sure(tr("Empty the Recycle Bin?"), &text, tr("Empty"), ask::Kind::Danger) {
            util::thread("empty", || {
                let _ = SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI);
            });
        }
    }
}
fn sure(head: &str, text: &str, yes: &str, kind: ask::Kind) -> bool {
    let (face, look) = dressed();
    let grave = kind == ask::Kind::Danger;
    let a = ask::Ask { head, text, glyph: Some('\u{E74D}'), grave, buttons: &[(yes, kind), (tr("Cancel"), ask::Kind::Normal)], first: usize::from(grave), ..Default::default() };
    ask::ask(0, look, &face, &a).button == Some(0)
}

/// For a menu of ours: draws it like the others. The window lives as long as the menu.
pub(crate) unsafe extern "system" fn owner(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_INITMENUPOPUP {
            let (face, look) = dressed();
            menu::opened(HMENU(w.0 as _), look, &face, |_| None);
        } else if let Some(r) = menu::message(m, w, l) {
            return r;
        }
        DefSubclassProc(h, m, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_deleted_for_good_is_gone() {
        let dir = std::env::temp_dir().join(format!("shellite-delete-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        std::fs::write(dir.join("folder").join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        let paths = ["folder", "b.txt"].map(|n| dir.join(n).to_string_lossy().into_owned());
        let r = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            throw_away(&paths, true)
        });
        r.join().unwrap().unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir(&dir).unwrap();
    }
}
