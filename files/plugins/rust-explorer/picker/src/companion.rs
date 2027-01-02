//! Answers the dialogs with which other programs ask for a file. `shellite-files.exe --picker`, started and ended by Shellite.
//!
//! Nothing is put into those programs and nothing is registered. Windows tells every program that wants to know when a window
//! opens (<https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook>). If it is a standard Open or Save
//! As dialog with everything where it belongs, it is hidden, ours is shown, the answer is written into the hidden one and its own
//! button is pressed. So the program gets what it expects from the dialog it opened, and may still refuse it.
//!
//! Every other dialog stays as it is: for choosing a folder, with something added to it, of a program that runs as
//! administrator or in a sandbox, or in a place without a path.
use crate::{Ask, Choice, names, several::Several};
use std::{io::{Read, Write}, os::windows::{ffi::OsStrExt, process::CommandExt}, path::{Path, PathBuf}, process::{ChildStdin, Command, Stdio}, ptr::{null, null_mut}, sync::{Arc, Condvar, Mutex, mpsc}, time::{Duration, Instant}};
use windows_sys::{Win32::{
    Foundation::*, Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow}, Security::*, System::{LibraryLoader::{LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW}, Threading::*},
    UI::{Accessibility::*, Controls::{EM_REPLACESEL, EM_SETSEL}, Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
}, core::{BOOL, PCWSTR, w}};

/// The command line that starts this.
pub const FLAG: &str = "--picker";
const RECOVER: &str = "--recover";
/// On the owner of a dialog of Windows that somebody asked for in place of ours.
pub(crate) const OURS: PCWSTR = w!("Shellite.DirectPicker");
/// On a dialog that is hidden; it is gone together with its window, so it never says something about another one.
const MARK: PCWSTR = w!("Shellite.HiddenOpen");
const CHECK: u32 = WM_APP + 3;
/// On a dialog that is still being made and cannot be seen when Windows shows it.
const VEILED: PCWSTR = w!("Shellite.VeiledOpen");
const VEIL: u32 = WM_APP + 5;
const PREPARE: u32 = WM_APP + 6;
const DISCARD: u32 = WM_APP + 7;
const LOAD: u32 = WM_APP + 8;
pub(super) const CHECK_ORDER: u32 = WM_APP + 9;
/// How long a dialog that is on screen may stay clear while it is not certain whose it is, and one that never comes.
const VEIL_LIMIT: Duration = Duration::from_millis(200);
const VEIL_FORGET: Duration = Duration::from_secs(3);
/// How long the second process waits for programs that hang, once all their dialogs can be seen.
const RECOVER_LIMIT: Duration = Duration::from_secs(2);
/// How long a program may take to hide its dialog.
const HIDE_LIMIT: Duration = Duration::from_millis(1200);
const RESTORE_EVENT_TIMEOUT: Duration = Duration::from_secs(2);
// The numbers of the box for the name and of the one for the kinds of files.
const NAME: i32 = 0x47c;
const TYPES: i32 = 0x470;

unsafe fn class(h: HWND, expected: &str) -> bool {
    let mut buf = [0; 64];
    let n = GetClassNameW(h, buf.as_mut_ptr(), 64);
    buf[..n as usize].iter().copied().eq(expected.encode_utf16())
}

/// A program that hangs must never hold this up.
unsafe fn message(h: HWND, msg: u32, wp: usize, lp: isize) -> Option<usize> {
    let mut value = 0;
    (SendMessageTimeoutW(h, msg, wp, lp, SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT, 80, &mut value) != 0).then_some(value)
}

unsafe fn label(h: HWND) -> Option<String> {
    let mut buf = vec![0u16; 32768];
    let cached = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as _) as usize;
    let n = if cached > 0 { cached } else { message(h, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as _)? };
    if n >= buf.len() - 1 { return None; }
    String::from_utf16(&buf[..n]).ok()
}

/// What Windows writes on that button in its own language. Programs that speak another one bring their own.
fn windows_button(id: u32) -> String {
    unsafe {
        let dll = LoadLibraryExW(w!("comdlg32.dll"), null_mut(), LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_SEARCH_SYSTEM32);
        if dll.is_null() { return String::new(); }
        let mut b = [0u16; 64];
        let n = LoadStringW(dll, id, b.as_mut_ptr(), 64).max(0) as usize;
        FreeLibrary(dll);
        String::from_utf16_lossy(&b[..n])
    }
}
fn windows_open() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| windows_button(370))
}
fn windows_save() -> &'static str {
    static TEXT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TEXT.get_or_init(|| windows_button(369))
}
fn plain(s: &str) -> String { s.replace('&', "").trim().to_string() }
fn save_button(label: &str) -> bool {
    let label = plain(label);
    !label.is_empty() && (label == plain(windows_save())
        || matches!(&*label, "Save" | "Сохранить" | "Speichern" | "Enregistrer" | "Guardar" | "Salvar" | "Salva" | "Kaydet" | "Uložit" | "Zapisz" | "Зберегти" | "Mentés" | "Lưu" | "保存" | "保存(S)" | "儲存" | "儲存(S)" | "저장" | "저장(S)"))
}
fn accepts_name(save: bool, name: &str) -> bool {
    name.is_empty() || (save && crate::save::valid_name(name))
}
fn open_button(label: &str) -> bool {
    let label = plain(label);
    !label.is_empty() && (label == plain(windows_open())
        || matches!(&*label, "Open" | "Открыть" | "Öffnen" | "Ouvrir" | "Abrir" | "Apri" | "Aç" | "Otevřít" | "Otwórz" | "Відкрити" | "Megnyitás" | "Mở" | "開く" | "開く(O)" | "打开" | "打开(O)" | "開啟" | "開啟(O)" | "열기" | "열기(O)"))
}

/// The folder behind "Address: Downloads" or "Dirección: C:\Fotos": what stands before the colon does not matter.
fn directory(address: &str) -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    let p = address.split_once(": ").map_or(address, |(_, s)| s).trim();
    if p.as_bytes().get(1) == Some(&b':') {
        return Path::new(p).is_absolute().then(|| PathBuf::from(p));
    }
    // A named Windows folder can be redirected to a network share.
    names::named_folder(p).filter(|path| path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))))
}

