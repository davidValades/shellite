//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::Post;
use smooth_core::tiles::Arrow;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key on its own.
    Win,
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    Quick,
    /// Win+N: the notifications in the home panel.
    Notifications,
    Tray,
    Search,
    /// Win+V: what was copied.
    Clips,
    /// Win+. and Win+; when there is no Explorer to answer them.
    Emoji,
    /// A key pressed while the panel of emojis is open. The keyboard stays with the program that has it.
    Pick(Stroke),
    /// Win+Space without Explorer: the next keyboard layout; with Shift the one before.
    Layout(bool),
    /// Ctrl+Win+V: the volume of each app, and where the sound goes.
    Sound,
    /// Alt+Tab pressed; true goes backwards.
    Switch(bool),
    /// Alt released: go to the chosen window.
    SwitchDone,
    /// A key pressed while the switcher is open.
    SwitchKey(u16),
    VolumeUp,
    VolumeDown,
    Mute,
    /// Win+E, Win+R and Win+D or Win+M, when there is no Explorer to answer them.
    Files,
    Run,
    Desktop,
    /// Win+Shift+M: what those two put away comes back.
    Restore,
    CreateDesktop,
    PreviousDesktop,
    NextDesktop,
    CloseDesktop,
    Settings,
    /// Win+Shift+S.
    Snip,
    /// Win and an arrow.
    Snap(Arrow),
    Arrange,
    /// Win+Shift and an arrow: to the screen on the right, or on the left.
    Throw(bool),
    /// Win+Tab, Win+X and Win+P.
    Overview,
    Tools,
    Project,
    /// A shortcut that belongs to Windows, but Windows did not get to see it. With Shift?
    Native(u16, bool),
}

/// A key together with all that decides what it types.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stroke {
    pub vk: u16,
    pub scan: u16,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// Handle standalone Win while leaving Win combinations to Windows.
pub static WIN_ONLY: AtomicBool = AtomicBool::new(false);
pub static WIN: AtomicBool = AtomicBool::new(false);
pub static ALT_TAB: AtomicBool = AtomicBool::new(false);
pub static VOLUME: AtomicBool = AtomicBool::new(false);
pub static CLIPS: AtomicBool = AtomicBool::new(false);
pub static NOTES: AtomicBool = AtomicBool::new(false);
/// Win+. is ours.
pub static EMOJI: AtomicBool = AtomicBool::new(false);
/// Set by the shell while the panel of emojis is open.
static PICKING: AtomicBool = AtomicBool::new(false);
/// Keys for that panel which the shell has not looked at yet.
static WAITING: AtomicU32 = AtomicU32::new(0);
/// With more than this the shell does not answer, and the keyboard goes back to the program in front.
const PATIENCE: u32 = 32;
/// Set by the shell while the window switcher is open.
pub static SWITCHING: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIP: AtomicU64 = AtomicU64::new(0);

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIP.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

