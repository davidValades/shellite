//! Deleting, renaming, pasting and dropping on the desktop where Windows would ask its own questions. What it does without
//! one, it goes on doing by itself.
use crate::desk_icons::Icons;
use crate::desk_menu::{asks, dressed, held, list, sure};
use crate::util;
use shellite_look::{ask, bin, clash};
use smooth_core::i18n::{plural, tr};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WARNING: char = '\u{E7BA}';

/// The files behind these. None when something among them is not a file: this computer, the bin, a letter from a mail.
fn files(items: &IShellItemArray, needs: SFGAO_FLAGS) -> Option<Vec<PathBuf>> {
    unsafe {
        let n = items.GetCount().ok().filter(|n| *n > 0)?;
        let one = |k| {
            let item = items.GetItemAt(k).ok()?;
            let has = item.GetAttributes(needs | SFGAO_FILESYSTEM).unwrap_or_default();
            Some(PathBuf::from(util::take(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?))).filter(|p| has & needs == needs && p.is_absolute())
        };
        (0..n).map(one).collect()
    }
}
fn name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}
fn size(n: u64) -> String {
    let mut b = [0u16; 32];
    unsafe { StrFormatByteSizeW(n as i64, &mut b) };
    util::text(&b)
}
fn say(a: &ask::Ask) -> ask::Answer {
    let (face, look) = dressed();
    ask::ask(0, look, &face, a)
}
fn worker(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
        let _ = unsafe { OleInitialize(None) };
        f();
        unsafe { OleUninitialize() };
    });
}

/// Delete the chosen icons. `false`: they are something that Windows has to delete.
pub(crate) fn delete(i: &Icons, for_good: bool) -> bool {
    let items = unsafe { i.view().GetItemObject::<IDataObject>(SVGIO_SELECTION).and_then(|d| SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(&d)) };
    let Some(paths) = items.ok().and_then(|i| files(&i, SFGAO_CANDELETE)) else { return false };
    if for_good || asks() {
        let what = if let [p] = &paths[..] { format!("“{}”", name(p)) } else { plural(paths.len() as u64, "item", "items") };
        let (head, yes, kind) = if for_good { (tr("Delete {} for good?"), tr("Delete"), ask::Kind::Danger) } else { (tr("Move {} to the Recycle Bin?"), tr("Move"), ask::Kind::Main) };
        if !sure(&head.replace("{}", &what), if for_good { tr("This cannot be undone.") } else { "" }, yes, kind) {
            return true;
        }
    }
    worker("delete", move || throw_away(paths, for_good));
    true
}

