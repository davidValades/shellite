//! Win+Space without Explorer: the keyboard layouts and input methods the user has, and going from one to the next.
use crate::util::{hwnd, id, reg_text, text};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// One of the ways to type that Windows switches between.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    kind: u32,
    language: u16,
    class: GUID,
    profile: GUID,
    /// The number of the layout; 0 for an input method.
    pub hkl: usize,
    /// The language and what the layout is called.
    pub name: (String, String),
}
impl Layout {
    fn is(&self, hkl: usize) -> bool {
        // A window with an input method only tells its language.
        self.hkl == hkl || self.hkl == 0 && self.language == hkl as u16
    }
}

/// What was chosen last and when, for quick presses: programs take a moment to follow.
static LAST: Mutex<Option<(Instant, usize)>> = Mutex::new(None);

/// The one after the current one, or before it. `None` when there is nothing to choose from.
fn after(all: &[Layout], now: usize, last: Option<usize>, back: bool) -> Option<usize> {
    let n = all.len();
    if n < 2 {
        return None;
    }
    let at = last.filter(|i| *i < n).or_else(|| all.iter().position(|l| l.is(now)));
    Some(at.map_or(0, |i| (i + if back { n - 1 } else { 1 }) % n))
}

fn manager() -> Result<ITfInputProcessorProfileMgr> {
    unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER) }
}
/// Those that are switched on. Call it on a thread with COM.
pub fn all() -> Vec<Layout> {
    unsafe {
        let Ok(m) = manager() else { return vec![] };
        let names = m.cast::<ITfInputProcessorProfiles>().ok();
        let Ok(e) = m.EnumProfiles(0) else { return vec![] };
        let mut v = vec![];
        loop {
            let (mut one, mut n) = ([TF_INPUTPROCESSORPROFILE::default()], 0);
            if e.Next(&mut one, &mut n).is_err() || n == 0 {
                break;
            }
            let p = one[0];
            if p.catid != GUID_TFCAT_TIP_KEYBOARD || p.dwFlags & TF_IPP_FLAG_ENABLED == 0 {
                continue;
            }
            let hkl = p.hkl.0 as usize & 0xffff_ffff;
            let method = names.as_ref().filter(|_| p.dwProfileType == TF_PROFILETYPE_INPUTPROCESSOR).and_then(|n| n.GetLanguageProfileDescription(&p.clsid, p.langid, &p.guidProfile).ok());
            let name = method.map_or_else(|| layout_name(hkl), |d| d.to_string());
            v.push(Layout { kind: p.dwProfileType, language: p.langid, class: p.clsid, profile: p.guidProfile, hkl, name: (language_name(p.langid), name) });
        }
        v
    }
}
fn language_name(id: u16) -> String {
    unsafe {
        let (mut tag, mut name) = ([0u16; 85], [0u16; 128]);
        LCIDToLocaleName(id as u32, Some(&mut tag), 0);
        GetLocaleInfoEx(PCWSTR(tag.as_ptr()), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut name));
        text(&name)
    }
}
const LAYOUTS: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts";
/// The name in the registry of a layout; the upper half of its number says which one it is.
fn key(hkl: usize) -> Option<String> {
    let high = hkl >> 16 & 0xffff;
    if high & 0xf000 != 0xf000 {
        return Some(format!("{:08x}", if high == 0 { hkl & 0xffff } else { high }));
    }
    let wanted = format!("{:04x}", high & 0xfff);
    unsafe {
        let mut root = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(LAYOUTS), None, KEY_READ, &mut root).ok().ok()?;
        let mut found = None;
        for i in 0.. {
            let (mut name, mut n) = ([0u16; 64], 64);
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let name = text(&name);
            if reg_text(HKEY_LOCAL_MACHINE, &format!(r"{LAYOUTS}\{name}"), "Layout Id").is_some_and(|l| l.eq_ignore_ascii_case(&wanted)) {
                found = Some(name);
                break;
            }
        }
        let _ = RegCloseKey(root);
        found
    }
}
fn layout_name(hkl: usize) -> String {
    let Some(path) = key(hkl).map(|k| format!(r"{LAYOUTS}\{k}")) else { return String::new() };
    let shown = reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Display Name").and_then(|s| unsafe {
        let mut b = [0u16; 256];
        SHLoadIndirectString(&HSTRING::from(s), &mut b, None).ok().map(|_| text(&b))
    });
    shown.or_else(|| reg_text(HKEY_LOCAL_MACHINE, &path, "Layout Text")).unwrap_or_default()
}

