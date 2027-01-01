//! The jump lists of Windows: read when a menu asks for one, never watched. See `core/jumps.rs` for what is in the files.
mod icons;
#[allow(non_snake_case)]
mod pins;
mod store;

use crate::util::{take, text};
use smooth_core::jumps::{self, Group};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, WIN32_FIND_DATAW};
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Something to choose from the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Jump {
    pub title: String,
    /// The document, or the program of a task. Empty for what is not a file.
    pub path: String,
    pub args: String,
    /// The app from the Store that is to be started with them. Empty for everything else.
    pub app: String,
    pub folder: bool,
    /// Where its picture is, if it has one of its own: a file and the number in it.
    pub icon: (String, i32),
    /// The shortcut as it was stored.
    pub link: Vec<u8>,
}

/// The list of a program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub groups: Vec<Group<Arc<Jump>>>,
    /// The name its pins go by. `None` where this Windows has no way to change them.
    pub pins: Option<String>,
}

// These have no names in the headers.
const fn listed(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid }
}
const CONTEXT: PROPERTYKEY = listed(20);
const GIVEN_TITLE: PROPERTYKEY = listed(27);
const LOGO: PROPERTYKEY = listed(29);

impl Jump {
    /// Tells pictures apart. It stays the same when Windows writes the list again.
    pub fn key(&self) -> String {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        let other = if self.path.is_empty() && self.app.is_empty() { BuildHasherDefault::<DefaultHasher>::default().hash_one(&self.link) } else { 0 };
        format!("{}|{}|{}|{}|{}|{other}", self.path.to_lowercase(), self.args, self.app, self.icon.0, self.icon.1)
    }
}
pub use icons::icon;

/// Bigger files than any program needs are left alone.
const MOST: u64 = 32 << 20;

fn place() -> Option<PathBuf> {
    crate::apps::known_dir(&FOLDERID_Recent)
}
/// The list of a program, which may go by several names. The first one with a file counts, for each of the two files.
pub fn read(ids: &[String]) -> Found {
    let Some(dir) = place() else { return Found::default() };
    let (all, id) = read_in(&dir, ids);
    Found { groups: all.into_iter().map(|g| Group { title: g.title, items: g.items.into_iter().map(Arc::new).collect() }).collect(), pins: id.filter(|_| pins::possible()) }
}
fn read_in(dir: &Path, ids: &[String]) -> (Vec<Group<Jump>>, Option<String>) {
    let mut names: Vec<(String, String)> = vec![];
    for id in ids.iter().flat_map(|id| spellings(id)).filter(|id| !id.is_empty()) {
        let name = jumps::file_name(&id);
        if !names.iter().any(|n| n.0 == name) {
            names.push((name, id));
        }
    }
    let file = |folder: &str, end: &str| {
        names.iter().find_map(|(n, id)| {
            let path = dir.join(folder).join(format!("{n}.{end}"));
            std::fs::metadata(&path).ok().filter(|m| m.len() <= MOST)?;
            Some((std::fs::read(path).ok()?, id.clone()))
        })
    };
    let (list, own) = (file("AutomaticDestinations", "automaticDestinations-ms"), file("CustomDestinations", "customDestinations-ms"));
    let id = list.as_ref().or(own.as_ref()).map(|f| f.1.clone());
    let documents = list.and_then(|f| documents(&f.0).ok()).unwrap_or_default();
    let own = own.and_then(|f| jumps::categories(&f.0, object));
    let mut out = jumps::arrange(&documents, own, |a, b| if a.path.is_empty() { a.link == b.link } else { a.path.eq_ignore_ascii_case(&b.path) && a.args == b.args });
    for g in &mut out {
        // A line between tasks has no name.
        g.items.retain(|j| !j.title.is_empty());
        if let jumps::Title::Own(name) = &mut g.title {
            *name = resolve(name);
        }
    }
    out.retain(|g| !g.items.is_empty());
    (out, id)
}
/// Pin something to the list of a program, or take it off, for Windows too. `id` is what `read` said.
pub fn pin(id: &str, j: &Jump, on: bool) -> Result<()> {
    pins::pin(&place().ok_or_else(Error::empty)?, id, &thing(j)?, on)
}
/// What Windows keeps in its lists: a document as such, and a shortcut only where it says more than that.
fn thing(j: &Jump) -> Result<IUnknown> {
    unsafe {
        let o = stored(&j.link)?;
        let Ok(l) = o.cast::<IShellLinkW>() else { return Ok(o) };
        if !j.args.is_empty() {
            return Ok(o);
        }
        let list = l.GetIDList()?;
        let item = SHCreateItemFromIDList::<IShellItem>(list);
        CoTaskMemFree(Some(list as _));
        item?.cast()
    }
}
/// The object behind `Jump::link`.
fn stored(link: &[u8]) -> Result<IUnknown> {
    unsafe {
        let wrong = || Error::from(windows::Win32::Foundation::E_FAIL);
        let (class, rest) = link.split_at_checked(16).ok_or_else(wrong)?;
        let class = if class[..4] == ShellLink.data1.to_le_bytes() { ShellLink } else { ShellItem };
        let o: IUnknown = CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER)?;
        o.cast::<IPersistStream>()?.Load(&SHCreateMemStream(Some(rest)).ok_or_else(wrong)?)?;
        Ok(o)
    }
}

