//! Installed apps, their icons, and what is pinned to the Windows taskbar.
use crate::image::{self, Pixels};
use crate::util::{reg_bytes, reg_keys, reg_text, reg_u32, take};
use crate::Post;
use smooth_core::removal::{self, Entries, Entry, Remove};
use smooth_core::tasks::Shortcut;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::FileSystem::{FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME};
use windows::Win32::Storage::Packaging::Appx::{GetStagedPackageOrigin, PackageOrigin, PackageOrigin_Inbox};
use windows::Win32::System::Com::*;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_NOTIFY, REG_NOTIFY_CHANGE_NAME, REG_NOTIFY_FILTER};
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, INFINITE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The name Windows knows it by, valid under `shell:AppsFolder`; a `steam:` link for games.
    pub id: String,
    pub name: String,
    /// The program behind the shortcut, if there is one.
    pub target: String,
    /// The folder of a package or a game.
    pub place: String,
    pub remove: Remove,
}

fn prop(i: &IShellItem2, k: &PROPERTYKEY) -> String {
    unsafe { i.GetString(k).map(take).unwrap_or_default() }
}

/// Known to Windows by these names, but not to the bindings.
const fn package(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid }
}
const PACKAGE_PLACE: PROPERTYKEY = package(15);
const PACKAGE_NAME: PROPERTYKEY = package(21);

/// Shortcuts that hand something to a common program, such as a prepared command prompt, must
/// not claim every window of that program. The flag says whether the shortcut has arguments.
fn own_targets(v: Vec<(App, bool)>) -> Vec<App> {
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
    let plain: std::collections::HashSet<String> = v.iter().filter(|a| !a.1).map(|a| a.0.target.to_lowercase()).collect();
    v.into_iter()
        .map(|(mut a, args)| {
            let t = a.target.to_lowercase();
            if args && (t.starts_with(&windows) || plain.contains(&t)) {
                a.target.clear();
            }
            a
        })
        .collect()
}

/// Everything in the Start menu's app list.
pub fn installed() -> Vec<App> {
    let read = || -> Result<Vec<(App, bool)>> {
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let list: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let mut out = vec![];
            loop {
                let mut one = [None];
                let mut n = 0;
                if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let Some(i) = one[0].take() else { break };
                let Ok(id) = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else { continue };
                let Ok(name) = i.GetDisplayName(SIGDN_NORMALDISPLAY) else { continue };
                let i = i.cast::<IShellItem2>().ok();
                let get = |k| i.as_ref().map(|i| prop(i, k)).unwrap_or_default();
                let mut a = App { id: take(id), name: take(name), target: get(&PKEY_Link_TargetParsingPath), ..Default::default() };
                if a.id.contains('!') {
                    a.place = get(&PACKAGE_PLACE);
                    a.remove = removable(get(&PACKAGE_NAME));
                }
                out.push((a, !get(&PKEY_Link_Arguments).is_empty()));
            }
            Ok(out)
        }
    };
    let mut v = own_targets(read().unwrap_or_default());
    // Manuals and web links next to programs only get in the way.
    v.retain(|a| {
        let t = a.target.to_lowercase();
        !(t.starts_with("http") || a.id.starts_with("http") || [".url", ".chm", ".txt", ".pdf", ".html", ".htm", ".rtf"].iter().any(|e| t.ends_with(e)))
    });
    let entries = Entries::new(entries());
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase() + "\\";
    for a in v.iter_mut().filter(|a| !a.id.contains('!')) {
        // What only starts a part of Windows can still have been installed.
        let own = a.target.get(1..3) == Some(":\\") && !a.target.to_lowercase().starts_with(&windows);
        a.remove = match (a.id.strip_prefix(STEAM), entries.find(&a.name, if own { &a.target } else { "" })) {
            (Some(n), _) => Remove::Steam(n.into()),
            (_, Some(e)) => Remove::Entry(e.clone()),
            _ if own => Remove::List,
            _ => Remove::No,
        };
    }
    v
}
fn removable(full: String) -> Remove {
    // Windows says no to these, although they come from the Store.
    let needed = ["Microsoft.SecHealthUI_", "Microsoft.DesktopAppInstaller_"].iter().any(|n| full.starts_with(n));
    let mut from = PackageOrigin::default();
    let known = !full.is_empty() && unsafe { GetStagedPackageOrigin(&HSTRING::from(&full), &mut from) }.is_ok();
    if known && !needed && from != PackageOrigin_Inbox {
        Remove::Package(full)
    } else {
        Remove::No
    }
}

