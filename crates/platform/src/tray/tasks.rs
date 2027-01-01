//! What programs put on their button through `ITaskbarList3`: progress, a small picture, and buttons for the preview.
//!
//! The library of Windows sends each call to the window that the taskbar names in `TaskbandHWND`. The messages are not
//! documented; they were read off by calling every method on a desktop of its own. Pictures and shared memory are only good
//! until the message is answered, so everything is copied here. Nothing is asked of the programs, and nothing is looked at
//! periodically. With Explorer around, its own list gets them.
use crate::foreign::Shared;
use crate::image::{self, Pixels};
use crate::util::hwnd;
use crate::Post;
use smooth_core::badges::{self, Button, Meter, Progress, Sent};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{ImageList_Destroy, ImageList_GetIcon, ImageList_GetImageCount, ImageList_Read, ILC_MASK, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::*;

const VALUE: u32 = WM_USER + 0x40;
const STATE: u32 = WM_USER + 0x41;
const ADD: u32 = WM_USER + 0x4C;
const UPDATE: u32 = WM_USER + 0x4D;
const IMAGES: u32 = WM_USER + 0x4E;
const BADGE: u32 = WM_USER + 0x4F;
const BADGE_TEXT: u32 = WM_USER + 0x55;
/// No program shows bigger pictures there.
const MOST_BYTES: usize = 4 << 20;
const MOST_IMAGES: i32 = 64;

pub type Thumb = Button<Arc<Pixels>>;
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Progress(Option<Progress>),
    Badge(Option<Arc<Pixels>>),
    /// The same for those who cannot see the picture.
    BadgeText(String),
    Buttons(Vec<Thumb>),
}

#[derive(Default)]
struct Kept {
    meter: Meter,
    images: Vec<Arc<Pixels>>,
    buttons: Vec<Thumb>,
}
type Tell = Post<(isize, News)>;
thread_local! {
    static POST: RefCell<Option<Tell>> = const { RefCell::new(None) };
    static KEPT: RefCell<HashMap<isize, Kept>> = RefCell::new(HashMap::new());
}

/// The window for the list of tasks inside of ours.
pub(super) unsafe fn open(parent: HWND, post: Tell) -> Option<HWND> {
    unsafe {
        let hi = GetModuleHandleW(None).ok()?;
        let class = w!("ShelliteTasks");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: class, ..Default::default() });
        let h = CreateWindowExW(Default::default(), class, w!("Tasks"), WS_CHILD, 0, 0, 0, 0, Some(parent), None, Some(hi.into()), None).ok()?;
        for m in [VALUE, STATE, ADD, UPDATE, IMAGES, BADGE, BADGE_TEXT] {
            let _ = ChangeWindowMessageFilterEx(h, m, MSGFLT_ALLOW, None);
        }
        POST.set(Some(post));
        Some(h)
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if matches!(m, VALUE | STATE | ADD | UPDATE | IMAGES | BADGE | BADGE_TEXT) {
        let of = w.0 as isize;
        if unsafe { IsWindow(Some(hwnd(of))) }.as_bool() {
            if let (Some(news), Some(p)) = (take(of, m, l), POST.with_borrow(Clone::clone)) {
                p((of, news));
            }
        }
        return LRESULT(1);
    }
    if m == WM_DESTROY {
        POST.take();
        KEPT.take();
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// What a message changes, if anything that can be seen.
fn take(of: isize, m: u32, l: LPARAM) -> Option<News> {
    KEPT.with_borrow_mut(|all| {
        if !all.contains_key(&of) {
            // A good moment to forget the windows that are gone.
            all.retain(|h, _| unsafe { IsWindow(Some(hwnd(*h))) }.as_bool());
        }
        match m {
            BADGE => {
                let picture = (l.0 != 0).then(|| image::from_hicon(HICON(l.0 as _))).flatten();
                return Some(News::Badge(picture.map(Arc::new)));
            }
            BADGE_TEXT => {
                let b = shared(l.0).unwrap_or_default();
                let text: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).take(260).collect();
                return Some(News::BadgeText(String::from_utf16_lossy(&text)));
            }
            _ => {}
        }
        let kept = all.entry(of).or_default();
        match m {
            VALUE | STATE => {
                let before = kept.meter.shown();
                if m == VALUE {
                    kept.meter.value(l.0 as u32);
                } else {
                    kept.meter.state(l.0 as u32);
                }
                let now = kept.meter.shown();
                // Some programs tell of every kilobyte.
                (now != before).then_some(News::Progress(now))
            }
            IMAGES => {
                kept.images = shared(l.0).map(|b| images(&b)).unwrap_or_default();
                None
            }
            _ => {
                let news = badges::sent(&shared(l.0)?)?;
                let before = kept.buttons.clone();
                let Kept { images, buttons, .. } = kept;
                badges::update(buttons, news, m == ADD, |s| picture(s, images));
                (*buttons != before).then(|| News::Buttons(buttons.clone()))
            }
        }
    })
}
fn picture(s: &Sent, images: &[Arc<Pixels>]) -> Option<Arc<Pixels>> {
    match s.icon {
        Some(i) if i != 0 => image::from_hicon(HICON(i as usize as _)).map(Arc::new),
        _ => images.get(usize::try_from(s.image?).ok()?).cloned(),
    }
}