/// Take the keys for the panel of emojis, or give them back.
pub fn pick(on: bool) {
    WAITING.store(0, Relaxed);
    PICKING.store(on, Relaxed);
}
/// The shell has looked at one of them.
pub fn picked() {
    // Its new name, `try_update`, is not in the oldest Rust that builds this.
    #[allow(deprecated)]
    let _ = WAITING.fetch_update(Relaxed, Relaxed, |n| Some(n.saturating_sub(1)));
}

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// By a finger, not by a program.
    by_hand: bool,
    /// Windows itself has seen a Win key held during this press.
    win_async: bool,
    /// Hardware timestamp when `win` became true.
    win_at: u32,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    /// Ctrl, Alt or Shift was held too, as at the beginning of a shortcut. Then letting go of Win does not mean Start.
    with: bool,
    alt: bool,
    shift: bool,
    alt_kept: bool,
    /// Windows does not know that Win is down, see `On::deaf`.
    hidden: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
    /// The last key that went to the panel of emojis, until it is let go.
    held: Option<u16>,
}
impl Default for Machine {
    fn default() -> Self {
        Self {
            win: false,
            by_hand: false,
            win_async: false,
            win_at: 0,
            used: false,
            kept: false,
            with: false,
            alt: false,
            shift: false,
            alt_kept: false,
            hidden: false,
            down: [false; 256],
            eaten: [false; 256],
            held: None,
        }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
}
struct On {
    win_only: bool,
    win: bool,
    alt_tab: bool,
    volume: bool,
    clips: bool,
    notes: bool,
    emoji: bool,
    /// The panel of emojis is open.
    picking: bool,
    switching: bool,
    /// Explorer is not there.
    alone: bool,
    /// Windows refuses the keys we would slip in. Some games see to that, even while they are minimised. Then the only
    /// way to keep its Start menu closed is not to tell it about Win at all.
    deaf: bool,
}

/// The modifiers as Windows sees them.
#[derive(Clone, Copy)]
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

impl Machine {
    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held, now: u32) {
        let win = matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN);
        if matches!(VIRTUAL_KEY(vk), VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL) {
            // These change with this very event.
            return;
        }
        if self.win && !win && self.hidden {
            // Windows is no help here. Long after the last key it was let go of where we could not see it.
            if now.wrapping_sub(self.win_at) >= 5000 {
                (self.win, self.used, self.hidden) = (false, true, false);
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        } else if self.win && !win {
            if h.win {
                self.win_async = true;
            } else if self.win_async || self.used || now.wrapping_sub(self.win_at) >= 2000 {
                self.used = true;
                self.win = false;
                self.win_async = false;
                self.down[VK_LWIN.0 as usize] = false;
                self.down[VK_RWIN.0 as usize] = false;
            }
        }
        self.alt &= h.alt;
        self.shift &= h.shift;
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
        }
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On, now: u32, injected: bool) -> Verdict {
        let i = vk as usize & 255;
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN) {
            // Whoever keeps Win back for a moment sends it again while the finger is still on it. Without a finger on it,
            // it is a press like any other: from a remote desktop, or the button of a mouse.
            if injected && (self.win && self.by_hand || !down && !self.down[i]) {
                return Verdict::default();
            }
            if down && !self.win {
                self.by_hand = !injected;
            }
        }
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on, now);
        if matches!(out.key, Some(Key::Pick(_))) {
            self.held = Some(vk);
        } else if self.held == Some(vk) {
            // Enter closes the panel. Held a little longer it would send the message the emoji is for.
            out.swallow |= down && was;
            self.held = self.held.filter(|_| down && was);
        }
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On, now: u32) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was && !self.win {
                        let with = self.alt || self.shift || self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
                        (self.win, self.win_async, self.used, self.with, self.kept, self.win_at) = (true, false, false, with, false, now);
                        self.hidden = on.deaf && (on.win || on.win_only);
                    }
                    if self.hidden {
                        self.win_at = now;
                        out.swallow = true;
                    }
                } else if !self.down[VK_LWIN.0 as usize] && !self.down[VK_RWIN.0 as usize] {
                    self.win_async = false;
                    let active = std::mem::replace(&mut self.win, false);
                    if active && !self.used && (on.win || on.win_only || self.kept) {
                        // Again, for those who hold Win back and give it to Windows only after the other key.
                        out.mask = true;
                        if !self.kept && !self.with {
                            out.key = Some(Key::Win);
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                if !down {
                    if on.switching {
                        out.key = Some(Key::SwitchDone);
                    }
                    out.mask = std::mem::take(&mut self.alt_kept);
                }
                self.alt = down;
                if self.win {
                    self.used = true;
                }
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                self.shift = down;
                self.with |= self.win && down;
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                self.used |= self.win && down;
                return out;
            }
            _ => {}
        }
        if on.volume && !self.win {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        if v == VK_TAB && self.alt && !self.win && on.alt_tab {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::Switch(self.shift)) };
        }
        // Ctrl+Esc is the standard Windows fallback for Start; Ctrl+Shift+Esc stays Task Manager.
        if on.win && v == VK_ESCAPE && !self.win && !self.alt && !self.shift && (self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize]) {
            return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Win) };
        }
        if on.switching && self.alt {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::SwitchKey(vk)) };
        }
        if on.picking && !self.win {
            if let Some(out) = self.pick(v, down, was) {
                return out;
            }
        }
        if self.win {
            let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
            if !self.alt && ctrl && !self.shift {
                let key = match v {
                    VK_V if on.win => Some(Key::Sound),
                    VK_D if on.alone => Some(Key::CreateDesktop),
                    VK_LEFT if on.alone => Some(Key::PreviousDesktop),
                    VK_RIGHT if on.alone => Some(Key::NextDesktop),
                    VK_F4 if on.alone => Some(Key::CloseDesktop),
                    _ => None,
                };
                if let Some(k) = key {
                    self.kept = true;
                    return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(k) };
                }
            }
            if !self.alt && !ctrl {
                let k = match vk {
                    0x56 if on.clips && !self.shift => Some(Key::Clips),
                    // The full stop, and the key that has the semicolon in the United States.
                    0xBE | 0xBA if on.emoji && !self.shift => Some(Key::Emoji),
                    0x20 if on.alone => Some(Key::Layout(self.shift)),
                    0x49 if on.alone && !self.shift => Some(Key::Settings),
                    0x53 if on.alone && self.shift => Some(Key::Snip),
                    0x25 | 0x27 if on.alone && self.shift => Some(Key::Throw(vk == 0x27)),
                    0x09 if on.alone => Some(Key::Overview),
                    0x58 if on.alone && !self.shift => Some(Key::Tools),
                    0x50 if on.alone && !self.shift => Some(Key::Project),
                    0x5A if on.alone && !self.shift && crate::tiles::ACTIVE.load(std::sync::atomic::Ordering::Relaxed) => Some(Key::Arrange),
                    0x25 if on.alone && !self.shift => Some(Key::Snap(Arrow::Left)),
                    0x26 if on.alone && !self.shift => Some(Key::Snap(Arrow::Up)),
                    0x27 if on.alone && !self.shift => Some(Key::Snap(Arrow::Right)),
                    0x28 if on.alone && !self.shift => Some(Key::Snap(Arrow::Down)),
                    0x45 if on.alone && !self.shift => Some(Key::Files),
                    0x52 if on.alone && !self.shift => Some(Key::Run),
                    0x44 | 0x4D if on.alone && !self.shift => Some(Key::Desktop),
                    0x4D if on.alone && self.shift => Some(Key::Restore),
                    _ if !on.win => None,
                    0x31..=0x39 => Some(Key::App(vk as usize - 0x31, self.shift)),
                    0x41 if !self.shift => Some(Key::Quick),
                    0x42 if !self.shift => Some(Key::Tray),
                    0x4E if on.notes && !self.shift => Some(Key::Notifications),
                    // Win+Shift+S is a screenshot and stays with Windows.
                    0x53 | 0x51 if !self.shift => Some(Key::Search),
                    _ => None,
                };
                if let Some(k) = k {
                    self.kept = true;
                    // At once: under load the release of Win may get to Windows without us.
                    return Verdict { swallow: true, mask: down && !was, key: (down && !was).then_some(k) };
                }
            }
            if down {
                self.used = true;
            }
            if self.hidden {
                self.win_at = now;
                let alone = !self.alt && !self.down[VK_LCONTROL.0 as usize] && !self.down[VK_RCONTROL.0 as usize];
                if alone && native(v, self.shift) {
                    return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Native(vk, self.shift)) };
                }
            }
        }
        out
    }
    /// A key while the panel of emojis is open; `None` when it goes to the program in front as always.
    fn pick(&self, v: VIRTUAL_KEY, down: bool, was: bool) -> Option<Verdict> {
        let ctrl = self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize];
        let moves = matches!(v, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_BACK);
        // Ctrl and Alt together are AltGr. Each on its own is a shortcut of the program, but for a few.
        let ours = match (ctrl, self.alt) {
            (true, false) => matches!(v, VK_TAB | VK_BACK | VK_HOME | VK_END),
            (false, true) => false,
            _ => !matches!(v.0, 0x14 | 0x2C | 0x5D | 0x5F | 0x70..=0x91 | 0xA6..=0xB7 | 0xE5),
        };
        // Held since before the panel opened: the program has seen it go down.
        if !ours || was && !self.eaten[v.0 as usize & 255] {
            return None;
        }
        let stroke = Stroke { vk: v.0, scan: 0, shift: self.shift, ctrl, alt: self.alt };
        // Letters do not repeat: the full stop that opened the panel may still be down.
        Some(Verdict { swallow: true, mask: false, key: (down && (!was || moves)).then_some(Key::Pick(stroke)) })
    }
}