const LISTS: [(HKEY, &str); 3] = [
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
];
/// What "Installed apps" in the settings of Windows lists, except packages.
fn entries() -> Vec<Entry> {
    each_entry(|e, _, _| e)
}
/// A line of that list with what else it says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    pub entry: Entry,
    pub version: String,
    pub publisher: String,
    /// In bytes, as the setup program counted them. 0: it did not say.
    pub size: u64,
}
/// Not on the thread of the interface.
pub fn all_listed() -> Vec<Listed> {
    each_entry(|entry, root, at| {
        let text = |v| reg_text(root, at, v).unwrap_or_default().trim().to_string();
        Listed { entry, version: text("DisplayVersion"), publisher: text("Publisher"), size: reg_u32(root, at, "EstimatedSize").unwrap_or(0) as u64 * 1024 }
    })
}
fn each_entry<T>(make: impl Fn(Entry, HKEY, &str) -> T) -> Vec<T> {
    let mut out = vec![];
    for (n, (root, list)) in LISTS.into_iter().enumerate() {
        for k in reg_keys(root, list) {
            let at = format!("{list}\\{k}");
            let text = |v| reg_text(root, &at, v).unwrap_or_default();
            let on = |v| reg_u32(root, &at, v) == Some(1);
            let name = text("DisplayName");
            if name.is_empty() || on("SystemComponent") || on("NoRemove") || !text("ParentKeyName").is_empty() {
                continue;
            }
            let mut command = removal::msi(&text("UninstallString"));
            if command.is_empty() && on("WindowsInstaller") {
                command = format!("MsiExec.exe /X{k}");
            }
            if !command.is_empty() {
                out.push(make(Entry { key: format!("{n}{k}"), name, place: text("InstallLocation"), icon: text("DisplayIcon"), command }, root, &at));
            }
        }
    }
    out
}
/// Whether an entry is still in the list.
pub fn listed(e: &Entry) -> bool {
    let list = e.key.get(..1).and_then(|n| LISTS.get(n.parse::<usize>().ok()?));
    list.is_some_and(|(root, list)| reg_text(*root, &format!("{list}\\{}", &e.key[1..]), "DisplayName").is_some())
}

/// Start whatever removes an app. `Ok(false)`: somebody has thought better of it.
/// A package is gone when this returns; everything else asks its own questions and takes its time.
pub fn uninstall(r: &Remove) -> std::result::Result<bool, String> {
    let (program, args) = match r {
        Remove::No | Remove::List => return Ok(false),
        Remove::Package(full) => {
            use windows::Management::Deployment::PackageManager;
            let gone = PackageManager::new().and_then(|m| m.RemovePackageAsync(&HSTRING::from(full))).and_then(|o| o.join());
            let error = gone.and_then(|d| Ok((d.ExtendedErrorCode()?, d.ErrorText()?))).map_err(|e| e.message())?;
            return if error.0.is_ok() { Ok(true) } else { Err(Error::from(error.0).message()) };
        }
        Remove::Steam(n) => (format!("steam://uninstall/{n}"), String::new()),
        Remove::Entry(e) => removal::split(&e.command, |p| Path::new(p).is_file()),
    };
    if crate::util::run(&program, &args, false) {
        return Ok(true);
    }
    let e = Error::from_thread();
    if e.code() == ERROR_CANCELLED.to_hresult() {
        Ok(false)
    } else {
        Err(e.message())
    }
}

const STEAM: &str = "steam://rungameid/";
fn steam_libs() -> Vec<PathBuf> {
    use smooth_core::feeds::vdf;
    let Some(root) = reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") else { return vec![] };
    let mut libs = vec![PathBuf::from(&root)];
    if let Ok(t) = std::fs::read_to_string(PathBuf::from(&root).join("steamapps/libraryfolders.vdf")) {
        libs.extend(vdf(&t, "path").into_iter().map(|p| PathBuf::from(p.replace("\\\\", "\\"))));
    }
    let mut seen = std::collections::HashSet::new();
    libs.retain(|p| seen.insert(p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()));
    libs
}
/// Installed Steam games.
pub fn steam() -> Vec<App> {
    use smooth_core::feeds::vdf;
    let mut out: Vec<App> = vec![];
    for l in steam_libs() {
        for f in std::fs::read_dir(l.join("steamapps")).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(f.path()) else { continue };
            if let (Some(id), Some(name)) = (vdf(&t, "appid").first(), vdf(&t, "name").first()) {
                let place = vdf(&t, "installdir").first().map(|d| l.join("steamapps/common").join(d).to_string_lossy().replace('/', "\\")).unwrap_or_default();
                let remove = Remove::Steam(id.to_string());
                let id = format!("{STEAM}{id}");
                if !name.starts_with("Steamworks") && !out.iter().any(|a| a.id == id) {
                    out.push(App { id, name: name.to_string(), place, remove, ..Default::default() });
                }
            }
        }
    }
    out
}

