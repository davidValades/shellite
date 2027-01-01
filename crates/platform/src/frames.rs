//! The line, the corners and the title bar Windows draws around the windows of other programs, in our colours.
//!
//! Windows offers these from outside (`DwmSetWindowAttribute`), so nothing is put into a program and no style of it changes.
//! Each window carries marks that say what was changed and by whom. If that Shellite ends in the middle, whoever comes next undoes it.
//! Windows does not tell which colours a program has chosen for itself. So the title bar is looked at before it is changed for the
//! first time, and again before every later change: where the colour is somebody else's, it stays.
use crate::still::{mark, orphan, unmark};
use crate::util::{hwnd, id};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;
use windows::core::{link, w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::StationsAndDesktops::{EnumDesktopWindows, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

link!("user32.dll" "system" fn PrintWindow(h: HWND, dc: HDC, flags: u32) -> BOOL);

const LINE: PCWSTR = w!("Shellite.Frames.Line.1");
const CORNERS: PCWSTR = w!("Shellite.Frames.Corners.1");
const TITLE: PCWSTR = w!("Shellite.Frames.Title.1");

/// As Windows wants them: 0x00bbggrr.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paint {
    pub active: u32,
    pub other: u32,
    pub title: u32,
    pub text: u32,
}
/// All windows that are to be dressed, and whether they are minimised. The others get back what they had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub paint: Paint,
    pub windows: Vec<(isize, bool)>,
    pub front: isize,
}
enum Order {
    Dress(Wanted),
    Finish(Sender<()>),
}

/// On a desktop nobody sees, where a check may change windows too. Not known means no.
pub fn unseen() -> bool {
    let mut name = [0u16; 64];
    unsafe {
        GetThreadDesktop(GetCurrentThreadId()).is_ok_and(|d| GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr() as _), size_of_val(&name) as u32, None).is_ok())
            && !crate::util::text(&name).eq_ignore_ascii_case("Default")
    }
}

/// Nothing of it runs until it is asked for, and nothing once it is dropped.
pub struct Frames(Sender<Order>);

impl Frames {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        crate::util::thread("frames", move || work(rx));
        Self(tx)
    }
    pub fn dress(&self, w: Wanted) {
        let _ = self.0.send(Order::Dress(w));
    }
    /// Give everything back, but do not wait for longer than that. Dropping it does the same without any waiting.
    pub fn finish(self, wait: Duration) {
        let (tx, rx) = channel();
        if self.0.send(Order::Finish(tx)).is_ok() {
            let _ = rx.recv_timeout(wait);
        }
    }
}

/// Switched off and on again at once, the second waits until the first has given everything back.
static ONE: Mutex<()> = Mutex::new(());

fn work(rx: Receiver<Order>) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut dressed = Wardrobe::default();
    while let Ok(mut order) = rx.recv() {
        // Only the last state counts.
        while let (Order::Dress(_), Ok(next)) = (&order, rx.try_recv()) {
            order = next;
        }
        match order {
            Order::Dress(w) => dressed.apply(&w),
            Order::Finish(done) => {
                dressed.clear();
                let _ = done.send(());
                return;
            }
        }
    }
    dressed.clear();
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Title {
    /// Not looked at yet.
    Unknown,
    /// The program draws it, or has chosen its colour.
    Theirs,
    Ours(u32, u32),
}
#[derive(Clone, Copy, Debug)]
struct Dress {
    pid: u32,
    line: u32,
    title: Title,
}
#[derive(Default)]
struct Wardrobe(HashMap<isize, Dress>);

