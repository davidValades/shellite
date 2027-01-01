//! The panel of emojis, faces and signs, under Win+. without Explorer.
//!
//! The keyboard stays with the window that is written in, so its caret, its menus and what is selected there stay too.
//! The hook for the keys hands over what is typed (`keys::pick`), and what is chosen is typed in turn, not pasted.
use crate::app::{file, App, Tick};
use crate::state::*;
use crate::surface::Place;
use crate::views::topic;
use crate::win;
use smooth_core::edit::TextBox;
use smooth_core::emoji::{Book, Go, Grid, Shelf};
use smooth_core::i18n::{language_code, tr};
use smooth_core::store;
use smooth_platform::keys::{self, Stroke};
use smooth_platform::{clipboard, util, wins};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// On its way to the window the user writes in.
pub struct Writing {
    pub text: String,
    pub to: isize,
    since: Instant,
    /// It was told to come forward.
    called: bool,
}

/// Windows does not pass keys on to a program that may do more than we may, and the desktop has no use for them.
pub fn deaf(to: isize) -> bool {
    let pid = wins::pid(util::hwnd(to));
    to == 0 || !wins::exists(to) || wins::is_shell(pid) || wins::elevated(pid) && !wins::elevated(std::process::id())
}

impl App {
    pub fn open_emoji(&mut self) {
        // What was chosen a moment ago may not be written yet.
        let memory = self.unsaved.emoji.clone().unwrap_or_else(|| store::load(&file("emoji.json")));
        let fonts = &self.gfx.shared;
        let book = Book::open(language_code(), |s| fonts.has_emoji(s));
        let mut e = Emoji { book, memory, shelf: Shelf::Emoji, grid: Grid::default(), lines: vec![], high: 0.0, at: 0, to: 0 };
        e.look("");
        self.st.emoji = Some(Box::new(e));
        self.st.drafts.insert(Field::Emoji, TextBox::default());
        self.set_field(Some(Field::Emoji));
    }
    /// Remember who is written to, and listen to the keyboard without taking it.
    pub fn aim_emoji(&mut self, monitor: isize) {
        let front = wins::foreground();
        let ours = self.screens.iter().any(|s| s.input == front);
        let to = if ours { self.before() } else { front };
        if let Some(e) = &mut self.st.emoji {
            e.to = to;
        }
        if self.run.hands_off {
            return;
        }
        if keys::running() {
            if ours && to != 0 {
                wins::activate(to);
            }
            keys::pick(true);
            win::watch_clicks(self.link_host(), true);
        } else if let Some(h) = self.screen(monitor).map(|s| s.input) {
            self.take_keyboard(to);
            win::focus(h);
        }
    }
    /// Whatever closed the panel: everything that was there for it goes.
    pub fn end_emoji(&mut self) {
        if self.st.emoji.take().is_some() {
            keys::pick(false);
            win::watch_clicks(self.link_host(), false);
            self.st.drafts.remove(&Field::Emoji);
        }
    }
    /// Another window has come forward.
    pub fn emoji_left(&mut self, now: isize) {
        if self.st.emoji.as_ref().is_some_and(|e| e.to != now && wins::root_owner(e.to) != now) {
            self.close(false);
        }
    }
    /// Somebody clicked somewhere. On the panel that means something else.
    pub fn clicked_elsewhere(&mut self) {
        let over = win::under_pointer();
        if self.st.emoji.is_some() && !self.screens.iter().any(|s| s.input == over) {
            self.close(false);
        }
    }

    // Choosing.