/// The masks of a kind of files, from "Pictures (*.png;*.jpg)". Many programs only write a name: then every file is shown, as
/// with a name typed into the dialog of Windows, and the program decides.
fn masks(label: &str) -> &str {
    let spec = label.rsplit_once('(').and_then(|(_, s)| s.trim_end().strip_suffix(')')).unwrap_or(label);
    let mask = |m: &str| { let m = m.trim(); m == "*" || m.strip_prefix("*.").is_some_and(|e| !e.is_empty() && !e.contains(['|', '?', '/', '\\'])) };
    if spec.split(';').all(mask) { spec } else { "*" }
}
fn spec(labels: &[String]) -> Option<String> {
    if labels.is_empty() || labels.iter().any(|l| l.is_empty() || l.contains(['|', '\0'])) { return None; }
    Some(labels.iter().map(|l| format!("{l}|{}|", masks(l))).collect())
}
/// The kinds of files a dialog offers, and which of them is chosen.
unsafe fn kinds(types: HWND) -> Option<(Vec<String>, usize)> {
    let start = Instant::now();
    let n = message(types, CB_GETCOUNT, 0, 0)?;
    let at = message(types, CB_GETCURSEL, 0, 0)?;
    if n == 0 || n > 200 || at >= n { return None; }
    let all: Option<Vec<String>> = (0..n).map(|i| {
        if start.elapsed() > VEIL_LIMIT { return None; }
        let len = message(types, CB_GETLBTEXTLEN, i, 0).filter(|l| *l < 16384)?;
        let mut b = vec![0u16; len + 1];
        let got = message(types, CB_GETLBTEXT, i, b.as_mut_ptr() as _).filter(|g| *g <= len)?;
        String::from_utf16(&b[..got]).ok()
    }).collect();
    Some((all?, at))
}

unsafe fn desktop_app(pid: u32) -> bool {
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if p.is_null() { return false; }
    let mut token = null_mut();
    let ok = OpenProcessToken(p, TOKEN_QUERY, &mut token);
    CloseHandle(p);
    if ok == 0 { return false; }
    let allowed = [TokenElevation, TokenIsAppContainer].iter().all(|&kind| {
        let (mut value, mut size) = (0u32, 0);
        GetTokenInformation(token, kind, &mut value as *mut _ as _, 4, &mut size) != 0 && value == 0
    });
    CloseHandle(token);
    allowed
}

/// Something that only the program itself knows about: a button, a box to tick, a dialog inside the dialog.
unsafe fn added(h: HWND) -> bool {
    unsafe extern "system" fn each(c: HWND, found: LPARAM) -> BOOL {
        let known = matches!(GetDlgCtrlID(c), IDOK | IDCANCEL) && GetParent(c) == GetAncestor(c, GA_ROOT);
        if !known && (class(c, "Button") || class(c, "#32770")) {
            // IsWindowVisible is false for every child once we hide the host. A program
            // can still add controls then. Ignore only ones it deliberately keeps hidden.
            let root = GetAncestor(c, GA_ROOT);
            let mut item = c;
            while item != root {
                if item.is_null() || GetWindowLongW(item, GWL_STYLE) as u32 & WS_VISIBLE == 0 { return 1; }
                item = GetParent(item);
            }
            *(found as *mut bool) = true;
            return 0;
        }
        1
    }
    let mut found = false;
    EnumChildWindows(h, Some(each), &mut found as *mut _ as isize);
    found
}

unsafe fn child(parent: HWND, c: PCWSTR) -> HWND {
    if parent.is_null() { return null_mut(); }
    FindWindowExW(parent, null_mut(), c, null())
}

/// Windows can put the name and type directly in the dialog or under separate DirectUI sinks.
/// Only look in those two places. The address bar has a combo and edit of its own.
unsafe fn fields(h: HWND, save: bool) -> Option<(HWND, HWND)> {
    let (combo, types) = (GetDlgItem(h, NAME), GetDlgItem(h, TYPES));
    if class(combo, "ComboBoxEx32") && class(types, "ComboBox") {
        let name = child(child(combo, w!("ComboBox")), w!("Edit"));
        return (!name.is_null()).then_some((name, types));
    }
    if !save { return None; }
    let ui = child(child(h, w!("DUIViewWndClassName")), w!("DirectUIHWND"));
    if ui.is_null() { return None; }
    let (mut name, mut types) = (None, None);
    let mut sink = null_mut();
    loop {
        sink = FindWindowExW(ui, sink, w!("FloatNotifySink"), null());
        if sink.is_null() { break; }
        let combo = child(sink, w!("ComboBox"));
        if combo.is_null() || GetWindowLongW(sink, GWL_STYLE) as u32 & WS_VISIBLE == 0 { continue; }
        // IsWindowVisible is false for every child once we hide the dialog.
        if GetWindowLongW(combo, GWL_STYLE) as u32 & WS_VISIBLE == 0 { continue; }
        match GetWindowLongW(combo, GWL_STYLE) & 3 {
            CBS_DROPDOWN => {
                let edit = child(combo, w!("Edit"));
                if edit.is_null() || GetDlgCtrlID(edit) != 0x3e9 || name.replace(edit).is_some() { return None; }
            }
            CBS_DROPDOWNLIST => if types.replace(combo).is_some() { return None; },
            _ => return None,
        }
    }
    Some((name?, types?))
}

unsafe fn built(h: HWND) -> bool {
    class(h, "#32770") && class(GetDlgItem(h, IDOK), "Button") && class(GetDlgItem(h, IDCANCEL), "Button")
        && (class(GetDlgItem(h, NAME), "ComboBoxEx32") || !child(h, w!("DUIViewWndClassName")).is_null())
}

#[derive(PartialEq)]
struct Parts { pid: u32, thread: u32, save: bool, name: HWND, ok: HWND, types: HWND, path: PathBuf }
#[derive(PartialEq)]
struct Dialog { parts: Parts, labels: Vec<String>, kind: usize, proposed: String }

// SAFETY: the HWNDs in this snapshot are opaque identifiers of foreign windows.
// No pointers are dereferenced and the controls are checked again before use.
unsafe impl Send for Dialog {}

/// All that can be told without waiting for the program, which is busy with its new window. `initial`: it is not hidden yet.
unsafe fn parts(h: HWND, initial: bool) -> Option<Parts> {
    if !built(h) || (initial && IsWindowVisible(h) == 0) || IsWindowEnabled(h) == 0 { return None; }
    let owner = GetWindow(h, GW_OWNER);
    if !owner.is_null() && !GetPropW(owner, OURS).is_null() { return None; }
    let ok = GetDlgItem(h, IDOK);
    let mut pid = 0;
    let thread = GetWindowThreadProcessId(h, &mut pid);
    if pid == GetCurrentProcessId() || !desktop_app(pid) || (initial && added(h)) { return None; }
    let button = label(ok)?;
    let save = save_button(&button);
    if !save && !open_button(&button) { return None; }
    let (name, types) = fields(h, save)?;
    for c in [name, types, ok] {
        if GetWindowThreadProcessId(c, null_mut()) != thread || IsWindowEnabled(c) == 0 || (initial && IsWindowVisible(c) == 0) { return None; }
    }
    let mut crumb = h;
    for c in [w!("WorkerW"), w!("ReBarWindow32"), w!("Address Band Root"), w!("msctls_progress32"), w!("Breadcrumb Parent"), w!("ToolbarWindow32")] {
        crumb = child(crumb, c);
        if crumb.is_null() { return None; }
    }
    let path = directory(&label(crumb)?)?;
    Some(Parts { pid, thread, save, name, ok, types, path })
}
/// The name and type must still match when the user confirms.
unsafe fn identify(h: HWND) -> Option<Dialog> {
    let parts = parts(h, false)?;
    if added(h) { return None; }
    let proposed = label(parts.name)?;
    if !accepts_name(parts.save, &proposed) { return None; }
    let (labels, kind) = kinds(parts.types)?;
    Some(Dialog { parts, labels, kind, proposed })
}