fn item(id: &str) -> Result<IShellItem> {
    unsafe {
        let direct = id.contains(":\\") || id.starts_with("\\\\") || id.starts_with("::");
        let p = if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") };
        SHCreateItemFromParsingName(&HSTRING::from(p), None)
    }
}

/// The program behind a shortcut, and the arguments it is started with.
pub(crate) fn behind(id: &str) -> (String, String) {
    let Some(i) = item(id).ok().and_then(|i| i.cast::<IShellItem2>().ok()) else { return Default::default() };
    // Windows fills in `%windir%` and the like for a shortcut, but not for a program.
    let mut args = vec![0u16; 32_768];
    unsafe { ExpandEnvironmentStringsW(&HSTRING::from(prop(&i, &PKEY_Link_Arguments)), Some(&mut args)) };
    (prop(&i, &PKEY_Link_TargetParsingPath), crate::util::text(&args))
}

/// The icon of an app id or of any file. `px` is the wanted size in pixels.
pub fn icon(id: &str, px: i32) -> Option<Pixels> {
    let files = folder_launcher(id).then(crate::desktop::file_manager).flatten();
    let id = files.as_deref().and_then(|p| p.to_str()).unwrap_or(id);
    if let Some(app) = id.strip_prefix(STEAM) {
        return steam_icon(app, px);
    }
    unsafe {
        let it = item(id).ok()?;
        if let Some(p) = id.contains('!').then(|| logo(&it, px)).flatten() {
            return Some(image::trim(p));
        }
        if let Some(p) = drawn(&it, px) {
            return Some(image::trim(p));
        }
        let f: IShellItemImageFactory = it.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p.map(image::trim)
    }
}
unsafe fn logo(it: &IShellItem, px: i32) -> Option<Pixels> {
    const LOGO: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x86D40B4D_9069_443C_819A_2A54090DCCEC), pid: 2 };
    let i: IShellItem2 = it.cast().ok()?;
    let (package, logo) = (prop(&i, &PACKAGE_PLACE), prop(&i, &LOGO));
    (!package.is_empty() && !logo.is_empty()).then(|| crate::app_logo::read(&package, &logo, px)).flatten()
}
/// Is there an icon in this program? Some only give one to their windows.
pub fn has_icon(exe: &str) -> bool {
    unsafe { ExtractIconExW(&HSTRING::from(exe), -1, None, None, 0) > 0 }
}
/// The icon straight from the file it is in. The usual way leaves every icon it has touched in a
/// list of the shell's, at 256×256 and for as long as the process lives: 48 MB for all apps here.
pub(crate) fn drawn(it: &IShellItem, px: i32) -> Option<Pixels> {
    unsafe {
        let x: IExtractIconW = it.BindToHandler(None, &BHID_SFUIObject).ok()?;
        let (mut path, mut index, mut flags) = ([0u16; 1024], 0, 0);
        x.GetIconLocation(GIL_FORSHELL, &mut path, &mut index, &mut flags).ok()?;
        let mut h = HICON::default();
        if flags & GIL_NOTFILENAME == 0 {
            SHDefExtractIconW(PCWSTR(path.as_ptr()), index, 0, Some(&mut h), None, px as u32).ok().ok()?;
        } else {
            x.Extract(PCWSTR(path.as_ptr()), index as u32, Some(&mut h), None, px as u32).ok()?;
        }
        let p = image::from_hicon(h);
        let _ = DestroyIcon(h);
        p
    }
}
/// A small preview of a file: the picture itself, a page, a video frame, or else its icon.
pub fn preview(path: &str, px: i32) -> Option<Pixels> {
    unsafe {
        let f: IShellItemImageFactory = item(path).ok()?.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_RESIZETOFIT).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p
    }
}
/// Open a file the way "Open with" does, in the program whose name has `part` in it. Newer versions of the Snipping
/// Tool take files in no other way.
fn open_with(path: &str, part: &str) -> bool {
    let part = part.to_string();
    hand(path, move |h| handler_name(h).contains(&part))
}
/// Open a file in a program that says it can: the one with this id, or at this path. False if it does not say so.
pub fn open_in(path: &str, id: &str, exe: &str) -> bool {
    let (id, exe) = (id.to_lowercase(), exe.to_lowercase());
    let at = exe.clone();
    let known = hand(path, move |h| {
        let own = || h.cast::<IObjectWithAppUserModelID>().and_then(|h| unsafe { h.GetAppID() }).map(take).unwrap_or_default().to_lowercase();
        !exe.is_empty() && handler_name(h) == exe || !id.is_empty() && own() == id
    });
    known || as_program(path, &at)
}
/// Some programs only say how they open files, and not which.
fn as_program(path: &str, exe: &str) -> bool {
    let Some(name) = Path::new(exe).file_name().filter(|n| Path::new(n).extension().is_some_and(|e| e == "exe")) else { return false };
    let class = HSTRING::from(format!(r"Applications\{}", name.to_string_lossy()));
    let (mut b, mut n) = ([0u16; 1024], 1024);
    unsafe {
        let found = AssocQueryStringW(ASSOCF_NOTRUNCATE, ASSOCSTR_EXECUTABLE, &class, w!("open"), Some(PWSTR(b.as_mut_ptr())), &mut n);
        // Another program may have the same name.
        if found.is_err() || !crate::util::text(&b).eq_ignore_ascii_case(exe) {
            return false;
        }
        let file = HSTRING::from(path);
        let mut how = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_CLASSNAME | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("open"),
            lpFile: PCWSTR(file.as_ptr()),
            lpClass: PCWSTR(class.as_ptr()),
            nShow: windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut how).is_ok()
    }
}
fn handler_name(h: &IAssocHandler) -> String {
    unsafe { h.GetName() }.map(take).unwrap_or_default().to_lowercase()
}
fn hand(path: &str, fits: impl Fn(&IAssocHandler) -> bool + Send + 'static) -> bool {
    let path = path.to_string();
    // The handlers refuse to work on a thread that shares its objects with others.
    let own = std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let done = invoke(&path, fits).is_ok();
        if done {
            // Leaving at once would take the request along.
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        CoUninitialize();
        done
    });
    own.join().unwrap_or(false)
}
fn invoke(path: &str, fits: impl Fn(&IAssocHandler) -> bool) -> Result<()> {
    unsafe {
        let ext = Path::new(path).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let all: IEnumAssocHandlers = SHAssocEnumHandlers(&HSTRING::from(ext), ASSOC_FILTER_NONE)?;
        loop {
            let (mut one, mut n) = ([None], 0);
            if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return Err(E_FAIL.into());
            }
            let Some(h) = one[0].take() else { continue };
            if fits(&h) {
                let data: IDataObject = item(path)?.BindToHandler(None, &BHID_DataObject)?;
                return h.Invoke(&data);
            }
        }
    }
}
/// Open a picture where it can be drawn on: in the Snipping Tool, or in whatever edits pictures here.
pub fn draw_on(path: &str) -> bool {
    unsafe {
        let snip = || -> Result<u32> {
            let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
            let one: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item(path)?)?;
            m.ActivateForFile(w!("Microsoft.ScreenSketch_8wekyb3d8bbwe!App"), &one, w!("open"))
        };
        // `ActivateForFile` comes second: with some versions it reports success and nothing opens.
        open_with(path, "screensketch") || snip().is_ok() || crate::util::edit(path)
    }
}
/// What a program that sends notifications calls itself; empty if nobody knows.
pub fn sender_name(id: &str) -> String {
    let key = format!(r"Software\Classes\AppUserModelId\{id}");
    let own = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| reg_text(root, &key, "DisplayName"));
    own.filter(|n| !n.is_empty() && !n.starts_with("ms-resource:") && !n.starts_with('@')).or_else(|| unsafe { item(id).ok()?.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(take) }).unwrap_or_default()
}
/// The picture a program registered for its notifications, when it is no app Windows knows.
pub fn sender_icon(id: &str) -> Option<Pixels> {
    let key = format!(r"Software\Classes\AppUserModelId\{id}");
    let path = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| reg_text(root, &key, "IconUri"))?;
    image::load(&path, 128).ok()
}
fn steam_icon(app: &str, px: i32) -> Option<Pixels> {
    let root = PathBuf::from(reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")?);
    let dir = root.join("appcache/librarycache").join(app);
    // Newer Steam keeps the square icon under a hashed name.
    let hashed = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "jpg") && p.file_stem().is_some_and(|s| s.len() == 40));
    let old = root.join(format!("appcache/librarycache/{app}_icon.jpg"));
    let file = hashed.or(old.exists().then_some(old));
    match file {
        Some(f) => image::load(&f.to_string_lossy(), px as u32).ok(),
        None => icon(&root.join("steam.exe").to_string_lossy().replace('/', "\\"), px),
    }
}