#[derive(Debug, PartialEq)]
enum Went {
    Well,
    /// The bin does not take this one.
    Refused(PathBuf),
    Wrong(Option<PathBuf>, Error),
}
/// Delete them, and ask about what the bin does not take or somebody still has open.
fn throw_away(mut paths: Vec<PathBuf>, mut for_good: bool) {
    loop {
        paths.retain(|p| p.symlink_metadata().is_ok());
        if paths.is_empty() {
            return;
        }
        let refused = (!for_good).then(|| paths.iter().find(|p| !bin::takes(p)).cloned()).flatten();
        match refused.map(Went::Refused).unwrap_or_else(|| unsafe { delete_all(&paths, for_good) }) {
            Went::Well => return,
            Went::Refused(p) => {
                let a = say(&ask::Ask {
                    head: &tr("Delete {} for good?").replace("{}", &format!("“{}”", name(&p))),
                    text: tr("The Recycle Bin does not take it: it is too large, or this drive has none."),
                    glyph: Some('\u{E74D}'),
                    grave: true,
                    buttons: &[(tr("Delete"), ask::Kind::Danger), (tr("Cancel"), ask::Kind::Normal)],
                    first: 1,
                    tick: (paths.len() > 1).then_some(tr("Do the same for the others")),
                    ..Default::default()
                });
                if a.button != Some(0) {
                    return;
                }
                if a.ticked {
                    for_good = true;
                } else if !matches!(unsafe { delete_all(std::slice::from_ref(&p), true) }, Went::Well) {
                    return;
                }
            }
            Went::Wrong(_, e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) || e.code() == E_ABORT => return,
            Went::Wrong(p, e) => {
                let what = name(p.as_deref().unwrap_or(&paths[0]));
                let a = say(&ask::Ask {
                    head: &tr("Could not delete {}.").replace("{}", &format!("“{what}”")),
                    text: &e.message(),
                    glyph: Some(WARNING),
                    grave: true,
                    buttons: &[(tr("Try again"), ask::Kind::Normal), (tr("Cancel"), ask::Kind::Normal)],
                    ..Default::default()
                });
                if a.button != Some(0) {
                    return;
                }
            }
        }
    }
}
unsafe fn delete_all(paths: &[PathBuf], for_good: bool) -> Went {
    let end = std::rc::Rc::new(RefCell::new(None));
    let run = || -> Result<()> {
        unsafe {
            let o: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            // Whatever we have overlooked, Windows still asks about itself.
            let how = if for_good { FILEOPERATION_FLAGS(0) } else { FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOFX_ADDUNDORECORD | FOFX_RECYCLEONDELETE };
            o.SetOperationFlags(how | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOFX_SHOWELEVATIONPROMPT | FOFX_EARLYFAILURE)?;
            for p in paths {
                o.DeleteItem(&SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p.as_path()), None)?, None)?;
            }
            let sink: IFileOperationProgressSink = Watch { for_good, end: end.clone() }.into();
            let cookie = o.Advise(&sink)?;
            let r = o.PerformOperations();
            let _ = o.Unadvise(cookie);
            r?;
            if o.GetAnyOperationsAborted()?.as_bool() {
                Err(E_ABORT.into())
            } else {
                Ok(())
            }
        }
    };
    let r = run();
    match (end.take(), r) {
        (Some(w), _) => w,
        (None, Ok(())) => Went::Well,
        (None, Err(e)) => Went::Wrong(None, e),
    }
}
/// Hears about every file that is deleted.
#[implement(IFileOperationProgressSink)]
struct Watch {
    for_good: bool,
    end: std::rc::Rc<RefCell<Option<Went>>>,
}
fn path_of(i: Ref<IShellItem>) -> PathBuf {
    i.ok().and_then(|i| unsafe { i.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) }).map(|p| util::take(p).into()).unwrap_or_default()
}
impl IFileOperationProgressSink_Impl for Watch_Impl {
    fn PreDeleteItem(&self, how: u32, item: Ref<IShellItem>) -> Result<()> {
        if !self.for_good && how & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.end.borrow_mut().get_or_insert(Went::Refused(path_of(item)));
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, item: Ref<IShellItem>, hr: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        if hr.is_err() {
            self.end.borrow_mut().get_or_insert(Went::Wrong(Some(path_of(item)), hr.into()));
        }
        Ok(())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

/// Two files with the same name: what now?
fn which(c: clash::Clash) -> Option<(clash::Say, bool)> {
    let about = |p: &Path| p.metadata().map(|m| size(m.len())).unwrap_or_default();
    let place = |p: &Path| p.parent().unwrap_or(p).display().to_string();
    let a = say(&ask::Ask {
        head: &tr("{} is already there").replace("{}", &format!("“{}”", name(c.old))),
        text: &format!("{}\n{}\n\n→ {}\n{}", place(c.new), about(c.new), place(c.old), about(c.old)),
        glyph: Some(WARNING),
        buttons: &[(tr("Leave it out"), ask::Kind::Main), (tr("Replace"), ask::Kind::Normal), (tr("Keep both"), ask::Kind::Normal), (tr("Cancel"), ask::Kind::Normal)],
        list: true,
        tick: c.many.then_some(tr("Do the same for the others")),
        ..Default::default()
    });
    let what = [clash::Say::Skip, clash::Say::Replace, clash::Say::Both].get(a.button?).copied()?;
    Some((what, a.ticked))
}
/// Copy or move these to the desktop, if a name among them is taken there. `then`: once they have arrived.
/// `false`: there is nothing to ask, or nothing that we could decide.
fn arrive(paths: &[PathBuf], cut: bool, then: impl FnOnce() + Send + 'static) -> bool {
    let Some(dir) = crate::apps::known_dir(&FOLDERID_Desktop) else { return false };
    if !clash::taken(paths, &dir) {
        return false;
    }
    match clash::plan(paths, &dir, cut, &mut which) {
        clash::Planned::Unclear => return false,
        clash::Planned::Cancelled => {}
        clash::Planned::Go(plan) => worker("arrive", move || match unsafe { clash::perform(&plan, cut, 0, None) } {
            Ok(true) => then(),
            Ok(false) => {}
            Err(e) => wrong(&e),
        }),
    }
    true
}
unsafe fn dropped(o: &IDataObject) -> Option<Vec<PathBuf>> {
    let hdrop = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    unsafe {
        o.QueryGetData(&hdrop).ok().ok()?;
        files(&SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(o).ok()?, SFGAO_FLAGS(0))
    }
}
/// What was copied or cut, if a name of it is taken on the desktop.
pub(crate) fn paste() -> bool {
    unsafe {
        let Ok(o) = OleGetClipboard() else { return false };
        let Some(paths) = dropped(&o) else { return false };
        let kind =
            FORMATETC { cfFormat: RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let cut = o.GetData(&kind).is_ok_and(|mut m| {
            let p = GlobalLock(m.u.hGlobal) as *const u32;
            let v = if p.is_null() { 0 } else { *p };
            let _ = GlobalUnlock(m.u.hGlobal);
            ReleaseStgMedium(&mut m);
            v & DROPEFFECT_MOVE.0 != 0
        });
        let now = GetClipboardSequenceNumber();
        // What was cut is not where it was any more.
        arrive(&paths, cut, move || {
            if cut && GetClipboardSequenceNumber() == now {
                let _ = OleSetClipboard(None);
            }
        })
    }
}

/// A new name for something on the desktop that has to be asked about first.
pub(crate) struct New {
    from: PathBuf,
    name: String,
    folder: bool,
    taken: bool,
    other_end: bool,
}
/// A name was typed under an icon. For the view it is then as if nothing had been typed: Windows would ask its own question.
pub(crate) fn renamed(i: &Icons, l: LPARAM) -> Option<New> {
    unsafe {
        if (*(l.0 as *const NMHDR)).code != LVN_ENDLABELEDITW {
            return None;
        }
        let d = &mut *(l.0 as *mut NMLVDISPINFOW);
        if d.item.pszText.is_null() {
            return None;
        }
        let item: IShellItem = i.view().cast::<IFolderView2>().ok()?.GetItem(d.item.iItem).ok()?;
        let from = PathBuf::from(util::take(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?));
        let shown = util::take(item.GetDisplayName(SIGDN_PARENTRELATIVEEDITING).ok()?);
        let new = asked(from, &shown, &d.item.pszText.to_string().ok()?)?;
        d.item.pszText = PWSTR::null();
        Some(new)
    }
}
fn asked(from: PathBuf, shown: &str, typed: &str) -> Option<New> {
    let name = new_name(&name(&from), shown, typed)?;
    let folder = from.symlink_metadata().ok()?.is_dir();
    let to = from.with_file_name(&name);
    let end = |p: &Path| p.extension().map(|e| e.to_ascii_lowercase());
    let taken = to.symlink_metadata().is_ok() && !to.as_os_str().eq_ignore_ascii_case(from.as_os_str());
    let other_end = !folder && from.extension().is_some() && end(&from) != end(&to);
    (taken || other_end).then_some(New { from, name, folder, taken, other_end })
}
pub(crate) fn rename(mut n: New) {
    let sure = |head: &str, text: &str, yes: &str| {
        let buttons = &[(yes, ask::Kind::Main), (tr("Cancel"), ask::Kind::Normal)];
        say(&ask::Ask { head, text, glyph: Some(WARNING), buttons, ..Default::default() }).button == Some(0)
    };
    if n.taken {
        let free = clash::free(n.from.parent().unwrap_or(&n.from), &n.name, n.folder, &Default::default());
        let head = tr("{} is already there").replace("{}", &format!("“{}”", n.name));
        if !sure(&head, &tr("Call it {}?").replace("{}", &format!("“{free}”")), tr("Rename")) {
            return;
        }
        n.name = free;
    }
    if n.other_end && !sure(tr("Change the extension?"), tr("The file may not open afterwards."), tr("Rename")) {
        return;
    }
    worker("rename", move || {
        let done = unsafe {
            SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(n.from.as_path()), None).and_then(|item| {
                let o: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
                o.SetOperationFlags(FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOFX_SHOWELEVATIONPROMPT | FOFX_EARLYFAILURE)?;
                o.RenameItem(&item, &HSTRING::from(n.name.as_str()), None)?;
                o.PerformOperations()
            })
        };
        if let Err(e) = done {
            wrong(&e);
        }
    });
}
/// Say what went wrong, unless it was somebody who stopped it.
fn wrong(e: &Error) {
    if e.code() != E_ABORT && e.code() != HRESULT::from_win32(ERROR_CANCELLED.0) && e.code() != COPYENGINE_E_USER_CANCELLED {
        crate::desk_menu::tell(&e.message(), true);
    }
}
/// What the file will be called: Windows can hide the end of a name. None for what is no name at all; it says so itself.
fn new_name(real: &str, shown: &str, typed: &str) -> Option<String> {
    let typed = typed.trim_start().trim_end_matches([' ', '.']);
    if typed.is_empty() || typed.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return None;
    }
    Some(format!("{typed}{}", real.strip_prefix(shown).unwrap_or("")))
}

/// What is dropped on the desktop goes through here first.
#[implement(IDropTarget)]
struct Door {
    window: HWND,
    inner: IDropTarget,
    right: Cell<bool>,
}
/// What is registered for this window of ours. OLE has kept it in this property since Windows 95, but nobody has promised that:
/// it is used only if it looks like an object of the shell.
unsafe fn target(h: HWND) -> Option<IDropTarget> {
    use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows::Win32::System::LibraryLoader::*;
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let p = GetPropW(h, w!("OleDropTargetInterface")).0;
        let read = |at: *const std::ffi::c_void| {
            let mut v = 0usize;
            ReadProcessMemory(GetCurrentProcess(), at, (&raw mut v).cast(), size_of::<usize>(), None).ok().map(|()| v as *const std::ffi::c_void)
        };
        let inside = |at: *const std::ffi::c_void| {
            let mut m = HMODULE::default();
            let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
            GetModuleHandleExW(how, PCWSTR(at.cast()), &mut m).is_ok()
        };
        // An object starts with a pointer to the list of its functions, and that with the first of them.
        let list = read(p).filter(|l| !p.is_null() && inside(*l))?;
        read(list).filter(|f| inside(*f))?;
        IUnknown::from_raw_borrowed(&p)?.cast().ok()
    }
}
/// From now on this view asks our way when something is dropped on it. None: it goes on as it was.
pub fn door(i: &Icons) -> Option<IDropTarget> {
    unsafe {
        // Whichever of the two windows takes it. The view does not hand out its own target, so it is where OLE keeps it.
        let (window, inner) = [Some(i.window), list(i.window)].into_iter().flatten().find_map(|h| Some((h, target(h)?)))?;
        let door: IDropTarget = Door { window, inner: inner.clone(), right: Cell::new(false) }.into();
        RevokeDragDrop(window).ok()?;
        match RegisterDragDrop(window, &door) {
            Ok(()) => Some(door),
            Err(_) => RegisterDragDrop(window, &inner).ok().and(None),
        }
    }
}
impl Door {
    /// What a drag with the right button does: 1 copy, 2 move, 3 shortcuts, 4 what other programs offer.
    fn choose(&self, at: &POINTL) -> u32 {
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return 4 };
            let lines = [
                (1, '\u{E8C8}', tr("Copy here")),
                (2, '\u{E8DE}', tr("Move here")),
                (3, '\u{E71B}', tr("Create shortcuts here")),
                (0, ' ', ""),
                (4, '\u{E712}', tr("More options…")),
                (5, '\u{E711}', tr("Cancel")),
            ];
            for (id, _, text) in &lines {
                let _ = AppendMenuW(m, if *id == 0 { MF_SEPARATOR } else { MF_STRING }, *id, &HSTRING::from(*text));
            }
            let signs = lines.iter().map(|l| (l.0 as u32, l.1)).collect();
            let id = crate::desk_menu::track(m, signs, POINT { x: at.x, y: at.y });
            let _ = DestroyMenu(m);
            id
        }
    }
    /// It would land on the desktop itself, not in a folder on it.
    fn outside(&self, at: &POINTL) -> bool {
        unsafe {
            let Some(l) = list(self.window).or(Some(self.window)) else { return false };
            let mut p = POINT { x: at.x, y: at.y };
            let _ = ScreenToClient(l, &mut p);
            let mut hit = LVHITTESTINFO { pt: p, ..Default::default() };
            SendMessageW(l, LVM_HITTEST, None, Some(LPARAM(&mut hit as *mut _ as isize))).0 < 0
        }
    }
}
impl IDropTarget_Impl for Door_Impl {
    fn DragEnter(&self, o: Ref<IDataObject>, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        self.right.set(k.contains(MK_RBUTTON));
        unsafe { self.inner.DragEnter(o.as_ref(), k, *at, &mut *e) }
    }
    fn DragOver(&self, k: MODIFIERKEYS_FLAGS, at: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { self.inner.DragOver(k, *at, &mut *e) }
    }
    fn DragLeave(&self) -> Result<()> {
        unsafe { self.inner.DragLeave() }
    }
    fn Drop(&self, o: Ref<IDataObject>, mut k: MODIFIERKEYS_FLAGS, at: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let allowed = *e;
            if self.right.get() {
                match self.choose(at) {
                    1 => k = MK_LBUTTON | MK_CONTROL,
                    2 => k = MK_LBUTTON | MK_SHIFT,
                    3 => k = MK_LBUTTON | MK_CONTROL | MK_SHIFT,
                    4 => return crate::desk_menu::dressed_up(|| self.inner.Drop(o.as_ref(), k, *at, &mut *e)),
                    _ => {
                        *e = DROPEFFECT_NONE;
                        return self.inner.DragLeave();
                    }
                }
            }
            // What it would do with these keys, and that it was the left button all the time.
            let mut will = allowed;
            self.inner.DragOver(k | MK_LBUTTON, *at, &mut will)?;
            let cut = will & DROPEFFECT_MOVE != DROPEFFECT_NONE;
            if (cut || will & DROPEFFECT_COPY != DROPEFFECT_NONE) && self.outside(at) {
                let paths = o.as_ref().and_then(|o| dropped(o)).unwrap_or_default();
                if arrive(&paths, cut, || {}) {
                    *e = DROPEFFECT_NONE; // whoever it came from has nothing left to do
                    return self.inner.DragLeave();
                }
            }
            self.inner.Drop(o.as_ref(), if self.right.get() { k } else { k | MK_LBUTTON }, *at, &mut *e)
        }
    }
}