/// The shortcuts of Windows that the shell can carry out by itself.
fn native(v: VIRTUAL_KEY, shift: bool) -> bool {
    if shift {
        v == VK_S
    } else {
        matches!(v, VK_D | VK_E | VK_G | VK_I | VK_L | VK_M | VK_P | VK_R | VK_UP | VK_DOWN)
    }
}

thread_local! {
    static STATE: RefCell<(Machine, Option<Post<Key>>)> = RefCell::new((Machine::default(), None));
}

const OURS: usize = 0x534d_4f4f;

/// False if Windows did not take it.
fn mask_key() -> bool {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe { SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32) == 2 }
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } } }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// The events that type a text whatever the keyboard has on it.
fn typing(text: &str) -> Vec<INPUT> {
    let key = |c: u16, up| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: c, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } },
    };
    text.encode_utf16().flat_map(|c| [key(c, false), key(c, true)]).collect()
}
/// Type a text into the window that has the keyboard, without the clipboard. False if Windows did not take it.
pub fn write(text: &str) -> bool {
    let all = typing(text);
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) as usize == all.len() }
}
/// Is something held down that would turn typed text into shortcuts?
pub fn commanding() -> bool {
    [VK_LWIN, VK_RWIN, VK_CONTROL, VK_MENU].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}