/// Resolve only ordinary interactive opens. Keep elevation, startup, uninstall and recovery independent.
pub(crate) fn file_route(id: &str) -> Option<shellite_ahead::route::Route> {
    use shellite_ahead::route::{self, Route};
    if let Some(route) = route::command(id, "") {
        return Some(route);
    }
    if route::location(id) || id.eq_ignore_ascii_case("Microsoft.Windows.ControlPanel") {
        return Some(Route::Folder(if route::location(id) { id.to_owned() } else { "shell:ControlPanelFolder".into() }));
    }
    let decoded = route::file_url(id);
    let path = Path::new(decoded.as_deref().unwrap_or(id));
    if !path.is_absolute() {
        return None;
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
        return shortcut_route(path);
    }
    (path.is_dir() || explorers_archive(path)).then(|| Route::Folder(path.to_string_lossy().into_owned()))
}

/// An archive that Windows would show in a window of Explorer. Files shows it like a folder. With another program for
/// archives it stays a file for that program.
pub(crate) fn explorers_archive(path: &Path) -> bool {
    shellite_ahead::archive::explorers(path)
}

pub(crate) fn shortcut_route(path: &Path) -> Option<shellite_ahead::route::Route> {
    use shellite_ahead::route::{self, Route};
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path.as_os_str()), STGM_READ).ok()?;
        if link.cast::<IShellLinkDataList>().ok()?.GetFlags().ok()? & SLDF_RUNAS_USER.0 as u32 != 0 {
            return None;
        }
    }
    let (target, args) = behind(&path.to_string_lossy());
    route::command(&target, &args)
        .or_else(|| (args.trim().is_empty() && (route::location(&target) || Path::new(&target).is_dir() || explorers_archive(Path::new(&target)))).then_some(Route::Folder(target)))
}

