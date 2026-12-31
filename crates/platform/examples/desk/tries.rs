//! What is dropped, moved, renamed and deleted among the icons, tried out from the outside: keys to the menus and questions
//! that come up, and a look at the files afterwards. A folder of its own stands in for the desktop, nothing goes to the bin.
use super::{shoot, LOOK};
use smooth_platform::util::{hwnd, id, take, text};
use smooth_platform::{desk_drop, desk_icons::Icons, desk_menu};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const DO: u32 = WM_APP + 20;
const ALL: DROPEFFECT = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
type Job = Box<dyn FnOnce(&Ctx) + Send>;

#[derive(Clone)]
struct Ctx {
    icons: Icons,
    door: IDropTarget,
    list: HWND,
}
thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
    /// Where the icons go when the view begins to drag them.
    static GOAL: RefCell<Option<(POINT, MODIFIERKEYS_FLAGS)>> = const { RefCell::new(None) };
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == DO {
            let job = Box::from_raw(l.0 as *mut Job);
            if let Some(c) = CTX.with_borrow(|c| c.clone()) {
                job(&c);
            }
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}
/// Below the code of the desktop: the view would drag with the mouse, and here is none.
unsafe extern "system" fn below(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_NOTIFY && [LVN_BEGINDRAG, LVN_BEGINRDRAG].contains(&(*(l.0 as *const NMHDR)).code) {
            if let (Some(c), Some((to, keys))) = (CTX.with_borrow(|c| c.clone()), GOAL.take()) {
                let o = c.icons.view().unwrap().GetItemObject::<IDataObject>(SVGIO_SELECTION).expect("selection");
                println!("     dragged: {:?}", c.drag(&o, to, keys));
                return LRESULT(0);
            }
        }
        DefSubclassProc(h, m, w, l)
    }
}
fn data(paths: &[PathBuf]) -> Result<IDataObject> {
    unsafe {
        let ids: Vec<*const ITEMIDLIST> = paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p.as_path())) as *const _).collect();
        let r = SHCreateShellItemArrayFromIDLists(&ids)?.BindToHandler(None, &BHID_DataObject);
        ids.iter().for_each(|i| ILFree(Some(*i)));
        r
    }
}
impl Ctx {
    fn drag(&self, o: &IDataObject, to: POINT, keys: MODIFIERKEYS_FLAGS) -> Result<(DROPEFFECT, DROPEFFECT)> {
        unsafe {
            let at = POINTL { x: to.x, y: to.y };
            let mut e = ALL;
            self.door.DragEnter(o, keys, at, &mut e)?;
            e = ALL;
            self.door.DragOver(keys, at, &mut e)?;
            let offers = e;
            e = ALL;
            self.door.Drop(o, keys & !(MK_LBUTTON | MK_RBUTTON), at, &mut e)?;
            Ok((offers, e))
        }
    }
    fn place(&self, name: &str) -> Option<POINT> {
        self.icons.places().iter().find(|(n, _)| n.rsplit('\\').next() == Some(name)).map(|(_, p)| POINT { x: p.0, y: p.1 })
    }
    /// The middle of an icon on the screen.
    fn spot(&self, name: &str) -> POINT {
        let mut p = self.place(name).unwrap_or_else(|| {
            println!("BAD  no icon {name} among {:?}", self.icons.places());
            POINT { x: 700, y: 500 }
        });
        (p.x, p.y) = (p.x + 24, p.y + 24);
        let _ = unsafe { ClientToScreen(self.list, &mut p) };
        p
    }
    fn shows(&self, name: &str) -> String {
        self.select(&[name.to_owned()]);
        unsafe {
            let v: IFolderView2 = self.icons.view().unwrap().cast().unwrap();
            let i: IShellItem = v.GetItem(v.GetFocusedItem().unwrap()).unwrap();
            take(i.GetDisplayName(SIGDN_PARENTRELATIVEEDITING).unwrap())
        }
    }
    fn select(&self, names: &[String]) {
        unsafe {
            let v: IFolderView2 = self.icons.view().unwrap().cast().unwrap();
            let _ = v.SelectItem(-1, SVSI_DESELECTOTHERS.0 as u32);
            for n in 0..v.ItemCount(SVGIO_ALLVIEW).unwrap() {
                let i: IShellItem = v.GetItem(n).unwrap();
                if names.contains(&take(i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).unwrap())) {
                    v.SelectItem(n, (SVSI_SELECT.0 | SVSI_FOCUSED.0) as u32).unwrap();
                }
            }
        }
    }
}

