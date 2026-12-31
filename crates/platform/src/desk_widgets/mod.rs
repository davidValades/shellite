//! Optional desktop companion to IShellView and layered per-pixel-alpha desktop widgets.
//! Files remain owned by the shell view; widgets use Direct2D + UpdateLayeredWindow with zero idle polling.
mod input;
mod paint;
#[cfg(test)]
mod tests;
use crate::{desk_account, desk_icons::Icons, desk_menu, desk_select, util};
use smooth_core::{
    i18n::tr,
    session::Arrangements,
    store,
    widgets::{self, Area, Layout, Point, Row, Service, ServiceKind, TileSize, TileStyle},
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicIsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
        Arc, Mutex,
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
const CMD: u32 = READY + 4;
const RECONCILE: usize = 0x539;
const SUB: usize = 0x425;

static COMPANION: AtomicIsize = AtomicIsize::new(0);
static ACTIVE_ROOT: AtomicIsize = AtomicIsize::new(0);
static SUMMARY: Mutex<Option<Summary>> = Mutex::new(None);
static PENDING_CMDS: Mutex<Vec<Command>> = Mutex::new(Vec::new());

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static MENU_OPEN: Cell<bool> = const { Cell::new(false) };
    static MENU_SIGNS: RefCell<Vec<(u32, char)>> = const { RefCell::new(Vec::new()) };
}

/// Live summary read by Settings and the bar menu with zero disk I/O while running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub mail: bool,
    pub github: bool,
    pub calendar: bool,
    pub size: TileSize,
    pub style: TileStyle,
    pub show_label: bool,
    pub hidden: bool,
}

impl Default for Summary {
    fn default() -> Self {
        Self { mail: true, github: true, calendar: true, size: TileSize::Medium, style: TileStyle::Clean, show_label: true, hidden: false }
    }
}