/// Windows tells about a dialog only when it is on screen already, but makes it some hundred milliseconds before. Until it is
/// known whether ours takes its place, it is clear. Only a dialog not shown yet: one in use is never touched.
unsafe fn veil(h: HWND, token: HANDLE, pipe: &mut ChildStdin, warm: &mut Option<Preparation>) {
    if !class(h, "#32770") || IsWindowVisible(h) != 0 || !GetPropW(h, MARK).is_null() || !GetPropW(h, VEILED).is_null() { return; }
    let owner = GetWindow(h, GW_OWNER);
    if !owner.is_null() && !GetPropW(owner, OURS).is_null() { return; }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    let style = GetWindowLongW(h, GWL_EXSTYLE);
    // Whoever has made it see-through on purpose keeps it like that.
    if pid == GetCurrentProcessId() || style as u32 & WS_EX_LAYERED != 0 || !desktop_app(pid) { return; }
    // The second process has to know first, or a dialog nobody can see could stay behind.
    if pipe.write_all(&(h as usize).to_ne_bytes()).is_err() || SetPropW(h, VEILED, token) == 0 { return; }
    let state = Arc::new((Mutex::new(Cover::default()), Condvar::new()));
    let (window, mark, shared) = (h as usize, token as usize, state.clone());
    let ui = GetCurrentThreadId();
    match std::thread::Builder::new().spawn(move || {
        cover(window as HWND, mark as HANDLE, &shared);
        PostThreadMessageW(ui, DISCARD, window, 0);
    }) {
        Ok(_) => VEILS.with_borrow_mut(|v| {
            v.retain(|(_, s)| !s.0.lock().unwrap().over);
            v.push((h, state));
            if warm.is_none() { *warm = Preparation::start(h, token, ui); }
        }),
        Err(_) => { RemovePropW(h, VEILED); }
    }
}

#[derive(Default)]
struct Cover {
    /// Being dealt with, which takes as long as somebody looks for a file in ours. `lift` always follows.
    held: bool,
    /// The controls matched. Give a busy application time to finish, even if our UI thread blocks.
    preparing: bool,
    /// It has to be seen again.
    over: bool,
}
type Shared = Arc<(Mutex<Cover>, Condvar)>;

/// One dialog, from clear to visible, on a thread of its own. Changing the style of a window waits for its program, however long
/// that hangs, and nobody else may wait with it. The limits are kept here for the same reason.
fn cover(h: HWND, token: HANDLE, state: &(Mutex<Cover>, Condvar)) {
    let begun = Instant::now();
    unsafe {
        SetWindowLongW(h, GWL_EXSTYLE, GetWindowLongW(h, GWL_EXSTYLE) | WS_EX_LAYERED as i32);
        let mut s = state.0.lock().unwrap();
        // The program may have hung for so long that it is too late.
        if begun.elapsed() > VEIL_FORGET || !s.over && SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA) == 0 { s.over = true; }
        let mut shown = None;
        while !s.over {
            if s.held { s = state.1.wait(s).unwrap(); continue; }
            if IsWindowVisible(h) != 0 { shown.get_or_insert_with(Instant::now); }
            let limit = if s.preparing { HIDE_LIMIT } else { VEIL_LIMIT };
            let late = shown.is_some_and(|t| t.elapsed() > limit);
            if late || begun.elapsed() > VEIL_FORGET || IsWindow(h) == 0 { s.over = true; break; }
            s = state.1.wait_timeout(s, Duration::from_millis(20)).unwrap().0;
        }
        drop(s);
        unveil(h, token);
    }
}
/// It can be seen when this returns. Its thread does what may have to wait.
unsafe fn lift(h: HWND) {
    let Some((_, state)) = VEILS.with_borrow_mut(|v| v.iter().position(|v| v.0 == h).map(|i| v.remove(i))) else { return };
    let mut s = state.0.lock().unwrap();
    if !s.over {
        s.over = true;
        SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
        state.1.notify_one();
    }
}
/// Waits for the program of the dialog, but only when it can be seen already.
unsafe fn unveil(h: HWND, token: HANDLE) {
    if GetPropW(h, VEILED) != token { return; }
    SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
    SetWindowLongW(h, GWL_EXSTYLE, GetWindowLongW(h, GWL_EXSTYLE) & !(WS_EX_LAYERED as i32));
    RemovePropW(h, VEILED);
    // Without the layer nothing has been painted yet.
    RedrawWindow(h, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
}

unsafe fn restore(h: HWND, token: HANDLE) {
    if GetPropW(h, MARK) != token { return; }
    // Even a visible dialog may have a hide pending in its queue. Put the show after it.
    ShowWindowAsync(h, if IsWindowVisible(h) != 0 { SW_SHOWNA } else { SW_SHOWNORMAL });
    RemovePropW(h, MARK);
}

#[derive(Default)]
struct Restored(Vec<(HWND, Instant)>);

impl Restored {
    fn remember_at(&mut self, h: HWND, now: Instant) {
        self.0.retain(|(window, _)| *window != h);
        self.0.push((h, now + RESTORE_EVENT_TIMEOUT));
    }
    fn consume(&mut self, h: HWND) -> bool { self.consume_at(h, Instant::now()) }
    fn consume_at(&mut self, h: HWND, now: Instant) -> bool {
        self.0.retain(|(_, expires)| *expires > now);
        if let Some(i) = self.0.iter().position(|(window, _)| *window == h) {
            self.0.remove(i);
            true
        } else { false }
    }
}

/// The program ends at once when something goes wrong in it. This second process sleeps until then, and brings back the dialogs
/// that were hidden or clear last.
fn recover(token: usize) {
    let mut pipe = std::io::stdin().lock();
    let mut bytes = [0; size_of::<usize>()];
    let mut last: Vec<usize> = vec![];
    while pipe.read_exact(&mut bytes).is_ok() {
        let h = usize::from_ne_bytes(bytes);
        last.retain(|v| *v != h);
        last.push(h);
        if last.len() > 16 { last.remove(0); }
    }
    // Only those with the mark of that process on them are touched.
    let (done, all) = mpsc::channel::<()>();
    for h in last {
        // One of them may belong to a program that hangs.
        let done = done.clone();
        std::thread::spawn(move || {
            unsafe {
                restore(h as HWND, token as HANDLE);
                unveil(h as HWND, token as HANDLE);
            }
            drop(done);
        });
    }
    drop(done);
    let _ = all.recv_timeout(RECOVER_LIMIT);
}

struct Hidden<'a>(HWND, HANDLE, &'a mut Restored);

thread_local! {
    /// Those that are clear and have not been dealt with. Each has a thread of its own, which also works while this one is busy.
    static VEILS: std::cell::RefCell<Vec<(HWND, Shared)>> = const { std::cell::RefCell::new(vec![]) };
    static ACTIVE: std::cell::Cell<(HWND, u8)> = const { std::cell::Cell::new((null_mut(), 0)) };
}