/// A copy of what another process has put into shared memory for us. It frees it when we have answered.
fn shared(l: isize) -> Option<Vec<u8>> {
    let s = Shared::open(l as i64, std::process::id())?;
    Some(unsafe { std::slice::from_raw_parts(s.at() as *const u8, s.size().min(MOST_BYTES)) }.to_vec())
}

/// The length of the bitmap at the start, headers included. `None` if Windows should not see it: it divides by the planes
/// and the bits of the header without looking at them.
fn bitmap(b: &[u8]) -> Option<usize> {
    let half = |at: usize| Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?));
    let word = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let (wide, high, bits) = (word(18)? as usize, word(22)? as usize, half(28)? as usize);
    let fine = b.starts_with(b"BM") && word(14)? == 40 && half(26)? == 1 && matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) && word(30)? == 0;
    if !fine || wide == 0 || high == 0 || wide > MOST_BYTES || high > MOST_BYTES {
        return None;
    }
    let colours = if bits <= 8 { 4 << bits } else { 0 };
    let all = 54 + colours + (wide * bits).div_ceil(32) * 4 * high;
    (all <= b.len()).then_some(all)
}
/// Whether both bitmaps of a list, the pictures and their mask, are what they say.
fn sound(b: &[u8]) -> bool {
    const HEAD: usize = 28;
    let Some(rest) = b.get(HEAD..).filter(|_| b.starts_with(b"IL")) else { return false };
    let Some(n) = bitmap(rest) else { return false };
    b[18] & ILC_MASK.0 as u8 == 0 || bitmap(&rest[n..]).is_some()
}

/// A list of pictures as Windows writes it into a file, after its length.
fn images(b: &[u8]) -> Vec<Arc<Pixels>> {
    let Some((n, b)) = b.split_first_chunk::<4>() else { return vec![] };
    let Some(b) = b.get(..u32::from_le_bytes(*n) as usize).filter(|b| sound(b)) else { return vec![] };
    unsafe {
        let Some(stream) = SHCreateMemStream(Some(b)) else { return vec![] };
        let list = ImageList_Read(&stream);
        if list.is_invalid() {
            return vec![];
        }
        let out = (0..ImageList_GetImageCount(list).min(MOST_IMAGES))
            .filter_map(|i| {
                let icon = ImageList_GetIcon(list, i, ILD_TRANSPARENT);
                let p = image::from_hicon(icon);
                let _ = DestroyIcon(icon);
                p.map(Arc::new)
            })
            .collect();
        let _ = ImageList_Destroy(Some(list));
        out
    }
}

/// Programs wait for this word before they show anything on their button. `None` once the list is there to be used.
static WAITING: Mutex<Option<Vec<isize>>> = Mutex::new(Some(vec![]));
fn created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) })
}
fn say(h: isize) {
    let _ = unsafe { PostMessageW(Some(hwnd(h)), created(), WPARAM(0), LPARAM(0)) };
}
/// This window has a button now.
pub fn has_button(h: isize) {
    if !crate::desktop::alone() {
        return;
    }
    match &mut *WAITING.lock().unwrap() {
        Some(later) => later.push(h),
        None => say(h),
    }
}
pub(super) fn ready(yes: bool) {
    let later = std::mem::replace(&mut *WAITING.lock().unwrap(), if yes { None } else { Some(vec![]) });
    later.into_iter().flatten().for_each(say);
}