/// Windows writes the well-known folders of a path as ids when it makes up a name for a program that has none.
fn spellings(id: &str) -> Vec<String> {
    let folders = [&FOLDERID_ProgramFilesX64, &FOLDERID_ProgramFilesX86, &FOLDERID_System, &FOLDERID_SystemX86, &FOLDERID_Windows];
    let mut out = vec![];
    if id.contains(":\\") {
        for f in folders {
            let Ok(dir) = (unsafe { SHGetKnownFolderPath(f, KF_FLAG_DEFAULT, None) }).map(take) else { continue };
            if let Some(rest) = id.get(dir.len()..).filter(|r| r.starts_with('\\') && id[..dir.len()].eq_ignore_ascii_case(&dir)) {
                out.push(format!("{{{f:?}}}{rest}"));
            }
        }
    }
    out.push(id.into());
    out
}

/// The inside of a list Windows has written. From memory, so that Windows can write a new one at any time.
fn storage(file: &[u8]) -> Result<IStorage> {
    unsafe {
        let bytes = CreateILockBytesOnHGlobal(Default::default(), true)?;
        bytes.WriteAt(0, file.as_ptr() as _, file.len() as u32, None)?;
        StgOpenStorageOnILockBytes(&bytes, None, STGM_READ | STGM_SHARE_EXCLUSIVE, None, None)
    }
}
fn stream(all: &IStorage, name: &str) -> Result<Vec<u8>> {
    unsafe {
        let s = all.OpenStream(&HSTRING::from(name), None, STGM_READ | STGM_SHARE_EXCLUSIVE, 0)?;
        let mut stat = STATSTG::default();
        s.Stat(&mut stat, STATFLAG_NONAME)?;
        let mut v = vec![0u8; stat.cbSize.min(MOST) as usize];
        let mut n = 0;
        s.Read(v.as_mut_ptr() as _, v.len() as u32, Some(&mut n)).ok()?;
        v.truncate(n as usize);
        Ok(v)
    }
}
fn entries(file: &[u8]) -> Result<Vec<jumps::Entry>> {
    Ok(jumps::documents(&stream(&storage(file)?, "DestList")?))
}
fn documents(file: &[u8]) -> Result<Vec<(jumps::Entry, Jump)>> {
    let all = storage(file)?;
    let mut list = jumps::documents(&stream(&all, "DestList")?);
    // A program can have thousands. Only what may be shown is worth reading, by either order.
    let (mut recent, mut often) = (list.clone(), list.clone());
    recent.sort_by_key(|e| std::cmp::Reverse(e.used));
    often.sort_by(|a, b| b.count.total_cmp(&a.count));
    let near: std::collections::HashSet<String> = recent.into_iter().take(3 * jumps::DOCUMENTS).chain(often.into_iter().take(3 * jumps::DOCUMENTS)).map(|e| e.stream).collect();
    list.retain(|e| e.pin.is_some() || near.contains(&e.stream));
    Ok(list.into_iter().filter_map(|e| Some((load(&ShellLink, &stream(&all, &e.stream).ok()?)?.0, e))).map(|(j, e)| (e, j)).collect())
}