impl<'a> Hidden<'a> {
    fn new(h: HWND, token: HANDLE, restored: &'a mut Restored) -> Self {
        ACTIVE.set((h, 0));
        Self(h, token, restored)
    }
    fn restore_at(&mut self, now: Instant) {
        if self.0.is_null() { return; }
        let h = std::mem::replace(&mut self.0, null_mut());
        ACTIVE.set((null_mut(), 0));
        self.2.remember_at(h, now);
        unsafe { restore(h, self.1); }
    }
}

impl Drop for Hidden<'_> {
    fn drop(&mut self) { self.restore_at(Instant::now()); }
}

/// The DirectUI type box has its own parent and ID. A changed highlight alone does not commit the format.
unsafe fn set_kind(d: &Dialog, kind: usize) -> bool {
    if kind == d.kind { return true; }
    let combo = d.parts.types;
    let parent = GetParent(combo);
    if kind >= d.labels.len() || GetWindowThreadProcessId(parent, null_mut()) != d.parts.thread
        || message(combo, CB_SETCURSEL, kind, 0) != Some(kind) { return false; }
    let id = (GetDlgCtrlID(combo) & 0xffff) as usize;
    // The host may call another COM apartment on a type change as well as on acceptance.
    // Queue both notifications on the same thread as the final BM_CLICK, in that order.
    for event in [CBN_SELCHANGE, CBN_SELENDOK] {
        if PostMessageW(parent, WM_COMMAND, id | (event as usize) << 16, combo as _) == 0 { return false; }
    }
    message(combo, CB_GETCURSEL, 0, 0) == Some(kind)
}

