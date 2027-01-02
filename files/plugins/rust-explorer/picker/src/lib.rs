//! Choosing a file to open or save, in the look of the folders. Whoever asks keeps the dialog of Windows as the way out.
//!
//! `choose` is for the programs of this workspace. `companion` answers for all others: it waits for their dialogs, see there.
#![allow(unsafe_op_in_unsafe_fn)]
pub mod companion;
mod icons;
pub use icons::sidebar_icons;
mod listing;
mod names;
mod paint;
mod save;
mod several;
mod window;

use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}, ptr::{null, null_mut}, sync::OnceLock};
use windows_sys::Win32::{
    Foundation::*, Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use winrust_common::{style::{icon_face, pal, style, ui_face}, t};
use window::*;

pub(crate) const READY: u32 = WM_APP + 1;
pub(crate) const ACTION: u32 = WM_APP + 2;
/// To a window that is already open: whoever asks takes several files.
pub(crate) const SEVERAL: u32 = WM_APP + 4;
pub(crate) const UP: i32 = 1000;
pub(crate) const LOCATION: i32 = 1001;
pub(crate) const QUERY: i32 = 1002;
pub(crate) const LIST: i32 = 1003;
pub(crate) const NAME: i32 = 1004;
pub(crate) const TYPES: i32 = 1005;
pub(crate) const STATUS: i32 = 1006;
pub(crate) const NATIVE: i32 = 1007;
pub(crate) const BACK: i32 = 1008;
pub(crate) const NEW_FOLDER: i32 = 1009;
/// The heads of the columns: name, date and size.
pub(crate) const SORT: i32 = 1020;
/// The folders on the left, and after them the drives.
pub(crate) const PLACE: i32 = 1030;
pub(crate) const PLACES: i32 = 1060;
pub(crate) const CLASS: &str = "Shellite.OpenPicker";

pub(crate) fn w(text: &str) -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() }

#[derive(Debug, PartialEq)]
pub enum Choice {
    /// More than one only for whoever asked for it.
    Files(Vec<PathBuf>),
    Cancel,
    Windows,
}

/// What is asked for.
pub struct Ask<'a> {
    pub owner: HWND,
    /// What the window is called; empty for "Open".
    pub title: &'a str,
    /// Where to begin; none for the folder of the user.
    pub folder: Option<&'a Path>,
    /// Kinds of files, as `name|*.a;*.b|name|*.*|`.
    pub spec: &'a str,
    /// Which of them is chosen at first.
    /// Afterwards the one it was when a file was chosen.
    pub kind: Cell<usize>,
    /// `owner` is the dialog of another program, which is hidden meanwhile and gets the answer.
    pub external: bool,
}

