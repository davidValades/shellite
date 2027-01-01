//! Deleting, renaming and pasting on the desktop where Windows would ask its own questions. What it does without
//! one, it goes on doing by itself.
use crate::desk_icons::Icons;
use crate::desk_menu::{asks, dressed, held, list, sure};
use crate::desk_undo::{self, Action, Binned};
use crate::util;
use shellite_look::{ask, bin, clash};
use smooth_core::i18n::{plural, tr};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::*;
use windows::Win32::Foundation::*;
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
pub(crate) fn size(n: u64) -> String {
    let mut b = [0u16; 32];
    unsafe { StrFormatByteSizeW(n as i64, &mut b) };
    util::text(&b)
}
fn say(a: &ask::Ask) -> ask::Answer {
    let (face, look) = dressed();
    ask::ask(0, look, &face, a)
}
pub(crate) fn worker(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
        if let Err(e) = unsafe { OleInitialize(None) } {
            return wrong(&e);
        }
        f();
        unsafe { OleUninitialize() };
    });
}

/// Delete the chosen icons. `false`: they are something that Windows has to delete.
pub(crate) fn delete(i: &Icons, for_good: bool) -> bool {
    let items = unsafe { i.data().and_then(|d| SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(&d)) };
    items.ok().and_then(|i| files(&i, SFGAO_CANDELETE)).map(|paths| discard(paths, for_good)).is_some()
}
/// Delete these, after a question if there has to be one.
pub(crate) fn discard(paths: Vec<PathBuf>, for_good: bool) {
    if for_good || asks() {
        let what = if let [p] = &paths[..] { format!("“{}”", name(p)) } else { plural(paths.len() as u64, "item", "items") };
        let (head, yes, kind) = if for_good { (tr("Delete {} for good?"), tr("Delete"), ask::Kind::Danger) } else { (tr("Move {} to the Recycle Bin?"), tr("Move"), ask::Kind::Main) };
        if !sure(&head.replace("{}", &what), if for_good { tr("This cannot be undone.") } else { "" }, yes, kind) {
            return;
        }
    }
    worker("delete", move || {
        let gone = throw_away(paths, for_good);
        if !gone.is_empty() {
            desk_undo::add(Action::Binned(gone));
        }
    });
}