pub fn shift() -> bool {
    unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 }
}
/// What a key types with the keyboard layout of a window.
pub fn character(k: Stroke, window: isize) -> Option<char> {
    // What programs type without a key, such as the keyboard on the screen, says so itself.
    if k.vk == VK_PACKET.0 {
        return char::from_u32(k.scan as u32).filter(|c| !c.is_control());
    }
    let mut state = [0u8; 256];
    for (key, on) in [(VK_SHIFT, k.shift), (VK_CONTROL, k.ctrl), (VK_MENU, k.alt)] {
        state[key.0 as usize] = if on { 0x80 } else { 0 };
    }
    let mut out = [0u16; 8];
    // Leaves alone what the program has typed so far of an accent.
    const LEAVE: u32 = 4;
    let n = unsafe { ToUnicodeEx(k.vk as u32, k.scan as u32, &state, &mut out, LEAVE, Some(GetKeyboardLayout(GetWindowThreadProcessId(crate::util::hwnd(window), None)))) };
    let c = char::decode_utf16(out[..n.clamp(0, 8) as usize].iter().copied()).next()?.ok()?;
    (!c.is_control()).then_some(c)
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    [VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let injected = k.flags.contains(LLKHF_INJECTED);
                let on = On {
                    win_only: WIN_ONLY.load(Relaxed),
                    win: WIN.load(Relaxed),
                    alone: crate::desktop::alone(),
                    alt_tab: ALT_TAB.load(Relaxed),
                    volume: VOLUME.load(Relaxed),
                    clips: CLIPS.load(Relaxed),
                    notes: NOTES.load(Relaxed),
                    emoji: EMOJI.load(Relaxed),
                    picking: PICKING.load(Relaxed),
                    switching: SWITCHING.load(Relaxed),
                    // Tried out before it matters: once Windows has seen Win it is too late.
                    deaf: down && matches!(VIRTUAL_KEY(k.vkCode as u16), VK_LWIN | VK_RWIN) && !mask_key(),
                };
                let v = STATE.with_borrow_mut(|(m, post)| {
                    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (held(VK_LWIN) || held(VK_RWIN)) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    m.agree(k.vkCode as u16, Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) }, k.time);
                    if on.switching && !m.alt && !held(VK_MENU) {
                        // Alt was released where we could not see it.
                        SWITCHING.store(false, Relaxed);
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    let mut v = m.step(k.vkCode as u16, down, &on, k.time, injected);
                    if let Some(Key::Pick(s)) = &mut v.key {
                        s.scan = k.scanCode as u16;
                        if WAITING.fetch_add(1, Relaxed) >= PATIENCE {
                            PICKING.store(false, Relaxed);
                        }
                    }
                    if v.key == Some(Key::Native(VK_S.0, true)) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                        // Before the shell gets to it, so the next key already goes to the switcher.
                        if matches!(key, Key::Switch(_)) {
                            SWITCHING.store(true, Relaxed);
                        }
                        p(key);
                    }
                    v
                });
                if v.mask {
                    mask_key();
                }
                if v.swallow {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Install the hook. Does nothing if it is already there.
pub fn start(post: Post<Key>) {
    if THREAD.load(Relaxed) != 0 {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("keys", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post)));
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        if let Ok(h) = h {
            let _ = UnhookWindowsHookEx(h);
        }
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}
/// Whether keys are taken at all.
pub fn running() -> bool {
    THREAD.load(Relaxed) != 0
}
/// Remove the hook entirely.
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        SWITCHING.store(false, Relaxed);
        pick(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: On = On { win_only: false, win: true, alt_tab: true, volume: true, clips: true, notes: true, emoji: true, picking: false, switching: false, deaf: false, alone: false };
    fn run(m: &mut Machine, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
        keys.iter().map(|k| m.step(k.0, k.1, on, 0, false)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn desktop_shortcuts_are_only_ours_without_explorer() {
        for (vk, key) in [(VK_D, Key::CreateDesktop), (VK_LEFT, Key::PreviousDesktop), (VK_RIGHT, Key::NextDesktop), (VK_F4, Key::CloseDesktop)] {
            for (first, second) in [(LWIN, VK_LCONTROL.0), (VK_RCONTROL.0, LWIN)] {
                let events = [(first, true), (second, true), (vk.0, true), (vk.0, true), (second, false), (vk.0, false), (first, false)];
                let native = run(&mut Machine::default(), &ALL, &events);
                assert!(native.iter().all(|v| !v.swallow && v.key.is_none()));
                let ours = run(&mut Machine::default(), &On { alone: true, win: false, ..ALL }, &events);
                assert_eq!(ours.iter().filter_map(|v| v.key).collect::<Vec<_>>(), [key]);
                assert!(ours[2].swallow && ours[3].swallow && ours[5].swallow);
            }
        }
    }

    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        assert!(v.iter().all(|v| !v.swallow));
    }
    /// With sticky keys a modifier is let go of before the other key is pressed, and Windows goes on saying that it is held.
    #[test]
    fn what_sticky_keys_hold_goes_to_windows() {
        let up = Held { win: false, alt: false, shift: false, ctrl: false };
        let tapped = |on: &On, modifier: u16, key: u16, held: Held| {
            let mut m = Machine::default();
            [(modifier, true, up), (modifier, false, held), (key, true, held), (key, false, up)].map(|(vk, down, held)| {
                m.agree(vk, held, 0);
                m.step(vk, down, on, 0, false)
            })
        };
        for on in [ALL, On { alone: true, ..ALL }] {
            // Windows gets every one of these keys, so it can put them together itself.
            for (modifier, key, held) in [
                (ALT, TAB, Held { alt: true, ..up }),
                (ALT, VK_F4.0, Held { alt: true, ..up }),
                (VK_LCONTROL.0, VK_ESCAPE.0, Held { ctrl: true, ..up }),
                (VK_LCONTROL.0, VK_C.0, Held { ctrl: true, ..up }),
                (VK_LSHIFT.0, VK_A.0, Held { shift: true, ..up }),
            ] {
                assert!(tapped(&on, modifier, key, held).iter().all(|v| *v == Verdict::default()), "{modifier:x} {key:x}");
            }
            // Win opens Start as soon as it is let go of, with a key of ours after it. So the settings do not promise that
            // Win and E work one after the other.
            let v = tapped(&on, LWIN, VK_E.0, Held { win: true, ..up });
            assert_eq!(v[1], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
            assert!([&v[0], &v[2], &v[3]].into_iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn win_z_and_arrows_have_only_one_owner() {
        // ACTIVE is shared with the drag tests. Exercise it in a separate process.
        if !crate::away::away("win_z_and_arrows_have_only_one_owner") {
            return;
        }
        for active in [false, true, false] {
            crate::tiles::ACTIVE.store(active, Relaxed);
            for alone in [false, true] {
                let on = On { alone, ..ALL };
                for (vk, key, ours) in [
                    (VK_Z, Key::Arrange, alone && active),
                    (VK_LEFT, Key::Snap(Arrow::Left), alone),
                    (VK_UP, Key::Snap(Arrow::Up), alone),
                    (VK_RIGHT, Key::Snap(Arrow::Right), alone),
                    (VK_DOWN, Key::Snap(Arrow::Down), alone),
                ] {
                    let v = run(&mut Machine::default(), &on, &[(LWIN, true), (vk.0, true), (vk.0, true), (vk.0, false), (LWIN, false)]);
                    assert_eq!(v[1].key, ours.then_some(key));
                    assert!(v[2..].iter().all(|e| e.key.is_none()));
                    assert!(v[1..4].iter().all(|e| e.swallow == ours));
                }
            }
        }
    }
    #[test]
    fn without_explorer_its_shortcuts_are_ours() {
        let on = On { alone: true, ..ALL };
        for (k, key) in [
            (0x45, Key::Files),
            (0x52, Key::Run),
            (0x44, Key::Desktop),
            (0x49, Key::Settings),
            (0x25, Key::Snap(Arrow::Left)),
            (0x28, Key::Snap(Arrow::Down)),
            (0x09, Key::Overview),
            (0x58, Key::Tools),
            (0x50, Key::Project),
        ] {
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (k, true), (k, false), (LWIN, false)]);
            assert_eq!((v[1].key, v[1].swallow, v[3].key), (Some(key), true, None));
        }
        let v = run(&mut Machine::default(), &on, &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true)]);
        assert_eq!(v[2].key, Some(Key::Snip));
        let v = run(&mut Machine::default(), &on, &[(LWIN, true), (VK_LSHIFT.0, true), (0x27, true), (0x27, false), (0x25, true)]);
        assert_eq!((v[2].key, v[4].key), (Some(Key::Throw(true)), Some(Key::Throw(false))));
        // With Explorer around, all of this is its business.
        for k in [0x09, 0x58, 0x50, 0x25] {
            assert!(run(&mut Machine::default(), &ALL, &[(LWIN, true), (k, true)]).iter().all(|v| v.key.is_none()), "{k:x}");
        }
        // Win+Shift+R is for recording the screen.
        assert!(run(&mut Machine::default(), &on, &[(LWIN, true), (VK_LSHIFT.0, true), (0x52, true)]).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn game_mode_keeps_win_combinations_native() {
        let on = On { win_only: true, win: false, alt_tab: false, volume: false, clips: false, notes: false, emoji: false, picking: false, switching: false, deaf: false, alone: false };
        for win in [LWIN, VK_RWIN.0] {
            let press = [(win, true), (win, false)];
            assert_eq!(run(&mut Machine::default(), &on, &press)[1], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
            for key in [VK_A.0, VK_S.0, VK_V.0, VK_E.0, VK_1.0] {
                let chord = [(win, true), (key, true), (key, false), (win, false)];
                assert!(run(&mut Machine::default(), &on, &chord).iter().all(|v| *v == Verdict::default()));
            }
        }
        let keys = [(ALT, true), (TAB, true), (TAB, false), (ALT, false), (VK_VOLUME_UP.0, true), (VK_VOLUME_UP.0, false)];
        assert!(run(&mut Machine::default(), &on, &keys).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn when_windows_takes_no_keys_from_us() {
        for on in [On { deaf: true, ..ALL }, On { deaf: true, win_only: true, win: false, clips: false, notes: false, ..ALL }] {
            // On its own: Windows hears nothing of it, so it cannot open its Start either.
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
            assert!(v.iter().all(|v| v.swallow));
            assert_eq!((v[0].key, v[1].key, v[2].key), (None, None, Some(Key::Win)));
            // What Windows would do with it is left to the shell, and what nobody can do goes to the game.
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (VK_E.0, true), (VK_E.0, false), (VK_W.0, true), (VK_W.0, false), (LWIN, false), (VK_E.0, true)]);
            assert_eq!((v[1].key, v[1].swallow, v[2].swallow), (Some(Key::Native(VK_E.0, false)), true, true));
            assert!(v[3..5].iter().all(|v| *v == Verdict::default()));
            assert_eq!((v[5].swallow, v[5].key), (true, None), "Start must not open afterwards");
            assert_eq!(v[6], Verdict::default());
        }
        let v = run(&mut Machine::default(), &On { deaf: true, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!((v[1].key, v[3].key), (Some(Key::App(2, false)), None));
        // Win left to Windows stays with Windows, whatever becomes of our keys.
        let v = run(&mut Machine::default(), &On { deaf: true, win: false, ..ALL }, &[(LWIN, true), (LWIN, false)]);
        assert!(v.iter().all(|v| !v.swallow && v.key.is_none()));
        // Several while it is held, although Windows says that it is not.
        let mut m = Machine::default();
        let on = On { deaf: true, ..ALL };
        let none = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut at = |vk: u16, down: bool, now: u32| {
            m.agree(vk, none, now);
            m.step(vk, down, &on, now, false)
        };
        at(LWIN, true, 0);
        for t in [1000, 3000, 6000] {
            assert_eq!(at(VK_UP.0, true, t).key, Some(Key::Native(VK_UP.0, false)));
            at(VK_UP.0, false, t + 50);
        }
        assert_eq!(at(VK_E.0, true, 20_000), Verdict::default(), "nobody holds it for that long");
    }
    #[test]
    fn game_switcher_works_with_or_without_start() {
        for win_only in [false, true] {
            let on = On { win_only, win: false, alt_tab: true, volume: false, clips: false, notes: false, emoji: false, picking: false, switching: false, deaf: false, alone: false };
            let mut m = Machine::default();
            let start = run(&mut m, &on, &[(ALT, true), (TAB, true)]);
            assert_eq!(start[1], Verdict { swallow: true, mask: false, key: Some(Key::Switch(false)) });
            let switching = On { switching: true, ..on };
            let next = run(&mut m, &switching, &[(TAB, false), (VK_LSHIFT.0, true), (TAB, true), (TAB, false), (VK_LSHIFT.0, false), (ALT, false)]);
            assert!(next[0].swallow);
            assert_eq!(next[2].key, Some(Key::Switch(true)));
            assert_eq!(next[5].key, Some(Key::SwitchDone));
        }
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
    }
    #[test]
    fn win_n_opens_notifications() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x4E, true), (0x4E, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Notifications) });
        assert!(v[2].swallow);
        assert_eq!(v[3], Verdict { swallow: false, mask: true, key: None });
        // With nothing to show here, it stays with Windows.
        let v = run(&mut Machine::default(), &On { notes: false, ..ALL }, &[(LWIN, true), (0x4E, true), (0x4E, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(On { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
        // Nothing else is touched when only this is on.
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn win_m_is_ours_only_without_explorer() {
        const M: u16 = 0x4D;
        let keys = [(LWIN, true), (M, true), (M, true), (M, false), (LWIN, false)];
        // Also in a game, where the other shortcuts stay with Windows.
        for win in [true, false] {
            let v = run(&mut Machine::default(), &On { alone: true, win, ..ALL }, &keys);
            assert_eq!(v[1], Verdict { swallow: true, mask: true, key: Some(Key::Desktop) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow, v[4].key), (None, true, true, None));
        }
        assert!(run(&mut Machine::default(), &ALL, &keys).iter().all(|v| *v == Verdict::default()));
        let shift = [(LWIN, true), (VK_LSHIFT.0, true), (M, true), (M, false), (VK_LSHIFT.0, false), (LWIN, false)];
        assert!(run(&mut Machine::default(), &ALL, &shift).iter().all(|v| *v == Verdict::default()));
        let v = run(&mut Machine::default(), &On { alone: true, ..ALL }, &shift);
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Restore) });
        assert!(v[3].swallow && v[5].key.is_none(), "Start must not open afterwards");
    }
    #[test]
    fn sound_shortcut() {
        const CTRL: u16 = VK_LCONTROL.0;
        const V: u16 = 0x56;
        // Ctrl then Win then V.
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (LWIN, true), (V, true), (V, true), (V, false), (LWIN, false), (CTRL, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Sound) });
        assert_eq!((v[3].key, v[3].swallow, v[4].swallow), (None, true, true));
        assert_eq!(v[5], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
        // Win then Ctrl then V.
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (CTRL, true), (V, true), (V, false), (CTRL, false), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::Sound) });
        assert!(v[3].swallow);
        // Ctrl+Win+Shift+V and win: false stay with Windows.
        for (on, keys) in [
            (ALL, &[(CTRL, true), (LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false), (VK_LSHIFT.0, false), (LWIN, false), (CTRL, false)][..]),
            (On { win: false, ..ALL }, &[(CTRL, true), (LWIN, true), (V, true), (V, false), (LWIN, false), (CTRL, false)][..]),
        ] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn alt_tab() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1].key, Some(Key::Switch(false)));
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (0x31, true), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::SwitchKey(0x31)) });
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
    }
    #[test]
    fn releases_follow_their_presses() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = 0x57;
        let mut m = Machine::default();
        // AltGr is Ctrl and Alt together; W was held before.
        run(&mut m, &ALL, &[(W, true), (CTRL, true), (VK_RMENU.0, true), (TAB, true)]);
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, false), (TAB, false), (0x31, true), (VK_RMENU.0, false)]);
        assert!(v[0].swallow, "repeats belong to the switcher");
        assert!(!v[1].swallow && !v[2].swallow, "Windows saw these go down");
        assert!(v[3].swallow, "and this one it did not");
        assert!(run(&mut m, &ALL, &[(0x31, false)])[0].swallow, "even when the switcher is gone");
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false }, 100);
        assert_eq!(m.step(0x41, true, &ALL, 100, false), Verdict::default(), "just the letter a");
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_space() {
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 110);
        assert_eq!(m.step(VK_SPACE.0, true, &ALL, 110, false), Verdict::default());
        // A downstream hook (e.g. PowerToys) re-injects Win down.
        assert_eq!(m.step(LWIN, true, &ALL, 110, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 220, false), Verdict::default());
        m.agree(VK_SPACE.0, no_win, 236);
        assert_eq!(m.step(VK_SPACE.0, false, &ALL, 236, false), Verdict::default());
    }
    #[test]
    fn deferred_win_and_injected_replay_for_win_v_passthrough_and_kept() {
        const V: u16 = 0x56;
        let no_win = Held { win: false, alt: false, shift: false, ctrl: false };

        // Passthrough (clips: false): system Win+V opens and releasing Win neither masks nor opens Start.
        let mut m = Machine::default();
        let off = On { clips: false, ..ALL };
        assert_eq!(m.step(LWIN, true, &off, 0, false), Verdict::default());
        m.agree(V, no_win, 200);
        assert_eq!(m.step(V, true, &off, 200, false), Verdict::default());
        assert_eq!(m.step(LWIN, true, &off, 200, true), Verdict::default());
        assert_eq!(m.step(V, false, &off, 300, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &off, 360, false), Verdict::default());

        // Kept (clips: true): Win+V is swallowed and emits Key::Clips; releasing Win only masks.
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        m.agree(V, no_win, 200);
        assert_eq!(m.step(V, true, &ALL, 200, false), Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
        assert_eq!(m.step(LWIN, true, &ALL, 200, true), Verdict::default());
        assert_eq!(m.step(V, false, &ALL, 300, false), Verdict { swallow: true, mask: false, key: None });
        assert_eq!(m.step(LWIN, false, &ALL, 360, false), Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn a_win_key_sent_by_a_program() {
        let mut m = Machine::default();
        let mut sent = |vk, down| m.step(vk, down, &ALL, 0, true);
        assert_eq!(sent(LWIN, true), Verdict::default());
        assert_eq!(sent(LWIN, false), Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        sent(LWIN, true);
        assert_eq!(sent(0x56, true), Verdict { swallow: true, mask: true, key: Some(Key::Clips) });
        sent(0x56, false);
        assert_eq!(sent(LWIN, false), Verdict { swallow: false, mask: true, key: None });
        // The next one is by hand again, and only the finger ends it.
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 0, true), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 0, false).key, Some(Key::Win));
    }
    #[test]
    fn stray_win_release_does_not_open_start() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
    }
    #[test]
    fn agree_clearing_win_suppresses_start_on_release() {
        let mut m = Machine::default();
        assert_eq!(m.step(LWIN, true, &ALL, 0, false), Verdict::default());
        // After 2s without Windows reporting Win held, agree() clears win and marks used.
        m.agree(VK_SPACE.0, Held { win: false, alt: false, shift: false, ctrl: false }, 2500);
        assert_eq!(m.step(VK_SPACE.0, true, &ALL, 2500, false), Verdict::default());
        assert_eq!(m.step(VK_SPACE.0, false, &ALL, 2510, false), Verdict::default());
        assert_eq!(m.step(LWIN, false, &ALL, 2520, false), Verdict::default());
    }
    #[test]
    fn both_win_keys_held() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(LWIN, true), (VK_RWIN.0, true), (0x33, true), (VK_RWIN.0, false), (LWIN, false)]);
        assert_eq!(v[0], Verdict::default());
        assert_eq!(v[1], Verdict::default());
        assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::App(2, false)) });
        assert_eq!(v[3], Verdict::default());
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
    }
    #[test]
    fn win_release_after_modifiers_or_without_press() {
        const CTRL: u16 = VK_LCONTROL.0;
        const SHIFT: u16 = VK_LSHIFT.0;
        // Modifiers held before Win, or Shift pressed with Win, must not open Start on Win release.
        for keys in [
            &[(CTRL, true), (LWIN, true), (LWIN, false), (CTRL, false)][..],
            &[(ALT, true), (LWIN, true), (LWIN, false), (ALT, false)][..],
            &[(SHIFT, true), (LWIN, true), (LWIN, false), (SHIFT, false)][..],
            &[(LWIN, true), (SHIFT, true), (SHIFT, false), (LWIN, false)][..],
        ] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| v.key.is_none()));
        }
        // Win+Shift+1 still launches a new window and masks Windows Start on release, in either modifier order.
        for keys in [
            &[(LWIN, true), (SHIFT, true), (0x31, true), (0x31, false), (SHIFT, false), (LWIN, false)][..],
            &[(SHIFT, true), (LWIN, true), (0x31, true), (0x31, false), (LWIN, false), (SHIFT, false)][..],
        ] {
            let v = run(&mut Machine::default(), &ALL, keys);
            assert_eq!(v[2], Verdict { swallow: true, mask: true, key: Some(Key::App(0, true)) });
            let release = v.iter().zip(keys).find(|(_, k)| *k == &(LWIN, false)).unwrap().0;
            assert_eq!(*release, Verdict { swallow: false, mask: true, key: None });
        }
        // Alt was let go where we could not see it, over a program running as administrator.
        let mut m = Machine::default();
        m.step(ALT, true, &ALL, 0, false);
        m.agree(LWIN, Held { win: false, alt: false, shift: false, ctrl: false }, 0);
        assert_eq!(run(&mut m, &ALL, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
    }
    #[test]
    fn ctrl_esc_opens_start() {
        const CTRL: u16 = VK_LCONTROL.0;
        const ESC: u16 = VK_ESCAPE.0;
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (ESC, true), (ESC, true), (ESC, false), (CTRL, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Win) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert!(v[3].swallow && !v[4].swallow);
        // Ctrl+Shift+Esc stays Task Manager, and handing Win back to Windows leaves Ctrl+Esc alone.
        let v = run(&mut Machine::default(), &ALL, &[(CTRL, true), (VK_LSHIFT.0, true), (ESC, true), (ESC, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(CTRL, true), (ESC, true), (ESC, false), (CTRL, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = On { win: false, alt_tab: false, volume: false, clips: false, notes: false, ..ALL };
        let v = run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn emojis_and_layouts_only_when_they_are_ours() {
        const STOP: u16 = 0xBE;
        for (k, on, want) in [
            (STOP, ALL, Some(Key::Emoji)),
            (0xBA, ALL, Some(Key::Emoji)),
            (STOP, On { emoji: false, ..ALL }, None),
            (VK_SPACE.0, On { alone: true, ..ALL }, Some(Key::Layout(false))),
            (VK_SPACE.0, ALL, None),
        ] {
            let v = run(&mut Machine::default(), &on, &[(LWIN, true), (k, true), (k, false), (LWIN, false)]);
            assert_eq!((v[1].key, v[1].swallow, v[2].swallow), (want, want.is_some(), want.is_some()), "{k:x}");
            assert!(want.is_none() || v[3].key.is_none(), "letting go of Win is not Start");
        }
        let v = run(&mut Machine::default(), &On { alone: true, ..ALL }, &[(LWIN, true), (VK_LSHIFT.0, true), (VK_SPACE.0, true)]);
        assert_eq!(v[2].key, Some(Key::Layout(true)));
    }
    #[test]
    fn the_panel_gets_what_is_typed_and_the_program_its_shortcuts() {
        let on = On { picking: true, ..ALL };
        let (a, ctrl, alt, right) = (0x41, VK_LCONTROL.0, VK_LMENU.0, VK_RIGHT.0);
        let stroke = |vk| Stroke { vk, ..Default::default() };
        // A letter comes once, an arrow repeats, and neither gets to the program.
        let v = run(&mut Machine::default(), &on, &[(a, true), (a, true), (a, false), (right, true), (right, true), (right, false)]);
        assert!(v.iter().all(|v| v.swallow));
        assert_eq!(v.iter().map(|v| v.key).collect::<Vec<_>>(), [Some(Key::Pick(stroke(a))), None, None, Some(Key::Pick(stroke(right))), Some(Key::Pick(stroke(right))), None]);
        // Shortcuts and modifiers are not ours; AltGr types.
        let v = run(&mut Machine::default(), &on, &[(ctrl, true), (0x43, true), (0x43, false), (VK_TAB.0, true), (ctrl, false), (alt, true), (a, true), (VK_F4.0, true)]);
        assert_eq!(v.iter().map(|v| v.swallow).collect::<Vec<_>>(), [false, false, false, true, false, false, false, false]);
        let v = run(&mut Machine::default(), &on, &[(ctrl, true), (VK_RMENU.0, true), (0x32, true)]);
        assert_eq!(v[2].key, Some(Key::Pick(Stroke { vk: 0x32, ctrl: true, alt: true, ..Default::default() })));
        // Win still means Win.
        assert_eq!(run(&mut Machine::default(), &on, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
    }
    #[test]
    fn a_key_goes_up_where_it_went_down() {
        let (open, closed) = (On { picking: true, ..ALL }, ALL);
        let mut m = Machine::default();
        // Down before the panel, up after it opened: all of it belongs to the program.
        assert!(!m.step(0x41, true, &closed, 0, false).swallow);
        assert_eq!(m.step(0x41, true, &open, 1, false), Verdict::default());
        assert!(!m.step(0x41, false, &open, 2, false).swallow);
        // Enter closes the panel; its release does not reach the program.
        assert!(m.step(VK_RETURN.0, true, &open, 3, false).key.is_some());
        // Nor do its repeats, which would send the message. Pressed again it is the program's.
        assert_eq!(m.step(VK_RETURN.0, true, &closed, 4, false), Verdict { swallow: true, ..Default::default() });
        assert!(m.step(VK_RETURN.0, false, &closed, 4, false).swallow);
        assert!(!m.step(VK_RETURN.0, true, &closed, 4, false).swallow && !m.step(VK_RETURN.0, false, &closed, 4, false).swallow);
        // The full stop that opened it is still down.
        m.step(LWIN, true, &closed, 5, false);
        assert_eq!(m.step(0xBE, true, &closed, 6, false).key, Some(Key::Emoji));
        m.step(LWIN, false, &open, 7, false);
        assert_eq!(m.step(0xBE, true, &open, 8, false), Verdict { swallow: true, ..Default::default() });
        assert!(m.step(0xBE, false, &open, 9, false).swallow);
    }
    #[test]
    fn a_text_is_typed_as_it_is() {
        let all: Vec<_> = typing("👋🏽é").iter().map(|i| unsafe { (i.Anonymous.ki.wVk.0, i.Anonymous.ki.wScan, i.Anonymous.ki.dwFlags.contains(KEYEVENTF_KEYUP), i.Anonymous.ki.dwExtraInfo) }).collect();
        let units: Vec<u16> = "👋🏽é".encode_utf16().collect();
        assert_eq!(all.len(), units.len() * 2);
        for (pair, u) in all.chunks(2).zip(units) {
            assert_eq!(pair, [(0, u, false, OURS), (0, u, true, OURS)]);
        }
    }
    #[test]
    fn a_shell_that_hangs_loses_the_keyboard_and_not_the_user() {
        pick(true);
        assert_eq!(WAITING.load(Relaxed), 0);
        picked();
        assert_eq!(WAITING.load(Relaxed), 0, "never below zero");
        assert!(PICKING.load(Relaxed));
        pick(false);
        assert!(!PICKING.load(Relaxed));
        assert_eq!(character(Stroke { vk: VK_PACKET.0, scan: 'ñ' as u16, ..Default::default() }, 0), Some('ñ'));
    }
}