static FACE: OnceLock<fn() -> &'static str> = OnceLock::new();
/// Where the typeface comes from. Question before each window, so that it can also look for new colours and another language.
pub fn dress_with(f: fn() -> &'static str) { let _ = FACE.set(f); }

pub(crate) struct View {
    pub(crate) dpi: i32,
    pub(crate) font: HFONT,
    pub(crate) bold: HFONT,
    pub(crate) glyphs: HFONT,
    /// Behind the list, and behind what is typed.
    pub(crate) surface: HBRUSH,
    pub(crate) sunk: HBRUSH,
    pub(crate) face: &'static str,
    pub(crate) many: Cell<bool>,
    pub(crate) saving: bool,
    pub(crate) kinds: RefCell<Vec<(String, String)>>,
    pub(crate) kind: Cell<usize>,
    pub(crate) order: Cell<listing::Order>,
    pub(crate) icons: icons::Cache,
    pub(crate) active_place: Cell<Option<usize>>,
    pub(crate) places: Vec<(PathBuf, String, &'static str)>,
    pub(crate) current: RefCell<PathBuf>,
    pub(crate) rows: RefCell<Vec<listing::Row>>,
    pub(crate) visible: RefCell<Vec<usize>>,
    /// What the keyboard belongs to when the window comes back to the front.
    pub(crate) focus: Cell<HWND>,
    /// The button or the line under the pointer.
    pub(crate) over: Cell<(i32, i32)>,
}

impl View {
    pub(crate) fn px(&self, x: i32) -> i32 { (x * self.dpi + 48) / 96 }
}

impl Drop for View {
    fn drop(&mut self) {
        unsafe { for o in [self.font, self.bold, self.glyphs, self.surface, self.sunk] { DeleteObject(o); } }
    }
}

/// What was typed: one name as it is, several in quotes.
fn typed(text: &str, many: bool) -> Vec<String> {
    let text = text.trim();
    if many && text.starts_with('"') {
        let all: Vec<String> = text.split('"').skip(1).step_by(2).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
        if !all.is_empty() { return all; }
    }
    let one = text.trim_matches('"').trim();
    if one.is_empty() { vec![] } else { vec![one.into()] }
}
/// The other way round.
pub(crate) fn quoted<S: AsRef<str>>(names: &[S]) -> String {
    match names {
        [one] => one.as_ref().into(),
        all => all.iter().map(|n| format!("\"{}\"", n.as_ref())).collect::<Vec<_>>().join(" "),
    }
}

/// The host can finish setting its name and file types after the first paint.
pub(crate) enum HostUpdate {
    /// The original dialog is still busy.
    Waiting,
    /// Reconcile the final controls with any edits already made in our window.
    Settled(Question),
    /// Return control to the original dialog.
    Windows,
}
/// What a program asks for, apart from the folder.
#[derive(Clone, PartialEq)]
pub(crate) struct Question {
    pub title: String,
    /// See `Ask`.
    pub spec: String,
    pub kind: usize,
    /// Only for saving.
    pub name: Option<String>,
}

/// The window before anybody sees it. Most of what it takes is the same for every question, so it can be made before that is known.
pub(crate) struct Window {
    pub(crate) h: HWND,
    view: Box<View>,
    reader: listing::Reader,
    loading: Option<PathBuf>,
    painted: Option<Question>,
}
impl Window {
    /// In the middle of the screen `owner` is on.
    unsafe fn place(owner: HWND) -> Option<(i32, RECT)> {
        let mut area = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST), &mut area) == 0 { return None; }
        let (r, dpi) = (area.rcWork, owner_dpi(owner));
        let (width, height) = ((900 * dpi / 96).min(r.right - r.left), (600 * dpi / 96).min(r.bottom - r.top));
        let (left, top) = ((r.left + r.right - width) / 2, (r.top + r.bottom - height) / 2);
        Some((dpi, RECT { left, top, right: left + width, bottom: top + height }))
    }
    pub(crate) unsafe fn new(owner: HWND, parent: HWND, saving: bool) -> Option<Window> {
        let face = FACE.get().map_or_else(ui_face, |f| f());
        let instance = GetModuleHandleW(null());
        let class = w(CLASS);
        let wc = WNDCLASSW { lpfnWndProc: Some(wnd), hInstance: instance, lpszClassName: class.as_ptr(), hIcon: LoadIconW(instance, 1 as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW), ..Default::default() };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS { return None; }
        let (dpi, r) = Self::place(owner)?;
        let h = CreateWindowExW(WS_EX_CONTROLPARENT, class.as_ptr(), null(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN, r.left, r.top, r.right - r.left, r.bottom - r.top, parent, null_mut(), instance, null());
        if h.is_null() { return None; }
        winrust_common::icons::apply_explorer(h);
        let font = |face: &str, size: i32, weight: i32| CreateFontW(-size * dpi / 96, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, w(face).as_ptr());
        let view = Box::new(View {
            icons: icons::Cache::new(h), active_place: Cell::new(None),
            dpi, face, font: font(face, 14, 400), bold: font(face, 14, 600), glyphs: font(icon_face(), 16, 400),
            surface: CreateSolidBrush(paint::list()), sunk: CreateSolidBrush(paint::pill()),
            saving, many: Cell::new(false), kind: Cell::new(0), kinds: RefCell::default(), order: Cell::new((0, true)), places: names::places(),
            current: RefCell::default(), rows: RefCell::default(), visible: RefCell::default(), focus: Cell::new(null_mut()), over: Cell::new((0, -1)),
        });
        let p = pal();
        for (what, value) in [(20, !style().light() as i32), (33, if style().square() { 1 } else { 2 }), (34, p.line as i32), (35, p.bg as i32), (36, p.text as i32)] {
            DwmSetWindowAttribute(h, what, &value as *const _ as _, 4); // dark, corners, border, title and its text
        }
        SetWindowLongPtrW(h, GWLP_USERDATA, &raw const *view as _);
        let Ok(reader) = listing::Reader::new(h as isize) else { DestroyWindow(h); return None };
        let made = Window { h, view, reader, loading: None, painted: None };
        controls(h, &made.view).then_some(made)
    }
    /// The dialog may have gone to another screen since the window was made.
    unsafe fn suits(&self, owner: HWND, saving: bool) -> bool {
        let Some((dpi, r)) = Self::place(owner) else { return false };
        if IsWindow(self.h) == 0 || self.view.saving != saving || self.view.dpi != dpi { return false; }
        let mut now = RECT::default();
        GetWindowRect(self.h, &mut now);
        if (now.left, now.top, now.right, now.bottom) != (r.left, r.top, r.right, r.bottom) {
            SetWindowPos(self.h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        true
    }
    /// The first directory may be known while Windows is still building the dialog.
    fn start(&mut self, folder: PathBuf) {
        if self.reader.request(vec![folder.clone()], listing::Request::Browse) { self.loading = Some(folder); }
    }
    unsafe fn paint_first(&mut self, a: Question) {
        if self.view.saving != a.name.is_some() || !sync_fields(self.h, &self.view, &a, None) { return; }
        let Some(listing::Result::Folder(path, mut rows)) = self.reader.next() else { self.loading = None; return };
        listing::sort(&mut rows, self.view.order.get());
        fill(self.h, &self.view, path, rows);
        EnableWindow(GetDlgItem(self.h, BACK), 0);
        if paint_covered(self.h) { self.painted = Some(a); }
    }
}
impl Drop for Window {
    fn drop(&mut self) { unsafe { if IsWindow(self.h) != 0 { DestroyWindow(self.h); } } }
}

/// Shows what is asked for. `was`: what it showed until now. What somebody has changed in the meantime stays.
unsafe fn sync_fields(h: HWND, v: &View, a: &Question, was: Option<&Question>) -> bool {
    if was.is_none_or(|w| w.title != a.title) {
        let title = if !a.title.is_empty() { &a.title } else if v.saving { save_text() } else { open_text() };
        SetWindowTextW(h, w(&format!("{title}  ·  Shellite")).as_ptr());
    }
    if was.is_none_or(|w| (&w.spec, w.kind) != (&a.spec, a.kind)) {
        let all: Vec<(String, String)> = listing::filters(&a.spec).into_iter().map(|(a, b)| (a.into(), b.into())).collect();
        if all.is_empty() { return false; }
        let kind = if was.is_none_or(|w| w.kind == v.kind.get()) { a.kind } else { v.kind.get() }.min(all.len() - 1);
        *v.kinds.borrow_mut() = all;
        offer(h, v, kind);
        if was.is_some() { refresh(h, v); }
    }
    if let Some(name) = &a.name && was.is_none_or(|w| w.name != a.name && w.name.as_deref() == Some(&*text(GetDlgItem(h, NAME)))) { propose(h, name); }
    true
}

/// Keep the native window in front while we draw. Hiding it earlier can activate an unrelated program.
unsafe fn run(window: &Window, folder: PathBuf, host: HWND, now: Question, mut update: impl FnMut() -> HostUpdate) -> Choice {
    let (h, v) = (window.h, &*window.view);
    let reader = &window.reader;
    let control = |id| GetDlgItem(h, id);
    let set = |id, s: &str| { SetDlgItemTextW(h, id, w(s).as_ptr()); };
    use listing::Request;
    let mut pending = window.painted.is_none();
    let mut before_create = None;
    let load = |paths: Vec<PathBuf>, request: Request| {
        if paths.is_empty() || paths.iter().any(|p| p.as_os_str().is_empty()) { return false; }
        status(h, t!("Загрузка…", "Loading…", ar: "جارٍ التحميل…", ja: "読み込み中…", pt: "Carregando…", zh: "加载中…", es: "Cargando…", tw: "載入中…", uk: "Завантаження…", de: "Wird geladen…", fr: "Chargement…", pl: "Ładowanie…"));
        reader.request(paths, request)
    };
    let mut history = Vec::<PathBuf>::new();
    let mut back = false;
    if window.loading.as_ref() != Some(&folder) && !load(vec![folder.clone()], Request::Browse) { return Choice::Windows; }
    if !host.is_null() && IsWindow(host) == 0 { return Choice::Windows; }
    let mut first = if pending { reader.first(std::time::Duration::from_millis(80)) } else { None };
    if !host.is_null() && pending && first.is_none() { return Choice::Windows; }
    let mut shown = false;
    let mut first_hide_pending = !host.is_null();
    let mut settled = host.is_null();
    let mut insists = 0;
    let mut order_checks = 2;
    let mut m = MSG::default();
    loop {
        let news = match first.take() {
            Some(a) => Some(a),
            None if shown && m.hwnd == h && m.message == READY => { m.message = WM_NULL; reader.next() }
            None => None,
        };
        if let Some(answer) = news {
            pending = false;
            match answer {
                listing::Result::Files(p) => return Choice::Files(p),
                listing::Result::Folder(p, mut rows) => {
                    if let Some(name) = before_create.take() { finish_folder(h, v, name); }
                    listing::sort(&mut rows, v.order.get());
                    let was = fill(h, v, p, rows);
                    if back { history.pop(); } else if !was.as_os_str().is_empty() && was != *v.current.borrow() { history.push(was); }
                    EnableWindow(control(BACK), !history.is_empty() as _);
                }
                listing::Result::Failed if before_create.is_some() => {
                    status(h, t!("Не удалось создать папку", "Could not create the folder", es: "No se pudo crear la carpeta", de: "Ordner konnte nicht erstellt werden", fr: "Impossible de créer le dossier"));
                    SetFocus(control(NAME));
                }
                listing::Result::Failed => {
                    if v.current.borrow().as_os_str().is_empty() { return Choice::Windows; }
                    set(LOCATION, &v.current.borrow().to_string_lossy());
                    status(h, t!("Файл или папка недоступны", "File or folder unavailable", ar: "الملف أو المجلد غير متوفر", ja: "ファイルまたはフォルダーが利用できません", pt: "Arquivo ou pasta indisponível", zh: "文件或文件夹不可用", es: "Archivo o carpeta no disponible", tw: "檔案或資料夾無法使用", uk: "Файл або тека недоступні", de: "Datei oder Ordner nicht verfügbar", fr: "Fichier ou dossier non disponible", pl: "Plik lub folder niedostępny"));
                }
            }
            back = false;
            // A button that is switched off while it has the focus leaves none behind.
            if shown && (GetFocus().is_null() || IsWindowEnabled(GetFocus()) == 0) && GetForegroundWindow() == h { SetFocus(control(LIST)); }
        }
        if !shown {
            shown = true;
            v.focus.set(control(NAME));
            if window.painted.is_none() && !paint_covered(h) { return Choice::Windows; }
            if !host.is_null() {
                if !companion::can_show(host, &folder, v.saving) { return Choice::Windows; }
                companion::above_owner(h, host);
            }
            if !uncover(h) { return Choice::Windows; }
            if host.is_null() { winrust_common::fg::force(h); } else {
                focus_if_active(h, host);
                // The native dialog is already transparent. Let its first show finish while our list
                // is usable. Hiding it mid-show can raise the owner before the dialog shows again.
                if SetTimer(h, 1, 250, None) == 0 { return Choice::Windows; }
            }
            SetFocus(control(NAME));
        }
        if IsWindow(h) == 0 { return Choice::Windows; }
        if !winrust_common::msg::next(&mut m) {
            if m.message == WM_QUIT { PostQuitMessage(m.wParam as i32); }
            return Choice::Windows;
        }
        if !host.is_null() && m.hwnd.is_null() && m.message == companion::CHECK_ORDER && m.wParam == host as usize {
            companion::above_owner(h, host);
            order_checks = 2;
        }
        if first_hide_pending && m.hwnd == h && m.message == WM_TIMER && m.wParam == 1 {
            first_hide_pending = false;
            if SetTimer(h, 1, 150, None) == 0 || !companion::hide(host) { return Choice::Windows; }
            continue;
        }
        // Question with every message, since a menu takes the one that tells of it.
        if !settled && !first_hide_pending {
            match update() {
                HostUpdate::Waiting => {}
                HostUpdate::Windows => return Choice::Windows,
                HostUpdate::Settled(a) => {
                    settled = true;
                    companion::above_owner(h, host);
                    // While a folder is made, its name stands in place of the one of the file.
                    match &mut before_create {
                        Some(name) if now.name.as_ref() == Some(name) => if let Some(new) = &a.name { name.clone_from(new); },
                        _ => {}
                    }
                    if !sync_fields(h, v, &a, Some(&now)) { return Choice::Windows; }
                    focus_if_active(h, host);
                }
            }
        }
        if m.hwnd == h && m.message == READY { continue; }
        let key = (m.message == WM_KEYDOWN || m.message == WM_SYSKEYDOWN) && (m.hwnd == h || IsChild(h, m.hwnd) != 0);
        let action = if m.message == ACTION && m.hwnd == h {
            Some(((m.wParam & 0xffff) as i32, (m.wParam >> 16) as u32))
        } else if key {
            let on_list = m.hwnd == control(LIST);
            let id = GetDlgCtrlID(m.hwnd);
            match m.wParam as u16 {
                VK_ESCAPE => Some((IDCANCEL, 0)),
                VK_RETURN if m.lParam & (1 << 30) != 0 => continue,
                VK_N if v.saving && GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_SHIFT as i32) < 0 => Some((NEW_FOLDER, 0)),
                VK_RETURN if v.saving && m.hwnd == control(QUERY) => continue,
                VK_RETURN if on_list => Some((LIST, LBN_DBLCLK)),
                VK_RETURN if id == LOCATION || matches!(id, BACK | UP | TYPES | NATIVE | NEW_FOLDER | IDCANCEL | SORT..PLACES) => Some((id, 0)),
                VK_RETURN => Some((IDOK, 0)),
                vk => match picker_shortcut(&winrust_common::shortcuts::snapshot(), vk as u32, winrust_common::shortcuts::current_mods(), on_list) {
                    Some(PickerKey::Up) => Some((UP, 0)),
                    Some(PickerKey::Refresh) => Some((LOCATION, 0)),
                    k @ Some(PickerKey::Address | PickerKey::Search) => {
                        let c = control(if k == Some(PickerKey::Address) { LOCATION } else { QUERY });
                        SetFocus(c);
                        SendMessageW(c, EM_SETSEL, 0, -1);
                        continue;
                    }
                    None => None,
                },
            }
        } else { None };
        if let Some((id, event)) = action {
            if id == NATIVE { return Choice::Windows; }
            if id == IDCANCEL {
                let Some(name) = before_create.take().filter(|_| !pending) else { return Choice::Cancel };
                finish_folder(h, v, name);
                EnableWindow(control(BACK), !history.is_empty() as _);
                EnableWindow(control(UP), v.current.borrow().parent().is_some() as _);
                refresh(h, v);
                continue;
            }
            if v.saving && pending || before_create.is_some() && id != IDOK { continue; }
            let current = v.current.borrow().clone();
            // The address might have been edited without pressing Enter. Never save in the previous folder.
            let commit = (event == 0 && matches!(id, IDOK | NEW_FOLDER)) || (id == LIST && event == LBN_DBLCLK);
            let (id, event) = if v.saving && commit && Path::new(&text(control(LOCATION))) != current { (LOCATION, 0) } else { (id, event) };
            let paths = match id {
                NEW_FOLDER if v.saving && !current.as_os_str().is_empty() => {
                    before_create = Some(begin_folder(h, v));
                    continue;
                }
                NAME if v.saving && event == EN_CHANGE => {
                    if selected(h, v).first().is_some_and(|&i| v.rows.borrow()[i].dir) {
                        SendMessageW(control(LIST), LB_SETCURSEL, usize::MAX, 0);
                        set(IDOK, save_text());
                    }
                    continue;
                }
                QUERY => { if event == EN_CHANGE { refresh(h, v); } continue; }
                TYPES => { if kinds(h, v) { refresh(h, v); } continue; }
                SORT..PLACE => {
                    let (col, up) = v.order.get();
                    let new = (id - SORT) as u8;
                    v.order.set((new, if new == col { !up } else { new == 0 })); // the newest and the largest first
                    listing::sort(&mut v.rows.borrow_mut(), v.order.get());
                    refresh(h, v);
                    for i in 0..3 { InvalidateRect(control(SORT + i), null(), 0); }
                    continue;
                }
                LIST if event == LBN_SELCHANGE || event == LBN_DBLCLK => {
                    let all = selected(h, v);
                    if event == LBN_SELCHANGE { named(h, v, &all); continue; }
                    let rows = v.rows.borrow();
                    match all[..] {
                        [] => continue,
                        [one] => {
                            let request = if rows[one].dir { Request::Browse } else if v.saving { Request::Save } else { Request::Open };
                            Some((vec![current.join(&rows[one].name)], request))
                        }
                        _ => Some((all.iter().filter(|i| !rows[**i].dir).map(|i| current.join(&rows[*i].name)).collect(), Request::Open)),
                    }
                }
                BACK => history.last().cloned().map(|p| (vec![p], Request::Browse)),
                UP => current.parent().map(|p| (vec![p.to_owned()], Request::Browse)),
                PLACE..PLACES => v.places.get((id - PLACE) as usize).map(|p| (vec![p.0.clone()], Request::Browse)),
                IDOK if event == 0 && v.saving => {
                    if current.as_os_str().is_empty() { continue; }
                    if before_create.is_none() && let Some(&i) = selected(h, v).first() && v.rows.borrow()[i].dir {
                        Some((vec![current.join(&v.rows.borrow()[i].name)], Request::Browse))
                    } else {
                        let name = text(control(NAME));
                        let full = save::full_path(&name).filter(|_| before_create.is_none());
                        if full.is_none() && !save::valid_name(&name) {
                            status(h, t!("Проверьте имя", "Check the name", es: "Revisa el nombre", de: "Namen prüfen", fr: "Vérifiez le nom"));
                            SetFocus(control(NAME));
                            continue;
                        }
                        Some((vec![full.unwrap_or_else(|| current.join(name))], if before_create.is_some() { Request::CreateFolder } else { Request::Save }))
                    }
                }
                LOCATION | IDOK if event == 0 => {
                    let all = typed(&text(control(if id == IDOK { NAME } else { LOCATION })), v.many.get() && id == IDOK);
                    if all.is_empty() || current.as_os_str().is_empty() { continue; }
                    Some((all.iter().map(|n| current.join(n)).collect(), if v.saving { Request::Browse } else { Request::Open }))
                }
                _ => None,
            };
            if let Some((paths, request)) = paths.filter(|p| !p.0.is_empty()) {
                if v.saving && (paths.len() != 1 || !save::local(&paths[0])) { return Choice::Windows; }
                back = id == BACK;
                pending = true;
                if !load(paths, request) { return Choice::Windows; }
            }
        } else {
            if m.message == WM_TIMER && m.hwnd == h && !host.is_null() {
                // Its program may show it again, and needs a moment to hide it again. It is clear meanwhile. Only if it stays there is it
                // wanted in place of ours: after eight times in a row, 1.2 seconds.
                insists = if settled && IsWindowVisible(host) != 0 { insists + 1 } else { 0 };
                if IsWindow(host) == 0 || insists == 8 { return Choice::Windows; }
                // The first timer message may already be queued when the hide arrives. Allow one full
                // interval for a late change in window order, then stop checking.
                if order_checks > 0 && settled && insists == 0 {
                    order_checks -= 1;
                    companion::above_owner(h, host);
                }
                focus_if_active(h, host);
                continue;
            }
            if IsDialogMessageW(h, &m) == 0 { TranslateMessage(&m); DispatchMessageW(&m); }
        }
    }
}

/// Its program waits for us. Whoever clicks on it wants to go on here.
unsafe fn focus_if_active(h: HWND, host: HWND) {
    let front = GetForegroundWindow();
    if !front.is_null() && (front == host || front == GetWindow(host, GW_OWNER)) && IsIconic(h) == 0 { winrust_common::fg::force(h); }
}

/// One file for a program of ours. The last folder is kept for this thread only. Whoever asks for the dialog of Windows here
/// must not get ours in its place once more: the mark tells the companion.
pub fn choose(owner: HWND, spec: &str, fallback: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    thread_local! { static LAST: RefCell<Option<PathBuf>> = const { RefCell::new(None) }; }
    let start = LAST.with_borrow(Clone::clone);
    let file = match open(&Ask { owner, title: "", folder: start.as_deref(), spec, kind: Cell::new(0), external: false }, |_| {}) {
        Choice::Cancel => return None,
        Choice::Files(all) => all.into_iter().next()?,
        Choice::Windows => {
            let marked = !owner.is_null() && unsafe { SetPropW(owner, companion::OURS, owner) } != 0;
            let file = fallback();
            if marked { unsafe { RemovePropW(owner, companion::OURS); } }
            file?
        }
    };
    LAST.set(file.parent().map(Path::to_owned));
    Some(file)
}

// GetDpiForWindow first shipped in Windows 10 1607. The host tools still
// support earlier Windows 10 builds, so do not add a load-time dependency.
unsafe fn owner_dpi(owner: HWND) -> i32 {
    use windows_sys::{core::{s, w}, Win32::System::LibraryLoader::GetProcAddress};
    if let Some(f) = GetProcAddress(GetModuleHandleW(w!("user32.dll")), s!("GetDpiForWindow")) {
        let dpi = std::mem::transmute::<_, unsafe extern "system" fn(HWND) -> u32>(f)(owner);
        if dpi != 0 { return dpi as i32; }
    }
    let dc = GetDC(null_mut());
    let dpi = GetDeviceCaps(dc, LOGPIXELSX as i32);
    ReleaseDC(null_mut(), dc);
    dpi.max(96)
}

/// A local dialog disables its owner for the modal loop. The dialog of another program stays enabled but hidden. `begun`
/// gets the window before it is shown.
pub fn open(ask: &Ask, begun: impl FnOnce(HWND)) -> Choice {
    show(ask, None, None, || HostUpdate::Waiting, begun).0
}

/// Only a recognised Save As host may accept a path which does not exist. `ready`: a window made for this dialog before.
/// `news` is asked until the dialog of the other program has settled.
pub(crate) fn show(ask: &Ask, save_as: Option<&str>, ready: Option<Window>, news: impl FnMut() -> HostUpdate, begun: impl FnOnce(HWND)) -> (Choice, Option<Window>) {
    let owner = ask.owner;
    // An owner in another process would tie the input of both together. That program has to stay free to hide its dialog
    // and to say what it thinks of the answer.
    let (parent, host) = if ask.external { (null_mut(), owner) } else { (owner, null_mut()) };
    let question = Question { title: ask.title.into(), spec: ask.spec.into(), kind: ask.kind.get(), name: save_as.map(Into::into) };
    unsafe {
        let folder = ask.folder.map_or_else(names::home, Path::to_path_buf);
        let window = match ready.filter(|w| {
            w.loading.as_ref().is_none_or(|p| p == &folder) && w.painted.as_ref().is_none_or(|a| a == &question)
                && w.suits(owner, save_as.is_some())
        }) {
            Some(w) => w,
            None => match Window::new(owner, parent, save_as.is_some()) { Some(w) => w, None => return (Choice::Windows, None) },
        };
        let h = window.h;
        if window.painted.is_none() && !sync_fields(h, &window.view, &question, None) { return (Choice::Windows, None); }
        let disable = !ask.external && !owner.is_null() && IsWindowEnabled(owner) != 0;
        if disable { EnableWindow(owner, 0); }
        begun(h);
        let result = run(&window, folder, host, question, news);
        ask.kind.set(window.view.kind.get());
        if disable { EnableWindow(owner, 1); }
        // While we are in front we may say who is next.
        if ask.external && GetForegroundWindow() == h {
            let mut pid = 0;
            GetWindowThreadProcessId(owner, &mut pid);
            if pid != 0 { AllowSetForegroundWindow(pid); }
            // Keep our window in front while the program closes its dialog and enables its owner.
            // Destroying it first lets Windows activate an unrelated window.
            if result != Choice::Windows { return (result, Some(window)); }
        }
        drop(window);
        if !parent.is_null() && IsWindow(parent) != 0 { SetActiveWindow(parent); }
        (result, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_shortcuts_follow_registry_and_protect_text_edits() {
        use winrust_common::shortcuts::{Action, MOD_CONTROL, MOD_SHIFT, Shortcut, defaults};
        let t = defaults();
        assert_eq!(picker_shortcut(&t, 0x08, 0, true), Some(PickerKey::Up));
        assert_eq!(picker_shortcut(&t, 0x08, 0, false), None);
        assert_eq!(picker_shortcut(&t, 0x74, 0, false), Some(PickerKey::Refresh));
        assert_eq!(picker_shortcut(&t, 0x4C, MOD_CONTROL, false), Some(PickerKey::Address));
        assert_eq!(picker_shortcut(&t, 0x46, MOD_CONTROL, false), Some(PickerKey::Search));

        let mut custom = t;
        custom[Action::ExplorerSearch as usize] = Shortcut::new(MOD_CONTROL | MOD_SHIFT, 0x46);
        assert_eq!(picker_shortcut(&custom, 0x46, MOD_CONTROL, false), None);
        assert_eq!(picker_shortcut(&custom, 0x46, MOD_CONTROL | MOD_SHIFT, false), Some(PickerKey::Search));
    }
    #[test]
    fn one_name_or_several() {
        assert_eq!(typed(" a b.txt ", true), ["a b.txt"]);
        assert_eq!(typed("\"a b.txt\"", false), ["a b.txt"]);
        assert_eq!(typed("\"a.txt\" \"b c.txt\"", true), ["a.txt", "b c.txt"]);
        assert!(typed("  ", true).is_empty() && typed("\"\"", true).is_empty());
        for names in [vec!["a b.txt"], vec!["a.txt", "b c.txt"]] { assert_eq!(typed(&quoted(&names), true), names); }
    }
}