/// Press a button of the preview.
pub fn press(h: isize, button: u32) {
    const CLICKED: usize = 0x1800;
    crate::wins::let_forward();
    let _ = unsafe { PostMessageW(Some(hwnd(h)), WM_COMMAND, WPARAM(CLICKED << 16 | (button as usize & 0xFFFF)), LPARAM(0)) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::badges::Phase;
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::StationsAndDesktops::*;
    use windows::Win32::UI::Controls::*;
    use windows::Win32::UI::Shell::*;

    const DESK: &str = "SHELLITE_TASKS_DESK";

    /// The other program, in a process of its own: only then do its pictures and texts travel as they do in earnest.
    #[test]
    #[ignore = "started by the test below"]
    fn program() {
        let Ok(name) = std::env::var(DESK) else { return };
        unsafe {
            let d = OpenDesktopW(&HSTRING::from(name), Default::default(), false, 0x1FF).unwrap();
            SetThreadDesktop(d).unwrap();
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            let h = CreateWindowExW(Default::default(), w!("Static"), w!("app"), WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None).unwrap();
            let t: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_ALL).unwrap();
            t.HrInit().unwrap();
            let icon = LoadIconW(None, IDI_WARNING).unwrap();
            for n in 0..1000 {
                t.SetProgressValue(h, n, 100_000).unwrap();
            }
            t.SetProgressState(h, TBPF_PAUSED).unwrap();
            t.SetOverlayIcon(h, icon, w!("3 nuevos, José")).unwrap();
            t.SetOverlayIcon(h, HICON::default(), None).unwrap();
            let list = ImageList_Create(16, 16, ILC_COLOR32, 2, 1);
            ImageList_ReplaceIcon(list, -1, icon);
            t.ThumbBarSetImageList(h, list).unwrap();
            let mut b = [
                THUMBBUTTON { dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS, iId: 7, hIcon: icon, ..Default::default() },
                THUMBBUTTON { dwMask: THB_BITMAP | THB_FLAGS, iId: 8, iBitmap: 0, dwFlags: THBF_DISABLED, ..Default::default() },
            ];
            for (to, c) in b[0].szTip.iter_mut().zip("Play".encode_utf16()) {
                *to = c;
            }
            t.ThumbBarAddButtons(h, &b).unwrap();
            b[1].dwFlags = THBF_DISMISSONCLICK;
            t.ThumbBarUpdateButtons(h, &b[1..]).unwrap();
            // Progress is posted, and what a window that is gone has posted does not count. So it stays until all has been read.
            let named = FindWindowW(w!("Shell_TrayWnd"), None).unwrap();
            PostMessageW(Some(named), WM_APP, WPARAM(0), LPARAM(0)).unwrap();
            let since = std::time::Instant::now();
            while IsWindow(Some(named)).as_bool() {
                assert!(since.elapsed() < Duration::from_secs(20), "nobody reads");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn what_another_program_puts_on_its_button() {
        // Other checks of this process have a window class of the same name, and there can be only one.
        const ALONE: &str = "SHELLITE_TASKS_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tray::tasks::tests::what_another_program_puts_on_its_button", "--nocapture"])
                .env(ALONE, "1")
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            return;
        }
        let name = format!("ShelliteTasks{}", std::process::id());
        let d = unsafe { CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), 0x1FF, None) }.unwrap();
        let raw = d.0 as isize;
        let (tx, news) = mpsc::channel();
        let (up, there) = mpsc::channel();
        let bar = std::thread::spawn(move || unsafe {
            SetThreadDesktop(HDESK(raw as _)).unwrap();
            let bar = CreateWindowExW(Default::default(), w!("Static"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
            // Under this name programs look for it.
            let class = w!("Shell_TrayWnd");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW_), lpszClassName: class, ..Default::default() });
            let named = CreateWindowExW(Default::default(), class, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
            let tx = Mutex::new(tx);
            let tasks = open(named, Arc::new(move |n| tx.lock().unwrap().send(n).unwrap())).unwrap();
            SetPropW(named, w!("TaskbandHWND"), Some(HANDLE(tasks.0))).unwrap();
            up.send(()).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                if m.message == WM_APP {
                    break;
                }
                DispatchMessageW(&m);
            }
            let _ = (DestroyWindow(named), DestroyWindow(bar));
        });
        there.recv().unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "tray::tasks::tests::program", "--ignored"]).env(DESK, &name).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        bar.join().unwrap();
        let _ = unsafe { CloseDesktop(d) };
        let all: Vec<_> = std::iter::from_fn(|| news.recv_timeout(Duration::from_millis(1)).ok()).map(|(_, n)| n).collect();
        let progress: Vec<_> = all.iter().filter_map(|n| if let News::Progress(p) = n { *p } else { None }).collect();
        // A thousand calls, of which two can be seen, and the pause.
        assert_eq!(progress, [(Phase::Normal, 0), (Phase::Normal, 1), (Phase::Paused, 1)].map(|(phase, percent)| Progress { phase, percent }));
        let rest: Vec<_> = all.into_iter().filter(|n| !matches!(n, News::Progress(_))).collect();
        let [News::Badge(Some(p)), News::BadgeText(t), News::Badge(None), News::BadgeText(none), News::Buttons(a), News::Buttons(b)] = &rest[..] else { panic!("{rest:?}") };
        assert!(p.w > 0 && p.bgra.iter().any(|b| *b != 0));
        assert_eq!((t.as_str(), none.as_str()), ("3 nuevos, José", ""));
        assert_eq!((a.len(), a[0].tip.as_str(), a[0].works(), a[1].works()), (2, "Play", true, false));
        assert!(a.iter().all(|b| b.icon.as_ref().is_some_and(|i| i.bgra.iter().any(|b| *b != 0))));
        assert!(b[1].works() && b[1].closes() && b[1].icon.is_some() && b[0] == a[0]);
    }
    #[allow(non_snake_case)]
    unsafe extern "system" fn DefWindowProcW_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }
    #[test]
    fn nonsense_instead_of_shared_memory() {
        for l in [0, -1, 1, 0x1234, 0xBFFF, 0xC000, 0xFFFF, 0x1_0000, isize::MAX, i32::MAX as isize] {
            assert_eq!(shared(l), None, "{l:#x}");
        }
        for b in [&[][..], &[1, 0, 0, 0], &[9, 0, 0, 0, b'I', b'L'], &[4, 0, 0, 0, b'I', b'L', 0, 0], &[2, 0, 0, 0, b'X', b'X']] {
            assert!(images(b).is_empty());
        }
    }

    /// One picture, as Windows writes the list, after its length.
    fn written(kind: IMAGELIST_CREATION_FLAGS) -> Vec<u8> {
        unsafe {
            let list = ImageList_Create(16, 16, kind, 2, 1);
            assert_eq!(ImageList_ReplaceIcon(list, -1, LoadIconW(None, IDI_WARNING).unwrap()), 0);
            let s = SHCreateMemStream(None).unwrap();
            assert!(ImageList_Write(list, &s).as_bool());
            let _ = ImageList_Destroy(Some(list));
            let mut n = 0;
            s.Seek(0, STREAM_SEEK_CUR, Some(&mut n)).unwrap();
            s.Seek(0, STREAM_SEEK_SET, None).unwrap();
            let mut v = vec![0u8; n as usize];
            s.Read(v.as_mut_ptr() as _, v.len() as u32, None).ok().unwrap();
            [(n as u32).to_le_bytes().to_vec(), v].concat()
        }
    }
    /// Windows divides by the planes and the bits of either bitmap, so a zero there used to end the shell.
    #[test]
    fn damaged_lists_of_pictures() {
        for depth in [ILC_COLOR4, ILC_COLOR8, ILC_COLOR16, ILC_COLOR24, ILC_COLOR32] {
            for kind in [depth, depth | ILC_MASK] {
                let good = written(kind);
                assert_eq!(images(&good).len(), 1, "{kind:?}");
                let first = 4 + 28;
                let second = first + bitmap(&good[first..]).unwrap();
                let heads = if kind == depth { vec![first] } else { vec![first, second] };
                for head in heads {
                    for (at, len) in [(26, 2), (28, 2), (18, 4), (22, 4)] {
                        let mut b = good.clone();
                        b[head + at..head + at + len].fill(0);
                        assert!(images(&b).is_empty(), "{kind:?} {head} {at}");
                    }
                    for (at, v) in (0..54).flat_map(|at| [0u8, 1, 0x7F, 0xFF].map(|v| (at, v))) {
                        let mut b = good.clone();
                        b[head + at] = v;
                        images(&b);
                    }
                }
                for n in 0..good.len() {
                    let mut b = good[..n].to_vec();
                    if n >= 4 {
                        b[..4].copy_from_slice(&(n as u32 - 4).to_le_bytes());
                    }
                    images(&b);
                }
            }
        }
    }
}
