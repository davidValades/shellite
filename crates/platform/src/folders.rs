//! Folders that other programs open, without Explorer.
//!
//! They have three ways. Most ask Windows to open the folder: `take_over` answers that for as long as the user is signed in.
//! "Show in folder" looks for a window that shows the folder and opens one if there is none: the file manager makes itself
//! known for that. Some start `explorer.exe` themselves: `Guests` closes the window that comes of it, and ours opens instead.
//!
//! How to catch those windows is learned from WinRust (<https://github.com/HuhDept/WinRust>, MIT or Apache-2.0).
use crate::util::{self, hwnd, id, text};
use smooth_core::session::{self, Guest, Shown};
use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Wdk::System::Registry::{NtQueryKey, KEY_INFORMATION_CLASS};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const KINDS: [&str; 3] = ["Directory", "Drive", "Folder"];
/// Archives that Windows shows like folders, and searches. Taken only while they lead to Explorer: whoever chose another
/// program for `.7z` has another name here, and one that put itself behind these names stays there.
const LIKE_FOLDERS: [&str; 5] = ["CompressedFolder", "ArchiveFolder", "CABFolder", "search-ms", "search"];

/// A tiny per-user snapshot for the independent file manager. No TOML parser or idle polling there.
/// See files/plugins/rust-explorer/src/ownstyle.rs.
/// `language`: the code of the one chosen in the settings, empty while it is that of Windows.
/// `look`: see `Palette::folders`; none while the colours are not known yet.
/// `icons`: "off" or the style and the enter and return times in milliseconds.
pub fn share_look(face: &str, language: &str, look: Option<&str>, icons: &str) {
    let tell = |name: &str, text: &str| {
        let path = util::data_dir().join(name);
        !std::fs::read_to_string(&path).is_ok_and(|s| s == text) && smooth_core::store::write_atomic(&path, text.as_bytes()).is_ok()
    };
    // All of them, not only the first one that is new.
    if !(tell("folder-font.txt", face) | tell("folder-language.txt", language) | look.is_some_and(|l| tell("folder-look.txt", l)) | tell("folder-icons.txt", icons)) {
        return;
    }
    unsafe {
        let msg = RegisterWindowMessageW(w!("ShelliteFolderFontChanged"));
        if msg != 0 {
            let _ = PostMessageW(Some(HWND_BROADCAST), msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// What `share_look` last wrote down, for a start that shows nothing but a question.
pub fn dress_as_before() {
    let read = |name: &str| std::fs::read_to_string(util::data_dir().join(name)).unwrap_or_default();
    let face = read("folder-font.txt");
    crate::desk_menu::dress(if face.is_empty() { "Segoe UI" } else { &face }, Some(&read("folder-look.txt")));
}

fn verb(kind: &str) -> String {
    format!(r"Software\Classes\{kind}\shell")
}
fn make(root: HKEY, path: &str, how: REG_OPEN_CREATE_OPTIONS) -> bool {
    unsafe {
        let mut k = HKEY::default();
        let r = RegCreateKeyExW(root, &HSTRING::from(path), None, None, how, KEY_WRITE, None, &mut k, None);
        r.is_ok() && RegCloseKey(k).is_ok()
    }
}
fn changed() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
/// Open folders with this program. The entries are gone by themselves when the user signs out, whatever happens to us, and
/// those of another file manager stay as they are. Returns for how many kinds of folders it is so.
pub fn take_over(exe: &Path) -> usize {
    let n = take_in(HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, &exe.to_string_lossy());
    changed();
    n
}
fn take_in(user: HKEY, machine: HKEY, exe: &str) -> usize {
    let mut n = 0;
    for kind in KINDS.into_iter().chain(LIKE_FOLDERS) {
        let shell = verb(kind);
        let command = format!(r"{shell}\open\command");
        if util::reg_keys(user, &shell).iter().any(|k| k.eq_ignore_ascii_case("open")) {
            if !util::reg_text(user, &command, "").is_some_and(|c| session::same_program(&c, exe)) {
                continue;
            }
        } else if KINDS.contains(&kind) {
            if !make(user, &shell, REG_OPTION_NON_VOLATILE) || !make(user, &command, REG_OPTION_VOLATILE) {
                continue;
            }
        } else if !util::reg_text(machine, &command, "").is_some_and(|c| explorers(&c)) || !make(user, &command, REG_OPTION_VOLATILE) {
            // Of these not even an empty key stays behind after the user signs out.
            continue;
        }
        // While there is a `DelegateExecute`, also the one for all users, Windows does not look at the command.
        let set = |name, value: &str| util::reg_set_text(user, &command, name, value).is_ok();
        n += usize::from(set("", &format!("\"{exe}\" \"%1\"")) && set("DelegateExecute", ""));
    }
    n
}
/// `%SystemRoot%\Explorer.exe /idlist,%I,%L`, whatever comes after the program.
fn explorers(command: &str) -> bool {
    shellite_ahead::route::command(&session::split(command).0, "").is_some()
}
/// As it was.
pub fn give_back(exe: &Path) {
    give_in(HKEY_CURRENT_USER, &exe.to_string_lossy());
    changed();
}
fn give_in(user: HKEY, exe: &str) {
    for kind in KINDS.into_iter().chain(LIKE_FOLDERS) {
        let open = format!(r"{}\open", verb(kind));
        if util::reg_text(user, &format!(r"{open}\command"), "").is_some_and(|c| session::same_program(&c, exe)) {
            util::reg_delete_tree(user, &open);
            // Nobody can make a key that stays below one that goes when the user signs out, so those above must not be left.
            if LIKE_FOLDERS.contains(&kind) && drop_passing(user, &verb(kind)) {
                drop_passing(user, &format!(r"Software\Classes\{kind}"));
            }
        }
    }
}
/// Removes a key that would be gone after signing out and has nothing in it. Says whether it did.
fn drop_passing(user: HKEY, path: &str) -> bool {
    /// `KeyFlagsInformation`, and what it tells: three numbers, of which the second has a bit for `REG_OPTION_VOLATILE`.
    const FLAGS: KEY_INFORMATION_CLASS = KEY_INFORMATION_CLASS(5);
    unsafe {
        let path = HSTRING::from(path);
        let mut k = HKEY::default();
        if RegOpenKeyExW(user, &path, None, KEY_READ, &mut k).is_err() {
            return false;
        }
        let (mut keys, mut values, mut flags, mut n) = (0, 0, [0u32; 3], 0);
        let empty = RegQueryInfoKeyW(k, None, None, None, Some(&mut keys), None, None, Some(&mut values), None, None, None, None).is_ok() && keys + values == 0;
        let passing = NtQueryKey(HANDLE(k.0), FLAGS, Some(flags.as_mut_ptr() as _), size_of_val(&flags) as u32, &mut n).is_ok() && flags[1] & 1 != 0;
        let _ = RegCloseKey(k);
        empty && passing && RegDeleteKeyW(user, &path).is_ok()
    }
}

/// Our file manager can make its next window before it is asked for one. It does so for as long as somebody has begun with it.
const AHEAD: PCWSTR = w!("ShelliteFilesAhead");
/// Held for as long as the next window is wanted. If the one that waits is ended from outside, the next folder that opens sees
/// this and begins again. The same name is in `files/plugins/rust-explorer/src/ahead.rs`.
pub struct Begun(HANDLE);
impl Begun {
    pub fn new() -> Option<Begun> {
        unsafe { CreateEventW(None, true, false, w!("Local\\ShelliteFilesBegun")) }.ok().map(Begun)
    }
}
impl Drop for Begun {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
pub fn ahead(exe: &Path) {
    util::run(&exe.to_string_lossy(), "--ahead", false);
}
/// There is another file manager in its place: the window that waits is still the old one, and nobody has seen it yet.
pub fn renew_ahead(exe: &Path) {
    let Ok(h) = (unsafe { FindWindowW(AHEAD, None) }) else { return };
    crate::wins::end(crate::wins::pid(h));
    ahead(exe);
}
pub fn no_more_ahead() {
    if let Ok(h) = unsafe { FindWindowW(AHEAD, None) } {
        unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.ok();
    }
}

/// The timer of the desktop that follows the windows of Explorer.
pub const TIMER: usize = 3;
static OWNER: AtomicIsize = AtomicIsize::new(0);
thread_local! {
    static GUESTS: RefCell<Vec<(isize, Instant, Option<shellite_ahead::namespace::Transfer>)>> = const { RefCell::new(vec![]) };
    /// Shown again, which is no reason to look at them once more.
    static KEPT: RefCell<Vec<isize>> = const { RefCell::new(vec![]) };
}

fn is_explorers(h: HWND) -> bool {
    let mut c = [0u16; 32];
    unsafe { GetClassNameW(h, &mut c) };
    text(&c) == "CabinetWClass"
}
unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, what: i32, child: i32, _: u32, _: u32) {
    if what != OBJID_WINDOW.0 || child != 0 || !is_explorers(h) {
        return;
    }
    let known = KEPT.with_borrow_mut(|k| {
        k.retain(|w| unsafe { IsWindow(Some(hwnd(*w))) }.as_bool());
        k.contains(&id(h))
    });
    if known {
        return;
    }
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
        GUESTS.with_borrow_mut(|g| {
            if !g.iter().any(|(w, ..)| *w == id(h)) {
                g.push((id(h), Instant::now(), None));
            }
        });
        SetTimer(Some(hwnd(OWNER.load(SeqCst))), TIMER, 50, None);
    }
}
/// Look out for windows of Explorer. The thread must go on handling messages, and `owner` hands on its `TIMER` to `follow`.
pub fn watch(owner: HWND) {
    OWNER.store(id(owner), SeqCst);
    unsafe { SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS) };
}

/// What that window shows so far.
fn look(h: isize) -> Option<Shown> {
    unsafe {
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        for i in 0..all.Count().ok()? {
            let Some(b) = all.Item(&VARIANT::from(i)).ok().and_then(|d| d.cast::<IWebBrowser2>().ok()) else { continue };
            if b.HWND().ok().map(|w| w.0) != Some(h) {
                continue;
            }
            let view: IShellFolderViewDual = b.Document().ok()?.cast().ok()?;
            let folder = view.Folder().ok()?.cast::<Folder2>().ok()?.Self_().ok()?.Path().ok()?.to_string();
            if crate::apps::explorers_archive(Path::new(&folder)) {
                // What is chosen in it is no file that could be shown.
                return Some(Shown { real: true, folder, chosen: None });
            }
            let chosen = view.SelectedItems().ok().and_then(|s| s.Item(&VARIANT::from(0)).ok()?.Path().ok()).map(|p| p.to_string());
            return Some(Shown { real: Path::new(&folder).is_dir(), folder, chosen });
        }
    }
    None
}
/// One turn of the timer. `false` when there is nothing left to follow.
pub fn follow() -> bool {
    let mut left = vec![];
    for (h, since, transfer) in GUESTS.take() {
        if !unsafe { IsWindow(Some(hwnd(h))) }.as_bool() {
            continue;
        }
        let shown = transfer.is_none().then(|| look(h)).flatten();
        let decision = session::guest(shown.as_ref(), since.elapsed().as_millis() as u64);
        let transfer = transfer.or_else(|| {
            let item = shown.as_ref()?;
            if !matches!(decision, Guest::Keep) || item.real || !shellite_ahead::namespace::address(&item.folder) {
                return None;
            }
            shellite_ahead::namespace::Transfer::start(&crate::desktop::file_manager()?, &item.folder, item.chosen.as_deref())
        });
        let ours = if let Some(mut pending) = transfer {
            let Some(ready) = pending.ready() else {
                left.push((h, since, Some(pending)));
                continue;
            };
            ready
        } else {
            match decision {
                Guest::Wait => {
                    left.push((h, since, None));
                    continue;
                }
                Guest::Folder(f) => crate::desktop::folder(&f),
                Guest::Reveal(f) => crate::desktop::select(&f),
                Guest::Keep => false,
            }
        };
        if ours {
            end(h);
        } else {
            KEPT.with_borrow_mut(|k| k.push(h));
            unsafe {
                let _ = ShowWindow(hwnd(h), SW_SHOW);
            }
        }
    }
    GUESTS.with_borrow_mut(|g| {
        g.extend(left);
        !g.is_empty()
    })
}

/// Close it, and the Explorer that was started just for it: it would stay for nothing.
fn end(h: isize) {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd(h), Some(&mut pid));
        let _ = PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    util::thread("guest", move || {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(50));
            if !unsafe { IsWindow(Some(hwnd(h))) }.as_bool() {
                // It may be about to show another one.
                std::thread::sleep(Duration::from_millis(500));
                return end_host(pid);
            }
        }
    });
}
unsafe extern "system" fn busy(h: HWND, l: LPARAM) -> BOOL {
    unsafe {
        let (pid, found) = &mut *(l.0 as *mut (u32, bool));
        let mut p = 0;
        GetWindowThreadProcessId(h, Some(&mut p));
        // A copy under way has a window, too.
        *found |= p == *pid && (IsWindowVisible(h).as_bool() || is_explorers(h));
        BOOL::from(!*found)
    }
}
fn end_host(pid: u32) {
    unsafe {
        let mut shell = 0;
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
        // Never the one that is the shell, should there be one after all.
        if !crate::desktop::alone() || pid == shell {
            return;
        }
        let Ok(p) = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return };
        let explorer = format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap_or_default());
        let mut state = (pid, false);
        let _ = EnumWindows(Some(busy), LPARAM(&mut state as *mut _ as isize));
        if !state.1 && util::process_path(pid).is_some_and(|p| p.eq_ignore_ascii_case(&explorer)) {
            let _ = TerminateProcess(p, 0);
        }
        let _ = CloseHandle(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `cargo test -p smooth-platform guests -- --ignored --nocapture`: what is read from the folders open in Explorer now.
    #[test]
    #[ignore]
    fn guests() {
        unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
            if is_explorers(h) {
                unsafe { (*(l.0 as *mut Vec<isize>)).push(id(h)) };
            }
            true.into()
        }
        let mut v: Vec<isize> = vec![];
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = EnumWindows(Some(add), LPARAM(&mut v as *mut _ as isize));
        }
        for h in v {
            let s = look(h);
            println!("{h:x}: {s:?} -> {:?}", session::guest(s.as_ref(), 1500));
        }
    }

    /// A registry in a file of its own. That of the user is never opened.
    fn hive(name: &str) -> (HKEY, std::path::PathBuf) {
        let file = std::env::temp_dir().join(format!("shellite-{name}-{}.hiv", std::process::id()));
        let mut k = HKEY::default();
        unsafe { RegLoadAppKeyW(&HSTRING::from(file.as_os_str()), &mut k, KEY_ALL_ACCESS.0, REG_PROCESS_APPKEY, None) }.ok().unwrap();
        (k, file)
    }
    #[test]
    fn archives_and_searches_are_taken_only_from_explorer() {
        let ((user, a), (machine, b)) = (hive("user"), hive("machine"));
        let command = |kind: &str| format!(r"{}\open\command", verb(kind));
        for (kind, line) in [
            ("CompressedFolder", r"%SystemRoot%\Explorer.exe /idlist,%I,%L"),
            ("ArchiveFolder", r"%SystemRoot%\Explorer.exe /idlist,%I,%L"),
            ("CABFolder", r#""C:\Program Files\Cabs\cabs.exe" "%1""#),
            ("search-ms", r"%SystemRoot%\Explorer.exe /separate,/idlist,%I,%L"),
            ("search", r"%SystemRoot%\Explorer.exe /separate,/idlist,%I,%L"),
        ] {
            util::reg_set_text(machine, &command(kind), "", line).unwrap();
        }
        // Somebody has another program for searches, for this user only.
        let other = r#""C:\Everything\everything.exe" "%1""#;
        util::reg_set_text(user, &command("search"), "", other).unwrap();
        // And what was there before us, or came while we were, is not ours to remove.
        let class = |kind: &str| format!(r"Software\Classes\{kind}");
        assert!(make(user, &class("ArchiveFolder"), REG_OPTION_NON_VOLATILE));
        let exe = r"C:\Program Files\Shellite\shellite-files.exe";
        let ours = |kind: &str| util::reg_text(user, &command(kind), "").is_some_and(|c| session::same_program(&c, exe));
        for _ in 0..2 {
            assert_eq!(take_in(user, machine, exe), KINDS.len() + 3);
            for kind in ["Directory", "CompressedFolder", "ArchiveFolder", "search-ms"] {
                assert!(ours(kind), "{kind}");
                assert_eq!(util::reg_text(user, &command(kind), "DelegateExecute").as_deref(), Some(""), "{kind}");
            }
        }
        assert_eq!(util::reg_text(user, &command("CABFolder"), ""), None);
        let (lasting, there) = (format!(r"{}\other", verb("CompressedFolder")), |path: &str| unsafe {
            let mut k = HKEY::default();
            RegOpenKeyExW(user, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() && RegCloseKey(k).is_ok()
        });
        assert!(!make(user, &lasting, REG_OPTION_NON_VOLATILE), "nothing that stays fits below what goes");
        util::reg_set_text(user, &class("search-ms"), "Theirs", "1").unwrap();
        give_in(user, exe);
        assert!(!there(&class("CompressedFolder")));
        assert!(make(user, &lasting, REG_OPTION_NON_VOLATILE));
        assert!(there(&class("ArchiveFolder")) && !there(&verb("ArchiveFolder")));
        assert_eq!(util::reg_text(user, &class("search-ms"), "Theirs").as_deref(), Some("1"));
        assert!(!there(&verb("search-ms")));
        for kind in KINDS.into_iter().chain(LIKE_FOLDERS).filter(|k| *k != "search") {
            assert_eq!(util::reg_text(user, &command(kind), ""), None, "{kind}");
        }
        assert_eq!(util::reg_text(user, &command("search"), "").as_deref(), Some(other));
        for (k, file) in [(user, a), (machine, b)] {
            let _ = unsafe { RegCloseKey(k) };
            for end in ["", ".LOG1", ".LOG2"] {
                let _ = std::fs::remove_file(format!("{}{end}", file.display()));
            }
        }
    }
}