impl Wardrobe {
    fn apply(&mut self, want: &Wanted) {
        self.0.retain(|h, d| {
            let same = crate::wins::pid(hwnd(*h)) == d.pid;
            let stays = same && want.windows.iter().any(|w| w.0 == *h);
            if same && !stays {
                undress(*h, Some(d.title));
            }
            stays
        });
        for (h, _) in &want.windows {
            let line = if *h == want.front { want.paint.active } else { want.paint.other };
            if let Some(d) = self.0.get_mut(h) {
                if d.line != line {
                    d.line = line;
                    set(*h, DWMWA_BORDER_COLOR, line);
                }
                continue;
            }
            // A window that takes no mark, as one of a program that runs as administrator, is left alone: nobody could undo it.
            let pid = crate::wins::pid(hwnd(*h));
            if pid == 0 || !mark(*h, LINE) {
                continue;
            }
            set(*h, DWMWA_BORDER_COLOR, line);
            if get(*h, DWMWA_WINDOW_CORNER_PREFERENCE) == Some(DWMWCP_DEFAULT.0 as u32) && mark(*h, CORNERS) {
                set(*h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
            }
            self.0.insert(*h, Dress { pid, line, title: Title::Unknown });
        }
        self.titles(want);
    }
    fn titles(&mut self, want: &Wanted) {
        let p = want.paint;
        let mut fresh = vec![];
        for (h, minimised) in &want.windows {
            let Some(d) = self.0.get_mut(h).filter(|_| !minimised) else { continue };
            match d.title {
                Title::Unknown if !native(*h) => d.title = Title::Theirs,
                Title::Unknown => fresh.push(*h),
                Title::Ours(title, text) if (title, text) != (p.title, p.text) => {
                    if seen(*h).is_some_and(|c| c != title) {
                        // The program has changed it in the meantime.
                        unmark(*h, TITLE);
                        d.title = Title::Theirs;
                    } else {
                        d.title = paint(*h, p);
                    }
                }
                _ => {}
            }
        }
        // A new window may still be fading from one state into another.
        for _ in 0..5 {
            if fresh.is_empty() {
                break;
            }
            let before: Vec<_> = fresh.iter().map(|h| seen(*h)).collect();
            std::thread::sleep(Duration::from_millis(40));
            let mut still = vec![];
            fresh = fresh
                .into_iter()
                .zip(before)
                .filter_map(|(h, before)| {
                    let now = seen(h);
                    let steady = now.is_some() && now == before && mark(h, TITLE);
                    if steady {
                        set(h, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
                        still.push((h, now));
                    }
                    (!steady).then_some(h)
                })
                .collect();
            if still.is_empty() {
                continue;
            }
            // Where the plain colour of Windows looks different, the program had chosen its own.
            let _ = unsafe { DwmFlush() };
            std::thread::sleep(Duration::from_millis(20));
            for (h, own) in still {
                let title = match (own, seen(h)) {
                    (Some(own), Some(plain)) if own != plain => {
                        set(h, DWMWA_CAPTION_COLOR, own);
                        unmark(h, TITLE);
                        Title::Theirs
                    }
                    _ => paint(h, p),
                };
                if let Some(d) = self.0.get_mut(&h) {
                    d.title = title;
                }
            }
        }
    }
    fn clear(&mut self) {
        for (h, d) in self.0.drain() {
            if crate::wins::pid(hwnd(h)) == d.pid {
                undress(h, Some(d.title));
            }
        }
    }
}

fn set(h: isize, a: DWMWINDOWATTRIBUTE, v: u32) -> bool {
    unsafe { DwmSetWindowAttribute(hwnd(h), a, &v as *const _ as _, 4) }.is_ok()
}
fn get(h: isize, a: DWMWINDOWATTRIBUTE) -> Option<u32> {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(hwnd(h), a, &mut v as *mut _ as _, 4) }.is_ok().then_some(v)
}
fn paint(h: isize, p: Paint) -> Title {
    set(h, DWMWA_CAPTION_COLOR, p.title);
    set(h, DWMWA_TEXT_COLOR, p.text);
    Title::Ours(p.title, p.text)
}
/// `title`: what we know of it. Nothing is known of a window that a Shellite which is gone has left behind.
fn undress(h: isize, title: Option<Title>) {
    let has = |what| unsafe { !GetPropW(hwnd(h), what).is_invalid() };
    set(h, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT);
    if has(CORNERS) {
        // Unless the program has chosen others since.
        if get(h, DWMWA_WINDOW_CORNER_PREFERENCE) == Some(DWMWCP_ROUND.0 as u32) {
            set(h, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT.0 as u32);
        }
        unmark(h, CORNERS);
    }
    if has(TITLE) {
        let changed = matches!(title, Some(Title::Ours(c, _)) if !unsafe { IsIconic(hwnd(h)) }.as_bool() && seen(h).is_some_and(|now| now != c));
        if !changed {
            set(h, DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT);
            set(h, DWMWA_TEXT_COLOR, DWMWA_COLOR_DEFAULT);
        }
        unmark(h, TITLE);
    }
    unmark(h, LINE);
}

/// Where the title bar is on the screen.
fn bar(h: isize) -> Option<RECT> {
    let mut t = TITLEBARINFO { cbSize: size_of::<TITLEBARINFO>() as u32, ..Default::default() };
    unsafe { GetTitleBarInfo(hwnd(h), &mut t).ok()? };
    let r = t.rcTitleBar;
    (r.right - r.left > 20 && r.bottom - r.top > 8).then_some(r)
}
/// Whether Windows draws the title bar. Programs that draw their own reach up into it with what is theirs.
fn native(h: isize) -> bool {
    let w = hwnd(h);
    let (Some(t), style) = (bar(h), unsafe { GetWindowLongW(w, GWL_STYLE) } as u32) else { return false };
    let mut p = POINT::default();
    // One with a picture of Windows behind it has made its own choice too.
    let plain = get(h, DWMWA_SYSTEMBACKDROP_TYPE).is_none_or(|b| b == DWMSBT_AUTO.0 as u32);
    plain && style & WS_CAPTION.0 == WS_CAPTION.0 && unsafe { ClientToScreen(w, &mut p) }.as_bool() && p.y >= t.bottom - 2
}
/// The colour of the title bar as Windows shows it, below its text.
fn seen(h: isize) -> Option<u32> {
    unsafe {
        let w = hwnd(h);
        if IsHungAppWindow(w).as_bool() || IsIconic(w).as_bool() {
            return None;
        }
        let t = bar(h)?;
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let (x, y) = ((t.left + t.right) / 2 - r.left, t.bottom - r.top - 3);
        if x < 0 || y < 0 {
            return None;
        }
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let b = CreateCompatibleBitmap(screen, x + 1, y + 1);
        let old = SelectObject(dc, b.into());
        // 2: what the window manager has, without asking the program to paint.
        let c = PrintWindow(w, dc, 2).as_bool().then(|| GetPixel(dc, x, y).0);
        SelectObject(dc, old);
        let _ = DeleteObject(b.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        c.filter(|c| *c != CLR_INVALID)
    }
}

/// Undo what a Shellite that is gone has left on the windows of this desktop. Those of one that still runs are left alone.
pub fn recover(reason: &'static str) {
    unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
        if orphan(id(h), LINE) {
            unsafe { &mut *(data.0 as *mut Vec<isize>) }.push(id(h));
        }
        true.into()
    }
    let mut left: Vec<isize> = vec![];
    unsafe {
        if let Ok(d) = GetThreadDesktop(GetCurrentThreadId()) {
            let _ = EnumDesktopWindows(Some(d), Some(collect), LPARAM(&mut left as *mut _ as isize));
        }
    }
    if left.is_empty() {
        return;
    }
    for h in left {
        undress(h, None);
    }
    crate::recovery::record(reason, "frames-undone", None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    const WINDOWS: &str = "windows=";
    const TEAL: u32 = 0x0060_4010;
    const GREEN: u32 = 0x0010_c030;
    const PLAIN: Paint = Paint { active: 0x0020_10e0, other: 0x0040_4040, title: TEAL, text: 0x00ff_ffff };

    /// The other programs: one window without wishes, one with a colour of its own, one that draws its title bar, one dialog.
    #[test]
    #[ignore = "a helper of the tests below"]
    fn other_program() {
        unsafe extern "system" fn own(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == WM_NCCALCSIZE && w.0 != 0 {
                return LRESULT(0);
            }
            // Asked to change its colour.
            if m == WM_APP {
                set(id(h), DWMWA_CAPTION_COLOR, w.0 as u32);
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        unsafe extern "system" fn usual(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == WM_NCCALCSIZE {
                return unsafe { DefWindowProcW(h, m, w, l) };
            }
            unsafe { own(h, m, w, l) }
        }
        unsafe {
            for (name, f) in [(w!("FramesOwn"), own as unsafe extern "system" fn(_, _, _, _) -> _), (w!("FramesUsual"), usual as _)] {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(f), lpszClassName: name, hbrBackground: HBRUSH(6 as _), ..Default::default() });
            }
            let open = |class, style, x| id(CreateWindowExW(Default::default(), class, w!("Some title"), style | WS_VISIBLE, x, 80, 500, 300, None, None, None, None).unwrap());
            let all = [
                open(w!("FramesUsual"), WS_OVERLAPPEDWINDOW, 20),
                open(w!("FramesUsual"), WS_OVERLAPPEDWINDOW, 60),
                open(w!("FramesOwn"), WS_OVERLAPPEDWINDOW, 90),
                open(w!("FramesUsual"), WS_POPUP | WS_CAPTION | WS_SYSMENU, 130),
            ];
            SetWindowPos(hwnd(all[2]), None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
            set(all[1], DWMWA_CAPTION_COLOR, GREEN);
            set(all[1], DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32);
            println!("{WINDOWS}{}", all.map(|h| h.to_string()).join(" "));
            let _ = std::io::stdout().flush();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }
    fn run(test: &str) -> (Child, [isize; 4]) {
        let mut p = Command::new(std::env::current_exe().unwrap()).args(["--exact", test, "--ignored", "--nocapture"]).stdout(Stdio::piped()).spawn().unwrap();
        let line = BufReader::new(p.stdout.take().unwrap()).lines().map_while(Result::ok).find_map(|l| l.split_once(WINDOWS).map(|l| l.1.to_string())).expect("windows");
        let v: Vec<isize> = line.split(' ').map(|n| n.trim().parse().unwrap()).collect();
        (p, v.try_into().unwrap())
    }
    fn until(what: &str, done: impl Fn() -> bool) {
        let since = Instant::now();
        while !done() {
            assert!(since.elapsed() < Duration::from_secs(8), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn wanted(all: &[isize], front: isize) -> Wanted {
        Wanted { paint: PLAIN, windows: all.iter().map(|h| (*h, false)).collect(), front }
    }
    fn marked(h: isize, what: PCWSTR) -> bool {
        unsafe { !GetPropW(hwnd(h), what).is_invalid() }
    }

    #[test]
    fn windows_of_another_program_on_a_private_desktop() {
        if !crate::away::away("windows_of_another_program_on_a_private_desktop") {
            return;
        }
        let (mut p, [usual, chosen, own, dialog]) = run("frames::tests::other_program");
        until("they show", || seen(usual).is_some() && seen(chosen) == Some(GREEN));
        std::thread::sleep(Duration::from_millis(400));
        let before = seen(usual);
        assert_eq!([usual, chosen, dialog, own].map(native), [true, true, true, false]);

        let mut all = Wardrobe::default();
        all.apply(&wanted(&[usual, chosen, own, dialog], usual));
        assert_eq!((seen(usual), seen(dialog)), (Some(TEAL), Some(TEAL)));
        // A colour of its own stays, and so do its corners.
        assert_eq!((seen(chosen), get(chosen, DWMWA_WINDOW_CORNER_PREFERENCE)), (Some(GREEN), Some(DWMWCP_DONOTROUND.0 as u32)));
        assert!(marked(chosen, LINE) && !marked(chosen, TITLE) && !marked(chosen, CORNERS) && !marked(own, TITLE));
        assert_eq!(get(usual, DWMWA_WINDOW_CORNER_PREFERENCE), Some(DWMWCP_ROUND.0 as u32));
        // Only the line follows the keyboard.
        all.apply(&wanted(&[usual, chosen, own, dialog], own));
        assert_eq!((all.0[&usual].line, all.0[&own].line), (PLAIN.other, PLAIN.active));

        // It changes its colour afterwards: nobody fights over it, also not when ours change or when it ends.
        unsafe { SendMessageW(hwnd(dialog), WM_APP, Some(WPARAM(GREEN as usize)), None) };
        until("its own colour", || seen(dialog) == Some(GREEN));
        let mut other = wanted(&[usual, chosen, own, dialog], own);
        other.paint.title = 0x0030_2010;
        all.apply(&other);
        until("ours have changed", || seen(usual) == Some(0x0030_2010));
        assert_eq!((seen(dialog), all.0[&dialog].title), (Some(GREEN), Title::Theirs));

        // Left out, and then all of them.
        other.windows.retain(|w| w.0 != usual);
        all.apply(&other);
        until("as it was", || seen(usual) == before);
        assert!(!marked(usual, LINE) && !marked(usual, TITLE) && !marked(usual, CORNERS));
        assert_eq!(get(usual, DWMWA_WINDOW_CORNER_PREFERENCE), Some(0));
        all.clear();
        assert_eq!((seen(chosen), seen(dialog)), (Some(GREEN), Some(GREEN)));
        assert!([chosen, own, dialog].iter().all(|h| !marked(*h, LINE)));
        p.kill().unwrap();
        p.wait().unwrap();
        // A window that is gone is no trouble.
        all.apply(&wanted(&[usual], usual));
        assert!(all.0.is_empty());
    }

    /// Dresses the windows it is told of and ends without a word.
    #[test]
    #[ignore = "a helper of the tests below"]
    fn dies_dressed() {
        let all: Vec<isize> = std::env::var("SHELLITE_DRESS").unwrap().split(' ').map(|n| n.parse().unwrap()).collect();
        Wardrobe::default().apply(&wanted(&all, all[0]));
        println!("{WINDOWS}{} 0 0 0", u8::from(all.iter().all(|h| marked(*h, LINE))));
        let _ = std::io::stdout().flush();
        std::process::abort();
    }
    #[test]
    fn what_a_dead_shellite_dressed_is_undone_on_a_private_desktop() {
        if !crate::away::away("what_a_dead_shellite_dressed_is_undone_on_a_private_desktop") {
            return;
        }
        let (mut p, all @ [usual, ..]) = run("frames::tests::other_program");
        until("they show", || seen(usual).is_some());
        std::thread::sleep(Duration::from_millis(400));
        let before = seen(usual);
        std::env::set_var("SHELLITE_DRESS", all.map(|h| h.to_string()).join(" "));
        let (mut dead, [done, ..]) = run("frames::tests::dies_dressed");
        let _ = dead.wait();
        assert_eq!(done, 1);
        assert_eq!(seen(usual), Some(TEAL), "nobody has undone it yet");
        recover("test");
        until("as it was", || seen(usual) == before);
        assert!(all.iter().all(|h| !marked(*h, LINE) && !marked(*h, TITLE) && !marked(*h, CORNERS)));
        // One of a Shellite that still runs is left alone.
        let mut ours = Wardrobe::default();
        ours.apply(&wanted(&[usual], usual));
        recover("test");
        assert_eq!(seen(usual), Some(TEAL));
        ours.clear();
        p.kill().unwrap();
    }

    /// Only when asked for, in a release build: `SHELLITE_MEASURE=1 cargo test --release -p smooth-platform what_frames_cost -- --nocapture`.
    #[test]
    fn what_frames_cost() {
        if std::env::var_os("SHELLITE_MEASURE").is_none() || !crate::away::away("what_frames_cost") {
            return;
        }
        let (mut p, all) = run("frames::tests::other_program");
        std::thread::sleep(Duration::from_millis(600));
        let median = |mut v: Vec<u128>| {
            v.sort();
            (v[v.len() / 2], v[v.len() - 1])
        };
        let (mut first, mut focus, mut look) = (vec![], vec![], vec![]);
        for _ in 0..20 {
            let mut w = Wardrobe::default();
            let t = Instant::now();
            w.apply(&wanted(&all[..1], all[0]));
            first.push(t.elapsed().as_micros());
            w.apply(&wanted(&all, all[0]));
            for i in 0..40 {
                let t = Instant::now();
                w.apply(&wanted(&all, all[i % 4]));
                focus.push(t.elapsed().as_micros());
            }
            let t = Instant::now();
            seen(all[0]);
            look.push(t.elapsed().as_micros());
            w.clear();
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("median and worst us: a new window, with its waits {:?}; change of focus among 4 {:?}; one look at a title {:?}", median(first), median(focus), median(look));
        p.kill().unwrap();
    }
}