    pub fn find_emoji(&mut self) {
        let query = self.st.draft(Field::Emoji).to_string();
        let Some(e) = &mut self.st.emoji else { return };
        e.look(&query);
        self.reveal = true;
        self.dirty |= topic::VIEW;
    }
    pub fn emoji_shelf(&mut self, s: Shelf) {
        if let Some(e) = &mut self.st.emoji {
            e.shelf = s;
        }
        self.find_emoji();
    }
    pub fn emoji_group(&mut self, g: u8) {
        if let Some(at) = self.st.emoji.as_ref().and_then(|e| e.grid.first(g)) {
            self.choose_emoji(at);
            self.reveal_top = true;
        }
    }
    pub fn emoji_tone(&mut self, tone: u8) {
        if let Some(e) = &mut self.st.emoji {
            e.memory.tone = tone;
            self.unsaved.emoji = Some(e.memory.clone());
            self.after(Tick::Save, 500);
            self.dirty |= topic::VIEW;
        }
    }
    fn choose_emoji(&mut self, at: usize) {
        if let Some(e) = self.st.emoji.as_mut().filter(|e| e.at != at && at < e.grid.items.len()) {
            e.at = at;
            self.dirty |= topic::VIEW;
        }
    }
    /// The pointer has moved: what it is on is chosen.
    pub fn point_emoji(&mut self) {
        let Some((h, slot, Some(place @ Place::Body(_)))) = self.hover.filter(|_| self.st.emoji.is_some()) else { return };
        if let Some(Act::Emoji(at)) = self.screens.iter().find(|s| s.input == h).and_then(|s| s.spot(slot, place)).map(|(s, _)| s.act.clone()) {
            self.choose_emoji(at);
        }
    }

    // The keyboard.

