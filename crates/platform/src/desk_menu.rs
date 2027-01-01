//! What a right click on the desktop opens, and what is asked before something there is thrown away. The view with the icons
//! has menus for both, with all that other programs add to them. They are asked for here instead of by the view, which would
//! paint them itself and ask its own question before it deletes anything.
use crate::desk_icons::Icons;
use crate::util;
use crate::{desk_drop, desk_files, desk_undo};
pub use shellite_look::ask;
use shellite_look::{glass, menu, Look};
use smooth_core::i18n::{plural, tr};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static DRESS: Mutex<Option<(String, Look)>> = Mutex::new(None);
/// How much of the accent the glass has, from 0 to 100.
static STRENGTH: AtomicU8 = AtomicU8::new(50);
/// The typeface and the colours, as `Palette::folders` writes them down.
pub fn dress(face: &str, look: Option<&str>) {
    let mut d = DRESS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(text) = look {
        let opacity = text.lines().find_map(|l| l.strip_prefix("opacity=")?.parse().ok());
        STRENGTH.store((glass::strength_of(opacity) * 100.0) as u8, Relaxed);
    }
    let look = look.and_then(Look::parse).or(d.as_ref().map(|d| d.1)).unwrap_or_default();
    *d = Some((face.into(), look));
}
pub(crate) fn dressed() -> (String, Look) {
    DRESS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| ("Segoe UI".into(), Look::default()))
}

/// The accent, and how much of it there is, from 0 to 1.
pub(crate) fn tinted() -> (u32, f32) {
    let accent = DRESS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or_else(|| Look::default().accent, |d| d.1.accent);
    (accent, STRENGTH.load(Relaxed) as f32 / 100.0)
}

/// The menu while it is open.
struct Open {
    /// None: Windows shows it by itself, and it is only drawn here.
    menu: Option<IContextMenu>,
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
        let _ = desk_drop::door(icons);
    }
}
pub(crate) fn list(view: HWND) -> Option<HWND> {
    unsafe { FindWindowExW(Some(view), None, w!("SysListView32"), None) }.ok().filter(|h| !h.is_invalid())
}
fn icons() -> Option<Icons> {
    ICONS.with_borrow(|i| i.clone())
}