/// The window that is typed into, in the program of `window`.
fn typed_into(window: isize) -> (HWND, usize) {
    unsafe {
        let w = hwnd(window);
        let thread = GetWindowThreadProcessId(w, None);
        let mut i = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let focus = GetGUIThreadInfo(thread, &mut i).ok().map(|_| i.hwndFocus).filter(|h| !h.is_invalid());
        (focus.unwrap_or(w), GetKeyboardLayout(thread).0 as usize & 0xffff_ffff)
    }
}
/// Ask a program to use a layout, as Windows does.
fn ask(window: isize, hkl: usize) -> bool {
    let to = typed_into(window).0;
    // The number is sign-extended there.
    unsafe { PostMessageW(Some(to), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl as u32 as i32 as isize)).is_ok() }
}
/// Go on to the next one in the program in front. Returns its language and name, or nothing if there is only one.
pub fn next(window: isize, back: bool) -> Option<(String, String)> {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let all = all();
    let i = after(&all, typed_into(window).1, last.filter(|l| l.0.elapsed() < Duration::from_secs(1)).map(|l| l.1), back)?;
    let to = &all[i];
    if to.kind == TF_PROFILETYPE_KEYBOARDLAYOUT && id(hwnd(window)) != 0 {
        ask(window, to.hkl);
    }
    // For everybody else, and the only way for input methods.
    unsafe {
        let hkl = HKL(to.hkl as u32 as i32 as isize as *mut _);
        let _ = manager().and_then(|m| m.ActivateProfile(to.kind, to.language, &to.class, &to.profile, hkl, TF_IPPMF_FORSESSION | TF_IPPMF_DONTCARECURRENTINPUTLANGUAGE));
    }
    *last = Some((Instant::now(), i));
    Some(to.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout(hkl: usize, language: u16) -> Layout {
        Layout { kind: if hkl == 0 { 1 } else { 2 }, language, class: GUID::zeroed(), profile: GUID::zeroed(), hkl, name: Default::default() }
    }
    #[test]
    fn one_after_the_other_and_around() {
        let all = [layout(0x0409_0409, 0x409), layout(0xf001_0409, 0x409), layout(0, 0x411)];
        assert_eq!([after(&all, 0x0409_0409, None, false), after(&all, 0xf001_0409, None, false), after(&all, 0x0411_0411, None, false)], [Some(1), Some(2), Some(0)]);
        assert_eq!([after(&all, 0x0409_0409, None, true), after(&all, 0x0409_0409, Some(1), false)], [Some(2), Some(2)], "a second quick press goes on from the first");
        assert_eq!(after(&all, 0x0c0a_0c0a, None, false), Some(0), "one that is not in the list");
        assert_eq!((after(&all[..1], 0x0409_0409, None, false), after(&[], 0, None, true)), (None, None));
        assert_eq!(after(&all[..2], 0x0409_0409, Some(7), false), Some(1), "one was removed meanwhile");
    }
    /// Only reads what is there.
    #[test]
    fn the_layouts_of_this_computer_have_names() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        for l in all() {
            println!("{l:x?}");
            assert!(!l.name.0.is_empty() && !l.name.1.is_empty(), "{l:x?}");
        }
        assert_eq!(key(0x0409_0409).as_deref(), Some("00000409"));
        assert_eq!(key(0xf002_0409).as_deref(), Some("00010409"), "Dvorak has a number of its own");
    }
    /// On a desktop nobody sees: the window that is typed into is asked, and nothing else is changed.
    #[test]
    fn the_window_with_the_keyboard_is_asked() {
        use windows::Win32::System::StationsAndDesktops::*;
        thread_local!(static ASKED: std::cell::Cell<isize> = const { std::cell::Cell::new(0) });
        unsafe extern "system" fn hear(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == WM_INPUTLANGCHANGEREQUEST {
                ASKED.set(l.0);
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        std::thread::spawn(|| unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteLayouts-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let class = w!("ShelliteLayouts");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), lpszClassName: class, ..Default::default() });
            let outer = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 200, 100, None, None, None, None).unwrap();
            let field = CreateWindowExW(WINDOW_EX_STYLE(0), class, None, WS_CHILD | WS_VISIBLE, 0, 0, 100, 50, Some(outer), None, None, None).unwrap();
            let _ = SetFocus(Some(field));
            assert_eq!(typed_into(id(outer)).0, field);
            assert!(ask(id(outer), 0xf001_0409));
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            assert_eq!(ASKED.get(), 0xf001_0409u32 as i32 as isize);
            DestroyWindow(outer).unwrap();
        })
        .join()
        .unwrap();
    }
}