/// The one who sits in front of it.
struct User {
    main: isize,
    view: isize,
    pictures: PathBuf,
    bad: u32,
}
fn until(what: impl Fn() -> bool) -> bool {
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_secs(8) {
        if what() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}
fn rest(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
fn window(class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowW(class, None) }.ok().filter(|h| unsafe { IsWindowVisible(*h) }.as_bool())
}
const MENU: PCWSTR = w!("#32768");
const ASK: PCWSTR = w!("ShelliteAsk");

impl User {
    fn part(&self, name: &str) -> bool {
        let run = std::env::args().nth(4).is_none_or(|a| a == name);
        if run {
            println!("== {name}");
        }
        run
    }
    fn check(&mut self, what: &str, ok: bool) {
        println!("{} {what}", if ok { "ok  " } else { "BAD " });
        self.bad += u32::from(!ok);
    }
    /// Without waiting for its end: it may open a menu or a question.
    fn start(&self, f: impl FnOnce(&Ctx) + Send + 'static) {
        let job: Box<Job> = Box::new(Box::new(f));
        let _ = unsafe { PostMessageW(Some(hwnd(self.main)), DO, WPARAM(0), LPARAM(Box::into_raw(job) as isize)) };
    }
    fn get<T: Send + 'static>(&self, f: impl FnOnce(&Ctx) -> T + Send + 'static) -> T {
        let (tx, rx) = channel();
        self.start(move |c| {
            let _ = tx.send(f(c));
        });
        rx.recv_timeout(Duration::from_secs(20)).expect("the window does not answer")
    }
    fn picture(&self, h: HWND, name: &str) {
        unsafe { shoot(h, &self.pictures.join(format!("{name}.png"))) };
    }
    fn key(&self, h: HWND, k: VIRTUAL_KEY) {
        let _ = unsafe { PostMessageW(Some(h), WM_KEYDOWN, WPARAM(k.0 as usize), LPARAM(1)) };
        rest(120);
    }
    /// Take the line of the menu that is reached with so many steps down.
    fn line(&mut self, down: usize, picture: &str) {
        let there = until(|| window(MENU).is_some());
        self.check(&format!("{picture}: a menu"), there);
        rest(400);
        if let Some(m) = window(MENU) {
            self.picture(m, picture);
        }
        let owner = unsafe { FindWindowW(w!("STATIC"), w!("ShelliteMenu")) }.unwrap_or(hwnd(self.view));
        (0..down).for_each(|_| self.key(owner, VK_DOWN));
        self.key(owner, if down == 0 { VK_ESCAPE } else { VK_RETURN });
        rest(300);
    }
    /// The question that is there says this, and gets this answer.
    fn answer(&mut self, says: &str, button: i32, tick: bool, picture: &str) {
        let there = until(|| window(ASK).is_some());
        rest(400);
        let Some(q) = window(ASK).filter(|_| there) else { return self.check(&format!("{picture}: a question"), false) };
        let mut t = [0u16; 1024];
        unsafe { GetWindowTextW(q, &mut t) };
        let t = text(&t);
        self.check(&format!("{picture}: {}", t.replace('\n', " | ")), t.contains(says));
        self.picture(q, picture);
        unsafe {
            if tick {
                let _ = PostMessageW(GetDlgItem(Some(q), 99).ok(), BM_CLICK, WPARAM(0), LPARAM(0));
                rest(150);
            }
            let b = GetDlgItem(Some(q), 100 + button).unwrap_or_default();
            self.key(b, VK_RETURN);
        }
        let old = id(q);
        until(|| window(ASK).map(id) != Some(old));
        rest(200);
    }
    fn quiet(&mut self, what: &str) {
        rest(700);
        self.check(&format!("{what}: no question"), window(ASK).is_none());
    }
    fn drop(&self, paths: &[PathBuf], on: Option<&str>, keys: MODIFIERKEYS_FLAGS) {
        let (paths, on) = (paths.to_vec(), on.map(str::to_owned));
        self.start(move |c| {
            let to = on.map_or(POINT { x: 800, y: 600 }, |n| c.spot(&n));
            println!("     dropped: {:?}", c.drag(&data(&paths).expect("data"), to, keys));
        });
    }
    /// Drag icons by the first of them, so far or onto another one.
    fn pull(&self, names: &[&str], by: (i32, i32), on: Option<&str>, keys: MODIFIERKEYS_FLAGS) {
        let (names, on): (Vec<String>, _) = (names.iter().map(|n| n.to_string()).collect(), on.map(str::to_owned));
        self.start(move |c| unsafe {
            c.select(&names);
            let from = c.spot(&names[0]);
            let to = on.map_or(POINT { x: from.x + by.0, y: from.y + by.1 }, |n| c.spot(&n));
            GOAL.set(Some((to, keys)));
            let mut at = from;
            let _ = ScreenToClient(c.list, &mut at);
            let code = if keys.contains(MK_RBUTTON) { LVN_BEGINRDRAG } else { LVN_BEGINDRAG };
            let n = NMLISTVIEW { hdr: NMHDR { hwndFrom: c.list, idFrom: GetDlgCtrlID(c.list) as usize, code }, ptAction: at, ..Default::default() };
            SendMessageW(c.icons.window, WM_NOTIFY, Some(WPARAM(n.hdr.idFrom)), Some(LPARAM(&raw const n as isize)));
        });
    }
    fn place(&self, name: &str) -> (i32, i32) {
        let name = name.to_owned();
        self.get(move |c| c.place(&name)).map_or((-1, -1), |p| (p.x, p.y))
    }
    /// The Delete key on these icons.
    fn delete(&self, names: &[&str], shift: bool) {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        self.start(move |c| unsafe {
            c.select(&names);
            let mut k = [0u8; 256];
            k[VK_SHIFT.0 as usize] = if shift { 0x80 } else { 0 };
            let _ = SetKeyboardState(&k);
            let m = MSG { hwnd: c.list, message: WM_KEYDOWN, wParam: WPARAM(VK_DELETE.0 as usize), ..Default::default() };
            println!("     delete taken: {}", c.icons.takes(&m));
            let _ = SetKeyboardState(&[0; 256]);
        });
    }
    fn rename(&self, name: &str, to: &str) {
        let name = name.to_owned();
        self.get(move |c| {
            c.select(&[name]);
            println!("     box: {:?}", desk_menu::rename(&c.icons));
        });
        rest(300);
        let list = self.get(|c| id(c.list));
        unsafe {
            let edit = FindWindowExW(Some(hwnd(list)), None, w!("Edit"), None).unwrap_or_default();
            println!("     the box is there: {}", IsWindow(Some(edit)).as_bool());
            // As if it were typed: with `SetWindowTextW` the box thinks that nobody has changed it.
            let to = HSTRING::from(to);
            SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            SendMessageW(edit, EM_REPLACESEL, Some(WPARAM(0)), Some(LPARAM(to.as_ptr() as isize)));
            self.key(edit, VK_RETURN);
        }
    }
}