/// The question for this key, if it is one. `true`: nothing is left to do for the view.
pub(crate) fn takes(i: &Icons, m: &MSG) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_DELETE, VK_V};
    if m.message != WM_KEYDOWN || list(i.window) != Some(m.hwnd) {
        return false;
    }
    let is = |k: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| m.wParam.0 == k.0 as usize;
    (is(VK_DELETE) && delete(i, held(VK_SHIFT))) || (is(VK_V) && held(VK_CONTROL) && !held(VK_SHIFT) && paste())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shellite-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        std::fs::write(dir.join("folder").join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        dir
    }
    #[test]
    fn what_is_deleted_for_good_is_gone() {
        let dir = folder("delete");
        let paths = vec![dir.join("folder"), dir.join("b.txt")];
        let end = std::thread::spawn(move || unsafe {
            let _ = OleInitialize(None);
            delete_all(&paths, true)
        });
        assert_eq!(end.join().unwrap(), Went::Well);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir(&dir).unwrap();
    }
    #[test]
    fn a_file_that_is_open_stays_and_is_named() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("open");
        let file = dir.join("b.txt");
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        let p = file.clone();
        let end = std::thread::spawn(move || unsafe {
            let _ = OleInitialize(None);
            match delete_all(&[p], true) {
                Went::Wrong(p, _) => p,
                w => panic!("{w:?}"),
            }
        });
        assert_eq!(end.join().unwrap().map(|p| name(&p)).as_deref(), Some("b.txt"));
        drop(held);
        assert!(file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// A file larger than any bin takes no room on the disk while nothing is in it.
    #[test]
    #[ignore = "needs a drive with NTFS and a bin"]
    fn what_the_bin_does_not_take_is_never_lost_without_a_question() {
        use windows::Win32::System::StationsAndDesktops::*;
        let dir = folder("large");
        let file = dir.join("large.bin");
        let fsutil = |a: &[&str], end: &str| std::process::Command::new("fsutil").args(a).arg(&file).args((!end.is_empty()).then_some(end)).status().unwrap().success();
        assert!(fsutil(&["file", "createnew"], "1") && fsutil(&["sparse", "setflag"], ""));
        std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(4 << 40).unwrap();
        let ours = bin::takes(&file);
        // And without us, Windows asks: on a desktop that nobody sees, where that question is only looked for.
        let desk = unsafe { CreateDesktopW(w!("ShelliteBinTest"), None, None, Default::default(), 0x01FF, None) }.unwrap();
        let (p, on) = (file.clone(), desk.0 as isize);
        let work = std::thread::spawn(move || unsafe {
            SetThreadDesktop(HDESK(on as _)).unwrap();
            let _ = OleInitialize(None);
            delete_all(&[p], false)
        });
        unsafe extern "system" fn close(h: HWND, l: LPARAM) -> BOOL {
            unsafe {
                let mut class = [0u16; 32];
                GetClassNameW(h, &mut class);
                let class = util::text(&class);
                if IsWindowVisible(h).as_bool() && !class.starts_with("UAC") {
                    let asked = &mut *(l.0 as *mut Vec<String>);
                    if !asked.contains(&class) {
                        asked.push(class);
                    }
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            true.into()
        }
        let mut asked: Vec<String> = vec![];
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if work.is_finished() {
                break;
            }
            let _ = unsafe { EnumDesktopWindows(Some(desk), Some(close), LPARAM(&raw mut asked as isize)) };
        }
        let end = work.is_finished().then(|| work.join().unwrap());
        let there = file.exists();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!ours && there && !asked.is_empty(), "ours {ours}, there {there}, asked {asked:?}, {end:?}");
    }
    #[test]
    fn only_some_names_are_asked_about() {
        let dir = folder("names");
        std::fs::write(dir.join("c.txt"), "c").unwrap();
        let what = |shown: &str, typed: &str| asked(dir.join("b.txt"), shown, typed).map(|n| (n.taken, n.other_end));
        assert_eq!((what("b.txt", "d.txt"), what("b.txt", "B.txt"), what("b.txt", "c.txt")), (None, None, Some((true, false))));
        assert_eq!((what("b.txt", "b.md"), what("b", "folder"), what("b", "c")), (Some((false, true)), None, Some((true, false))));
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn a_hidden_ending_stays() {
        let n = |real, shown, typed| new_name(real, shown, typed);
        assert_eq!(n("notes.txt", "notes", "ideas").as_deref(), Some("ideas.txt"));
        assert_eq!(n("notes.txt", "notes.txt", " ideas.md. ").as_deref(), Some("ideas.md"));
        assert_eq!((n("notes.txt", "notes", "a/b"), n("notes.txt", "notes", " . ")), (None, None));
    }
}