/// The class ids are stored the way they are in memory.
fn object(class: [u8; 16], bytes: &[u8]) -> Option<(Jump, usize)> {
    let number = |a: &[u8]| a.iter().rev().fold(0u32, |n, b| n << 8 | *b as u32);
    let class = GUID { data1: number(&class[..4]), data2: number(&class[4..6]) as u16, data3: number(&class[6..8]) as u16, data4: class[8..].try_into().ok()? };
    load(&class, bytes)
}
/// Only links and items of the shell: nothing else is started because a file names it.
fn load(class: &GUID, bytes: &[u8]) -> Option<(Jump, usize)> {
    if ![ShellLink, ShellItem].contains(class) {
        return None;
    }
    unsafe {
        let o: IUnknown = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER).ok()?;
        let s = SHCreateMemStream(Some(bytes))?;
        o.cast::<IPersistStream>().ok()?.Load(&s).ok()?;
        let mut at = 0;
        s.Seek(0, STREAM_SEEK_CUR, Some(&mut at)).ok()?;
        let at = at as usize;
        let mut link = vec![];
        link.extend(class.data1.to_le_bytes());
        link.extend(class.data2.to_le_bytes());
        link.extend(class.data3.to_le_bytes());
        link.extend(class.data4);
        link.extend(bytes.get(..at)?);
        Some((if *class == ShellLink { of_link(&o.cast().ok()?, link)? } else { of_item(&o.cast().ok()?, link) }, at))
    }
}

/// Names from the resources of a program look like `@file,-12`.
fn resolve(name: &str) -> String {
    if !name.starts_with('@') {
        return name.into();
    }
    let mut b = [0u16; 512];
    unsafe { SHLoadIndirectString(&HSTRING::from(name), &mut b, None) }.map(|_| text(&b)).unwrap_or_default()
}
fn property(o: &impl Interface, key: &PROPERTYKEY) -> String {
    unsafe {
        let Ok(v) = o.cast::<IPropertyStore>().and_then(|s| s.GetValue(key)) else { return String::new() };
        if v.is_empty() {
            return String::new();
        }
        PropVariantToStringAlloc(&v).map(take).unwrap_or_default()
    }
}
fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
/// Nothing here looks for the file: it may be on a computer that is switched off.
fn of_link(l: &IShellLinkW, link: Vec<u8>) -> Option<Jump> {
    unsafe {
        let (mut path, mut found) = ([0u16; 1024], WIN32_FIND_DATAW::default());
        let _ = l.GetPath(&mut path, &mut found, SLGP_RAWPATH.0 as u32);
        let mut args = vec![0u16; 32_768];
        let _ = l.GetArguments(&mut args);
        let path = crate::util::expand(&text(&path)).unwrap_or_default();
        let (mut at, mut n) = ([0u16; 1024], 0);
        let _ = l.GetIconLocation(&mut at, &mut n);
        let logo = property(l, &LOGO);
        let icon = if logo.is_empty() { (text(&at), n) } else { (logo, 0) };
        let (app, context) = (property(l, &PKEY_AppUserModel_ID), property(l, &CONTEXT));
        // The path is made up from the id. Others have an id as well, but a real path.
        if app.contains('!') && (!context.is_empty() || file_name(&path) == app) {
            let args = if context.is_empty() { property(l, &PKEY_Link_Arguments) } else { context };
            let title = Some(resolve(&property(l, &PKEY_Title))).filter(|t| !t.is_empty()).unwrap_or_else(|| store::title(&app, &property(l, &GIVEN_TITLE)));
            return Some(Jump { title, args, app, link, icon, ..Default::default() });
        }
        let mut title = resolve(&property(l, &PKEY_Title));
        if title.is_empty() && property(l, &PKEY_AppUserModel_IsDestListSeparator).is_empty() {
            title = file_name(&path);
        }
        if title.is_empty() && property(l, &PKEY_AppUserModel_IsDestListSeparator).is_empty() {
            let list = l.GetIDList().ok().filter(|p| !p.is_null())?;
            title = SHGetNameFromIDList(list, SIGDN_NORMALDISPLAY).map(take).unwrap_or_default();
            CoTaskMemFree(Some(list as _));
        }
        Some(Jump { title, path, args: text(&args), folder: found.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0, link, icon, ..Default::default() })
    }
}
fn of_item(i: &IShellItem, link: Vec<u8>) -> Jump {
    unsafe {
        let name = |how| i.GetDisplayName(how).map(take).unwrap_or_default();
        let folder = i.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).is_ok_and(|a| a == SFGAO_FOLDER);
        Jump { title: name(SIGDN_NORMALDISPLAY), path: name(SIGDN_FILESYSPATH), folder, link, ..Default::default() }
    }
}

