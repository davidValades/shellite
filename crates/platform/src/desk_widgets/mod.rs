//! Optional desktop companion to IShellView. Files remain owned by the shell view.
//! Only the bounded set of account shortcuts and the open panel have child controls.
mod input;
mod paint;
#[cfg(test)]
mod tests;
use crate::{desk_account, desk_icons::Icons, desk_menu, util};
use smooth_core::{
    i18n::tr,
    session::Arrangements,
    store,
    widgets::{self, Area, Layout, Point, Row, Service},
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicIsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Ole::OleInitialize, RemoteDesktop::*},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

const READY: u32 = WM_APP + 0x531;
const SYNC: u32 = READY + 1;
const SAVE: u32 = READY + 2;
const RETHEME: u32 = READY + 3;
const RECONCILE: usize = 0x539;
const SUB: usize = 0x425;
static COMPANION: AtomicIsize = AtomicIsize::new(0);
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| Some(f(a.try_borrow_mut().ok()?.as_mut()?)))
}
fn post(root: HWND, msg: u32) {
    unsafe {
        let _ = PostMessageW(Some(root), msg, WPARAM(0), LPARAM(0));
    }
}
#[derive(Default)]
struct Panel {
    id: u32,
    rows: Vec<Row>,
    reviews: bool,
    index: Option<usize>,
    status: String,
    linking: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Close,
    Link,
    Refresh,
    Unlink,
    Tab(bool),
    Read(usize),
    Back,
    Visit,
    Nothing,
}
struct Button {
    action: Action,
    area: Area,
    name: String,
    active: bool,
    row: Option<Row>,
}
enum Part {
    Tile(u32),
    Panel,
    Button(Button),
    Body,
}
struct Control {
    h: HWND,
    part: Part,
    area: Area,
}
struct Gesture {
    id: u32,
    start: Point,
    guide: Option<Area>,
    initial: BTreeSet<u32>,
    modified: bool,
}
enum Reply {
    Settings(Option<Layout>, Arrangements),
    Code(u64, String),
    Linked(u32),
    Rows(u64, widgets::feed::Answer<Vec<Row>>),
    Forgot(u32, bool),
    Failed,
}
enum Job {
    Read(u64, u32, Service, bool, bool, Arc<AtomicBool>),
    Forget(u32),
}
struct App {
    root: HWND,
    icons: Option<Icons>,
    list: HWND,
    demo: bool,
    companion: bool,
    paper: Option<crate::desktop::Paper>,
    width: i32,
    height: i32,
    dpi: i32,
    contrast: bool,
    look: shellite_look::Look,
    stock: Vec<HICON>,
    cache: paint::Cache,
    areas: Vec<Area>,
    key: String,
    legacy: Arrangements,
    restored: BTreeSet<String>,
    occupied: Vec<Area>,
    data: Layout,
    cells: BTreeMap<u32, Area>,
    selected: BTreeSet<u32>,
    gesture: Option<Gesture>,
    panel: Panel,
    controls: Vec<Control>,
    font: HFONT,
    hot: Option<Action>,
    serial: u64,
    cancel: Arc<AtomicBool>,
    jobs: Option<SyncSender<Job>>,
    answers: Receiver<Reply>,
    writes: Option<SyncSender<Layout>>,
    loaded: bool,
    dirty: bool,
}
impl Drop for App {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        unsafe {
            for h in self.stock.drain(..) {
                let _ = DestroyIcon(h);
            }
            let _ = DeleteObject(self.font.into());
        }
    }
}
fn default_widgets() -> Layout {
    let mut data = Layout::default();
    for s in [Service::Gmail, Service::GitHub, Service::GoogleCalendar] {
        let _ = data.add(s);
    }
    data
}
fn sample() -> Layout {
    let mut data = default_widgets();
    for a in data.accounts.values_mut() {
        a.linked = true;
    }
    data
}
fn settings(path: &std::path::Path, demo: bool) -> Option<Layout> {
    let data: Layout = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).ok()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if demo {
                sample()
            } else {
                Layout::default()
            }
        }
        _ => return None,
    };
    (data.accounts.len() <= 32 && data.accounts.keys().all(|i| *i > 3 && *i <= data.next)).then_some(data)
}
impl App {
    fn new(root: HWND, icons: Option<Icons>, light: bool) -> Self {
        Self::with_mode(root, icons, light, false)
    }
    fn with_mode(root: HWND, icons: Option<Icons>, light: bool, companion: bool) -> Self {
        let (tx, answers) = mpsc::channel();
        let demo = icons.is_none() && !companion;
        let list = icons.as_ref().and_then(|i| desk_menu::list(i.window)).unwrap_or_default();
        let mut stock = vec![];
        if demo {
            let large = unsafe { SHGetImageList::<IImageList>(SHIL_JUMBO as i32) }.ok();
            for id in [SIID_DESKTOPPC, SIID_FOLDER, SIID_RECYCLER] {
                let mut info = SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as _, ..Default::default() };
                unsafe {
                    let _ = SHGetStockIconInfo(id, SHGSI_SYSICONINDEX | SHGSI_ICON | SHGSI_LARGEICON, &mut info);
                    if let Some(icon) = large.as_ref().and_then(|l| l.GetIcon(info.iSysImageIndex, 0).ok()) {
                        let _ = DestroyIcon(info.hIcon);
                        stock.push(icon);
                    } else {
                        stock.push(info.hIcon);
                    }
                }
            }
        }
        let mut contrast = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as _, ..Default::default() };
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETHIGHCONTRAST, contrast.cbSize, Some((&raw mut contrast).cast()), Default::default());
        }
        let contrast = contrast.dwFlags.contains(HCF_HIGHCONTRASTON);
        let mut app = Self {
            root,
            icons,
            list,
            demo,
            companion,
            paper: None,
            width: 960,
            height: 680,
            dpi: 96,
            contrast,
            look: paint::palette(light, contrast),
            stock,
            cache: Default::default(),
            areas: vec![],
            key: String::new(),
            legacy: Default::default(),
            restored: Default::default(),
            occupied: vec![],
            data: Layout::default(),
            cells: Default::default(),
            selected: Default::default(),
            gesture: None,
            panel: Panel::default(),
            controls: vec![],
            font: HFONT::default(),
            hot: None,
            serial: 0,
            cancel: Default::default(),
            jobs: None,
            answers,
            writes: None,
            loaded: false,
            dirty: false,
        };
        if root.is_invalid() {
            return app;
        }
        let h = util::id(root);
        let reply = move |r| {
            if tx.send(r).is_ok() {
                post(util::hwnd(h), READY);
            }
        };
        let (writes, rx) = mpsc::sync_channel::<Layout>(2);
        let report = reply.clone();
        util::thread("desktop-layout", move || {
            let folder = util::data_dir();
            let path = folder.join(if demo { "desktop-demo-v1.json" } else { "desktop-native-v1.json" });
            let data = settings(&path, demo);
            let mut legacy = Arrangements::new();
            if !demo {
                for name in ["desktop-explorer-v1.json", "desktop.json"] {
                    if let Some(saved) = std::fs::read(folder.join(name)).ok().and_then(|b| serde_json::from_slice::<Arrangements>(&b).ok()) {
                        legacy.extend(saved);
                    }
                }
            }
            report(Reply::Settings(data, legacy));
            while let Ok(mut next) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    next = newer
                }
                if store::save(&path, &next).is_err() {
                    report(Reply::Failed)
                }
                post(util::hwnd(h), SAVE);
            }
        });
        app.writes = Some(writes);
        if !demo {
            let (jobs, rx) = mpsc::sync_channel(3);
            app.jobs = Some(jobs);
            util::thread("desktop-accounts", move || {
                while let Ok(job) = rx.recv() {
                    match job {
                        Job::Read(serial, id, s, reviews, link, cancel) => {
                            if cancel.load(Ordering::Acquire) {
                                continue;
                            }
                            let result = desk_account::load(id, s, reviews, link, &cancel, |code| reply(Reply::Code(serial, code)), || reply(Reply::Linked(id)));
                            if !cancel.load(Ordering::Acquire) {
                                reply(Reply::Rows(serial, result));
                            }
                        }
                        Job::Forget(id) => reply(Reply::Forgot(id, desk_account::forget(id).is_ok())),
                    }
                }
            });
        }
        app
    }
    fn save(&mut self) {
        if let Some(tx) = &self.writes {
            self.dirty = tx.try_send(self.data.clone()).is_err();
        }
    }
    fn replies(&mut self) {
        while let Ok(reply) = self.answers.try_recv() {
            match reply {
                Reply::Settings(Some(mut data), legacy) => {
                    let mut seeded = false;
                    if !self.demo && data.accounts.is_empty() {
                        data = default_widgets();
                        seeded = true;
                    } else if self.companion && data.accounts.values().all(|a| !a.visible) {
                        for a in data.accounts.values_mut() {
                            a.visible = true;
                        }
                        seeded = true;
                    }
                    if self.companion && data.hidden {
                        data.hidden = false;
                    }
                    self.data = data;
                    self.legacy = legacy;
                    self.loaded = true;
                    self.sync(false);
                    if seeded {
                        self.save();
                    }
                }
                Reply::Settings(None, _) | Reply::Failed => self.error("Cannot save the desktop layout"),
                Reply::Code(n, code) if n == self.serial => {
                    self.panel.status = format!("github.com/login/device\r\n\r\n{code}");
                    self.rebuild_panel();
                }
                Reply::Linked(id) => {
                    if let Some(a) = self.data.accounts.get_mut(&id) {
                        a.linked = true;
                        self.save();
                    } else if let Some(jobs) = &self.jobs {
                        let _ = jobs.try_send(Job::Forget(id));
                    }
                }
                Reply::Rows(n, result) if n == self.serial => {
                    self.panel.linking = false;
                    match result {
                        Ok(rows) => {
                            self.panel.rows = rows;
                            self.panel.status = if self.panel.rows.is_empty() { tr("Nothing to show").into() } else { String::new() };
                        }
                        Err(e) => self.panel.status = tr(e).into(),
                    }
                    self.rebuild_panel();
                }
                Reply::Forgot(id, ok) => {
                    if ok {
                        self.data.unlink(id);
                        self.save();
                        if self.panel.id == id {
                            self.open(id, false, false);
                        }
                    } else {
                        self.error("Windows could not access the credentials");
                    }
                }
                _ => {}
            }
        }
    }
    fn error(&self, msg: &'static str) {
        unsafe {
            MessageBoxW(Some(self.root), &HSTRING::from(tr(msg)), w!("Shellite"), MB_OK | MB_ICONWARNING);
        }
    }
    fn name(&self, id: u32) -> String {
        match id {
            1 => tr("This PC").into(),
            2 => tr("Projects").into(),
            3 => tr("Recycle Bin").into(),
            _ => {
                let Some(a) = self.data.accounts.get(&id) else { return String::new() };
                if self.data.accounts.values().filter(|b| b.visible && b.service.art() == a.service.art()).count() > 1 {
                    format!("{} {}", a.service.label(), id - 3)
                } else {
                    a.service.label().into()
                }
            }
        }
    }
    fn close(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.serial += 1;
        self.panel = Panel::default();
        self.hot = None;
        self.clear_controls(false);
    }
    fn open(&mut self, id: u32, reviews: bool, link: bool) {
        self.close();
        self.panel = Panel { id, reviews, ..Default::default() };
        if let Some(a) = self.data.accounts.get_mut(&id) {
            if self.demo && link {
                a.linked = true;
            }
            if !a.linked && !link {
                self.panel.status = tr("Disconnected").into();
            } else if self.demo {
                self.panel.rows = widgets::sample(a.service, reviews);
            } else {
                self.cancel = Default::default();
                self.panel.linking = link;
                let job = Job::Read(self.serial, id, a.service, reviews, link, self.cancel.clone());
                self.panel.status = if self.jobs.as_ref().is_some_and(|j| j.try_send(job).is_ok()) {
                    if link {
                        tr("Continue in your browser")
                    } else {
                        tr("Loading…")
                    }
                } else {
                    self.panel.linking = false;
                    tr("Try again")
                }
                .into();
            }
            if self.demo && link {
                self.save();
            }
        } else {
            self.panel.status = format!("{}  ·  {}", self.name(id), tr("Demo"));
        }
        self.rebuild_panel();
    }
    pub(super) fn unlink(&mut self, id: u32, reopen: bool) {
        if unsafe { MessageBoxW(Some(self.root), &HSTRING::from(tr("Remove the credentials from this PC?")), w!("Shellite"), MB_YESNO | MB_DEFBUTTON2) } != IDYES {
            return;
        }
        self.close();
        if self.demo {
            self.data.unlink(id);
            self.save();
            if reopen && self.data.accounts.contains_key(&id) {
                self.open(id, false, false);
            }
        } else if self.jobs.as_ref().is_none_or(|j| j.try_send(Job::Forget(id)).is_err()) {
            self.error("Try again")
        }
    }
    fn invoke(&mut self, action: Action) {
        let id = self.panel.id;
        match action {
            Action::Close => {
                self.close();
                self.focus(id);
            }
            Action::Link => self.open(id, false, true),
            Action::Unlink => self.unlink(id, true),
            Action::Refresh => self.open(id, self.panel.reviews, false),
            Action::Tab(r) => self.open(id, r, false),
            Action::Read(i) => {
                self.panel.index = Some(i);
                self.rebuild_panel();
            }
            Action::Back => {
                self.panel.index = None;
                self.rebuild_panel();
            }
            Action::Visit => {
                if let Some(url) = self.detail().and_then(|r| r.url.clone()) {
                    util::thread("desktop-repository", move || {
                        util::open(&url);
                    });
                }
            }
            Action::Nothing => {}
        }
    }
    fn detail(&self) -> Option<&Row> {
        self.panel.rows.get(self.panel.index?)
    }
    fn panel_area(&self) -> Option<Area> {
        let r = *self.cells.get(&self.panel.id)?;
        let screen = *self.areas.iter().find(|a| a.contains(r.center()))?;
        let mut p = screen.panel(r);
        p.dpi = p.dpi.min(p.w * 96 / 394).min(p.h * 96 / 382).max(1);
        p.w = p.scale(394);
        p.h = p.scale(382);
        Some(p)
    }
    fn reading_area(&self, a: Area) -> Area {
        Area { x: a.x + a.scale(22), y: a.y + a.scale(135), w: a.scale(350), h: a.scale(176), ..a }
    }
    fn buttons(&self) -> Vec<Button> {
        let Some(a) = self.panel_area() else { return vec![] };
        let mut out = vec![];
        let p = &self.panel;
        let mut add = |action, x, y, w, h, name: &str, active, row: Option<&Row>| {
            let area = Area { x: a.x + a.scale(x), y: a.y + a.scale(y), w: a.scale(w), h: a.scale(h), ..a };
            let name = row.map(|r| format!("{} {} {}", r.title, r.subtitle, r.time)).unwrap_or_else(|| name.into());
            out.push(Button { action, area, name, active, row: row.cloned() });
        };
        use Action::*;
        let account = self.data.accounts.get(&p.id);
        if let Some(r) = self.detail() {
            add(Nothing, 12, 70, 370, 56, "", false, Some(r));
            add(Back, 14, 338, 120, 32, tr("Back"), true, None);
            if r.url.is_some() {
                add(Visit, 162, 338, 218, 32, tr("Open on GitHub"), true, None);
            }
        } else if let Some(acc) = account {
            let gh = acc.service == Service::GitHub;
            if gh && acc.linked {
                add(Tab(false), 14, 70, 178, 30, tr("Repositories"), !p.reviews, None);
                add(Tab(true), 198, 70, 178, 30, tr("Reviews"), p.reviews, None);
            }
            for (i, row) in p.rows.iter().enumerate() {
                let height = if gh { 54 } else { 62 };
                add(Read(i), 12, if gh { 105 } else { 70 } + height * i as i32, 370, height, "", false, Some(row));
            }
            if !p.linking {
                if acc.linked {
                    if p.status == tr("Link the account again") {
                        add(Link, 14, 338, 160, 32, tr("Link account"), true, None);
                    } else {
                        add(Refresh, 14, 338, 125, 32, tr("Refresh"), false, None);
                    }
                    add(Unlink, 191, 338, 188, 32, tr("Unlink account"), false, None);
                } else {
                    add(Link, 14, 338, 365, 32, if self.demo { tr("Use demo account") } else { tr("Link account") }, true, None);
                }
            }
        }
        add(Close, 342, 13, 36, 36, "×", false, None);
        out
    }

    fn screens(&mut self) {
        if self.demo {
            self.key = format!("demo-{}x{}-{}", self.width, self.height, self.dpi);
            self.areas = vec![Area { x: 10, y: 10, w: self.width - 20, h: self.height - 20, dpi: self.dpi }];
            return;
        }
        let monitors = util::monitors();
        let legacy = monitors.iter().map(|m| format!("{}x{}@{},{}", m.w, m.h, m.x, m.y)).collect::<Vec<_>>().join(" ");
        self.areas = monitors
            .iter()
            .filter_map(|m| unsafe {
                let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
                GetMonitorInfoW(HMONITOR(m.id as _), &mut info).as_bool().then(|| {
                    let r = info.rcWork;
                    Area { x: r.left - GetSystemMetrics(SM_XVIRTUALSCREEN), y: r.top - GetSystemMetrics(SM_YVIRTUALSCREEN), w: r.right - r.left, h: r.bottom - r.top, dpi: (m.scale * 96.) as i32 }
                })
            })
            .collect();
        let key = format!("{legacy} {:?}", self.areas);
        if key != self.key {
            self.restored.clear();
            self.key = key;
        }
        if let Some(i) = &self.icons {
            if let Some(saved) = self.data.files.get(&self.key).or_else(|| self.legacy.get(&legacy)) {
                let pending = saved.iter().filter(|(k, _)| !self.restored.contains(*k)).map(|(k, v)| (k.clone(), *v)).collect::<smooth_core::session::Places>();
                if !pending.is_empty() {
                    let now = i.places();
                    self.restored.extend(now.into_iter().map(|p| p.0));
                    i.put_back(&pending, (self.width, self.height));
                }
            }
        }
    }
    fn sync(&mut self, commit: bool) {
        if !self.loaded {
            return;
        }
        self.close();
        unsafe {
            let mut r = RECT::default();
            if GetClientRect(self.root, &mut r).is_err() || r.right < 100 || r.bottom < 100 {
                return;
            }
            self.width = r.right;
            self.height = r.bottom;
            self.dpi = GetDpiForWindow(self.root) as i32;
            self.screens();
            self.occupied.clear();
            if self.companion {
                self.paper = crate::desktop::paper(self.paper.take());
                self.occupied = crate::desk_icons::explorer_occupied();
            }
            if let Some(i) = &self.icons {
                let _ = ShowWindow(i.window, if self.data.hidden { SW_HIDE } else { SW_SHOWNOACTIVATE });
                let n = SendMessageW(self.list, LVM_GETITEMCOUNT, None, None).0;
                for index in 0..n {
                    let mut r = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
                    if SendMessageW(self.list, LVM_GETITEMRECT, Some(WPARAM(index as usize)), Some(LPARAM(&raw mut r as _))).0 != 0 {
                        self.occupied.push(Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, dpi: 96 });
                    }
                }
                if commit && n > 0 {
                    let places = i.places();
                    if places.len() == n as usize {
                        self.data.files.entry(self.key.clone()).or_default().extend(places);
                        self.save();
                    }
                }
            }
        }
        self.reflow();
    }
    fn reflow(&mut self) {
        self.clear_controls(true);
        let mut ids = if self.demo { vec![1, 2, 3] } else { vec![] };
        ids.extend(self.data.accounts.iter().filter(|(_, a)| a.visible).map(|(&id, _)| id));
        self.cells = widgets::arrange(&self.areas, &ids, self.data.cells.get(&self.key).unwrap_or(&BTreeMap::new()), &self.occupied);
        if self.data.hidden {
            self.update_region();
            return;
        }
        for (id, a) in self.cells.clone() {
            self.control(Part::Tile(id), a, &self.name(id));
        }
        self.update_region();
    }
    pub(super) fn update_region(&self) {
        if !self.companion || self.root.is_invalid() {
            return;
        }
        unsafe {
            let all = CreateRectRgn(0, 0, 0, 0);
            for c in &self.controls {
                let r = paint::rect(c.area);
                let one = CreateRectRgn(r.left, r.top, r.right, r.bottom);
                CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
                let _ = DeleteObject(one.into());
            }
            if let Some(g) = self.gesture.as_ref().and_then(|g| g.guide) {
                let r = paint::rect(g);
                let one = CreateRectRgn(r.left, r.top, r.right, r.bottom);
                CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
                let _ = DeleteObject(one.into());
            }
            SetWindowRgn(self.root, Some(all), true);
        }
    }
    pub(super) fn apply_theme(&mut self, light: bool) {
        self.look = paint::palette(light, self.contrast);
        for c in &self.controls {
            unsafe {
                let _ = InvalidateRect(Some(c.h), None, false);
            }
        }
    }
    fn clear_controls(&mut self, all: bool) {
        self.controls.retain(|c| {
            if !all && matches!(c.part, Part::Tile(_)) {
                return true;
            }
            unsafe {
                let _ = DestroyWindow(c.h);
            }
            false
        });
        if !all {
            self.update_region();
        }
    }
    fn control(&mut self, part: Part, area: Area, title: &str) {
        unsafe {
            let (class, style) = match part {
                Part::Body => (w!("EDIT"), WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32)),
                Part::Panel => (w!("STATIC"), WINDOW_STYLE(0)),
                _ => (w!("BUTTON"), WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as _)),
            };
            let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(title), WS_CHILD | WS_CLIPSIBLINGS | style, area.x, area.y, area.w, area.h, Some(self.root), None, None, None) else {
                return;
            };
            let _ = SetWindowSubclass(h, Some(input::child), SUB, 0);
            if matches!(part, Part::Body) {
                let _ = DeleteObject(self.font.into());
                self.font = paint::font(area.scale(14), false);
                SendMessageW(h, WM_SETFONT, Some(WPARAM(self.font.0 as _)), None);
            }
            self.controls.push(Control { h, part, area });
            let _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
    fn rebuild_panel(&mut self) {
        self.clear_controls(false);
        self.hot = None;
        let Some(a) = self.panel_area() else { return };
        self.control(Part::Panel, a, "");
        for b in self.buttons() {
            let name = if b.action == Action::Close { tr("Close").to_string() } else { b.name.clone() };
            let area = b.area;
            self.control(Part::Button(b), area, &name);
        }
        if let Some(body) = self.detail().map(|r| r.body.clone()) {
            self.control(Part::Body, self.reading_area(a), &body);
        }
        self.update_region();
        if let Some(h) = self.controls.iter().find(|c| matches!(c.part, Part::Body)).or_else(|| self.controls.iter().find(|c| matches!(c.part, Part::Button(_)))) {
            unsafe {
                if GetForegroundWindow() == self.root || IsChild(self.root, GetFocus()).as_bool() {
                    let _ = SetFocus(Some(h.h));
                }
            }
        }
    }
    fn focus(&self, id: u32) {
        if let Some(c) = self.controls.iter().find(|c| matches!(c.part,Part::Tile(i) if i==id)) {
            unsafe {
                let _ = SetFocus(Some(c.h));
            }
        }
    }
    fn toggle(&mut self) {
        self.close();
        self.data.hidden = !self.data.hidden;
        self.sync(false);
        self.save();
        unsafe {
            let _ = SetFocus(Some(if self.data.hidden || self.demo { self.root } else { self.list }));
        }
    }
}
const ADD: usize = 0x8800;
const TOGGLE: usize = 0x8900;
const EXISTING: usize = 0x9000;
impl App {
    pub(super) fn add_menu(&self, m: HMENU) {
        unsafe {
            let Ok(sub) = CreatePopupMenu() else { return };
            for (index, s) in Service::ALL.iter().enumerate() {
                let name = format!("{}  ·  {}", s.label(), s.provider());
                let _ = AppendMenuW(sub, MF_STRING, ADD + index, &HSTRING::from(name));
            }
            for (index, (id, a)) in self.data.accounts.iter().enumerate().filter(|(_, (_, a))| !a.visible) {
                let name = format!("{}  ·  #{}", a.service.provider(), id - 3);
                let _ = AppendMenuW(sub, MF_STRING, EXISTING + index, &HSTRING::from(name));
            }
            let _ = AppendMenuW(m, MF_POPUP, sub.0 as _, &HSTRING::from(tr("Add widget")));
        }
    }
    fn menu(&self, m: HMENU) {
        if !self.loaded {
            return;
        }
        unsafe {
            let Ok(sub) = CreatePopupMenu() else { return };
            for (index, s) in Service::ALL.iter().enumerate() {
                let name = format!("{}  ·  {}", s.label(), s.provider());
                let _ = AppendMenuW(sub, MF_STRING, ADD + index, &HSTRING::from(name));
            }
            for (index, (id, a)) in self.data.accounts.iter().enumerate().filter(|(_, (_, a))| !a.visible) {
                let name = format!("{}  ·  #{}", a.service.provider(), id - 3);
                let _ = AppendMenuW(sub, MF_STRING, EXISTING + index, &HSTRING::from(name));
            }
            let _ = InsertMenuW(m, 0, MF_BYPOSITION | MF_POPUP, sub.0 as _, &HSTRING::from(tr("Add widget")));
            let _ = InsertMenuW(m, 1, MF_BYPOSITION | MF_STRING, TOGGLE, &HSTRING::from(if self.data.hidden { tr("Show icons") } else { tr("Hide icons") }));
            let _ = InsertMenuW(m, 2, MF_BYPOSITION | MF_SEPARATOR, 0, None);
        }
    }
    fn command(&mut self, n: usize) {
        if n == TOGGLE {
            self.toggle();
            return;
        }
        let id = if n >= EXISTING {
            let Some((&id, a)) = self.data.accounts.iter_mut().nth(n - EXISTING) else { return };
            a.visible = true;
            id
        } else {
            let Some(&s) = Service::ALL.get(n.wrapping_sub(ADD)) else { return };
            let Some(id) = self.data.add(s) else {
                self.error("No space for another widget");
                return;
            };
            id
        };
        self.data.hidden = false;
        self.sync(false);
        self.save();
        if self.cells.contains_key(&id) {
            self.open(id, false, false)
        } else {
            self.error("No space for another widget")
        }
    }
}
pub(crate) fn extend(m: HMENU) {
    with(|a| a.menu(m));
}
/// Retain the shell's drawing of item images, overlays, labels and drop highlights.
/// Add a focus rim only after it has painted the selected file.
pub(crate) unsafe fn notification(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let (list, accent, contrast) = with(|a| (a.list, a.look.accent, a.contrast))?;
    unsafe {
        let hdr = (l.0 as *const NMHDR).as_ref()?;
        if hdr.hwndFrom != list {
            return None;
        }
        match hdr.code {
            LVN_INSERTITEM | LVN_DELETEITEM | LVN_DELETEALLITEMS => {
                changed(false);
                None
            }
            NM_CUSTOMDRAW if !contrast => {
                let result = DefSubclassProc(h, m, w, l);
                let draw = &*(l.0 as *const NMCUSTOMDRAW);
                let extra = match draw.dwDrawStage {
                    CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW,
                    CDDS_ITEMPREPAINT if draw.uItemState.contains(CDIS_SELECTED) => CDRF_NOTIFYPOSTPAINT,
                    CDDS_ITEMPOSTPAINT if draw.uItemState.contains(CDIS_SELECTED) => {
                        let before = SetDCBrushColor(draw.hdc, COLORREF(accent));
                        FrameRect(draw.hdc, &draw.rc, HBRUSH(GetStockObject(DC_BRUSH).0));
                        SetDCBrushColor(draw.hdc, before);
                        0
                    }
                    _ => 0,
                };
                Some(LRESULT(result.0 | extra as isize))
            }
            _ => None,
        }
    }
}
pub(crate) fn command(id: u32) -> bool {
    id >= ADD as u32 && with(|a| a.command(id as usize)).is_some()
}
pub(crate) fn changed(commit: bool) {
    with(|app| unsafe {
        if commit {
            post(app.root, SYNC)
        } else {
            SetTimer(Some(app.root), RECONCILE, 250, None);
        }
    });
}
pub(crate) fn active() -> bool {
    with(|a| a.loaded).unwrap_or(false)
}
pub(crate) fn owns(h: HWND) -> bool {
    with(|a| a.controls.iter().any(|c| c.h == h)).unwrap_or(false)
}
pub(crate) fn begin(root: HWND, icons: Option<Icons>, light: bool) -> bool {
    begin_mode(root, icons, light, false)
}
fn begin_mode(root: HWND, icons: Option<Icons>, light: bool, companion: bool) -> bool {
    unsafe {
        let app = App::with_mode(root, icons, light, companion);
        if !app.demo && !app.companion && (app.list.is_invalid() || !SetWindowSubclass(app.list, Some(input::list), SUB, 0).as_bool()) {
            return false;
        }
        if !SetWindowSubclass(root, Some(input::host), SUB, 0).as_bool() {
            return false;
        }
        let _ = WTSRegisterSessionNotification(root, NOTIFY_FOR_THIS_SESSION);
        APP.set(Some(app));
        true
    }
}
pub(crate) fn retheme(light: bool) {
    with(|a| a.apply_theme(light));
}
pub(crate) fn end(root: HWND) {
    let detached = APP.with(|slot| slot.borrow_mut().take());
    let Some(mut app) = detached else { return };
    app.close();
    app.clear_controls(true);
    unsafe {
        if let Some(icons) = &app.icons {
            let _ = ShowWindow(icons.window, SW_SHOWNOACTIVATE);
        }
        if !app.list.is_invalid() {
            let _ = RemoveWindowSubclass(app.list, Some(input::list), SUB);
        }
        let _ = RemoveWindowSubclass(root, Some(input::host), SUB);
        let _ = WTSUnRegisterSessionNotification(root);
    }
}
unsafe extern "system" fn companion_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_WINDOWPOSCHANGING => {
                let p = &mut *(l.0 as *mut WINDOWPOS);
                p.hwndInsertAfter = HWND_BOTTOM;
                p.flags &= !SWP_NOZORDER;
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                let r = crate::desktop::everything();
                let _ = SetWindowPos(h, Some(HWND_BOTTOM), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
                DefWindowProcW(h, msg, w, l)
            }
            WM_ERASEBKGND => {
                with(|app| app.background(HDC(w.0 as _)));
                LRESULT(1)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = COMPANION.compare_exchange(util::id(h), 0, Ordering::SeqCst, Ordering::SeqCst);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
/// Optional desktop widgets alongside Explorer (no injection; bottom-pinned window clipped to widget tiles).
pub(crate) fn set_companion(on: bool, light: bool) {
    let existing = util::hwnd(COMPANION.load(Ordering::SeqCst));
    if !on {
        let old = util::hwnd(COMPANION.swap(0, Ordering::SeqCst));
        if !old.is_invalid() {
            unsafe {
                let _ = PostMessageW(Some(old), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    if !existing.is_invalid() {
        unsafe {
            let _ = PostMessageW(Some(existing), RETHEME, WPARAM(usize::from(light)), LPARAM(0));
        }
        return;
    }
    let _ = std::thread::Builder::new().name("desktop-widgets".into()).spawn(move || unsafe {
        if OleInitialize(None).is_err() {
            return;
        }
        let Ok(hi) = GetModuleHandleW(None) else { return };
        let class = w!("ShelliteDesktopWidgets");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(companion_proc),
            style: CS_DBLCLKS,
            hInstance: hi.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let r = crate::desktop::everything();
        let Ok(root) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!("Shellite Widgets"),
            WS_POPUP | WS_CLIPCHILDREN,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(hi.into()),
            None,
        ) else {
            return;
        };
        if COMPANION.compare_exchange(0, util::id(root), Ordering::SeqCst, Ordering::SeqCst).is_err() {
            let _ = DestroyWindow(root);
            return;
        }
        let excluded = BOOL(1);
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(root, windows::Win32::Graphics::Dwm::DWMWA_EXCLUDED_FROM_PEEK, (&raw const excluded).cast(), 4);
        SetWindowRgn(root, Some(CreateRectRgn(0, 0, 0, 0)), false);
        if !begin_mode(root, None, light, true) {
            let _ = DestroyWindow(root);
            return;
        }
        let _ = ShowWindow(root, SW_SHOWNOACTIVATE);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}
unsafe extern "system" fn demo_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_ERASEBKGND => {
                with(|app| app.background(HDC(w.0 as _)));
                LRESULT(1)
            }
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOZORDER);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}
/// Standalone and offline. Does not acquire the shell mutex, enumerate files or run startup actions.
pub fn demo(args: &[String]) -> Result<()> {
    unsafe {
        OleInitialize(None)?;
        let light = args.iter().any(|s| s == "light");
        for s in args {
            if smooth_core::i18n::find(s).is_some() {
                smooth_core::i18n::set_language(s);
            }
        }
        if args.first().is_some_and(|s| s == "render") {
            let path = PathBuf::from(args.get(2).ok_or(E_INVALIDARG)?);
            let mut app = App::new(HWND::default(), None, light);
            app.data = sample();
            app.dpi = 144;
            app.width = 1320;
            app.height = 930;
            app.screens();
            app.cells = widgets::arrange(&app.areas, &[1, 2, 3, 4, 5, 6], &BTreeMap::new(), &[]);
            let view = args[1].as_str();
            let id = match view {
                "icons" => 0,
                "mail" | "message" => 4,
                "github" | "reviews" => 5,
                "calendar" | "event" => 6,
                _ => return Err(E_INVALIDARG.into()),
            };
            if id > 0 {
                let reviews = view == "reviews";
                let rows = widgets::sample(app.data.accounts[&id].service, reviews);
                app.panel = Panel { id, rows, reviews, index: matches!(view, "message" | "event").then_some(0), ..Default::default() };
            }
            return paint::render(&mut app, &path);
        }
        let name = w!("ShelliteWidgetDemo");
        let wc = WNDCLASSW { lpfnWndProc: Some(demo_proc), style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW, lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&wc);
        let root = CreateWindowExW(Default::default(), name, w!("Shellite  ·  Demo"), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 980, 760, None, None, None, None)?;
        if !begin(root, None, light) {
            return Err(E_FAIL.into());
        }
        let _ = ShowWindow(root, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
