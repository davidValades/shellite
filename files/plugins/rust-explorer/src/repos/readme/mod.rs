//! The document, its location and visible images belong to one side panel.
mod image;
mod local;
mod parse;
mod remote;
mod view;

use super::*;
use parse::Document;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action { Readme, Branches, Site, Link(usize), Copy(usize), Back, Editor }

pub(crate) struct Book { path: PathBuf, print: u64, document: Document }
pub(crate) enum Reply {
    Home(Option<PathBuf>, Option<Book>),
    Site(Option<remote::Site>),
    Page(usize, Book, String, bool),
    Folder(usize, PathBuf),
    Picture(usize, usize, Option<image::Pixels>),
}
#[derive(Default)]
pub(super) struct Reader {
    home: Option<PathBuf>,
    site: Option<remote::Site>,
    book: Option<Book>,
    back: Vec<(PathBuf, usize, i32)>,
    ticket: usize,
    view: RefCell<Viewport>,
}

#[derive(Default)]
struct Viewport {
    first: usize,
    offset: i32,
    bottom: bool,
    hits: Vec<(RECT, Action)>,
    images: HashMap<usize, Option<image::Pixels>>,
    heights: HashMap<usize, i32>,
    /// Of the blocks in sight: measuring their words takes longer than drawing them.
    layouts: HashMap<usize, view::Layout>,
    pending: Option<usize>,
    layout: (i32, i32, u32, &'static str),
    wheel: i32,
}

fn book(root: &Path, path: &Path, stop: &dyn Fn() -> bool) -> Option<Book> {
    let (text, cut) = local::read(root, path)?;
    if stop() || text.trim().is_empty() { return None; }
    let document = parse::parse(&text, cut, stop);
    let print = { let mut h = std::hash::DefaultHasher::new(); std::hash::Hash::hash(&text, &mut h); std::hash::Hasher::finish(&h) };
    (!stop() && (document.cut || !document.blocks.is_empty())).then(|| Book { path: path.into(), print, document })
}

fn preference() -> PathBuf { place_file().with_file_name("git-pane-branches") }
pub(super) fn remember(branches: bool) {
    let file = preference();
    if branches {
        if let Some(dir) = file.parent() { let _ = fs::create_dir_all(dir); }
        let _ = fs::write(file, "");
    } else { let _ = fs::remove_file(file); }
}

/// Only the worker touches project files. A missing README leaves the preference alone.
pub(super) fn discover(root: &Path, stop: &dyn Fn() -> bool) -> Reply {
    let home = local::local_root(root).then(|| local::find(root, stop)).flatten()
        .filter(|file| file.metadata().is_ok_and(|m| m.len() > 0));
    if preference().exists() { return Reply::Home(home, None); }
    let page = home.as_deref().and_then(|path| book(root, path, stop));
    Reply::Home(home.filter(|_| page.is_some()), page)
}

pub(super) fn website(root: &Path, branch: &str, stop: &dyn Fn() -> bool) -> Reply {
    Reply::Site(if local::local_root(root) { remote::read(root, branch, stop) } else { None })
}

pub(super) fn post(hwnd: isize, serial: u64, reply: Reply) -> bool {
    wm::ROWS.post(hwnd, listing::Answer::Repos(Update::Reader(serial, Box::new(reply)))).is_ok()
}

pub(super) struct Task {
    pub hwnd: isize,
    pub root: PathBuf,
    pub serial: u64,
    pub stop: Arc<AtomicBool>,
}

impl Task {
    fn run(self, work: impl FnOnce(&Path, &dyn Fn() -> bool) -> Option<Reply> + Send + 'static) -> bool {
        std::thread::Builder::new().name("repo-document".into()).spawn(move || {
            let stop = || self.stop.load(Ordering::Relaxed);
            if !stop() && let Some(reply) = work(&self.root, &stop) && !stop() { post(self.hwnd, self.serial, reply); }
        }).is_ok()
    }
}

pub(super) use view::trim;

impl Reader {
    pub(super) fn tabs(&self) -> bool { self.home.is_some() }
    pub(super) fn reading(&self) -> bool { self.book.is_some() }
    pub(super) fn hit(&self, x: i32, y: i32) -> Option<Action> {
        self.view.borrow().hits.iter().rev().find(|(b, _)| ui::inside(b, x, y)).map(|(_, a)| *a)
    }
    pub(super) fn scroll(&self, delta: i32) {
        let v = &mut *self.view.borrow_mut();
        let (steps, rest) = wheel_steps(v.wheel, delta * 3);
        v.wheel = rest;
        if steps > 0 || !v.bottom { v.offset -= steps * sc(22); }
        v.hits.clear();
    }
    pub(super) fn receive(&mut self, reply: Reply) -> Option<PathBuf> {
        match reply {
            Reply::Site(site) => self.site = site,
            Reply::Home(home, book) => {
                let nested = !self.back.is_empty() && self.home == home && book.is_some();
                self.home = home;
                if !nested {
                    let pair = self.book.as_ref().zip(book.as_ref()).filter(|(a, b)| a.path == b.path);
                    // The window came to the front and nothing has changed: its pictures must not blink.
                    if pair.is_some_and(|(a, b)| a.print == b.print) { self.view.get_mut().pending = None; }
                    else {
                        let same = pair.is_some();
                        let old = self.view.take();
                        if same { self.view.get_mut().first = old.first; self.view.get_mut().offset = old.offset; }
                    }
                    self.book = book;
                    self.back.clear();
                } else { self.view.get_mut().pending = None; }
            }
            Reply::Folder(t, dir) if t == self.ticket => return Some(dir),
            Reply::Page(t, page, anchor, back) if t == self.ticket => {
                let old = self.view.take();
                let v = self.view.get_mut();
                if back {
                    if let Some((_, first, offset)) = self.back.pop() { v.first = first; v.offset = offset; }
                } else {
                    if let Some(from) = &self.book {
                        if self.back.len() == 16 { self.back.remove(1); }
                        self.back.push((from.path.clone(), old.first, old.offset));
                    }
                    v.first = page.document.heading(&anchor).unwrap_or_default();
                }
                self.book = Some(page);
            }
            Reply::Picture(t, id, pixels) if t == self.ticket => {
                let v = self.view.get_mut();
                if v.pending == Some(id) {
                    v.pending = None;
                    if let Some(p) = &pixels { v.heights.insert(id, p.height); }
                    v.images.insert(id, pixels);
                }
            }
            _ => {}
        }
        None
    }
    pub(super) fn activate(&mut self, action: Action, task: Task) {
        if action == Action::Site {
            if let Some(site) = &self.site { winrust_common::launch::url(&site.url); }
            return;
        }
        let Some(page) = &self.book else { return };
        let file = page.path.clone();
        let link = match action {
            Action::Copy(index) => {
                if let Some(block) = page.document.blocks.get(index) && matches!(block.kind, parse::Kind::Code) {
                    let code = block.spans.iter().map(|s| s.text.as_str()).collect::<String>();
                    let _ = sh::clip_text(task.hwnd as HWND, &code);
                }
                return;
            }
            Action::Link(i) => {
                let Some(url) = page.document.links.get(i) else { return };
                if winrust_common::launch::is_safe_http_url(url) { winrust_common::launch::url(url); return; }
                if let Some(anchor) = url.strip_prefix('#') {
                    if let Some(index) = local::decode(anchor).and_then(|a| page.document.heading(&a)) {
                        let v = self.view.get_mut();
                        v.first = index;
                        v.offset = 0;
                        v.hits.clear();
                    }
                    return;
                }
                url.clone()
            }
            Action::Editor if page.document.cut => {
                task.run(move |root, _| {
                    if local::local_root(root) && local::checked(root, &file) && let Some(windows) = env::var_os("SystemRoot") {
                        let _ = std::process::Command::new(PathBuf::from(windows).join(r"System32\notepad.exe")).arg(file).spawn();
                    }
                    None
                });
                return;
            }
            Action::Back => String::new(),
            _ => return,
        };
        let back = self.back.last().map(|v| v.0.clone());
        self.ticket = self.ticket.wrapping_add(1);
        self.view.get_mut().pending = None;
        let t = self.ticket;
        task.run(move |root, stop| {
            let going_back = action == Action::Back;
            let path = if going_back { back? } else { local::resolve(root, &file, &link)? };
            if path.is_file() && local::markdown(&path) {
                let anchor = link.split_once('#').and_then(|(_, a)| local::decode(a)).unwrap_or_default();
                return Some(Reply::Page(t, book(root, &path, stop)?, anchor, going_back));
            }
            let folder = if path.is_dir() { path } else { path.parent()?.to_owned() };
            (folder.starts_with(root) && folder.is_dir()).then_some(Reply::Folder(t, folder))
        });
    }
}