impl Summary {
    fn from_layout(data: &Layout) -> Self {
        Self {
            mail: data.has_visible(ServiceKind::Mail),
            github: data.has_visible(ServiceKind::GitHub),
            calendar: data.has_visible(ServiceKind::Calendar),
            size: data.size,
            style: data.style,
            show_label: data.show_label,
            hidden: data.hidden,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    ToggleKind(ServiceKind, bool),
    SetSize(TileSize),
    SetStyle(TileStyle),
    SetLabels(bool),
    SetHidden(bool),
}

pub fn summary() -> Summary {
    if let Ok(guard) = SUMMARY.lock() {
        if let Some(s) = guard.as_ref() {
            return s.clone();
        }
    }
    let path = util::data_dir().join("desktop-native-v1.json");
    let data = settings(&path, false).unwrap_or_else(default_widgets);
    let data = if !data.initialized && data.accounts.is_empty() { default_widgets() } else { data };
    let s = Summary::from_layout(&data);
    if let Ok(mut guard) = SUMMARY.lock() {
        *guard = Some(s.clone());
    }
    s
}

pub fn send_command(cmd: Command) {
    let target = {
        let c = util::hwnd(COMPANION.load(Ordering::SeqCst));
        if !c.is_invalid() {
            c
        } else {
            util::hwnd(ACTIVE_ROOT.load(Ordering::SeqCst))
        }
    };
    if !target.is_invalid() {
        if let Ok(mut guard) = SUMMARY.lock() {
            if let Some(s) = guard.as_mut() {
                match cmd {
                    Command::ToggleKind(ServiceKind::Mail, on) => {
                        s.mail = on;
                        if on {
                            s.hidden = false;
                        }
                    }
                    Command::ToggleKind(ServiceKind::GitHub, on) => {
                        s.github = on;
                        if on {
                            s.hidden = false;
                        }
                    }
                    Command::ToggleKind(ServiceKind::Calendar, on) => {
                        s.calendar = on;
                        if on {
                            s.hidden = false;
                        }
                    }
                    Command::SetSize(sz) => s.size = sz,
                    Command::SetStyle(st) => s.style = st,
                    Command::SetLabels(on) => s.show_label = on,
                    Command::SetHidden(h) => s.hidden = h,
                }
            }
        }
        if let Ok(mut q) = PENDING_CMDS.lock() {
            q.push(cmd);
        }
        post(target, CMD);
        return;
    }
    // Widgets layer is currently off: apply directly to the saved layout so turning it on reflects the choice.
    let path = util::data_dir().join("desktop-native-v1.json");
    let mut data = settings(&path, false).unwrap_or_default();
    if !data.initialized && data.accounts.is_empty() {
        data = default_widgets();
    }
    apply_layout_cmd(&mut data, cmd);
    let _ = store::save(&path, &data);
    publish_summary(&data);
}

fn publish_summary(data: &Layout) {
    if let Ok(mut guard) = SUMMARY.lock() {
        *guard = Some(Summary::from_layout(data));
    }
}

fn apply_layout_cmd(data: &mut Layout, cmd: Command) {
    match cmd {
        Command::ToggleKind(kind, on) => data.set_kind_visible(kind, on),
        Command::SetSize(size) => data.set_global_size(size),
        Command::SetStyle(style) => data.set_global_style(style),
        Command::SetLabels(on) => data.set_global_label(on),
        Command::SetHidden(hidden) => {
            data.initialized = true;
            data.hidden = hidden;
        }
    }
}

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
    scroll: f32,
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

#[derive(Clone)]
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
}

struct Control {
    h: HWND,
    part: Part,
    area: Area,
}

struct Gesture {
    id: u32,
    start: Point,
    grab: Point,
    guide: Option<Area>,
    guide_state: paint::DropState,
    ghost_win: HWND,
    guide_win: HWND,
    ghost_dpi: i32,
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
    d2d: Option<paint::D2d>,
    areas: Vec<Area>,
    key: String,
    legacy: Arrangements,
    restored: BTreeSet<String>,
    occupied: Vec<Area>,
    data: Layout,
    cells: BTreeMap<u32, Area>,
    selected: BTreeSet<u32>,
    hover_tile: Option<u32>,
    gesture: Option<Gesture>,
    panel: Panel,
    panel_win: HWND,
    panel_buttons: Vec<Button>,
    panel_focus: Option<Action>,
    controls: Vec<Control>,
    font: HFONT,
    hot: Option<Action>,
    pressed_action: Option<Action>,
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
        self.destroy_drag_overlays();
        if !self.panel_win.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.panel_win);
            }
            self.panel_win = HWND::default();
        }
        for c in self.controls.drain(..) {
            unsafe {
                let _ = DestroyWindow(c.h);
            }
        }
        unsafe {
            for h in self.stock.drain(..) {
                let _ = DestroyIcon(h);
            }
            let _ = DeleteObject(self.font.into());
        }
    }
}

pub(crate) fn high_contrast() -> bool {
    let mut contrast = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as _, ..Default::default() };
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETHIGHCONTRAST, contrast.cbSize, Some((&raw mut contrast).cast()), Default::default());
    }
    contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
}