#[derive(Debug, PartialEq)]
enum Went {
    Well,
    /// The bin does not take this one.
    Refused(PathBuf),
    Wrong(Option<PathBuf>, Error),
}
/// Delete them, and ask about what the bin does not take or somebody still has open. Those that are in the bin now come back.
pub(crate) fn throw_away(paths: Vec<PathBuf>, for_good: bool) -> Vec<Binned> {
    let mut gone = vec![];
    throw(paths, for_good, &mut gone);
    gone
}
fn throw(mut paths: Vec<PathBuf>, mut for_good: bool, gone: &mut Vec<Binned>) {
    loop {
        paths.retain(|p| p.symlink_metadata().is_ok());
        if paths.is_empty() {
            return;
        }
        let refused = (!for_good).then(|| paths.iter().find(|p| !bin::takes(p)).cloned()).flatten();
        match refused.map(Went::Refused).unwrap_or_else(|| unsafe { delete_all(&paths, for_good, gone) }) {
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
                } else if !matches!(unsafe { delete_all(std::slice::from_ref(&p), true, gone) }, Went::Well) {
                    return;
                }
            }
            Went::Wrong(_, e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) || e.code() == E_ABORT => return,
            Went::Wrong(p, e) => {
                let what = name(p.as_deref().unwrap_or(&paths[0]));
                let a = say(&ask::Ask {
                    head: &tr("Could not delete {}.").replace("{}", &format!("“{what}”")),
                    text: &why(&e),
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
unsafe fn delete_all(paths: &[PathBuf], for_good: bool, gone: &mut Vec<Binned>) -> Went {
    let end = std::rc::Rc::new(RefCell::new(None));
    let binned = std::rc::Rc::new(RefCell::new(vec![]));
    let run = || -> Result<()> {
        unsafe {
            let o: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            // Whatever we have overlooked, Windows still asks about itself.
            let how = if for_good { FILEOPERATION_FLAGS(0) } else { FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOFX_ADDUNDORECORD | FOFX_RECYCLEONDELETE };
            o.SetOperationFlags(how | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOFX_SHOWELEVATIONPROMPT | FOFX_EARLYFAILURE)?;
            for p in paths {
                o.DeleteItem(&SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p.as_path()), None)?, None)?;
            }
            let sink: IFileOperationProgressSink = Watch { for_good, end: end.clone(), binned: binned.clone() }.into();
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
    gone.append(&mut binned.borrow_mut());
    match (end.take(), r) {
        (Some(w), _) => w,
        (None, Ok(())) => Went::Well,
        (None, Err(e)) => Went::Wrong(None, e),
    }
}
/// Hears about every file that is deleted.
#[implement(IFileOperationProgressSink, Agile = false)]
struct Watch {
    for_good: bool,
    end: std::rc::Rc<RefCell<Option<Went>>>,
    binned: std::rc::Rc<RefCell<Vec<Binned>>>,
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
    fn PostDeleteItem(&self, _: u32, item: Ref<IShellItem>, hr: HRESULT, now: Ref<IShellItem>) -> Result<()> {
        if hr.is_err() {
            self.end.borrow_mut().get_or_insert(Went::Wrong(Some(path_of(item)), hr.into()));
        } else if let Some(now) = now.as_ref().filter(|_| !self.for_good) {
            unsafe {
                let id = SHGetIDListFromObject(now)?;
                let bytes = std::slice::from_raw_parts(id.cast::<u8>(), ILGetSize(Some(id)) as usize).to_vec();
                CoTaskMemFree(Some(id as _));
                self.binned.borrow_mut().push((path_of(item), bytes));
            }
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
pub(crate) fn arrive(i: &Icons, paths: &[PathBuf], cut: bool, then: impl FnOnce() + Send + 'static) -> bool {
    let Some(dir) = i.dir() else { return false };
    if !clash::taken(paths, &dir) {
        return false;
    }
    match clash::plan(paths, &dir, cut, &mut which) {
        clash::Planned::Unclear => return false,
        clash::Planned::Cancelled => {}
        clash::Planned::Go(plan) => worker("arrive", move || {
            let end = unsafe { clash::perform(&plan, cut, 0, None) };
            desk_undo::note(&plan, cut);
            match end {
                Ok(true) => then(),
                Ok(false) => {}
                Err(e) => wrong(&e),
            }
        }),
    }
    true
}
pub(crate) unsafe fn dropped(o: &IDataObject) -> Option<Vec<PathBuf>> {
    let hdrop = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    unsafe {
        o.QueryGetData(&hdrop).ok().ok()?;
        files(&SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(o).ok()?, SFGAO_FLAGS(0))
    }
}
// The native view has no IShellView to handle an ordinary paste. Run the
// directory walk and any conflict prompts on the file operation thread.
pub(crate) fn paste_into(dir: &Path, paths: &[PathBuf], cut: bool) -> Result<bool> {
    let mut clear = true;
    let plan = match clash::plan(paths, dir, cut, &mut which) {
        clash::Planned::Go(plan) => plan,
        clash::Planned::Cancelled => return Ok(false),
        // Leave ambiguous names and links to IFileOperation, with its prompts enabled.
        clash::Planned::Unclear => {
            clear = false;
            clash::Plan { steps: paths.iter().map(|from| clash::Step { from: from.clone(), dir: dir.into(), name: None, replace: false }).collect(), merged: Vec::new() }
        }
    };
    if plan.steps.is_empty() {
        return Ok(false);
    }
    let end = unsafe { clash::perform(&plan, cut, 0, None) };
    if clear {
        desk_undo::note(&plan, cut);
    } else {
        desk_undo::forget();
    }
    end
}

pub(crate) fn cut(o: &IDataObject) -> bool {
    unsafe {
        let kind =
            FORMATETC { cfFormat: RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let Ok(mut m) = o.GetData(&kind) else { return false };
        let mut effect = 0;
        if m.tymed == kind.tymed && GlobalSize(m.u.hGlobal) >= size_of::<u32>() {
            let p = GlobalLock(m.u.hGlobal).cast::<u32>();
            if !p.is_null() {
                effect = p.read();
                let _ = GlobalUnlock(m.u.hGlobal);
            }
        }
        ReleaseStgMedium(&mut m);
        effect == DROPEFFECT_MOVE.0
    }
}

// A second paste must not start another move while a conflict dialog is open.
static PASTING: AtomicBool = AtomicBool::new(false);
struct Pasting;
impl Drop for Pasting {
    fn drop(&mut self) {
        PASTING.store(false, Ordering::Release);
    }
}

pub(crate) fn paste(i: &Icons) -> bool {
    unsafe {
        let now = GetClipboardSequenceNumber();
        let Ok(o) = OleGetClipboard() else { return false };
        let Some(paths) = dropped(&o) else { return false };
        let cut = cut(&o);
        let clear = move || {
            if cut && now != 0 && GetClipboardSequenceNumber() == now {
                let _ = OleSetClipboard(None);
            }
        };
        if i.native().is_none() {
            return arrive(i, &paths, cut, clear);
        }
        let Some(dir) = i.dir() else { return false };
        if PASTING.swap(true, Ordering::Acquire) {
            return true;
        }
        let pending = Pasting;
        worker("paste", move || {
            let _pending = pending;
            match paste_into(&dir, &paths, cut) {
                Ok(true) if cut && paths.iter().all(|p| p.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)) => clear(),
                Ok(_) => {}
                Err(e) => wrong(&e),
            }
        });
        true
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
        let item = i.item(d.item.iItem).ok()?;
        let Ok(from) = item.GetDisplayName(SIGDN_FILESYSPATH).map(|p| PathBuf::from(util::take(p))) else {
            // This computer or the bin. Windows keeps the name for the user.
            if let Some(list) = i.native() {
                let typed = d.item.pszText.to_string().ok()?;
                d.item.pszText = PWSTR::null();
                if let Err(e) = list.name_system(i, d.item.iItem, &typed) {
                    worker("desktop rename", move || wrong(&e));
                }
            }
            return None;
        };
        let shown = util::take(item.GetDisplayName(SIGDN_PARENTRELATIVEEDITING).ok()?);
        let typed = d.item.pszText.to_string().ok()?;
        if let Some(list) = i.native() {
            d.item.pszText = PWSTR::null();
            if typed != shown {
                list.renaming(&from);
                worker("desktop rename", move || {
                    if let Some(new) = prepare(from, &shown, &typed) {
                        rename(new);
                    }
                });
            }
            return None;
        }
        let new = asked(from, &shown, &typed)?;
        d.item.pszText = PWSTR::null();
        Some(new)
    }
}
fn asked(from: PathBuf, shown: &str, typed: &str) -> Option<New> {
    prepare(from, shown, typed).filter(|n| n.taken || n.other_end)
}
fn prepare(from: PathBuf, shown: &str, typed: &str) -> Option<New> {
    let name = new_name(&name(&from), shown, typed)?;
    let folder = from.symlink_metadata().ok()?.is_dir();
    let to = from.with_file_name(&name);
    let end = |p: &Path| p.extension().map(|e| e.to_ascii_lowercase());
    let taken = to.symlink_metadata().is_ok() && !to.as_os_str().eq_ignore_ascii_case(from.as_os_str());
    let other_end = !folder && from.extension().is_some() && end(&from) != end(&to);
    Some(New { from, name, folder, taken, other_end })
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
        match done {
            Ok(()) => desk_undo::add(Action::Moved(vec![(n.from.clone(), n.from.with_file_name(&n.name))])),
            Err(e) => wrong(&e),
        }
    });
}
pub(crate) fn why(e: &Error) -> String {
    shellite_look::reason(e, tr("Another program has it open."))
}
/// Say what went wrong, unless it was somebody who stopped it.
fn wrong(e: &Error) {
    if !stopped(e) {
        crate::desk_menu::tell(&why(e), true);
    }
}
pub(crate) fn stopped(e: &Error) -> bool {
    [E_ABORT, HRESULT::from_win32(ERROR_CANCELLED.0), COPYENGINE_E_USER_CANCELLED].contains(&e.code())
}
/// What the file will be called: Windows can hide the end of a name. None for what is no name at all; it says so itself.
fn new_name(real: &str, shown: &str, typed: &str) -> Option<String> {
    let typed = typed.trim_start().trim_end_matches([' ', '.']);
    if typed.is_empty() || typed.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) {
        return None;
    }
    Some(format!("{typed}{}", real.strip_prefix(shown).unwrap_or("")))
}

/// The question for this key, if it is one. `true`: nothing is left to do for the view.
pub(crate) fn takes(i: &Icons, m: &MSG) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_DELETE, VK_V};
    if m.message != WM_KEYDOWN || list(i.window) != Some(m.hwnd) {
        return false;
    }
    let is = |k: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| m.wParam.0 == k.0 as usize;
    if is(VK_V) && held(VK_CONTROL) && !held(VK_SHIFT) {
        let repeated = m.lParam.0 & (1 << 30) != 0;
        return (repeated && i.native().is_some()) || paste(i);
    }
    is(VK_DELETE) && delete(i, held(VK_SHIFT))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = crate::util::long_temp().join(format!("shellite-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        std::fs::write(dir.join("folder").join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        dir
    }
    #[test]
    fn recycling_refuses_a_permanent_delete() {
        let dir = folder("recycle-check");
        let file = dir.join("b.txt");
        unsafe {
            OleInitialize(None).unwrap();
            {
                let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file.as_path()), None).unwrap();
                let end = std::rc::Rc::new(RefCell::new(None));
                let sink: IFileOperationProgressSink = Watch { for_good: false, end: end.clone(), binned: Default::default() }.into();
                sink.PreDeleteItem(TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as _, &item).unwrap();
                assert!(end.borrow().is_none());
                assert_eq!(sink.PreDeleteItem(0, &item).unwrap_err().code(), E_ABORT);
                assert_eq!(end.take(), Some(Went::Refused(file.clone())));
                assert!(sink.cast::<IAgileObject>().is_err());
            }
            OleUninitialize();
        }
        assert_eq!(std::fs::read(&file).unwrap(), b"b");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_is_deleted_for_good_is_gone() {
        let dir = folder("delete");
        let paths = vec![dir.join("folder"), dir.join("b.txt")];
        let end = std::thread::spawn(move || unsafe {
            let _ = OleInitialize(None);
            delete_all(&paths, true, &mut vec![])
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
            match delete_all(&[p], true, &mut vec![]) {
                Went::Wrong(p, e) => {
                    assert_eq!(why(&e), tr("Another program has it open."));
                    p
                }
                w => panic!("{w:?}"),
            }
        });
        assert_eq!(end.join().unwrap().map(|p| name(&p)).as_deref(), Some("b.txt"));
        drop(held);
        assert!(file.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
    /// A file larger than any bin takes no room on the disk while nothing is in it. To the shell it must not get: it would ask, but
    /// in its own words, and without `FOF_WANTNUKEWARNING` it would delete the file without a word.
    #[test]
    #[ignore = "needs a drive with NTFS and a bin"]
    fn what_the_bin_does_not_take_is_known_before() {
        let dir = folder("large");
        let file = dir.join("large.bin");
        let fsutil = |a: &[&str], end: &str| std::process::Command::new("fsutil").args(a).arg(&file).args((!end.is_empty()).then_some(end)).status().unwrap().success();
        assert!(fsutil(&["file", "createnew"], "1") && fsutil(&["sparse", "setflag"], ""));
        std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(4 << 40).unwrap();
        let takes = [bin::takes(&dir.join("b.txt")), bin::takes(&dir.join("folder")), bin::takes(&file)];
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(takes, [true, true, false]);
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