/// Only inspect classic Start shortcuts. Store app identifiers stay with their activation handler.
fn start_route(id: &str) -> Option<shellite_ahead::route::Route> {
    if id.contains(['!', ':', '\\', '/']) || folder_launcher(id) {
        return None;
    }
    let item = item(id).ok()?;
    let path = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take)? };
    let path = Path::new(&path);
    path.extension().filter(|ext| ext.eq_ignore_ascii_case("lnk"))?;
    shortcut_route(path)
}

pub fn launch(id: &str, admin: bool) -> bool {
    if !admin && crate::desktop::alone() {
        if let Some(route) = file_route(id).or_else(|| start_route(id)) {
            return crate::desktop::route(route);
        }
        if folder_launcher(id) {
            return crate::desktop::route(shellite_ahead::route::Route::Folder(crate::desktop::COMPUTER.into()));
        }
    }
    if !admin && folder_launcher(id) && crate::desktop::folder(crate::desktop::COMPUTER) {
        return true;
    }
    if id.starts_with("steam:") {
        return crate::util::open(id);
    }
    let direct = Path::new(id).is_absolute();
    if admin && !direct {
        // Only a real program can be started as administrator.
        let (target, args) = behind(id);
        if !target.is_empty() {
            return crate::util::run(&target, &args, true);
        }
        return crate::util::run(&format!("shell:AppsFolder\\{id}"), "", true);
    }
    crate::util::run(&if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") }, "", admin)
}

/// Resolve the imported pin at use time. Never rewrite Windows shortcuts.
pub fn folder_launcher(id: &str) -> bool {
    static WINDOWS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    smooth_core::tasks::folder_pin(id, WINDOWS.get_or_init(|| std::env::var("SystemRoot").unwrap_or_default()))
}

/// Only group our installed file manager with the imported pin. No disk lookup per window.
pub fn folder_window(exe: &str) -> bool {
    static FILES: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let files = FILES.get_or_init(|| std::env::current_exe().ok().map(|p| p.with_file_name("shellite-files.exe")));
    files.as_ref().and_then(|p| p.to_str()).is_some_and(|p| exe.eq_ignore_ascii_case(p))
}

/// What is pinned to the Windows taskbar, in its order.
pub fn taskbar_pins() -> Vec<Shortcut> {
    let blob = reg_bytes(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband", "Favorites").unwrap_or_default();
    let mut out: Vec<Shortcut> = vec![];
    let mut at = 0;
    // Records of: one byte, a length, an item id list. 0xFF ends them.
    while at + 5 <= blob.len() && blob[at] != 0xFF {
        let n = u32::from_le_bytes(blob[at + 1..at + 5].try_into().unwrap()) as usize;
        let Some(list) = blob.get(at + 5..at + 5 + n) else { break };
        if let Some(p) = pin(list) {
            if !out.iter().any(|o| o.id == p.id) {
                out.push(p);
            }
        }
        at += 5 + n;
    }
    out
}
fn pin(list: &[u8]) -> Option<Shortcut> {
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    // Check the chain of lengths before letting the shell walk it.
    let mut at = 0;
    loop {
        let n = u16::from_le_bytes(list.get(at..at + 2)?.try_into().ok()?) as usize;
        if n == 0 {
            break;
        }
        if n < 2 {
            return None;
        }
        at += n;
    }
    unsafe {
        let i: IShellItem2 = SHCreateItemFromIDList(list.as_ptr() as *const ITEMIDLIST).ok()?;
        let target = prop(&i, &PKEY_Link_TargetParsingPath);
        let mut id = prop(&i, &PKEY_AppUserModel_ID);
        if id.is_empty() {
            id = target.clone();
        }
        let file = i.GetDisplayName(SIGDN_FILESYSPATH).map(take).unwrap_or_default();
        if id.is_empty() {
            id = file.clone();
        }
        let args = prop(&i, &PKEY_Link_Arguments);
        let plain = args.is_empty();
        if !plain && !file.is_empty() && shellite_ahead::route::command(&target, "").is_some() {
            id = file.clone();
        }
        (!id.is_empty()).then_some(Shortcut { id, program: if plain { target } else { String::new() }, file })
    }
}

/// Recently used documents, newest first: name and full path.
pub fn recent(max: usize) -> Vec<(String, String)> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let dir = PathBuf::from(dir).join(r"Microsoft\Windows\Recent");
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "lnk"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    let mut out: Vec<(String, String)> = vec![];
    for (_, p) in v.into_iter().take(max * 4) {
        if let Some(t) = link_target(&p.to_string_lossy()) {
            let path = Path::new(&t);
            // Do not wake a sleeping network share just to list it.
            if !t.starts_with("\\\\") && path.is_file() && !out.iter().any(|o| o.1 == t) {
                out.push((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), t));
            }
        }
        if out.len() == max {
            break;
        }
    }
    out
}
fn link_target(lnk: &str) -> Option<String> {
    unsafe {
        let i: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(lnk), None).ok()?;
        Some(prop(&i, &PKEY_Link_TargetParsingPath)).filter(|t| !t.is_empty())
    }
}