fn default_widgets() -> Layout {
    let mut data = Layout::default();
    for s in [Service::Gmail, Service::GitHub, Service::GoogleCalendar] {
        let _ = data.add(s);
    }
    data.initialized = true;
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
        Ok(bytes) => {
            let mut l: Layout = serde_json::from_slice(&bytes).ok()?;
            // Existing saved layouts from earlier versions already chose their widgets.
            if !l.accounts.is_empty() || !l.cells.is_empty() {
                l.initialized = true;
            }
            l
        }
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
        let contrast = high_contrast();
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
            d2d: paint::D2d::new().ok(),
            areas: vec![],
            key: String::new(),
            legacy: Default::default(),
            restored: Default::default(),
            occupied: vec![],
            data: Layout::default(),
            cells: Default::default(),
            selected: Default::default(),
            hover_tile: None,
            gesture: None,
            panel: Panel::default(),
            panel_win: HWND::default(),
            panel_buttons: vec![],
            panel_focus: None,
            controls: vec![],
            font: HFONT::default(),
            hot: None,
            pressed_action: None,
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
            let legacy = if demo { Some(Arrangements::new()) } else { crate::desktop::layouts_patiently() };
            // Not known, and nothing newer to go by: do not start from the places that Windows gives them.
            let data = data.filter(|d| legacy.is_some() || !d.files.is_empty());
            report(Reply::Settings(data, legacy.unwrap_or_default()));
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

    pub(super) fn to_screen(&self, p: Point) -> Point {
        if self.companion {
            unsafe { (p.0 + GetSystemMetrics(SM_XVIRTUALSCREEN), p.1 + GetSystemMetrics(SM_YVIRTUALSCREEN)) }
        } else {
            let mut pt = POINT { x: p.0, y: p.1 };
            unsafe {
                let _ = ClientToScreen(self.root, &mut pt);
            }
            (pt.x, pt.y)
        }
    }

    pub(super) fn to_client(&self, p: Point) -> Point {
        if self.companion {
            unsafe { (p.0 - GetSystemMetrics(SM_XVIRTUALSCREEN), p.1 - GetSystemMetrics(SM_YVIRTUALSCREEN)) }
        } else {
            let mut pt = POINT { x: p.0, y: p.1 };
            unsafe {
                let _ = ScreenToClient(self.root, &mut pt);
            }
            (pt.x, pt.y)
        }
    }

    fn save(&mut self) {
        if !self.demo {
            publish_summary(&self.data);
        }
        if let Some(tx) = &self.writes {
            self.dirty = tx.try_send(self.data.clone()).is_err();
        }
    }

    fn process_commands(&mut self) {
        if !self.loaded {
            return;
        }
        let cmds: Vec<Command> = PENDING_CMDS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        if cmds.is_empty() {
            return;
        }
        self.close();
        for cmd in cmds {
            apply_layout_cmd(&mut self.data, cmd);
        }
        self.save();
        self.sync(false);
    }

    fn replies(&mut self) {
        while let Ok(reply) = self.answers.try_recv() {
            match reply {
                Reply::Settings(Some(mut data), legacy) => {
                    let mut seeded = false;
                    if !self.demo && !data.initialized && data.accounts.is_empty() {
                        data = default_widgets();
                        seeded = true;
                    }
                    self.data = data;
                    self.legacy = legacy;
                    self.loaded = true;
                    if !self.demo {
                        publish_summary(&self.data);
                    }
                    self.sync(false);
                    if seeded {
                        self.save();
                    }
                    self.process_commands();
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
                        self.repaint_tile(id);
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
                        self.repaint_tile(id);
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

    pub(super) fn name(&self, id: u32) -> String {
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

    pub(super) fn panel_header(&self) -> (Option<&'static str>, String, String) {
        let p = &self.panel;
        if let Some(acc) = self.data.accounts.get(&p.id) {
            let alias = if self.demo { "demo@example.com".to_string() } else { format!("{}  ·  #{}", acc.service.provider(), p.id - 3) };
            (Some(acc.service.art()), acc.service.label().into(), alias)
        } else {
            (None, tr("Desktop").into(), tr("Demo").into())
        }
    }

    fn close(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.serial += 1;
        self.panel = Panel::default();
        self.hot = None;
        self.pressed_action = None;
        self.panel_focus = None;
        self.panel_buttons.clear();
        if !self.panel_win.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.panel_win);
            }
            self.panel_win = HWND::default();
        }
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
            self.repaint_tile(id);
            if reopen && self.data.accounts.contains_key(&id) {
                self.open(id, false, false);
            }
        } else if self.jobs.as_ref().is_none_or(|j| j.try_send(Job::Forget(id)).is_err()) {
            self.error("Try again")
        }
    }

    pub(super) fn invoke(&mut self, action: Action) {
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
                self.panel.scroll = 0.0;
                self.rebuild_panel();
            }
            Action::Back => {
                self.panel.index = None;
                self.panel.scroll = 0.0;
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

    pub(super) fn detail(&self) -> Option<&Row> {
        self.panel.rows.get(self.panel.index?)
    }

    pub(super) fn panel_area(&self) -> Option<Area> {
        let r = *self.cells.get(&self.panel.id)?;
        let screen = *self.areas.iter().find(|a| a.contains(r.center()))?;
        let mut p = screen.panel(r);
        p.dpi = p.dpi.min(p.w * 96 / 404).min(p.h * 96 / 396).max(1);
        p.w = p.scale(404);
        p.h = p.scale(396);
        Some(p)
    }

    pub(super) fn buttons(&self) -> Vec<Button> {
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
            add(Nothing, 14, 72, 376, 56, "", false, Some(r));
            add(Back, 16, 350, 118, 34, tr("Back"), false, None);
            if r.url.is_some() {
                add(Visit, 168, 350, 220, 34, tr("Open on GitHub"), true, None);
            }
        } else if let Some(acc) = account {
            let gh = acc.service == Service::GitHub;
            if gh && acc.linked {
                add(Tab(false), 16, 74, 182, 30, tr("Repositories"), !p.reviews, None);
                add(Tab(true), 206, 74, 182, 30, tr("Reviews"), p.reviews, None);
            }
            for (i, row) in p.rows.iter().enumerate() {
                let height = if gh { 55 } else { 64 };
                add(Read(i), 12, if gh { 110 } else { 74 } + height * i as i32, 380, height, "", false, Some(row));
            }
            if !p.linking {
                if acc.linked {
                    if p.status == tr("Link the account again") {
                        add(Link, 16, 350, 164, 34, tr("Link account"), true, None);
                    } else {
                        add(Refresh, 16, 350, 128, 34, tr("Refresh"), false, None);
                    }
                    add(Unlink, 198, 350, 190, 34, tr("Unlink account"), false, None);
                } else {
                    add(Link, 16, 350, 372, 34, if self.demo { tr("Use demo account") } else { tr("Link account") }, true, None);
                }
            }
        }
        add(Close, 356, 16, 32, 32, tr("Close"), false, None);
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
            if self.companion {
                let r = crate::desktop::everything();
                self.width = r.right - r.left;
                self.height = r.bottom - r.top;
                self.dpi = GetDpiForWindow(self.root).max(96) as i32;
            } else {
                let mut r = RECT::default();
                if GetClientRect(self.root, &mut r).is_err() || r.right < 100 || r.bottom < 100 {
                    return;
                }
                self.width = r.right;
                self.height = r.bottom;
                self.dpi = GetDpiForWindow(self.root).max(96) as i32;
            }
            self.screens();
            self.occupied.clear();
            if self.companion {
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

    pub(super) fn reflow(&mut self) {
        self.clear_controls(true);
        let mut ids = if self.demo { vec![1, 2, 3] } else { vec![] };
        ids.extend(self.data.accounts.iter().filter(|(_, a)| a.visible).map(|(&id, _)| id));
        let data = &self.data;
        self.cells = widgets::arrange_for(&self.areas, &ids, data.cells.get(&self.key).unwrap_or(&BTreeMap::new()), &self.occupied, |id| (data.tile_size(id), data.tile_label(id)));
        if self.data.hidden {
            return;
        }
        for (id, a) in self.cells.clone() {
            if self.companion {
                self.spawn_layered_tile(id, a);
            } else {
                self.control(Part::Tile(id), a, &self.name(id));
            }
        }
    }

    fn spawn_layered_tile(&mut self, id: u32, area: Area) {
        unsafe {
            let Ok(hi) = GetModuleHandleW(None) else { return };
            let class = w!("ShelliteWidgetTile");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(input::layered_tile_proc),
                style: CS_DBLCLKS,
                hInstance: hi.into(),
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let (sx, sy) = self.to_screen((area.x, area.y));
            let Ok(h) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, &HSTRING::from(self.name(id)), WS_POPUP, sx, sy, area.w, area.h, None, None, Some(hi.into()), None)
            else {
                return;
            };
            let excluded = BOOL(1);
            let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_EXCLUDED_FROM_PEEK, (&raw const excluded).cast(), 4);
            self.controls.push(Control { h, part: Part::Tile(id), area });
            self.repaint_tile(id);
            let _ = SetWindowPos(h, Some(HWND_BOTTOM), sx, sy, area.w, area.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    pub(super) fn repaint_tile(&mut self, id: u32) {
        let Some((h, a)) = self.controls.iter().find(|c| matches!(c.part, Part::Tile(i) if i == id)).map(|c| (c.h, c.area)) else { return };
        if self.companion {
            let (sx, sy) = self.to_screen((a.x, a.y));
            let name = self.name(id);
            let focus = unsafe { GetFocus() == h };
            let spec = self.tile_draw(id, a, &name, focus);
            let alpha = if spec.dragging_origin { 76 } else { 255 };
            if let Some(d2d) = self.d2d.as_mut() {
                d2d.present_layered(h, (sx, sy), (a.w, a.h), alpha, |d| d.draw_tile(&spec));
            }
        } else {
            unsafe {
                let _ = InvalidateRect(Some(h), None, false);
            }
        }
    }

    pub(super) fn repaint_all_tiles(&mut self) {
        let ids: Vec<u32> = self
            .controls
            .iter()
            .filter_map(|c| match c.part {
                Part::Tile(id) => Some(id),
                _ => None,
            })
            .collect();
        for id in ids {
            self.repaint_tile(id);
        }
    }

    pub(super) fn repaint_panel(&mut self) {
        if self.companion {
            if self.panel_win.is_invalid() {
                return;
            }
            let Some(a) = self.panel_area() else { return };
            let (sx, sy) = self.to_screen((a.x, a.y));
            let pad = paint::PANEL_PAD;
            let (art, title, subtitle) = self.panel_header();
            let status = self.panel.status.clone();
            let detail_body = self.detail().map(|r| r.body.clone());
            let buttons = self.panel_buttons.clone();
            let spec = paint::PanelDraw {
                art,
                title: &title,
                subtitle: &subtitle,
                status: &status,
                detail_body: detail_body.as_deref(),
                detail_scroll: self.panel.scroll,
                buttons: &buttons,
                hot: self.hot,
                pressed: self.pressed_action,
                focused: self.panel_focus,
                look: self.look,
                contrast: self.contrast,
                panel_area: a,
                origin_x: a.x,
                origin_y: a.y,
                pad,
            };
            if let Some(d2d) = self.d2d.as_mut() {
                d2d.present_layered(self.panel_win, (sx - pad, sy - pad), (a.w + pad * 2, a.h + pad * 2), 255, |d| d.draw_panel(&spec));
            }
        } else {
            for c in &self.controls {
                if !matches!(c.part, Part::Tile(_)) {
                    unsafe {
                        let _ = InvalidateRect(Some(c.h), None, false);
                    }
                }
            }
        }
    }

    pub(super) fn apply_theme(&mut self, light: bool) {
        self.look = paint::palette(light, self.contrast);
        self.repaint_all_tiles();
        self.repaint_panel();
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
    }

    fn control(&mut self, part: Part, area: Area, title: &str) {
        unsafe {
            let (class, style) = match part {
                Part::Panel => (w!("STATIC"), WINDOW_STYLE(0)),
                _ => (w!("BUTTON"), WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as _)),
            };
            let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), class, &HSTRING::from(title), WS_CHILD | WS_CLIPSIBLINGS | style, area.x, area.y, area.w, area.h, Some(self.root), None, None, None) else {
                return;
            };
            let _ = SetWindowSubclass(h, Some(input::child), SUB, 0);
            self.controls.push(Control { h, part, area });
            let _ = SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }

    fn rebuild_panel(&mut self) {
        self.clear_controls(false);
        if !self.panel_win.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.panel_win);
            }
            self.panel_win = HWND::default();
        }
        self.hot = None;
        self.pressed_action = None;
        self.panel_focus = None;
        let Some(a) = self.panel_area() else { return };
        self.panel_buttons = self.buttons();

        if self.companion {
            unsafe {
                let Ok(hi) = GetModuleHandleW(None) else { return };
                let class = w!("ShelliteWidgetPanel");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(input::layered_panel_proc),
                    style: CS_DBLCLKS,
                    hInstance: hi.into(),
                    lpszClassName: class,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let pad = paint::PANEL_PAD;
                let (sx, sy) = self.to_screen((a.x, a.y));
                let Ok(h) = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    class,
                    w!("Shellite Widget"),
                    WS_POPUP,
                    sx - pad,
                    sy - pad,
                    a.w + pad * 2,
                    a.h + pad * 2,
                    None,
                    None,
                    Some(hi.into()),
                    None,
                ) else {
                    return;
                };
                self.panel_win = h;
                self.repaint_panel();
                let _ = ShowWindow(h, SW_SHOW);
                let _ = SetForegroundWindow(h);
            }
            return;
        }

        // Demo / shell-alone mode: child controls on root so UI Automation and private_desktop tests work.
        self.control(Part::Panel, a, "");
        for b in self.panel_buttons.clone() {
            let name = if b.action == Action::Close { tr("Close").to_string() } else { b.name.clone() };
            let area = b.area;
            self.control(Part::Button(b), area, &name);
        }
        if let Some(h) = self.controls.iter().find(|c| matches!(c.part, Part::Button(_))) {
            unsafe {
                if GetForegroundWindow() == self.root || IsChild(self.root, GetFocus()).as_bool() {
                    let _ = SetFocus(Some(h.h));
                }
            }
        }
    }

    pub(super) fn destroy_drag_overlays(&mut self) {
        if let Some(g) = &mut self.gesture {
            unsafe {
                if !g.ghost_win.is_invalid() {
                    let _ = DestroyWindow(g.ghost_win);
                    g.ghost_win = HWND::default();
                }
                if !g.guide_win.is_invalid() {
                    let _ = DestroyWindow(g.guide_win);
                    g.guide_win = HWND::default();
                }
            }
        }
    }

    pub(super) fn focus(&self, id: u32) {
        if let Some(c) = self.controls.iter().find(|c| matches!(c.part, Part::Tile(i) if i == id)) {
            unsafe {
                let _ = SetFocus(Some(c.h));
            }
        }
    }

    fn toggle(&mut self) {
        self.close();
        self.data.initialized = true;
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
const KIND_TOGGLE: usize = 0x9100;
const SIZE_BASE: usize = 0x9200;
const STYLE_BASE: usize = 0x9300;
const LABEL_TOGGLE: usize = 0x9400;

impl App {
    pub(super) fn populate_widget_menu(&self, m: HMENU, signs: &mut Vec<(u32, char)>) {
        unsafe {
            let Ok(widgets_sub) = CreatePopupMenu() else { return };
            for (idx, kind) in ServiceKind::ALL.iter().enumerate() {
                let id = KIND_TOGGLE + idx;
                let flags = MF_STRING | if self.data.has_visible(*kind) { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
                let _ = AppendMenuW(widgets_sub, flags, id, &HSTRING::from(kind.label()));
            }
            let _ = AppendMenuW(widgets_sub, MF_SEPARATOR, 0, None);
            let Ok(add_sub) = CreatePopupMenu() else { return };
            for (index, s) in Service::ALL.iter().enumerate() {
                let name = format!("{}  ·  {}", s.label(), s.provider());
                let _ = AppendMenuW(add_sub, MF_STRING, ADD + index, &HSTRING::from(name));
            }
            for (index, (id, a)) in self.data.accounts.iter().enumerate().filter(|(_, (_, a))| !a.visible) {
                let name = format!("{}  ·  #{}", a.service.provider(), id - 3);
                let _ = AppendMenuW(add_sub, MF_STRING, EXISTING + index, &HSTRING::from(name));
            }
            let _ = AppendMenuW(widgets_sub, MF_POPUP, add_sub.0 as _, &HSTRING::from(tr("Add widget")));
            signs.push((add_sub.0 as u32, '\u{E710}'));
            let _ = AppendMenuW(m, MF_POPUP, widgets_sub.0 as _, &HSTRING::from(tr("Widgets")));
            signs.push((widgets_sub.0 as u32, '\u{E71D}'));
        }
    }

    fn menu(&self, m: HMENU) {
        if !self.loaded {
            return;
        }
        unsafe {
            let Ok(sub) = CreatePopupMenu() else { return };
            for (idx, kind) in ServiceKind::ALL.iter().enumerate() {
                let flags = MF_STRING | if self.data.has_visible(*kind) { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
                let _ = AppendMenuW(sub, flags, KIND_TOGGLE + idx, &HSTRING::from(kind.label()));
            }
            let _ = AppendMenuW(sub, MF_SEPARATOR, 0, None);
            for (index, s) in Service::ALL.iter().enumerate() {
                let name = format!("{}  ·  {}", s.label(), s.provider());
                let _ = AppendMenuW(sub, MF_STRING, ADD + index, &HSTRING::from(name));
            }
            for (index, (id, a)) in self.data.accounts.iter().enumerate().filter(|(_, (_, a))| !a.visible) {
                let name = format!("{}  ·  #{}", a.service.provider(), id - 3);
                let _ = AppendMenuW(sub, MF_STRING, EXISTING + index, &HSTRING::from(name));
            }
            let _ = InsertMenuW(m, 0, MF_BYPOSITION | MF_POPUP, sub.0 as _, &HSTRING::from(tr("Widgets")));
            let _ = InsertMenuW(m, 1, MF_BYPOSITION | MF_STRING, TOGGLE, &HSTRING::from(if self.data.hidden { tr("Show icons") } else { tr("Hide icons") }));
            let _ = InsertMenuW(m, 2, MF_BYPOSITION | MF_SEPARATOR, 0, None);
        }
    }

    pub(super) fn command(&mut self, n: usize) {
        if n == TOGGLE {
            self.toggle();
            return;
        }
        if (KIND_TOGGLE..KIND_TOGGLE + ServiceKind::ALL.len()).contains(&n) {
            let kind = ServiceKind::ALL[n - KIND_TOGGLE];
            let next = !self.data.has_visible(kind);
            self.data.set_kind_visible(kind, next);
            self.sync(false);
            self.save();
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
    with(|a| a.panel_win == h || a.controls.iter().any(|c| c.h == h)).unwrap_or(false)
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
        if !app.demo {
            ACTIVE_ROOT.store(util::id(root), Ordering::SeqCst);
        }
        APP.set(Some(app));
        true
    }
}

pub(crate) fn retheme(light: bool) {
    with(|a| a.apply_theme(light));
}

pub(crate) fn end(root: HWND) {
    let _ = ACTIVE_ROOT.compare_exchange(util::id(root), 0, Ordering::SeqCst, Ordering::SeqCst);
    let detached = APP.with(|slot| slot.borrow_mut().take());
    let Some(mut app) = detached else { return };
    // In the middle of a rectangle, that would stay on the glass.
    if app.gesture.is_some() {
        app.finish(None);
    }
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
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = COMPANION.compare_exchange(util::id(h), 0, Ordering::SeqCst, Ordering::SeqCst);
                let _ = ACTIVE_ROOT.compare_exchange(util::id(h), 0, Ordering::SeqCst, Ordering::SeqCst);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, w, l),
        }
    }
}

/// Optional desktop widgets alongside Explorer (no injection; per-pixel alpha layered windows).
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
        let Ok(root) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!("Shellite Widgets"), WS_POPUP, 0, 0, 1, 1, None, None, Some(hi.into()), None) else {
            return;
        };
        if COMPANION.compare_exchange(0, util::id(root), Ordering::SeqCst, Ordering::SeqCst).is_err() {
            let _ = DestroyWindow(root);
            return;
        }
        if !begin_mode(root, None, light, true) {
            let _ = DestroyWindow(root);
            return;
        }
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
            let data = &app.data;
            app.cells = widgets::arrange_for(&app.areas, &[1, 2, 3, 4, 5, 6], &BTreeMap::new(), &[], |id| (data.tile_size(id), data.tile_label(id)));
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