unsafe extern "system" fn view(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_NOTIFY && crate::desk_select::begins(l) {
            return LRESULT(1);
        }
        if let Some(i) = ICONS.with_borrow(|icons| icons.as_ref().filter(|i| i.window == h && i.native().is_some()).cloned()) {
            if let Some(result) = i.native().and_then(|v| v.message(&i, m, w, l)) {
                return result;
            }
        }
        match m {
            WM_CONTEXTMENU => {
                // Without one of ours Windows shows its own.
                if icons().is_some_and(|i| show(h, &i, if chosen(&i) > 0 { SVGIO_SELECTION } else { SVGIO_BACKGROUND }, place(&i, l)).is_ok()) {
                    return LRESULT(0);
                }
            }
            // The one after dragging with the right button: Windows opens it by itself.
            WM_INITMENUPOPUP if OPEN.with_borrow(Option::is_none) => {
                let r = DefSubclassProc(h, m, w, l);
                OPEN.set(Some(Open { menu: None, signs: vec![] }));
                let (face, look) = dressed();
                menu::opened(HMENU(w.0 as _), look, &face, |_| None);
                return r;
            }
            WM_DESTROY => desk_drop::shut(h),
            WM_NCDESTROY => ICONS.set(None),
            WM_EXITMENULOOP if OPEN.with_borrow(|o| o.as_ref().is_some_and(|o| o.menu.is_none())) => {
                OPEN.set(None);
                menu::closed();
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
            WM_NOTIFY => {
                crate::desk_widgets::notification(l);
                if let Some(result) = crate::desk_glass::draw(h, m, w, l) {
                    return result;
                }
                // It comes back when the icons have been dropped.
                if desk_drop::dragging(l) {
                    let own = icons().filter(|i| i.native().is_some());
                    let r = if let Some((i, list)) = own.as_ref().and_then(|i| Some((i, i.native()?))) {
                        list.drag(i, &*(l.0 as *const windows::Win32::UI::Controls::NMLISTVIEW));
                        LRESULT(0)
                    } else {
                        DefSubclassProc(h, m, w, l)
                    };
                    desk_drop::dragged();
                    crate::desk_widgets::changed(true);
                    if let Some(i) = icons() {
                        if let Some(list) = i.native() {
                            list.update();
                        } else {
                            crate::desktop::icons_changed();
                        }
                    }
                    return r;
                }
                let ours = icons().and_then(|i| desk_files::renamed(&i, l));
                let r = DefSubclassProc(h, m, w, l);
                if let Some(new) = ours {
                    desk_files::rename(new);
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
        let open = OPEN.with_borrow(|o| o.as_ref()?.menu.clone())?;
        let mut r = LRESULT(0);
        if let Ok(c) = open.cast::<IContextMenu3>() {
            c.HandleMenuMsg2(m, w, l, Some(&mut r)).ok()?;
        } else {
            open.cast::<IContextMenu2>().ok()?.HandleMenuMsg(m, w, l).ok()?;
        }
        Some(r)
    }
}
/// The box in which a name is changed, and the sign that icons may stand elsewhere.
unsafe extern "system" fn names(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_CTLCOLOREDIT {
            let (dc, look) = (HDC(w.0 as _), dressed().1);
            SetTextColor(dc, COLORREF(look.text));
            SetBkColor(dc, COLORREF(look.bg));
            SetDCBrushColor(dc, COLORREF(look.bg));
            return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
        }
        // Windows can move icons without a message or an event, but not without one of these. A hidden list is not drawn.
        if matches!(m, WM_PAINT | WM_SETREDRAW) {
            crate::desktop::icons_redrawn();
        }
        crate::desk_glass::message(h, m, w);
        if let Some(r) = crate::desk_select::message(h, m, w, l) {
            return r;
        }
        DefSubclassProc(h, m, w, l)
    }
}

fn chosen(i: &Icons) -> i32 {
    if let Some(list) = i.native() {
        return list.chosen();
    }
    unsafe { i.view().and_then(Interface::cast::<IFolderView>).and_then(|v| v.ItemCount(SVGIO_SELECTION)) }.unwrap_or(0)
}
/// Where the menu opens: at the pointer, or with the key for menus at the icon.
fn place(i: &Icons, l: LPARAM) -> POINT {
    unsafe {
        if l.0 != -1 {
            return POINT { x: l.0 as i16 as i32, y: (l.0 >> 16) as i16 as i32 };
        }
        let at = || -> Result<POINT> {
            let mut p = if let Some(list) = i.native() {
                list.focused_position()?
            } else {
                let v: IFolderView = i.view()?.cast()?;
                let item = v.Item(v.GetFocusedItem()?)?;
                let pos = v.GetItemPosition(item);
                CoTaskMemFree(Some(item as _));
                pos?
            };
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
pub(crate) fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}

unsafe fn show(h: HWND, i: &Icons, of: _SVGIO, at: POINT) -> Result<()> {
    unsafe {
        let shift = held(VK_SHIFT);
        let what: IContextMenu = if let Some(list) = i.native() {
            if of == SVGIO_SELECTION {
                list.selection(i)?
            } else {
                i.folder()?.CreateViewObject(h)?
            }
        } else {
            let view = i.view()?;
            let menu: IContextMenu = view.GetItemObject(of)?;
            // Only with it are there ways to look at the desktop and to sort it.
            let _ = IUnknown_SetSite(&menu, view);
            menu
        };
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
        let mut signs: Vec<_> = signs.collect();
        if of == SVGIO_BACKGROUND {
            if let Some(list) = i.native() {
                let paste =
                    (0..GetMenuItemCount(Some(m)).max(0)).map(|n| GetMenuItemID(m, n)).filter(|id| (1..=0x7FFF).contains(id)).any(|id| verb(id).is_some_and(|v| v.eq_ignore_ascii_case("paste")));
                list.extend(m, !paste, &mut signs);
            }
            crate::desk_widgets::extend(m);
        }
        OPEN.set(Some(Open { menu: Some(what.clone()), signs }));
        let _ = SetForegroundWindow(h);
        let id = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, h, None).0 as u32;
        OPEN.set(None);
        menu::closed();
        let verb = (1..=0x7fff).contains(&id).then(|| verb(id)).flatten().unwrap_or_default().to_lowercase();
        let _ = DestroyMenu(m);
        if id == 0 || i.native().is_some_and(|list| list.command(i, id)) || crate::desk_widgets::command(id) {
            return Ok(());
        }
        match verb.as_str() {
            "newfolder" if of == SVGIO_BACKGROUND => {
                if let Some(list) = i.native() {
                    list.create_folder();
                    return Ok(());
                }
            }
            // The kinds of files in "New" are called by their ends.
            new if of == SVGIO_BACKGROUND && new.starts_with('.') => {
                if let Some(list) = i.native() {
                    list.name_next();
                }
            }
            // Windows starts Explorer for each of these. A folder has a window of its own here either way.
            "open" | "explore" | "opennewwindow" | "opennewprocess" | "opennewtab" if of == SVGIO_SELECTION && i.open_folders() => return Ok(()),
            "opencontaining" if of == SVGIO_SELECTION && i.show_targets() => return Ok(()),
            "rename" => return rename(i),
            "empty" => {
                empty();
                return Ok(());
            }
            "delete" if desk_files::delete(i, shift) => return Ok(()),
            "paste" if desk_files::paste(i) => return Ok(()),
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
        let done = what.InvokeCommand((&c as *const CMINVOKECOMMANDINFOEX).cast());
        if let Some(list) = i.native() {
            match verb.as_str() {
                "cut" if done.is_ok() => list.cut(i),
                // The name of a shortcut is up to Windows.
                "link" => desk_undo::forget(),
                _ => {}
            }
        } else {
            // Sort by, Auto arrange, Align to grid and Refresh go through `InvokeCommand`.
            crate::desktop::icons_changed();
        }
        Ok(())
    }
}
/// Open the box for a new name at the icon that is chosen.
pub fn rename(i: &Icons) -> Result<()> {
    if let Some(list) = i.native() {
        return list.edit();
    }
    unsafe {
        let v: IFolderView = i.view()?.cast()?;
        let item = v.Item(v.GetFocusedItem()?)?;
        let r = i.view()?.SelectItem(item, (SVSI_EDIT.0 | SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0) as u32);
        CoTaskMemFree(Some(item as _));
        r
    }
}

/// Windows can be told to ask before something goes to the recycle bin.
pub(crate) fn asks() -> bool {
    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    let mut s = SHELLSTATEA::default();
    unsafe { SHGetSetSettings(Some(&mut s), SSF_NOCONFIRMRECYCLE, false) };
    s._bitfield1 & 4 == 0 || [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].iter().any(|k| util::reg_u32(*k, POLICY, "ConfirmFileDelete") == Some(1))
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
/// A question with a way out. The one that cannot be undone has its first button on that way.
pub fn sure(head: &str, text: &str, yes: &str, kind: ask::Kind) -> bool {
    let (face, look) = dressed();
    let grave = kind == ask::Kind::Danger;
    let a = ask::Ask { head, text, glyph: Some('\u{E74D}'), grave, buttons: &[(yes, kind), (tr("Cancel"), ask::Kind::Normal)], first: usize::from(grave), ..Default::default() };
    ask::ask(0, look, &face, &a).button == Some(0)
}

/// Show a menu of ours at this place, with these symbols, and wait for the answer.
pub(crate) fn track(m: HMENU, signs: Vec<(u32, char)>, at: POINT) -> u32 {
    unsafe {
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("ShelliteMenu"), WS_POPUP, 0, 0, 0, 0, None, None, None, None) else { return 0 };
        let signs = Box::into_raw(Box::new(signs));
        let _ = SetWindowSubclass(h, Some(owner), 1, signs as usize);
        let _ = SetForegroundWindow(h);
        let id = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, h, None).0 as u32;
        menu::closed();
        let _ = DestroyWindow(h);
        drop(Box::from_raw(signs));
        id
    }
}

/// Something to know, with nothing to decide.
pub fn tell(head: &str, bad: bool) {
    let (face, look) = dressed();
    let glyph = Some(if bad { '\u{E7BA}' } else { '\u{E73E}' });
    ask::ask(0, look, &face, &ask::Ask { head, glyph, grave: bad, buttons: &[(tr("Close"), ask::Kind::Main)], ..Default::default() });
}

/// For a menu of ours: draws it like the others. `signs`: null, or the symbols. The window lives as long as the menu.
pub(crate) unsafe extern "system" fn owner(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, signs: usize) -> LRESULT {
    unsafe {
        if m == WM_INITMENUPOPUP {
            let (face, look) = dressed();
            let signs = (signs as *const Vec<(u32, char)>).as_ref();
            menu::opened(HMENU(w.0 as _), look, &face, |id| signs?.iter().find(|s| s.0 == id).map(|s| s.1));
        } else if let Some(r) = menu::message(m, w, l) {
            return r;
        }
        DefSubclassProc(h, m, w, l)
    }
}