/// A file that no bin has room for, with nothing in it.
fn huge(p: &Path) {
    let fsutil = |a: &[&str], end: Option<&str>| std::process::Command::new("fsutil").args(a).arg(p).args(end).stdout(std::process::Stdio::null()).status().unwrap().success();
    assert!(fsutil(&["file", "createnew"], Some("1")) && fsutil(&["sparse", "setflag"], None));
    std::fs::OpenOptions::new().write(true).open(p).unwrap().set_len(4 << 40).unwrap();
}
fn in_the_bin() -> i64 {
    let mut n = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut n) }.map_or(-1, |()| n.i64NumItems)
}

fn story(u: &mut User, root: &Path) {
    let (desk, from) = (root.join("desk"), root.join("from"));
    // Every thread has to be where nobody sees it.
    let mut name = [0u16; 64];
    unsafe { GetUserObjectInformationW(HANDLE(GetThreadDesktop(windows::Win32::System::Threading::GetCurrentThreadId()).unwrap().0), UOI_NAME, Some(name.as_mut_ptr().cast()), 128, None) }.unwrap();
    assert_eq!(text(&name), "ShelliteDesk");
    let read = |p: PathBuf| std::fs::read_to_string(p).ok();
    let on = |n: &str| read(desk.join(n));
    let bring = |n: &str| {
        std::fs::write(from.join(n), format!("new {n}")).unwrap();
        from.join(n)
    };
    let shown = |u: &User, n: &'static str| until(|| u.get(move |c| c.place(n).is_some()));
    let ctrl = MK_LBUTTON | MK_CONTROL;
    let bin = in_the_bin();
    let old = |n: &str, t: &str| std::fs::write(desk.join(n), t).unwrap();

    if u.part("left") {
        u.drop(&[bring("copy.txt")], None, ctrl);
        let ok = until(|| on("copy.txt").is_some()) && from.join("copy.txt").exists();
        u.check("copied", ok);
        u.drop(&[bring("move.txt")], None, MK_LBUTTON);
        let ok = until(|| on("move.txt").is_some() && !from.join("move.txt").exists());
        u.check("moved", ok);
        u.drop(&[bring("in.txt")], Some("box"), ctrl);
        let ok = until(|| on("box\\in.txt").is_some());
        u.check("copied into a folder", ok);
    }
    if u.part("right") {
        u.drop(&[bring("r1.txt")], None, MK_RBUTTON);
        u.line(1, "right-copy");
        let ok = until(|| on("r1.txt").is_some()) && from.join("r1.txt").exists();
        u.check("copy here", ok);
        u.drop(&[bring("r2.txt")], None, MK_RBUTTON);
        u.line(2, "right-move");
        let ok = until(|| on("r2.txt").is_some() && !from.join("r2.txt").exists());
        u.check("move here", ok);
        let before = std::fs::read_dir(&desk).unwrap().count();
        u.drop(&[bring("r3.txt")], None, MK_RBUTTON);
        u.line(3, "right-link");
        let ok = until(|| std::fs::read_dir(&desk).unwrap().flatten().any(|e| e.path().extension().is_some_and(|e| e == "lnk")));
        u.check("a shortcut here", ok && on("r3.txt").is_none());
        u.drop(&[bring("r4.txt")], None, MK_RBUTTON);
        u.line(0, "right-esc");
        u.drop(&[bring("r4.txt")], None, MK_RBUTTON);
        u.line(5, "right-cancel");
        rest(500);
        u.check("nothing after Esc and Cancel", on("r4.txt").is_none() && std::fs::read_dir(&desk).unwrap().count() == before + 1);
        u.drop(&[bring("r4.txt")], None, MK_RBUTTON);
        u.line(4, "right-more");
        u.line(0, "right-windows");
        u.check("nothing after Esc in the menu of Windows", on("r4.txt").is_none() && window(MENU).is_none());
    }
    if u.part("same") {
        std::fs::write(desk.join("same.txt"), "old").unwrap();
        u.drop(&[bring("same.txt")], None, ctrl);
        u.answer("same.txt", 3, false, "same-cancel");
        u.check("cancelled", on("same.txt").as_deref() == Some("old") && on("same (2).txt").is_none());
        u.drop(&[bring("same.txt")], None, ctrl);
        u.answer("same.txt", 0, false, "same-skip");
        u.check("left out", on("same.txt").as_deref() == Some("old") && on("same (2).txt").is_none());
        u.drop(&[bring("same.txt")], None, ctrl);
        u.answer("same.txt", 2, false, "same-both");
        let ok = until(|| on("same (2).txt").as_deref() == Some("new same.txt")) && on("same.txt").as_deref() == Some("old");
        u.check("both kept", ok);
        u.drop(&[bring("same.txt")], None, MK_RBUTTON);
        u.line(1, "right-same");
        u.answer("same.txt", 1, false, "same-replace");
        let ok = until(|| on("same.txt").as_deref() == Some("new same.txt"));
        u.check("replaced, after the menu", ok);
        std::fs::write(desk.join("copy.txt"), "old").unwrap();
        std::fs::write(desk.join("same.txt"), "old").unwrap();
        u.drop(&[bring("copy.txt"), bring("same.txt")], None, ctrl);
        u.answer(".txt", 1, true, "same-all");
        let ok = until(|| on("copy.txt").as_deref() == Some("new copy.txt") && on("same.txt").as_deref() == Some("new same.txt"));
        u.check("one answer for both", ok);
        u.quiet("one answer for both");
    }
    if u.part("icons") {
        shown(u, "a.txt");
        let (a, b) = (u.place("a.txt"), u.place("b.txt"));
        u.pull(&["a.txt"], (300, 200), None, MK_LBUTTON);
        rest(500);
        let now = u.place("a.txt");
        println!("     {a:?} -> {now:?}");
        u.check("one icon goes along", (now.0 - a.0 - 300).abs() < 80 && (now.1 - a.1 - 200).abs() < 80 && u.place("b.txt") == b);
        u.pull(&["a.txt", "b.txt"], (100, 100), None, MK_LBUTTON);
        rest(500);
        let two = (u.place("a.txt"), u.place("b.txt"));
        println!("     {now:?} {b:?} -> {two:?}");
        u.check("two icons go along", two.0 != now && two.1 != b);
        u.pull(&["a.txt"], (-200, 0), None, MK_RBUTTON);
        u.line(2, "right-icon");
        rest(500);
        let three = u.place("a.txt");
        println!("     {:?} -> {three:?}", two.0);
        u.check("moved with the right button", three != two.0 && on("a.txt").as_deref() == Some("a"));
        u.pull(&["a.txt"], (3, 3), None, MK_LBUTTON);
        u.quiet("on itself");
        u.check("on itself: it is still there", on("a.txt").as_deref() == Some("a"));
        u.pull(&["b.txt"], (0, 0), Some("box"), MK_LBUTTON);
        let ok = until(|| on("box\\b.txt").is_some() && on("b.txt").is_none());
        u.check("into a folder", ok);
        u.pull(&["a.txt"], (120, 0), None, ctrl);
        let ok = until(|| std::fs::read_dir(&desk).unwrap().flatten().filter(|e| read(e.path()).as_deref() == Some("a")).count() == 2);
        u.check("with Ctrl it is a copy", ok);
    }
    if u.part("name") {
        // The end of a name that Windows knows may be hidden, and then it is not typed.
        old("n.txt", "a");
        old("copy.txt", "copy");
        shown(u, "n.txt");
        let whole = u.get(|c| c.shows("n.txt")) == "n.txt";
        println!("     endings are shown: {whole}");
        u.rename("n.txt", if whole { "copy.txt" } else { "copy" });
        u.answer("copy (2).txt", 0, false, "name-taken");
        let ok = until(|| on("copy (2).txt").as_deref() == Some("a"));
        u.check("another name", ok && on("copy.txt").as_deref() == Some("copy"));
        // This one nobody knows.
        old("n.shtry", "n");
        shown(u, "n.shtry");
        u.rename("n.shtry", "n.shtry2");
        u.answer("", 1, false, "end-cancel");
        u.check("the ending stays", on("n.shtry").is_some());
        u.rename("n.shtry", "n.shtry2");
        u.answer("", 0, false, "end-changed");
        let ok = until(|| on("n.shtry2").as_deref() == Some("n"));
        u.check("another ending", ok);
        shown(u, "n.shtry2");
        u.rename("n.shtry2", "plain.shtry2");
        let ok = until(|| on("plain.shtry2").is_some());
        u.check("a free name", ok);
        u.quiet("a free name");
    }
    if u.part("delete") {
        huge(&desk.join("huge.bin"));
        old("r1.txt", "r1");
        shown(u, "huge.bin");
        u.delete(&["huge.bin"], false);
        u.answer("huge.bin", 1, false, "bin-cancel");
        u.check("too large for the bin, cancelled", desk.join("huge.bin").exists());
        u.delete(&["huge.bin"], false);
        u.answer("huge.bin", 0, false, "bin-delete");
        let ok = until(|| !desk.join("huge.bin").exists());
        u.check("too large for the bin, deleted", ok);
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(desk.join("r1.txt")).unwrap();
        u.delete(&["r1.txt"], true);
        u.answer("r1.txt", 0, false, "for-good");
        u.answer(smooth_core::i18n::tr("Another program has it open."), 0, false, "in-use");
        u.answer("r1.txt", 1, false, "in-use-again");
        u.check("in use: it stays", on("r1.txt").is_some());
        u.delete(&["r1.txt"], true);
        u.answer("r1.txt", 0, false, "for-good-2");
        until(|| window(ASK).is_some());
        drop(held);
        u.answer("r1.txt", 0, false, "in-use-freed");
        let ok = until(|| on("r1.txt").is_none());
        u.check("in use, then free: deleted", ok);
        u.quiet("the end");
        u.check("the bin is as it was", in_the_bin() == bin);
    }
}