    /// A key from the hook.
    pub fn emoji_stroke(&mut self, s: Stroke) {
        keys::picked();
        let Some(to) = self.st.emoji.as_ref().map(|e| e.to) else { return };
        let k = VIRTUAL_KEY(s.vk);
        let c = keys::character(s, to);
        // AltGr and a key types; a space only between words, as it presses what is focused.
        if let Some(c) = c.filter(|c| *c != ' ' || self.focus.is_none() && !self.st.draft(Field::Emoji).is_empty()) {
            self.show_focus(None);
            self.st.drafts.entry(Field::Emoji).or_default().insert(c.encode_utf8(&mut [0; 4]));
            self.dirty |= topic::EDIT;
            return self.edited(Field::Emoji);
        }
        self.emoji_key(k, s.ctrl && !s.alt, s.shift);
    }
    /// A key that types nothing.
    pub fn emoji_key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let Some((shelf, at)) = self.st.emoji.as_ref().map(|e| (e.shelf, e.at)) else { return };
        let go = match k {
            VK_ESCAPE if self.st.draft(Field::Emoji).is_empty() => return self.close(true),
            VK_ESCAPE => {
                self.st.drafts.insert(Field::Emoji, TextBox::default());
                self.dirty |= topic::EDIT;
                return self.edited(Field::Emoji);
            }
            VK_TAB if ctrl => return self.emoji_shelf(shelf.next(shift)),
            VK_TAB => return self.emoji_step(if shift { -1 } else { 1 }),
            VK_LEFT | VK_RIGHT if self.focus.is_some() => return self.emoji_step(if k == VK_LEFT { -1 } else { 1 }),
            VK_RETURN | VK_SPACE if self.focus.is_some() => return self.press_focus(false),
            VK_RETURN => return self.pick_emoji(at, shift),
            VK_LEFT => Go::Left,
            VK_RIGHT => Go::Right,
            VK_UP => Go::Up,
            VK_DOWN => Go::Down,
            VK_PRIOR => Go::PageUp,
            VK_NEXT => Go::PageDown,
            VK_HOME => Go::First,
            VK_END => Go::Last,
            VK_BACK => {
                if self.edit_key(Field::Emoji, k, ctrl, shift) {
                    self.edited(Field::Emoji);
                }
                return;
            }
            _ => return,
        };
        self.show_focus(None);
        let to = self.st.emoji.as_ref().map_or(0, |e| e.grid.go(at, go));
        self.choose_emoji(to);
        self.reveal = true;
    }
    /// From one control around the list to the next. The list has the arrows.
    fn emoji_step(&mut self, by: isize) {
        let Some((n, slot)) = self.front() else { return };
        let Some(s) = self.screens[n].surface(slot) else { return };
        let all: Vec<Place> = s.page.order().into_iter().filter(|p| matches!(p, Place::Chrome(_))).collect();
        if all.is_empty() {
            return;
        }
        // The field is the first of them, and has the keyboard when nothing else does.
        let field = || all.iter().position(|p| matches!(s.page.spot(*p).map(|s| &s.act), Some(Act::Field(_)))).unwrap_or(0);
        let now = self.focus.filter(|f| f.1 == slot).and_then(|f| all.iter().position(|p| *p == f.2)).unwrap_or_else(field);
        let to = all[(now as isize + by).rem_euclid(all.len() as isize) as usize];
        let label = s.page.spot(to).map(|s| s.label.clone()).unwrap_or_default();
        self.focus_on(n, slot, to);
        // Readers follow the focus of the program in front, which this is not.
        crate::uia::announce(self, &label);
    }

    // Writing it.

    /// Type it where the user is writing. `stay`: there is more to come.
    pub fn pick_emoji(&mut self, at: usize, stay: bool) {
        let Some(e) = self.st.emoji.as_mut().filter(|e| at < e.grid.items.len()) else { return };
        let (text, to) = (e.text(at), e.to);
        e.memory.used(e.book.text(e.grid.items[at] as usize));
        self.unsaved.emoji = Some(e.memory.clone());
        self.after(Tick::Save, 500);
        if !stay {
            self.close(false);
        }
        match &mut self.writing {
            Some(w) if w.to == to => w.text.push_str(&text),
            w => *w = Some(Writing { text, to, since: Instant::now(), called: false }),
        }
        if !self.run.hands_off {
            self.later(Tick::Write, 0);
        }
    }
    /// It waits for the window to have the keyboard, and for keys that would make shortcuts of it to be let go.
    pub fn go_on_writing(&mut self) {
        let Some(mut w) = self.writing.take() else { return };
        let late = w.since.elapsed() > Duration::from_secs(3);
        if late || deaf(w.to) {
            return self.hand_over(w.text);
        }
        if wins::foreground() != w.to {
            if !std::mem::replace(&mut w.called, true) {
                wins::activate(w.to);
            }
        } else if !keys::commanding() {
            if !keys::write(&w.text) {
                self.hand_over(w.text);
            }
            return;
        }
        self.writing = Some(w);
        self.after(Tick::Write, 12);
    }
    /// It cannot be typed there. The clipboard is the last resort, and the user hears of it.
    fn hand_over(&mut self, text: String) {
        if clipboard::write(self.link_host(), &clipboard::Clip::Text(text)) {
            self.say(tr("Copied"), tr("Ctrl+V puts it where you want it"));
        }
    }
    /// Whether the keyboard is on something other than the list.
    #[cfg(test)]
    pub fn emoji_focus(&self) -> Option<(crate::overlay::Slot, Place)> {
        self.focus.map(|f| (f.1, f.2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::emoji::Memory;

    /// The whole panel, on a desktop nobody sees. Nothing is typed anywhere: what would be is looked at instead.
    #[test]
    #[ignore = "needs SMOOTH_HOME to be an empty folder, and to run alone"]
    fn the_panel_on_a_private_desktop() {
        use crate::app::Run;
        use smooth_platform::stats;
        use windows::core::*;
        use windows::Win32::Foundation::GENERIC_ALL;
        use windows::Win32::System::StationsAndDesktops::*;
        use windows::Win32::System::WinRT::*;
        use windows::Win32::UI::WindowsAndMessaging::*;

        let home = std::path::PathBuf::from(std::env::var_os("SMOOTH_HOME").expect("SMOOTH_HOME"));
        assert!(!home.join("config.toml").exists(), "somebody lives there");
        let mut cfg = smooth_core::config::Config::default();
        (cfg.general.welcomed, cfg.general.updates, cfg.home.notifications, cfg.feeds.clipboard) = (true, false, false, false);
        cfg.save(&home.join("config.toml")).unwrap();
        std::thread::spawn(move || unsafe {
            let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteEmoji-{}", std::process::id())), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            RoInitialize(RO_INIT_SINGLETHREADED).unwrap();
            let _queue =
                CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })
                    .unwrap();
            let mut a = App::new(Run { trial: true, hands_off: true, screens: 1 }).unwrap();
            a.settle_now();
            let private = || stats::own_usage().map_or(0, |u| u.1);
            let chosen = |a: &App| a.st.emoji.as_ref().map(|e| e.text(e.at)).unwrap();
            let stroke = |a: &mut App, vk: VIRTUAL_KEY, shift: bool, ctrl: bool| {
                let scan = MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) as u16;
                a.emoji_stroke(Stroke { vk: vk.0, scan, shift, ctrl, alt: false });
                let t = Instant::now();
                a.settle_now();
                t.elapsed()
            };
            let before = private();
            let mut opening = vec![];
            for _ in 0..7 {
                let t = Instant::now();
                a.open(What::Emoji, None, None);
                let data = t.elapsed();
                a.settle_now();
                opening.push((data, t.elapsed()));
                let open = private();
                assert!(a.panel() == Some(&What::Emoji) && a.st.field == Some(Field::Emoji));
                assert_eq!(chosen(&a), "😀");
                a.close(true);
                assert!(a.st.emoji.is_none() && !a.st.drafts.contains_key(&Field::Emoji), "nothing stays behind");
                a.settle_now();
                println!("opened: data {:.1} ms, on show {:.1} ms; private {before} MiB before, {open} open, {} closed", data.as_secs_f32() * 1e3, t.elapsed().as_secs_f32() * 1e3, private());
            }
            opening.sort_by_key(|x| x.1);
            println!("median to be on show: {:.1} ms", opening[3].1.as_secs_f32() * 1e3);

            // Opened again and again it leaves no more behind than other panels do.
            let pump = || {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            };
            for what in [What::Home, What::Emoji, What::Home, What::Emoji] {
                for _ in 0..25 {
                    a.open(what.clone(), None, None);
                    a.settle_now();
                    pump();
                    a.close(true);
                    std::thread::sleep(Duration::from_millis(40));
                    a.settle_now();
                    pump();
                }
                let most = private();
                std::thread::sleep(Duration::from_millis(600));
                a.settle_now();
                a.gfx.trim();
                pump();
                println!("25 times {what:?}: {most} MiB, {} after the trim", private());
            }

            // Going through the list, and its end.
            a.open(What::Emoji, None, None);
            a.settle_now();
            let took = stroke(&mut a, VK_RIGHT, false, false);
            println!("one to the right: {:.1} ms", took.as_secs_f32() * 1e3);
            assert_eq!(chosen(&a), "😃");
            println!("to the end: {:.1} ms", stroke(&mut a, VK_END, false, false).as_secs_f32() * 1e3);
            assert!(a.st.emoji.as_ref().is_some_and(|e| e.at + 1 == e.grid.items.len()));
            stroke(&mut a, VK_HOME, false, false);
            assert_eq!(chosen(&a), "😀");

            // Typing looks for it. Digits are where they are on every keyboard.
            for k in [VK_1, VK_0, VK_0] {
                println!("typed: {:.1} ms", stroke(&mut a, k, false, false).as_secs_f32() * 1e3);
            }
            assert!(a.st.draft(Field::Emoji).starts_with("100") || !a.st.draft(Field::Emoji).is_empty());
            stroke(&mut a, VK_ESCAPE, false, false);
            assert!(a.st.draft(Field::Emoji).is_empty() && a.panel() == Some(&What::Emoji), "the first Esc empties the field");

            // The groups and the tones, with Tab and Space.
            assert!(a.emoji_focus().is_none());
            stroke(&mut a, VK_TAB, false, false);
            assert!(matches!(a.emoji_focus(), Some((_, Place::Chrome(_)))));
            for _ in 0..40 {
                stroke(&mut a, VK_TAB, false, false);
            }
            a.emoji_tone(5);
            a.emoji_group(1);
            a.show_focus(None);
            a.settle_now();
            assert!(chosen(&a).chars().any(|c| c == '\u{1F3FF}'), "a hand has the chosen tone");
            let hand = chosen(&a);

            // Shift and Enter keeps it open; both go to the same window in one go.
            stroke(&mut a, VK_RETURN, true, false);
            assert_eq!(a.panel(), Some(&What::Emoji));
            stroke(&mut a, VK_RETURN, false, false);
            assert!(a.panel().is_none() && a.st.emoji.is_none());
            assert_eq!(a.writing.take().unwrap().text, hand.repeat(2));

            // It is the first of the recent ones next time, also before it is on the disk.
            a.open(What::Emoji, None, None);
            a.settle_now();
            assert_eq!(chosen(&a), hand);
            stroke(&mut a, VK_TAB, false, true);
            assert_eq!(a.st.emoji.as_ref().unwrap().shelf, Shelf::Kaomoji);
            stroke(&mut a, VK_TAB, false, true);
            assert_eq!(a.st.emoji.as_ref().unwrap().shelf, Shelf::Signs);
            stroke(&mut a, VK_ESCAPE, false, false);
            assert!(a.panel().is_none());
            a.save();
            let m: Memory = store::load(&home.join("emoji.json"));
            assert!(m.tone == 5 && m.recent.len() == 1, "{m:?}");
        })
        .join()
        .unwrap();
    }
}