/// Writes the answer into the dialog and presses its button. False when it is no longer as it was.
unsafe fn answer(h: HWND, d: &Dialog, files: &[PathBuf], kind: usize) -> bool {
    if d.parts.save && files.len() != 1 { return false; }
    let Some(names) = files.iter().map(|p| p.to_str()).collect::<Option<Vec<_>>>() else { return false };
    let text = crate::quoted(&names);
    if !set_kind(d, kind) || parts(h, false).as_ref() != Some(&d.parts) { return false; }
    // Preserve the host's exact proposal (including an extension hidden by Windows) if nothing changed.
    let unchanged = d.parts.save && kind == d.kind && files[0] == d.parts.path.join(&d.proposed);
    if !unchanged {
        let wide: Vec<u16> = std::ffi::OsStr::new(&text).encode_wide().chain(Some(0)).collect();
        let name = d.parts.name;
        if d.parts.save {
            // WM_SETTEXT changes what the edit displays but DirectUI may still return the old path.
            // Replacing the selection also notifies the host of the edit, including a changed folder.
            if message(name, EM_SETSEL, 0, -1).is_none() || message(name, EM_REPLACESEL, 0, wide.as_ptr() as _).is_none() { return false; }
        } else if message(name, WM_SETTEXT, 0, wide.as_ptr() as _) != Some(1) { return false; }
        if label(name).as_deref() != Some(&text) { return false; }
    }
    if GetPropW(h, MARK) != GetCurrentProcessId() as usize as HANDLE || parts(h, false).as_ref() != Some(&d.parts)
        || message(d.parts.types, CB_GETCURSEL, 0, 0) != Some(kind) { return false; }
    // Posted, not sent: COM refuses calls out of a program that handles a message somebody waits for (RPC_E_CANTCALLOUT_ININPUTSYNCCALL),
    // and some make one before they take the file, such as the host of the dialogs of packaged apps.
    PostMessageW(d.parts.ok, BM_CLICK, 0, 0) != 0
}
/// Whether the dialog goes away by itself. It does not when its program has something to say about the answer.
unsafe fn leaves(h: HWND) -> bool {
    let begun = Instant::now();
    let mut shown = None;
    while begun.elapsed() < Duration::from_secs(3) {
        if IsWindow(h) == 0 { return true; }
        let above = GetWindow(h, GW_ENABLEDPOPUP);
        // A busy program may not have hidden it again yet, see `present`. It is clear until then.
        if IsWindowVisible(h) == 0 { shown = None; } else if shown.get_or_insert_with(Instant::now).elapsed() > HIDE_LIMIT { return false; }
        if !above.is_null() && above != h && IsWindowVisible(above) != 0 { return false; }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

/// Only one tentative window. No folder or window is kept ready between requests.
/// The controls can answer before the program enters ShowWindow, then be busy for another 100 ms.
struct Preparation {
    host: HWND,
    window: Option<crate::Window>,
    fields: mpsc::Receiver<EarlyFields>,
    early: Option<EarlyFields>,
}
struct EarlyFields {
    save: bool,
    name: usize,
    types: usize,
    labels: Vec<String>,
    kind: usize,
    proposed: String,
}

impl Preparation {
    unsafe fn start(h: HWND, token: HANDLE, ui: u32) -> Option<Self> {
        let (send, fields_rx) = mpsc::channel();
        let (window, mark) = (h as usize, token as usize);
        std::thread::Builder::new().spawn(move || {
            let h = window as HWND;
            let start = Instant::now();
            let mut asked = false;
            while start.elapsed() < VEIL_FORGET && GetPropW(h, VEILED) as usize == mark && GetPropW(h, MARK).is_null() && IsWindowVisible(h) == 0 {
                if built(h) && let Some(button) = label(GetDlgItem(h, IDOK)) {
                    let save = save_button(&button);
                    if !save && !open_button(&button) { return; }
                    if !asked {
                        PostThreadMessageW(ui, PREPARE, window, save as isize);
                        asked = true;
                    }
                    if let Some((name, types)) = fields(h, save) && let Some((labels, kind)) = kinds(types)
                        && let Some(proposed) = label(name) && accepts_name(save, &proposed) {
                        let _ = send.send(EarlyFields { save, name: name as usize, types: types as usize, labels, kind, proposed });
                        PostThreadMessageW(ui, LOAD, window, 0);
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }).ok()?;
        Some(Self { host: h, window: None, fields: fields_rx, early: None })
    }
}

/// A host that timed out has already been given back. Never hide it again.
pub(super) unsafe fn can_show(h: HWND, folder: &Path, saving: bool) -> bool {
    let token = GetCurrentProcessId() as usize as HANDLE;
    // An ordinary picker cannot cover a topmost owner. Leave its own dialog in place.
    let owner = GetWindow(h, GW_OWNER);
    if !owner.is_null() && GetWindowLongW(owner, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 { return false; }
    if GetPropW(h, MARK) != token || GetPropW(h, VEILED) != token || parts(h, true).is_none_or(|p| p.path != folder || p.save != saving) { return false; }
    VEILS.with_borrow(|v| v.iter().find(|v| v.0 == h).is_some_and(|(_, state)| {
        let mut s = state.0.lock().unwrap();
        if s.over { return false; }
        s.held = true;
        true
    }))
}

/// Hiding an owned dialog can put the disabled owner above the picker, even when the picker still has the keyboard.
/// Move only our window, just above that owner. Keep other programs in front and never take activation here.
pub(super) unsafe fn above_owner(h: HWND, host: HWND) {
    let owner = GetWindow(host, GW_OWNER);
    if owner.is_null() || IsIconic(h) != 0 { return; }
    let mut prev = h;
    // The order can change during the walk.
    for _ in 0..128 {
        prev = GetWindow(prev, GW_HWNDPREV);
        if prev.is_null() { return; }
        if prev != owner { continue; }
        let mut after = GetWindow(owner, GW_HWNDPREV);
        if after == h { return; }
        if !after.is_null() && GetWindowLongW(after, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 { after = HWND_TOP; }
        SetWindowPos(h, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        return;
    }
}

/// A program can raise its owner after both the hide and show notifications. Watch desktop
/// order changes from that program while the picker is open. Ignore changes inside controls.
unsafe extern "system" fn reordered(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let host = ACTIVE.get().0;
    if !host.is_null() && h == GetDesktopWindow() {
        PostThreadMessageW(GetCurrentThreadId(), CHECK_ORDER, host as _, 0);
    }
}

/// Wake the modal loop on a hide or a repeated show. Waiting for the next timer can leave
/// the program on top for 150 ms. Only the thread of this dialog is watched, only while we show ours.
unsafe extern "system" fn hidden(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, id: i32, _: u32, _: u32) {
    if obj == OBJID_WINDOW && id == 0 && h == ACTIVE.get().0 {
        PostThreadMessageW(GetCurrentThreadId(), CHECK_ORDER, h as _, 0);
    }
}

pub(super) unsafe fn hide(h: HWND) -> bool {
    // SW_HIDE can raise the owner over our list, even when the picker keeps the focus.
    // Keep both windows in place on every hide, including the program's second show.
    let flags = SWP_ASYNCWINDOWPOS | SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE;
    GetPropW(h, MARK) == GetCurrentProcessId() as usize as HANDLE && SetWindowPos(h, null_mut(), 0, 0, 0, 0, flags) != 0
}

/// A host may be busy showing its dialog again when the first hide arrives. Keep the
/// picker free to handle the change of order while we wait for the final fields.
unsafe fn read_back(h: HWND) -> Option<mpsc::Receiver<(Dialog, String)>> {
    let (tx, rx) = mpsc::channel();
    let (window, ui) = (h as usize, GetCurrentThreadId());
    std::thread::Builder::new().spawn(move || {
        let h = window as HWND;
        if GetPropW(h, MARK) == GetCurrentProcessId() as usize as HANDLE
            && let Some(d) = identify(h) && tx.send((d, label(h).unwrap_or_default())).is_ok() {
            PostThreadMessageW(ui, WM_NULL, 0, 0);
        }
    }).ok()?;
    Some(rx)
}

unsafe fn present(h: HWND, pipe: &mut ChildStdin, restored: &mut Restored, several: &Several, mut warm: Option<Preparation>) {
    let begun = Instant::now();
    let token = GetCurrentProcessId() as usize as HANDLE;
    let initial = loop {
        if GetPropW(h, VEILED) != token || !built(h) || IsWindowVisible(h) == 0 || begun.elapsed() > VEIL_LIMIT { return; }
        if let Some(p) = parts(h, true) { break p; }
        std::thread::sleep(Duration::from_millis(10));
    };
    if !GetPropW(h, MARK).is_null() || pipe.write_all(&(h as usize).to_ne_bytes()).is_err() || SetPropW(h, MARK, token) == 0 { return; }
    let _hidden = Hidden::new(h, token, restored);
    VEILS.with_borrow(|v| if let Some((_, state)) = v.iter().find(|v| v.0 == h) { state.0.lock().unwrap().preparing = true; });
    let early = warm.as_mut().and_then(|w| w.early.take().or_else(|| w.fields.try_recv().ok()))
        .filter(|f| f.save == initial.save && f.name == initial.name as usize && f.types == initial.types as usize);
    let mut dialog = if let Some(EarlyFields { labels, kind, proposed, .. }) = early {
        Dialog { parts: initial, labels, kind, proposed }
    } else {
        loop {
            if GetPropW(h, MARK) != token || begun.elapsed() >= HIDE_LIMIT || !built(h) { return; }
            if let Some(d) = identify(h) { break d; }
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let Some(filters) = spec(&dialog.labels) else { return };
    let owner = GetWindow(h, GW_OWNER);
    let owner_thread = if owner.is_null() { 0 } else { GetWindowThreadProcessId(owner, null_mut()) };
    let title = label(h).unwrap_or_default();
    let path = dialog.parts.path.clone();
    let proposed = dialog.parts.save.then(|| dialog.proposed.clone());
    let ask = Ask { owner: h, title: &title, folder: Some(&path), spec: &filters, kind: std::cell::Cell::new(dialog.kind), external: true };
    let order = SetWinEventHook(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER, null_mut(), Some(reordered),
        dialog.parts.pid, 0, WINEVENT_OUTOFCONTEXT);
    let hook = SetWinEventHook(EVENT_OBJECT_HIDE, EVENT_OBJECT_HIDE, null_mut(), Some(hidden),
        dialog.parts.pid, dialog.parts.thread, WINEVENT_OUTOFCONTEXT);
    let mut retry = Instant::now() + Duration::from_millis(40);
    let until = Instant::now() + HIDE_LIMIT;
    let mut reading: Option<mpsc::Receiver<(Dialog, String)>> = None;
    let update = || {
        use crate::{Question, HostUpdate};
        if GetPropW(h, MARK) != token || Instant::now() >= until { return HostUpdate::Windows; }
        if IsWindowVisible(h) != 0 {
            if Instant::now() >= retry {
                if !hide(h) { return HostUpdate::Windows; }
                retry = Instant::now() + Duration::from_millis(40);
            }
            return HostUpdate::Waiting;
        }
        let Some(rx) = &reading else {
            reading = read_back(h);
            return if reading.is_some() { HostUpdate::Waiting } else { HostUpdate::Windows };
        };
        let (d, title) = match rx.try_recv() {
            Ok(d) => d,
            Err(mpsc::TryRecvError::Empty) => return HostUpdate::Waiting,
            Err(mpsc::TryRecvError::Disconnected) => {
                reading = None;
                return HostUpdate::Waiting;
            }
        };
        if d.parts != dialog.parts { return HostUpdate::Windows; }
        let Some(spec) = spec(&d.labels) else { return HostUpdate::Windows };
        dialog = d;
        HostUpdate::Settled(Question { title, spec, kind: dialog.kind, name: dialog.parts.save.then(|| dialog.proposed.clone()) })
    };
    let (result, front) = crate::show(&ask, proposed.as_deref(), warm.and_then(|w| w.window), update, |ours| {
        if proposed.is_none() { several.ask(h as isize, ours as isize); }
    });
    if !order.is_null() { UnhookWinEvent(order); }
    if !hook.is_null() { UnhookWinEvent(hook); }
    // Another folder, a name in it, another dialog with the same number: then the program goes on with its own.
    if result == Choice::Windows || GetPropW(h, MARK) != token { return; }
    if result == Choice::Cancel {
        if parts(h, false).as_ref() != Some(&dialog.parts) { return; }
    } else if identify(h).as_ref() != Some(&dialog) { return; }
    match result {
        Choice::Files(files) => { if !answer(h, &dialog, &files, ask.kind.get()) { return; } }
        Choice::Cancel => { if PostMessageW(h, WM_COMMAND, IDCANCEL as _, 0) == 0 { return; } }
        Choice::Windows => return,
    }
    // Never take focus back from a program the user switched to while the answer was being checked.
    if leaves(h) && owner_thread != 0 && GetWindowThreadProcessId(owner, null_mut()) == owner_thread
        && IsWindowVisible(owner) != 0 && IsIconic(owner) == 0 && front.as_ref().is_some_and(|w| GetForegroundWindow() == w.h) {
        SetForegroundWindow(owner);
    }
}

/// The parts only a dialog for files has are made long before it is shown.
unsafe extern "system" fn made(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, id: i32, _: u32, _: u32) {
    if obj == OBJID_WINDOW && id == 0 && !h.is_null() && ACTIVE.get().0.is_null() && (class(h, "DUIViewWndClassName") || class(h, "ComboBoxEx32")) {
        PostThreadMessageW(GetCurrentThreadId(), VEIL, GetAncestor(h, GA_ROOT) as _, 0);
    }
}

unsafe extern "system" fn shown(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, id: i32, _: u32, _: u32) {
    if obj == OBJID_WINDOW && id == 0 && !h.is_null() && class(h, "#32770") {
        // Some hosts show their dialog a second time on the first idle cycle.
        let (active, n) = ACTIVE.get();
        if active == h {
            if n < 3 && IsWindowVisible(h) != 0 && GetPropW(h, MARK) == GetCurrentProcessId() as usize as HANDLE {
                ACTIVE.set((h, n + 1));
                // Showing the dialog can raise its owner before the next hide takes effect.
                PostThreadMessageW(GetCurrentThreadId(), CHECK_ORDER, h as _, 0);
                hide(h);
            }
            return;
        }
        // Another one is being answered, so this one stays with Windows for now.
        if !active.is_null() { lift(h); }
        PostThreadMessageW(GetCurrentThreadId(), CHECK, h as _, 0);
    }
}

/// Windows tells only about the desktop one is on, so each has its own.
unsafe fn desktop_name() -> String {
    use windows_sys::Win32::System::StationsAndDesktops::*;
    let mut name = [0u16; 128];
    let ok = GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()), UOI_NAME, name.as_mut_ptr() as _, size_of_val(&name) as _, null_mut());
    if ok == 0 { return String::new(); }
    String::from_utf16_lossy(name.split(|c| *c == 0).next().unwrap_or_default())
}
fn only_name(desktop: &str) -> Vec<u16> {
    let private = !desktop.is_empty() && !desktop.eq_ignore_ascii_case("Default");
    crate::w(&format!("Local\\Shellite.OpenPicker{}{}", if private { "." } else { "" }, if private { desktop } else { "" }))
}

/// Goes on until whoever started it closes the other end of its input, also by ending. `args`: what follows `FLAG`.
pub fn run(mut args: impl Iterator<Item = String>) {
    if winrust_common::proc::elevated() { return; }
    if args.next().as_deref() == Some(RECOVER) {
        if let Some(token) = args.next().and_then(|s| s.parse().ok()).filter(|&t| t != 0) { recover(token); }
        return;
    }
    unsafe {
        // One is enough. The one before may still be ending.
        let only = CreateMutexW(null(), 0, only_name(&desktop_name()).as_ptr());
        if only.is_null() || !matches!(WaitForSingleObject(only, 10_000), WAIT_OBJECT_0 | WAIT_ABANDONED) { return; }
        let Ok(mut reader) = std::env::current_exe().and_then(|exe| Command::new(exe).args([FLAG, RECOVER, &GetCurrentProcessId().to_string()])
            .stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW).spawn()) else { return };
        let me = GetCurrentThreadId();
        std::thread::spawn(move || {
            let mut end = [0];
            while matches!(std::io::stdin().read(&mut end), Ok(1..)) {}
            PostThreadMessageW(me, WM_QUIT, 0, 0);
        });
        std::thread::spawn(names::learn);
        let several = Several::new();
        let mut restored = Restored::default();
        let mut warm: Option<Preparation> = None;
        let hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, null_mut(), Some(shown), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let making = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_CREATE, null_mut(), Some(made), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let token = GetCurrentProcessId() as usize as HANDLE;
        // Never seen. When the last window of a thread goes, the next one takes two seconds to get the keyboard.
        CreateWindowExW(0, w!("STATIC"), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), null_mut(), null());
        let mut m = MSG::default();
        while !hook.is_null() && winrust_common::msg::next(&mut m) {
            if m.hwnd.is_null() && m.message == CHECK {
                let h = m.wParam as HWND;
                // The modal loop cannot look after a second, speculative window.
                let ready = warm.take().filter(|w| w.host == h);
                // Showing a fallback emits the same event as a new Open dialog.
                if !restored.consume(h) && let Some(pipe) = reader.stdin.as_mut() { present(h, pipe, &mut restored, &several, ready); }
                // Whatever has become of it, it can be seen again.
                lift(h);
            } else if m.hwnd.is_null() && m.message == VEIL {
                if let Some(pipe) = reader.stdin.as_mut() { veil(m.wParam as HWND, token, pipe, &mut warm); }
            } else if m.hwnd.is_null() && matches!(m.message, PREPARE | LOAD) {
                let Some(w) = warm.as_mut().filter(|w| w.host == m.wParam as HWND && GetPropW(w.host, VEILED) == token) else { continue };
                if m.message == PREPARE {
                    w.window = crate::Window::new(w.host, null_mut(), m.lParam != 0);
                } else {
                    w.early = w.fields.try_recv().ok();
                    if let Some(window) = &mut w.window && let Some(p) = parts(w.host, false) { window.start(p.path); }
                }
            } else if m.message == crate::READY && let Some(w) = warm.as_mut()
                && let Some(window) = w.window.as_mut().filter(|window| window.h == m.hwnd) {
                if GetPropW(w.host, VEILED) == token && let Some(f) = &w.early && let Some(spec) = spec(&f.labels) {
                    window.paint_first(crate::Question { title: label(w.host).unwrap_or_default(), spec, kind: f.kind, name: f.save.then(|| f.proposed.clone()) });
                }
            } else if m.hwnd.is_null() && m.message == DISCARD {
                warm.take_if(|w| w.host == m.wParam as HWND);
            } else { TranslateMessage(&m); DispatchMessageW(&m); }
        }
        // The second process does what their threads no longer get done.
        while let Some(h) = VEILS.with_borrow(|v| v.first().map(|v| v.0)) { lift(h); }
        for hook in [hook, making] { if !hook.is_null() { UnhookWinEvent(hook); } }
        drop(reader.stdin.take());
        let _ = reader.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_in_any_language_is_a_local_folder() {
        let profile = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        let name = profile.file_name().unwrap().to_string_lossy();
        for before in ["Address", "Dirección", "地址"] {
            assert_eq!(directory(&format!("{before}: {name}")), Some(profile.clone()));
            assert_eq!(directory(&format!(r"{before}: D:\Fotos de Ana: no")), Some(PathBuf::from(r"D:\Fotos de Ana: no")));
            assert_eq!(directory(&format!(r"{before}: D:\Trabajo")), Some(PathBuf::from(r"D:\Trabajo")));
        }
        for invalid in ["Dirección: no hay tal carpeta", "Address: ..", "Address: D:foo", r"Address: Desktop\child", r"Address: \\server\share", "Address: "] {
            assert_eq!(directory(invalid), None);
        }
    }
    #[test]
    fn only_the_button_that_opens_a_file() {
        for yes in ["&Open", "&Abrir", "Abrir", "開く(&O)", windows_open()] { assert!(open_button(yes), "{yes}"); }
        for no in ["", "Save", "&Guardar", "Seleccionar carpeta", "Select Folder", "OK", "Aceptar", "Abrir y guardar"] { assert!(!open_button(no), "{no}"); }
    }
    #[test]
    fn only_a_save_dialog_takes_a_proposed_name() {
        for yes in ["&Save", "&Guardar", "Guardar", "Enregistrer", "保存(&S)", windows_save()] { assert!(save_button(yes), "{yes}"); }
        for no in ["", "&Open", "&Abrir", "Save and run", "OK", "Choose folder", "Guardar y abrir"] { assert!(!save_button(no), "{no}"); }
        assert!(accepts_name(false, ""));
        assert!(!accepts_name(false, "v1"));
        assert!(accepts_name(true, "v1"));
        assert!(accepts_name(true, "Informe nº 3.html"));
        assert!(accepts_name(true, ""));
        assert!(!accepts_name(true, r"C:\otra\carpeta"));
    }

    #[test]
    fn the_kinds_of_files_and_their_masks() {
        assert_eq!(masks("Todos los archivos (*.*)"), "*.*");
        assert_eq!(masks("Imágenes (JPEG) (*.png;*.jpg)"), "*.png;*.jpg");
        assert_eq!((masks("*.txt"), masks("Fotos"), masks("Fotos (todas)"), masks("Raro (*.a|b)")), ("*.txt", "*", "*", "*"));
        assert_eq!(spec(&["Texto (*.txt)".into(), "Todos".into()]).unwrap(), "Texto (*.txt)|*.txt|Todos|*|");
        assert!(spec(&[]).is_none() && spec(&["a|b".into()]).is_none());
    }

    #[test]
    #[ignore = "creates an isolated Windows desktop"]
    fn the_picker_stays_above_its_owner_but_below_another_program() {
        use windows_sys::Win32::System::StationsAndDesktops::*;
        use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
        unsafe extern "system" fn observe(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
            if msg == WM_WINDOWPOSCHANGING {
                let flags = (*(lp as *const WINDOWPOS)).flags;
                if flags & SWP_HIDEWINDOW != 0 { SetWindowLongPtrW(h, GWLP_USERDATA, flags as isize); }
            }
            DefSubclassProc(h, msg, wp, lp)
        }
        unsafe {
            let name = crate::w(&format!("ShelliteOrder{}", std::process::id()));
            let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
            assert!(!desktop.is_null());
            let saved = GetThreadDesktop(GetCurrentThreadId());
            assert_ne!(SetThreadDesktop(desktop), 0);
            let make = |x, style, parent| CreateWindowExW(0, w!("BUTTON"), null(), WS_POPUP | style, x, 20, 200, 120, parent, null_mut(), null_mut(), null());
            let picker = make(20, WS_VISIBLE, null_mut());
            let owner = make(20, WS_VISIBLE | WS_DISABLED, null_mut());
            let host = CreateWindowExW(0, w!("#32770"), null(), WS_POPUP, 400, 20, 200, 120, owner, null_mut(), null_mut(), null());
            let other = make(140, WS_VISIBLE, null_mut());
            for h in [picker, owner, host, other] { assert!(!h.is_null()); }
            let at = |x| WindowFromPoint(POINT { x, y: 80 });
            assert_eq!(at(80), owner);
            assert_eq!(at(180), other);
            let active = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow();
            above_owner(picker, host);
            assert_eq!(at(80), picker);
            assert_eq!(at(180), other);
            assert_eq!(windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow(), active);
            assert_ne!(SetPropW(host, MARK, GetCurrentProcessId() as usize as HANDLE), 0);
            assert_ne!(SetWindowSubclass(host, Some(observe), 1, 0), 0);
            for repeat in [false, true] {
                SetWindowLongPtrW(host, GWLP_USERDATA, 0);
                SetWindowPos(host, null_mut(), 0, 0, 0, 0, SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE);
                assert_ne!(IsWindowVisible(host), 0);
                assert_eq!(at(80), picker);
                assert_eq!(at(180), other);
                let mut m = MSG::default();
                if repeat {
                    // The program moved in front between the first hide and the next show.
                    SetWindowPos(picker, owner, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
                    assert_eq!(at(80), owner);
                    ACTIVE.set((host, 0));
                    shown(null_mut(), EVENT_OBJECT_SHOW, host, OBJID_WINDOW, 0, 0, 0);
                    ACTIVE.set((null_mut(), 0));
                    assert_ne!(PeekMessageW(&mut m, null_mut(), CHECK_ORDER, CHECK_ORDER, PM_REMOVE), 0);
                    assert!(m.hwnd.is_null() && m.wParam == host as usize);
                    above_owner(picker, host);
                } else {
                    assert!(hide(host));
                }
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&m); }
                assert_eq!(IsWindowVisible(host), 0);
                let keep = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER;
                assert_eq!(GetWindowLongPtrW(host, GWLP_USERDATA) as u32 & keep, keep);
                assert_eq!(at(80), picker);
                assert_eq!(at(180), other);
                assert_eq!(windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow(), active);
            }
            // The owner moves again without another show or hide. Only the order event can wake us.
            ACTIVE.set((host, 0));
            let hook = SetWinEventHook(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER, null_mut(), Some(reordered),
                GetCurrentProcessId(), 0, WINEVENT_OUTOFCONTEXT);
            assert!(!hook.is_null());
            SetWindowPos(owner, other, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            assert_eq!(at(80), owner);
            let mut m = MSG::default();
            let until = Instant::now() + Duration::from_secs(1);
            while PeekMessageW(&mut m, null_mut(), CHECK_ORDER, CHECK_ORDER, PM_REMOVE) == 0 {
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(1));
            }
            UnhookWinEvent(hook);
            ACTIVE.set((null_mut(), 0));
            assert!(m.hwnd.is_null() && m.wParam == host as usize);
            above_owner(picker, host);
            assert_eq!(at(80), picker);
            assert_eq!(at(180), other);
            assert_eq!(windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow(), active);
            RemovePropW(host, MARK);
            for h in [other, host, owner, picker] { DestroyWindow(h); }
            assert_ne!(SetThreadDesktop(saved), 0);
            CloseDesktop(desktop);
        }
    }

    #[test]
    fn a_late_custom_button_counts_even_after_hiding_the_host() {
        unsafe {
            let host = CreateWindowExW(0, w!("STATIC"), null(), WS_POPUP, 0, 0, 32, 32, null_mut(), null_mut(), null_mut(), null());
            assert!(!host.is_null());
            let button = |style, id| CreateWindowExW(0, w!("BUTTON"), null(), WS_CHILD | style, 0, 0, 16, 16, host, id as _, null_mut(), null());
            assert!(!button(WS_VISIBLE, IDOK).is_null());
            assert!(!button(0, 900).is_null());
            assert!(!added(host));
            assert!(!button(WS_VISIBLE, 901).is_null());
            let found = added(host);
            DestroyWindow(host);
            assert!(found);
        }
    }

    #[test]
    fn type_notifications_are_queued_before_the_click() {
        unsafe {
            let parent = CreateWindowExW(0, w!("STATIC"), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), null_mut(), null());
            let combo = CreateWindowExW(0, w!("COMBOBOX"), null(), WS_CHILD | CBS_DROPDOWNLIST as u32, 0, 0, 0, 0, parent, TYPES as _, null_mut(), null());
            assert!(!combo.is_null());
            for label in [w!("HTML"), w!("Text")] { SendMessageW(combo, CB_ADDSTRING, 0, label as _); }
            let d = Dialog {
                parts: Parts { pid: GetCurrentProcessId(), thread: GetCurrentThreadId(), save: true, name: null_mut(), ok: null_mut(), types: combo, path: PathBuf::new() },
                labels: vec!["HTML".into(), "Text".into()], kind: 0, proposed: String::new(),
            };
            assert!(set_kind(&d, 1));
            let mut m = MSG::default();
            for event in [CBN_SELCHANGE, CBN_SELENDOK] {
                assert_ne!(PeekMessageW(&mut m, parent, WM_COMMAND, WM_COMMAND, PM_REMOVE), 0);
                assert_eq!((m.wParam, m.lParam), (TYPES as usize | (event as usize) << 16, combo as isize));
            }
            assert_eq!(PeekMessageW(&mut m, parent, WM_COMMAND, WM_COMMAND, PM_REMOVE), 0);
            DestroyWindow(parent);
        }
    }

    #[test]
    fn each_desktop_has_its_own_picker() {
        let name = |d| String::from_utf16(&only_name(d)).unwrap();
        // The one in use keeps its name, so an older version still gives way.
        assert_eq!((name("Default"), name("")), ("Local\\Shellite.OpenPicker\0".into(), "Local\\Shellite.OpenPicker\0".into()));
        assert_eq!(name("ShelliteDesk"), "Local\\Shellite.OpenPicker.ShelliteDesk\0");
    }

    #[test]
    fn restored_show_suppression_is_one_shot() {
        let h = 1usize as HWND;
        let now = Instant::now();
        let mut restored = Restored::default();
        restored.remember_at(h, now);
        assert!(restored.consume_at(h, now + Duration::from_millis(1)));
        assert!(!restored.consume_at(h, now + Duration::from_millis(2)));
    }

    #[test]
    fn restored_show_suppression_expires_and_is_scoped_per_window() {
        let (h, other) = (1usize as HWND, 2usize as HWND);
        let now = Instant::now();
        let mut restored = Restored::default();
        restored.remember_at(h, now);
        assert!(!restored.consume_at(other, now + Duration::from_millis(1)));
        assert!(restored.consume_at(h, now + Duration::from_millis(1)));
        restored.remember_at(other, now);
        assert!(!restored.consume_at(other, now + RESTORE_EVENT_TIMEOUT));
    }

    #[test]
    fn hidden_restore_refreshes_suppression_after_long_browse() {
        let (h, token) = (1usize as HWND, 1usize as HANDLE);
        let hidden_at = Instant::now();
        let restored_at = hidden_at + RESTORE_EVENT_TIMEOUT + Duration::from_secs(5);
        let mut restored = Restored::default();
        restored.remember_at(h, hidden_at);
        let mut hidden = Hidden::new(h, token, &mut restored);
        assert_eq!(ACTIVE.get(), (h, 0));
        hidden.restore_at(restored_at);
        drop(hidden);
        assert_eq!(ACTIVE.get(), (null_mut(), 0));
        assert!(restored.consume_at(h, restored_at + Duration::from_millis(500)));
        assert!(!restored.consume_at(h, restored_at + Duration::from_millis(501)));

        let mut hidden = Hidden::new(h, token, &mut restored);
        hidden.restore_at(restored_at);
        drop(hidden);
        assert!(!restored.consume_at(h, restored_at + RESTORE_EVENT_TIMEOUT));
    }

    #[test]
    #[ignore = "creates an isolated Windows desktop"]
    fn restore_only_the_marked_window() {
        use windows_sys::Win32::System::StationsAndDesktops::*;
        unsafe {
            let name: Vec<u16> = format!("ShelliteRecovery{}\0", std::process::id()).encode_utf16().collect();
            let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
            assert!(!desktop.is_null());
            let saved = GetThreadDesktop(GetCurrentThreadId());
            assert_ne!(SetThreadDesktop(desktop), 0);
            let h = CreateWindowExW(0, w!("STATIC"), null(), WS_POPUP, 0, 0, 32, 32, null_mut(), null_mut(), null_mut(), null());
            assert!(!h.is_null());
            let token = GetCurrentProcessId() as usize as HANDLE;
            assert_ne!(SetPropW(h, MARK, token), 0);
            restore(h, GetCurrentProcess());
            assert_eq!(GetPropW(h, MARK), token);
            assert_eq!(IsWindowVisible(h), 0);
            let mut restored = Restored::default();
            drop(Hidden::new(h, token, &mut restored));
            assert!(restored.consume(h));
            let mut m = MSG::default();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&m); }
            assert_ne!(IsWindowVisible(h), 0);
            assert!(GetPropW(h, MARK).is_null());

            // The program may still be busy with its dialog when we give it back. Both requests go
            // to its input queue before it can process either of them.
            assert_ne!(SetPropW(h, MARK, token), 0);
            let hwnd = h as usize;
            std::thread::spawn(move || {
                assert!(hide(hwnd as HWND));
                restore(hwnd as HWND, GetCurrentProcessId() as usize as HANDLE);
            }).join().unwrap();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&m); }
            assert_ne!(IsWindowVisible(h), 0);
            assert!(GetPropW(h, MARK).is_null());
            DestroyWindow(h);
            SetThreadDesktop(saved);
            CloseDesktop(desktop);
        }
    }
}