/// Open what was chosen: a document in the program whose list it is from, a task the way its shortcut says.
/// Needs a thread of its own that can wait.
pub fn open(j: &Jump, id: &str, exe: &str) -> bool {
    if !j.app.is_empty() {
        return store::activate(&j.app, &j.args).is_ok();
    }
    let document = !j.path.is_empty() && j.args.is_empty() && !j.path.to_lowercase().ends_with(".exe");
    if document && j.folder {
        return crate::util::open(&j.path);
    }
    if document && crate::apps::open_in(&j.path, id, exe) {
        return true;
    }
    let link = j.link.clone();
    let own = std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let done = invoke(&link);
        CoUninitialize();
        done.is_ok()
    });
    own.join().unwrap_or(false) || document && crate::util::open(&j.path)
}
/// What a double click on the shortcut would do. Windows knows how to start each kind, also apps from the Store.
fn invoke(link: &[u8]) -> Result<()> {
    unsafe {
        let wrong = || Error::from(windows::Win32::Foundation::E_FAIL);
        let o = stored(link)?;
        let menu: IContextMenu = match o.cast::<IShellItem>() {
            Ok(i) => i.BindToHandler(None, &BHID_SFUIObject)?,
            Err(_) => o.cast()?,
        };
        let list = CreatePopupMenu()?;
        let done = menu.QueryContextMenu(list, 0, 1, 0x7fff, CMF_DEFAULTONLY).ok().and_then(|_| {
            let first = GetMenuDefaultItem(list, 0, GMDI_GOINTOPOPUPS);
            if first == u32::MAX || first == 0 {
                return Err(wrong());
            }
            let how = CMINVOKECOMMANDINFO {
                cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                // Without this it would go on in a thread that ends with this one.
                fMask: SEE_MASK_NOASYNC,
                lpVerb: PCSTR((first - 1) as usize as _),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            menu.InvokeCommand(&how)
        });
        let _ = DestroyMenu(list);
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::jumps::Title;

    fn com() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    }
    /// A shortcut as a program stores it, without its class.
    fn link(path: &str, args: &str, title: &str) -> Vec<u8> {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(&HSTRING::from(path)).unwrap();
            l.SetArguments(&HSTRING::from(args)).unwrap();
            if !title.is_empty() {
                let s: IPropertyStore = l.cast().unwrap();
                s.SetValue(&PKEY_Title, &PROPVARIANT::from(title)).unwrap();
                s.Commit().unwrap();
            }
            saved(&l)
        }
    }
    fn saved(l: &IShellLinkW) -> Vec<u8> {
        unsafe {
            let s = SHCreateMemStream(None).unwrap();
            l.cast::<IPersistStream>().unwrap().Save(&s, true).unwrap();
            let mut n = 0;
            s.Seek(0, STREAM_SEEK_CUR, Some(&mut n)).unwrap();
            s.Seek(0, STREAM_SEEK_SET, None).unwrap();
            let mut v = vec![0u8; n as usize];
            s.Read(v.as_mut_ptr() as _, v.len() as u32, None).ok().unwrap();
            v
        }
    }
    /// A task of an app from the Store, with what those that are here have in them.
    fn store_task(app: &str, args: &str, title: &str, given: &str) -> Vec<u8> {
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let s: IPropertyStore = l.cast().unwrap();
            for (key, v) in [(PKEY_AppUserModel_ID, app), (CONTEXT, args), (PKEY_Link_Arguments, args), (PKEY_Title, title), (GIVEN_TITLE, given)] {
                s.SetValue(&key, &PROPVARIANT::from(v)).unwrap();
            }
            s.Commit().unwrap();
            saved(&l)
        }
    }
    /// The file Windows writes: documents with their pin and the time they were used.
    pub(super) fn automatic(path: &Path, items: &[(&str, i32, u64)]) {
        unsafe {
            let how = STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE;
            let all = StgCreateDocfile(&HSTRING::from(path), how, None).unwrap();
            let put = |name: &str, bytes: &[u8]| {
                let s = all.CreateStream(&HSTRING::from(name), how, 0, 0).unwrap();
                s.Write(bytes.as_ptr() as _, bytes.len() as u32, None).ok().unwrap();
            };
            let (n, pins) = (items.len() as u32, items.iter().filter(|i| i.1 >= 0).count() as u32);
            let mut list: Vec<u8> = [6, n, pins, 0, n + 8, 0, n, 0].iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
            for (i, (at, pin, used)) in items.iter().enumerate() {
                put(&format!("{:x}", i + 9), &link(at, "", ""));
                list.extend([0; 88]);
                list.extend((i as u32 + 9).to_le_bytes());
                list.extend([0; 8]);
                list.extend(used.to_le_bytes());
                list.extend(pin.to_le_bytes());
                list.extend([0; 16]);
                list.extend([1, 0, b'x', 0, 0, 0, 0, 0]);
            }
            put("DestList", &list);
        }
    }
    /// The file a program writes, with nothing but tasks.
    fn custom(path: &Path, tasks: &[Vec<u8>]) {
        let mut v: Vec<u8> = [2u32, 1, 0, 2, tasks.len() as u32].iter().flat_map(|n| n.to_le_bytes()).collect();
        for t in tasks {
            v.extend(0x0002_1401u32.to_le_bytes());
            v.extend([0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
            v.extend(t);
        }
        v.extend(0xBABF_FBABu32.to_le_bytes());
        std::fs::write(path, v).unwrap();
    }
    fn folder(name: &str) -> PathBuf {
        let dir = crate::util::long_temp().join(format!("shellite-jumps-{name}-{}", std::process::id()));
        for sub in ["AutomaticDestinations", "CustomDestinations"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        dir
    }

    #[test]
    fn a_list_of_documents_pins_and_tasks() {
        com();
        let dir = folder("read");
        let doc = dir.join("letter.txt");
        std::fs::write(&doc, "").unwrap();
        let (doc, sub) = (doc.to_string_lossy().into_owned(), dir.join("CustomDestinations").to_string_lossy().into_owned());
        let name = jumps::file_name("Test.App");
        automatic(&dir.join(format!(r"AutomaticDestinations\{name}.automaticDestinations-ms")), &[(r"C:\gone\old.txt", -1, 1), (&doc, -1, 2), (&sub, 0, 0)]);
        let show = || read_in(&dir, &["Nobody".into(), "Test.App".into()]).0;
        let g = show();
        assert_eq!(read_in(&dir, &["Nobody".into(), "Test.App".into()]).1.as_deref(), Some("Test.App"));
        let titles = |g: &Group<Jump>| g.items.iter().map(|j| j.title.clone()).collect::<Vec<_>>();
        assert_eq!(
            g.iter().map(|g| (g.title.clone(), titles(g))).collect::<Vec<_>>(),
            [(Title::Pinned, vec!["CustomDestinations".into()]), (Title::Recent, vec!["letter.txt".into(), "old.txt".into()])]
        );
        assert!(g[0].items[0].folder && !g[1].items[0].folder);
        assert_eq!(g[1].items[0].path.to_lowercase(), doc.to_lowercase());

        let cmd = r"C:\Windows\System32\cmd.exe";
        custom(&dir.join(format!(r"CustomDestinations\{name}.customDestinations-ms")), &[link(cmd, "/c a", "First"), link(cmd, "/c b", "Second")]);
        let g = show();
        assert_eq!(g.iter().map(|g| &g.title).collect::<Vec<_>>(), [&Title::Pinned, &Title::Tasks]);
        assert_eq!(g[1].items.iter().map(|j| (j.title.as_str(), j.args.as_str())).collect::<Vec<_>>(), [("First", "/c a"), ("Second", "/c b")]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_task_of_a_store_app_is_the_app_and_what_to_tell_it() {
        com();
        for (key, name) in [(CONTEXT, "System.AppUserModel.ActivationContext"), (GIVEN_TITLE, "System.AppUserModel.DestListProvidedTitle")] {
            assert_eq!(unsafe { PSGetNameFromPropertyKey(&key) }.map(take).unwrap(), name);
        }
        let app = "Shellite.Test_1234567890abc!App";
        let j = load(&ShellLink, &store_task(app, "test://page/?id=1", "Page", "Page")).unwrap().0;
        assert_eq!((j.title.as_str(), j.app.as_str(), j.args.as_str(), j.path.as_str()), ("Page", app, "test://page/?id=1", ""));
        // The title of a version that is gone, and no app to ask.
        let j = load(&ShellLink, &store_task(app, "a", "@{Shellite.Test_1.0.0.0_x64__1234567890abc?ms-resource:///Resources/Page}", "ms-resource:///Resources/Page")).unwrap().0;
        assert_eq!(j.title, "");
        // Nobody else gets to open what an app that is not there was to be told.
        assert!(!open(&j, "", ""));
        // A program that gives its shortcuts an id is still a program.
        let l = load(&ShellLink, &link(r"C:\Windows\System32\cmd.exe", "/c exit", "Task")).unwrap().0;
        assert_eq!((l.app.as_str(), l.args.as_str()), ("", "/c exit"));
    }

    #[test]
    fn lines_have_the_picture_of_what_they_open() {
        com();
        let dir = folder("icons");
        let see = |j: &Jump| icon(j, "", 32).map(|p| p.bgra);
        let plain = |path: &str| load(&ShellLink, &link(path, "", "")).unwrap().0;
        let notes = dir.join("notes.txt");
        std::fs::write(&notes, "").unwrap();
        let text = see(&plain(&notes.to_string_lossy())).unwrap();
        assert!(text.iter().any(|b| *b != 0));
        // What is gone, or on a computer that does not answer, looks like others of its kind.
        assert!(see(&plain(&dir.join("gone.txt").to_string_lossy())).is_some());
        let since = std::time::Instant::now();
        assert!(see(&Jump { path: r"\\shellite.invalid\x\gone.txt".into(), ..Default::default() }).is_some());
        assert!(since.elapsed() < std::time::Duration::from_secs(1), "nobody asked that computer");
        let sub = see(&plain(&dir.to_string_lossy())).unwrap();
        assert!(sub != text);
        // A task has its own, or else that of its program.
        let cmd = r"C:\Windows\System32\cmd.exe";
        let task = |icon: (String, i32)| Jump { path: cmd.into(), args: "/c exit".into(), icon, link: load(&ShellLink, &link(cmd, "/c exit", "Task")).unwrap().0.link, ..Default::default() };
        let (own, other) = (see(&task(Default::default())).unwrap(), see(&task((r"%SystemRoot%\System32\shell32.dll".into(), 3))).unwrap());
        assert!(own != other && own != text);
        std::fs::remove_dir_all(dir).unwrap();
        // An app may only point into its own folder.
        assert_eq!(store::picture("A_1!App", "ms-appdata:///local/../../x.png"), None);
        assert!(store::picture("A_1!App", "ms-appdata:///local/a/x.png").unwrap().ends_with(r"\Packages\A_1\LocalState\a\x.png"));
        assert_eq!(store::picture("A_1!App", r"C:\x.ico"), None);
    }

    #[test]
    fn a_task_runs_the_way_its_shortcut_says() {
        if !crate::away::away("a_task_runs_the_way_its_shortcut_says") {
            return;
        }
        let dir = folder("run");
        let out = dir.join("done.txt");
        com();
        let bytes = link(r"C:\Windows\System32\cmd.exe", &format!("/c echo fine>\"{}\"", out.display()), "Task");
        let (task, _) = load(&ShellLink, &bytes).unwrap();
        assert!(open(&task, "", ""));
        let since = std::time::Instant::now();
        while !std::fs::read_to_string(&out).is_ok_and(|t| t.trim() == "fine") {
            assert!(since.elapsed() < std::time::Duration::from_secs(10), "it did not run");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Windows writes here. The profile of this process is a folder of its own, and nothing is written unless the list that Windows
    /// reads is the one in there.
    #[test]
    fn windows_pins_and_unpins_in_a_list_of_its_own() {
        if !crate::away::away("windows_pins_and_unpins_in_a_list_of_its_own") {
            return;
        }
        let home = folder("pin");
        let recent = home.join(r"AppData\Roaming\Microsoft\Windows\Recent");
        std::fs::create_dir_all(recent.join("AutomaticDestinations")).unwrap();
        unsafe { std::env::set_var("USERPROFILE", &home) };
        com();
        assert_eq!(unsafe { SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_DEFAULT, None) }.map(take).unwrap().to_lowercase(), recent.to_string_lossy().to_lowercase());
        let id = format!("Shellite.Test.{}", std::process::id());
        let docs: Vec<String> = ["a", "b", "c"].iter().map(|n| home.join(format!("{n}.txt")).to_string_lossy().into_owned()).collect();
        docs.iter().for_each(|d| std::fs::write(d, "").unwrap());
        let file = recent.join(format!(r"AutomaticDestinations\{}.automaticDestinations-ms", jumps::file_name(&id)));
        let sub = home.join("Folder");
        std::fs::create_dir(&sub).unwrap();
        let gone = home.join("gone.txt");
        std::fs::write(&gone, "").unwrap();
        let page = link(r"C:\Windows\System32\cmd.exe", "/c exit", "Page");
        let plain = |path: &str| load(&ShellLink, &link(path, "", "")).unwrap().0;
        let all = [plain(&docs[0]), plain(&docs[1]), plain(&sub.to_string_lossy()), plain(&gone.to_string_lossy()), load(&ShellLink, &page).unwrap().0];
        std::fs::remove_file(&gone).unwrap();
        let pinned = || {
            let found = read(std::slice::from_ref(&id));
            assert!(found.pins.is_none_or(|p| p == id));
            found.groups.into_iter().filter(|g| g.title == Title::Pinned).flat_map(|g| g.items).collect::<Vec<_>>()
        };
        let names = || pinned().iter().map(|j| j.title.clone()).collect::<Vec<_>>();
        // Windows writes the first list of a program itself.
        for (n, j) in all.iter().enumerate() {
            pin(&id, j, true).unwrap_or_else(|e| panic!("{}: {e}", j.title));
            assert!(file.exists());
            assert_eq!(pins::seen(&id).unwrap().1[0] as usize, n + 1);
        }
        assert_eq!(names(), ["a.txt", "b.txt", "Folder", "gone.txt", "Page"]);
        assert!(pinned()[2].folder);
        assert_eq!(pinned()[4].args, "/c exit");
        // Asking twice changes nothing.
        assert!(pin(&id, &all[1], true).is_err());
        assert_eq!(names().len(), 5);
        // What the menu has is what was read, not what was pinned.
        for (n, j) in pinned().iter().enumerate() {
            pin(&id, j, false).unwrap_or_else(|e| panic!("{}: {e}", j.title));
            assert_eq!((pinned().len(), pins::seen(&id).unwrap().1[0] as usize), (4 - n, 4 - n));
        }
        // A file we cannot read stays as it is.
        std::fs::write(&file, "something new").unwrap();
        assert!(pin(&id, &all[0], true).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"something new");
        if let Ok(real) = std::env::var("SHELLITE_REAL") {
            std::fs::copy(real, &file).unwrap();
            let count = || entries(&std::fs::read(&file).unwrap()).unwrap().len();
            let (all, had) = (count(), pinned().len());
            let j = read(std::slice::from_ref(&id)).groups.into_iter().find(|g| g.title != Title::Pinned).unwrap().items[0].clone();
            pin(&id, &j, true).unwrap();
            assert_eq!((count(), pinned().len()), (all, had + 1));
            pin(&id, &j, false).unwrap();
            println!("REAL COPY {all} entries, {} after; {had} pins, {} after", count(), pinned().len());
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn programs_without_an_id_go_by_their_folder() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert_eq!(spellings(&format!(r"{windows}\System32\notepad.exe"))[0].to_uppercase(), r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\NOTEPAD.EXE");
        assert_eq!(spellings("Vendor.App"), ["Vendor.App"]);
        assert_eq!(spellings(r"D:\x\y.exe"), [r"D:\x\y.exe"]);
    }

    /// Reads the lists of this computer and says how many there are and how long it took, without what is in them.
    #[test]
    #[ignore = "looks at the files of the user"]
    fn all_lists_here() {
        com();
        let dir = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join(r"Microsoft\Windows\Recent");
        let names: std::collections::HashSet<String> = ["AutomaticDestinations", "CustomDestinations"]
            .iter()
            .flat_map(|d| std::fs::read_dir(dir.join(d)).unwrap().flatten())
            .map(|f| f.file_name().to_string_lossy().split('.').next().unwrap().to_string())
            .collect();
        for a in crate::apps::installed() {
            let ids = [a.id.clone(), a.target.clone()];
            if !ids.iter().flat_map(|i| spellings(i)).any(|i| names.contains(&jumps::file_name(&i))) {
                continue;
            }
            let t = std::time::Instant::now();
            let g = read(&ids).groups;
            let (t, i) = (t.elapsed(), std::time::Instant::now());
            let all: Vec<_> = g.iter().flat_map(|g| &g.items).collect();
            let own = all.iter().filter(|j| Path::new(&store::picture(if j.app.is_empty() { &a.id } else { &j.app }, &j.icon.0).unwrap_or_else(|| j.icon.0.clone())).exists()).count();
            let had = all.iter().filter(|j| icon(j, &a.id, 32).is_some()).count();
            let i = i.elapsed();
            let kinds: Vec<_> = g.iter().map(|g| (if matches!(g.title, Title::Own(_)) { "Own".into() } else { format!("{:?}", g.title) }, g.items.len())).collect();
            println!("LIST {:.1} ms {kinds:?} {}, {had} of {} pictures ({own} of its own) {:.1} ms", t.as_secs_f64() * 1000.0, a.name, all.len(), i.as_secs_f64() * 1000.0);
        }
    }
}