/// Dropping on the bin of the real desktop, which is only looked at: what is dropped is too large and stays.
fn on_the_bin(u: &mut User, root: &Path) {
    let n = in_the_bin();
    let p = root.join("from").join("huge.bin");
    huge(&p);
    let q = p.clone();
    u.start(move |c| {
        let name = c.icons.places().into_iter().map(|p| p.0).find(|n| n.starts_with("::{645FF040")).expect("no bin");
        println!("     dropped: {:?}", c.drag(&data(&[q]).unwrap(), c.spot(&name), MK_LBUTTON));
    });
    u.answer("huge.bin", 1, false, "on-the-bin");
    u.check("on the bin: it stays", p.exists() && in_the_bin() == n);
}

/// `real`: with the icons of the desktop, for its bin.
pub unsafe fn run(pictures: PathBuf, real: bool) {
    unsafe {
        let root = std::env::temp_dir().join(format!("shellite-desk-{}", std::process::id()));
        let desk = root.join("desk");
        std::fs::create_dir_all(desk.join("box")).unwrap();
        std::fs::create_dir_all(root.join("from")).unwrap();
        ["a", "b"].iter().for_each(|n| std::fs::write(desk.join(format!("{n}.txt")), n).unwrap());
        let class = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("DeskTries"), hbrBackground: CreateSolidBrush(COLORREF(0x503020)), ..Default::default() };
        RegisterClassW(&class);
        let h = CreateWindowExW(Default::default(), w!("DeskTries"), w!("Desk"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 1100, 800, None, None, None, None).expect("window");
        desk_menu::dress("Segoe UI Variable Text", Some(LOOK));
        let icons = Icons::of(h, (!real).then_some(&*desk)).expect("icons");
        let _ = SetWindowSubclass(icons.window, Some(below), 7, 0);
        desk_menu::begin(&icons);
        println!("registered by itself: {}", RevokeDragDrop(icons.window).is_ok());
        let door = desk_drop::door(&icons).expect("door");
        let list = FindWindowExW(Some(icons.window), None, w!("SysListView32"), None).expect("list");
        let mut u = User { main: id(h), view: id(icons.window), pictures, bad: 0 };
        CTX.set(Some(Ctx { icons: icons.clone(), door, list }));
        std::thread::spawn(move || {
            rest(2500);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if real { on_the_bin(&mut u, &root) } else { story(&mut u, &root) }));
            let _ = std::fs::remove_dir_all(&root);
            println!("END: {} bad, finished: {}, all cleaned: {}", u.bad, r.is_ok(), !root.exists());
            std::process::exit(i32::from(u.bad > 0 || r.is_err()));
        });
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            if !icons.takes(&m) {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