/// Put a shortcut to a program in a folder.
pub fn write_link(at: &Path, exe: &str, args: &str, about: &str) -> Result<()> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe))?;
        l.SetArguments(&HSTRING::from(args))?;
        l.SetDescription(&HSTRING::from(about))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

pub(crate) enum Source {
    Dir(HANDLE),
    Reg(HKEY, HANDLE, REG_NOTIFY_FILTER),
}
impl Source {
    fn dir(path: &Path, subtree: bool) -> Option<Source> {
        Self::watch(path, subtree, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME)
    }
    pub(crate) fn watch(path: &Path, subtree: bool, changes: windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE) -> Option<Source> {
        let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(path.as_os_str()), subtree, changes) }.ok()?;
        (!h.is_invalid()).then_some(Source::Dir(h))
    }
    pub(crate) fn reg(root: HKEY, path: &str, changes: REG_NOTIFY_FILTER) -> Option<Source> {
        unsafe {
            let mut key = HKEY::default();
            RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_NOTIFY, &mut key).ok().ok()?;
            let Ok(event) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(key);
                return None;
            };
            let s = Source::Reg(key, event, changes);
            s.arm().then_some(s)
        }
    }
    pub(crate) fn handle(&self) -> HANDLE {
        match *self {
            Source::Dir(h) | Source::Reg(_, h, _) => h,
        }
    }
    pub(crate) fn arm(&self) -> bool {
        unsafe {
            match *self {
                Source::Dir(h) => FindNextChangeNotification(h).is_ok(),
                Source::Reg(key, event, changes) => RegNotifyChangeKeyValue(key, false, changes, Some(event), true).is_ok(),
            }
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            match *self {
                Source::Dir(h) => {
                    let _ = FindCloseChangeNotification(h);
                }
                Source::Reg(key, event, _) => {
                    // Cancel any pending notification on the key before closing its event handle.
                    let _ = RegCloseKey(key);
                    let _ = CloseHandle(event);
                }
            }
        }
    }
}

pub(crate) fn known_dir(id: &GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(take).filter(|p| !p.is_empty()).map(PathBuf::from) }
}
fn steam_dirs() -> Vec<PathBuf> {
    steam_libs().into_iter().map(|l| l.join("steamapps")).filter(|d| d.is_dir()).take(8).collect()
}

fn wait_loop(mut sources: Vec<Source>, stop: Option<HANDLE>, post: Post<()>) {
    while !sources.is_empty() {
        let mut handles: Vec<HANDLE> = sources.iter().map(Source::handle).collect();
        if let Some(s) = stop {
            handles.push(s);
        }
        let r = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        let i = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if i >= sources.len() {
            break;
        }
        if !sources[i].arm() {
            sources.remove(i);
        }
        post(());
    }
}

/// Reports whenever apps are installed or removed; sleeps in between.
pub fn watch(post: Post<()>) {
    crate::util::thread("apps-watch", move || {
        let mut sources = vec![];
        for id in [&FOLDERID_StartMenu, &FOLDERID_CommonStartMenu] {
            if let Some(dir) = known_dir(id) {
                sources.extend(Source::dir(&dir, true));
            }
        }
        for dir in steam_dirs() {
            sources.extend(Source::dir(&dir, false));
        }
        const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
        for (root, path) in [(HKEY_CURRENT_USER, PACKAGES)].into_iter().chain(LISTS) {
            sources.extend(Source::reg(root, path, REG_NOTIFY_CHANGE_NAME));
        }
        wait_loop(sources, None, post);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_shortcut_with_arguments_does_not_own_the_program() {
        let a = |n: &str, t: &str| App { id: n.into(), name: n.into(), target: t.into(), ..Default::default() };
        let cmd = format!("{}\\system32\\cmd.exe", std::env::var("SystemRoot").unwrap());
        let v = own_targets(vec![(a("Build prompt", &cmd), true), (a("Mail", r"C:\B\brave.exe"), true), (a("Brave", r"C:\B\brave.exe"), false), (a("Discord", r"C:\D\Update.exe"), true)]);
        assert_eq!(v.iter().map(|a| a.target.is_empty()).collect::<Vec<_>>(), [true, true, false, false]);
    }
    #[test]
    fn programs_with_and_without_an_icon() {
        assert!(has_icon(&format!("{}\\explorer.exe", std::env::var("SystemRoot").unwrap())));
        assert!(!has_icon(&std::env::current_exe().unwrap().to_string_lossy()), "tests are built without one");
    }
    #[test]
    fn dir_watcher_hears_added_and_removed_shortcuts() {
        use std::sync::mpsc::channel;
        use std::time::Duration;
        use windows::Win32::System::Threading::SetEvent;
        let dir = std::env::temp_dir().join(format!("smooth-apps-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stop = unsafe { CreateEventW(None, true, false, None) }.unwrap();
        let stop_raw = stop.0 as isize;
        let (tx, rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let watch_dir = dir.clone();
        let handle = std::thread::spawn(move || {
            let src = Source::dir(&watch_dir, true).unwrap();
            let _ = ready_tx.send(());
            wait_loop(
                vec![src],
                Some(HANDLE(stop_raw as _)),
                std::sync::Arc::new(move |()| {
                    let _ = tx.send(());
                }),
            );
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let file = dir.join("demo.lnk");
        std::fs::write(&file, b"x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "adding a shortcut notifies");
        while rx.try_recv().is_ok() {}
        std::fs::remove_file(&file).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "removing a shortcut notifies");
        unsafe {
            let _ = SetEvent(stop);
        }
        handle.join().unwrap();
        unsafe {
            let _ = CloseHandle(stop);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn interactive_routes_do_not_execute_shortcuts() {
        use shellite_ahead::route::Route;
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let windows = std::env::var("SystemRoot").unwrap();
        let at = std::env::temp_dir().join(format!("smooth-select-{}.lnk", std::process::id()));
        write_link(&at, &format!(r"{windows}\explorer.exe"), r#"/select,"%SystemRoot%\a,b c.txt""#, "").unwrap();
        let route = file_route(&at.to_string_lossy());
        let _ = std::fs::remove_file(&at);
        assert_eq!(route, Some(Route::Select(format!(r"{windows}\a,b c.txt"))));
        assert_eq!(file_route(&windows), Some(Route::Folder(windows)));
        assert_eq!(file_route("control.exe"), Some(Route::Folder("shell:ControlPanelFolder".into())));
        assert_eq!(file_route(r"shell:AppsFolder\Vendor!App"), None);
        assert_eq!(file_route("ms-settings:display"), None);
        assert_eq!(start_route("Vendor.Package!App"), None);
        assert_eq!(start_route("Microsoft.Windows.Explorer"), None);
    }

    #[test]
    fn a_shortcut_keeps_its_arguments() {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let windows = std::env::var("SystemRoot").unwrap();
        let at = std::env::temp_dir().join(format!("smooth-arguments-{}.lnk", std::process::id()));
        write_link(&at, &format!(r"{windows}\System32\cmd.exe"), r#"/k dir "%SystemRoot%\Fonts""#, "").unwrap();
        let (target, args) = behind(&at.to_string_lossy());
        let _ = std::fs::remove_file(&at);
        assert_eq!(target.to_lowercase(), format!(r"{windows}\System32\cmd.exe").to_lowercase());
        assert_eq!(args, format!(r#"/k dir "{windows}\Fonts""#));
    }

    /// The programs are copies of one that writes its name next to them, and the registry is a file that only this process has.
    #[test]
    fn a_document_opens_in_the_program_it_is_from() {
        use windows::Win32::System::Registry::*;
        if !crate::away::away("a_document_opens_in_the_program_it_is_from") {
            return;
        }
        let dir = crate::util::long_temp().join(format!("shellite-own-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let mut hive = HKEY::default();
        unsafe {
            RegLoadAppKeyW(&HSTRING::from(at("hive")), &mut hive, (KEY_READ | KEY_WRITE).0, 0, None).ok().unwrap();
            RegOverridePredefKey(HKEY_CLASSES_ROOT, Some(hive)).ok().unwrap();
        }
        let put = |key: &str, name: &str, v: &str| unsafe {
            let mut k = HKEY::default();
            RegCreateKeyW(hive, &HSTRING::from(key), &mut k).ok().unwrap();
            let v: Vec<u8> = v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            RegSetValueExW(k, &HSTRING::from(name), None, REG_SZ, Some(&v)).ok().unwrap();
            RegCloseKey(k).ok().unwrap();
        };
        for (class, name) in [("Test.Usual", "usual"), ("Test.Other", "other"), (r"Applications\quiet.exe", "quiet"), ("Test.Unlisted", "unlisted")] {
            let exe = at(&format!("{name}.exe"));
            std::fs::copy(r"C:\Windows\System32\cmd.exe", &exe).unwrap();
            put(&format!(r"{class}\shell\open\command"), "", &format!("\"{exe}\" /c echo \"%1\">\"{}\"", at(&format!("{name}.txt"))));
        }
        put(".shellitetest", "", "Test.Usual");
        put(r".shellitetest\OpenWithProgids", "Test.Other", "");
        let doc = at("a letter.shellitetest");
        std::fs::write(&doc, "").unwrap();
        for name in ["other", "quiet", "usual"] {
            assert!(open_in(&doc, "", &at(&format!("{}.exe", name.to_uppercase()))), "{name}");
            let since = std::time::Instant::now();
            while std::fs::read_to_string(at(&format!("{name}.txt"))).unwrap_or_default().trim() != format!("\"{doc}\"") {
                assert!(since.elapsed() < std::time::Duration::from_secs(10), "{name} did not get it");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let others = ["other", "quiet", "usual"].iter().filter(|n| Path::new(&at(&format!("{n}.txt"))).exists()).count();
            assert_eq!(others, 1, "only {name}");
            std::fs::remove_file(at(&format!("{name}.txt"))).unwrap();
        }
        // One that never said it can, one of the same name elsewhere, and none.
        assert!(!open_in(&doc, "", &at("unlisted.exe")) && !open_in(&doc, "", r"C:\elsewhere\quiet.exe") && !open_in(&doc, "", ""));
        unsafe {
            RegOverridePredefKey(HKEY_CLASSES_ROOT, None).ok().unwrap();
            RegCloseKey(hive).ok().unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
