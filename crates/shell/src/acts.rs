//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, panel_owner, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::toast::Press;
use smooth_core::{quickadd, Rect};
use smooth_platform::{activator, apps, audio, clipboard, media, net, notify, power, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn show_desktop(&mut self) {
        self.end_peek();
        self.finish_coming();
        self.close(false);
        let mut open: Vec<_> = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        if let Some(i) = open.iter().position(|h| *h == self.st.active) {
            open[..=i].rotate_right(1);
        }
        smooth_platform::desktop::show_desktop(open);
        for s in &self.screens {
            s.raise();
        }
        self.after(Tick::Windows, 80);
    }
    pub fn restore_windows(&mut self) {
        self.end_peek();
        self.finish_coming();
        smooth_platform::desktop::restore_windows();
        self.after(Tick::Windows, 80);
    }
    pub fn act(&mut self, a: Act, at: At) {
        if let Act::Open(What::Arrange(pick)) = &a {
            if let Some(menu) = &mut self.shown.menu {
                menu.what = What::Arrange(pick.clone());
                self.focus = None;
                self.dirty |= topic::VIEW;
            }
            return;
        }
        // A menu is gone once something was chosen from it. After a pin it shows the new list.
        if at.slot == Slot::Menu && !matches!(a, Act::JumpPin(..)) {
            self.close_menu();
        }
        match a {
            Act::PlaceWindow(choice) => self.place_window(at.monitor, choice),
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, p) != Some(i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                if w == What::Update && self.st.toast.as_ref().is_some_and(|t| t.to == To::Update) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (self.st.cfg.bar.floating_panels && panel_owner(&w).is_some() || matches!(w, What::Widget(smooth_core::config::Island::Apps | smooth_core::config::Island::Game)))
                        .then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => self.close(true),

            Act::App(id) => self.app(&id, at),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false, false, Some(at)),
            Act::Jump(id, what) => {
                self.expect();
                self.close(false);
                let exe = self.st.app(&id).map(|a| a.target.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| id.clone());
                util::thread("jump", move || {
                    smooth_platform::jumps::open(&what, &id, &exe);
                });
            }
            Act::JumpPin(id, what, on) => {
                if let Some(list) = self.st.jumps.pins.clone() {
                    let names = self.st.jump_names(&id);
                    let have = self.st.jump_icons.keys().cloned().collect();
                    jobs::jump_pin(&self.link, id, names, (list, what, on), have, std::sync::Arc::downgrade(&self.st.jump_open));
                }
            }
            Act::Admin(id) => self.launch(id, true, false, None),
            Act::NewWindow(id) => self.launch(id, false, true, Some(at)),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                let mut v = crate::views::start::pinned(&self.st).to_vec();
                v.retain(|p| *p != id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::Basics | Act::SelectProgram(_) | Act::ConfirmPrograms | Act::ShowProgram(_) => self.program_action(a),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id, at.monitor) {
                    self.closes(h);
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::Workspace(command) => self.workspace(command),
            Act::OverviewPage(i) => {
                self.st.selected = i.min(self.st.switch.len().saturating_sub(1));
                self.dirty |= topic::VIEW;
            }
            Act::Window(h) | Act::CloseWindow(h) if !self.reveal_target(h) => self.windows(),
            Act::Window(h) => {
                self.close(false);
                self.bring(h);
            }
            Act::ShowDesktop => self.show_desktop(),
            Act::CloseWindow(h) => {
                self.closes(h);
                wins::close(h);
                self.after(Tick::Windows, 200);
                if self.st.overview.is_some() {
                    // A save prompt can cancel WM_CLOSE. Wait for the window list.
                    return;
                }
                self.st.wins.retain(|x| x.hwnd != h);
                self.st.switch.retain(|x| *x != h);
                self.switch_all.retain(|x| *x != h);
                self.st.selected = self.st.selected.min(self.st.switch.len().saturating_sub(1));
                self.dirty |= topic::ALL;
            }

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                if t == Tab::Notes {
                    self.to.notes(notify::Cmd::Look);
                }
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Emoji(i) => self.pick_emoji(i, smooth_platform::keys::shift()),
            Act::Shelf(s) => self.emoji_shelf(s),
            Act::EmojiGroup(g) => self.emoji_group(g),
            Act::Tone(t) => self.emoji_tone(t),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::NoteOpen(id) => {
                let note = self.note(id);
                if let Some(n) = note.as_ref().filter(|n| n.link.is_none()) {
                    if let Some(launch) = n.answer.launch.clone() {
                        self.expect();
                        self.close(false);
                        return self.answer(n, launch, None);
                    }
                }
                self.dismiss(id);
                match note {
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NotePress(id, i) => {
                let Some(n) = self.note(id) else { return };
                match n.answer.buttons.get(i).map(|b| b.to.clone()) {
                    Some(Press::Link(l)) => {
                        self.dismiss(id);
                        self.act(Act::Url(l), at);
                    }
                    Some(Press::Program(arguments)) => {
                        self.expect();
                        self.answer(&n, arguments, None);
                    }
                    None => {}
                }
            }
            Act::NoteReply(id) => {
                let again = self.st.reply == Some(id);
                if !again {
                    self.st.drafts.remove(&Field::Reply);
                }
                let here = self.panel() == Some(&What::Home) && self.st.tab == Tab::Notes;
                if again && here {
                    self.st.reply = None;
                    self.set_field(None);
                } else {
                    self.st.reply = Some(id);
                    if !here {
                        self.set_field(None);
                        self.st.tab = Tab::Notes;
                        self.open(What::Home, Some(at.monitor), None);
                    }
                    self.set_field(Some(Field::Reply));
                }
                self.dirty |= topic::VIEW | topic::NOTES;
            }
            Act::BalloonOpen => {
                let Some(t) = self.st.toast.take() else { return };
                self.dirty |= topic::NOTES;
                if !matches!(&t.to, To::Balloon(b) if b.click()) && !t.note.aumid.is_empty() {
                    self.show(&self.st.sender(&t.note));
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NotesClear => {
                self.to.notes(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                if on {
                    self.after(Tick::Rescan, 0);
                }
                self.dirty |= topic::NET;
            }
            Act::RefreshWifi => self.after(Tick::Rescan, 0),
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Microphone(id) => {
                self.st.sound.input.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Press(h, button, closes) => {
                if closes {
                    self.close(false);
                }
                tray::press(h, button);
            }
            Act::RemoveDrive(id) => self.remove_drive(&id),
            Act::Mixer => {
                self.st.mixer ^= true;
                let _ = self.to.audio.send(audio::Cmd::Watch(self.st.mixer));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteInput => {
                self.st.sound.input_muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::InputMute(self.st.sound.input_muted));
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                self.st.mode = Some(m);
                let _ = self.to.power.send(power::Pick::Mode(m));
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                self.st.plans.iter_mut().for_each(|p| p.active = p.id == id);
                let _ = self.to.power.send(power::Pick::Plan(id));
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::TaskManager => {
                self.expect();
                self.close(false);
                util::thread("task manager", smooth_platform::desktop::task_manager);
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    util::open(&u);
                });
            }
            Act::Control(ask) => self.control(ask),
            Act::Classic(panel) => {
                self.expect();
                self.close(false);
                util::thread("open", move || {
                    util::run("control.exe", panel, false);
                });
            }
            Act::Tool(name) => {
                self.expect();
                self.close(false);
                util::thread("open", move || {
                    util::run(name, "", false);
                });
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::MoveAccount(id) => {
                // Pick up and place with Enter, Space or two clicks.
                if let Some(m) = self.st.account_move.take() {
                    self.move_account(&m.id, &id);
                } else {
                    self.st.account_move = Some(AccountMove { id, target: None, drag: None });
                }
                self.dirty |= topic::VIEW;
            }
            Act::EditMetrics(width) => {
                self.st.metric_edit = Some(MetricEdit::new(&self.st.cfg.bar, width, !self.motion.reduced));
                if !self.motion.reduced {
                    self.after(Tick::MetricMerge, 16);
                }
                self.dirty |= topic::VIEW;
            }
            Act::FinishMetrics(save) => {
                if let Some(mut edit) = self.st.metric_edit.take() {
                    if save {
                        self.set(|c| edit.commit(&mut c.bar));
                        if !self.motion.reduced {
                            edit.selected = None;
                            edit.motion = Some((Instant::now(), DropMotion::Close));
                            self.st.metric_edit = Some(edit);
                            self.after(Tick::MetricMerge, 16);
                        }
                    }
                    self.show_focus(None);
                    self.dirty |= topic::METRIC_ISLANDS;
                }
            }
            Act::SelectMetric(id) => {
                if let Some(edit) = &mut self.st.metric_edit {
                    edit.selected = if edit.selected == Some(id) { None } else { Some(id) };
                    self.dirty |= topic::VIEW;
                }
            }
            Act::HideMetric(id) => {
                if let Some(edit) = &mut self.st.metric_edit {
                    if edit.hide(id, !self.motion.reduced) {
                        if edit.motion.is_some() {
                            self.after(Tick::MetricMerge, 10);
                        }
                        self.show_focus(None);
                        self.dirty |= topic::VIEW;
                    }
                }
            }
            Act::GroupAllMetrics => {
                if let Some(edit) = &mut self.st.metric_edit {
                    edit.group_all(!self.motion.reduced);
                    if !self.motion.reduced && edit.motion.is_some() {
                        self.after(Tick::MetricMerge, 10);
                    }
                    self.dirty |= topic::VIEW;
                }
            }
            Act::SplitAllMetrics => {
                if let Some(edit) = &mut self.st.metric_edit {
                    edit.split_all(!self.motion.reduced);
                    if !self.motion.reduced && edit.motion.is_some() {
                        self.after(Tick::MetricMerge, 10);
                    }
                    self.dirty |= topic::VIEW;
                }
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::Desktop(on) => {
                if self.st.features_busy {
                    return;
                }
                self.st.features_busy = true;
                // Windows takes a second or two for its part.
                self.st.desktop = on;
                let link = self.link.clone();
                util::thread("desktop switch", move || {
                    let r = if on { crate::entry::enable(&std::env::current_exe().unwrap_or_default()).map(|()| crate::entry::turn_off_replaced()) } else { crate::entry::choose_explorer() };
                    let (explorer, policies) = match r {
                        Ok(p) => (Ok(()), p),
                        Err(e) => (Err(e), Ok(())),
                    };
                    link.send(jobs::Msg::Desktop(explorer));
                    if policies.is_err() {
                        link.send(jobs::Msg::WindowsFeatures(on, policies));
                    }
                });
                self.dirty |= topic::VIEW;
            }
            Act::DesktopWidget(cmd) => {
                smooth_platform::desk_widgets::send_command(cmd);
                if self.shown.menu.is_some() {
                    self.close_menu();
                }
                self.dirty |= topic::VIEW;
            }

            Act::TemperatureService(remove) => {
                if self.st.pawn_busy || self.st.service_installed != remove {
                    return;
                }
                self.st.pawn_busy = true;
                self.dirty |= topic::VIEW;
                let link = self.link.clone();
                util::thread("thermal-setup", move || link.send(jobs::Msg::TemperatureSetup(remove, smooth_platform::thermal_setup::request(remove))));
            }
            Act::WindowsFeatures(off) => {
                if self.st.features_busy || if off { !self.st.desktop || !self.st.features.can_disable() } else { !self.st.features.ours() } {
                    return;
                }
                self.st.features_busy = true;
                self.dirty |= topic::VIEW;
                let link = self.link.clone();
                util::thread("windows features", move || {
                    let r = if off { smooth_platform::search_policy::request(smooth_platform::search_policy::Ask::Off) } else { crate::entry::restore_features() };
                    // What they choose here also holds the next time this is installed or the desktop is switched on.
                    if r.is_ok() {
                        crate::entry::keep_windows_parts(!off);
                    }
                    link.send(jobs::Msg::WindowsFeatures(off, r));
                });
            }
            Act::PawnIO => {
                if self.st.pawn_busy {
                    return;
                }
                self.st.pawn_busy = true;
                if self.st.pawn.take().is_some() {
                    self.st.pawn_value = None;
                    self.st.temperatures.clear();
                } else {
                    self.st.pawn = jobs::pawn(&self.link, self.st.pawn_installed);
                }
                self.dirty |= topic::VIEW | topic::STATS | topic::COOLING;
            }
            Act::Claude(to) => {
                let done = if to == Claude::Code { crate::install::claude_setup() } else { crate::install::claude_undo() };
                match &done {
                    Ok(()) if to == Claude::Code => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Ok(()) => {}
                    Err(e) => self.say(tr("That did not work"), e),
                }
                if done.is_ok() || to == Claude::Off {
                    self.set(|c| c.ai.claude = to != Claude::Off);
                }
                self.after(Tick::Limits, 0);
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, self.run.trial);
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::Quit => self.quit(),
            // Without Explorer this is the way back to it.
            Act::RestartExplorer if smooth_platform::desktop::alone() => self.quit(),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str, at: At) {
        let w = self.windows_of(id, at.monitor);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false, false, Some(at));
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                self.put_away(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                self.bring(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                self.bring(first);
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    fn show(&mut self, id: &str) {
        // On whatever screen it is.
        let all: Vec<isize> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o == id)).map(|w| w.hwnd).collect();
        let Some(w) = smooth_core::tasks::to_show(&all, self.st.active) else {
            return self.launch(id.to_string(), false, false, None);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        self.bring(w);
    }
    fn launch(&mut self, id: String, admin: bool, new_window: bool, at: Option<At>) {
        self.expect();
        self.close(false);
        self.starts(&id);
        if !admin {
            self.launching(&id, new_window, at);
        }
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    /// One that is in the list, or only at the top of the screen.
    fn note(&self, id: u32) -> Option<notify::Note> {
        self.st.notes.iter().chain(self.st.toast.as_ref().map(|t| &t.note)).find(|n| n.id == id).cloned()
    }
    /// Hand an answer to the program that asked. The notification stays until it is taken.
    fn answer(&mut self, n: &notify::Note, arguments: String, text: Option<String>) {
        // A program that starts first takes a while, and one click is one answer.
        if self.st.answering.contains(&n.id) {
            return;
        }
        self.st.answering.push(n.id);
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == n.id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
        let (id, link, notes, aumid) = (n.id, self.link.clone(), self.to.notes.clone(), n.aumid.clone());
        let reply = activator::Reply { class: n.answer.activator, aumid: n.aumid.clone(), arguments, inputs: n.answer.filled(text.as_deref()) };
        let moved = move || drop(notes.map(|n| n.send(notify::Cmd::Moved(aumid))));
        activator::press(reply, moved, move |heard| link.send(jobs::Msg::Answered(id, heard, text.clone())));
    }
    /// Comes twice for a program that took too long.
    pub fn answered(&mut self, id: u32, heard: activator::Heard, written: Option<&str>) {
        self.st.answering.retain(|a| *a != id);
        self.dirty |= topic::NOTES;
        if heard == activator::Heard::Silent {
            // Everything stays as it was, to try again or to leave it. The user may be doing something else by now.
            return;
        }
        let taken = heard == activator::Heard::Taken;
        let sender = self.note(id).filter(|n| !n.aumid.is_empty()).map(|n| self.st.sender(&n));
        let draft = if self.st.reply == Some(id) { self.st.draft(Field::Reply) } else { "" };
        if smooth_core::toast::over(taken, written, draft) {
            if self.st.reply == Some(id) {
                self.st.reply = None;
                self.st.drafts.remove(&Field::Reply);
                if self.st.field == Some(Field::Reply) {
                    self.set_field(None);
                }
            }
            self.dismiss(id);
        }
        if let Some(s) = sender.filter(|_| !taken) {
            self.show(&s);
        }
    }
    fn dismiss(&mut self, id: u32) {
        if id != 0 {
            self.to.notes(notify::Cmd::Remove(id));
            self.st.notes.retain(|n| n.id != id);
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let point = |x: f32, y: f32| (screen.m.x + (x * screen.scale).round() as i32, screen.m.y + (y * screen.scale).round() as i32);
            let (x, y) = point(at.x, at.y);
            let ((left, top), (right, bottom)) = (point(at.from.x, at.from.y), point(at.from.right(), at.from.bottom()));
            // Some programs open their menu with the left button too.
            if c == tray::Click::Right || self.shown.panel.is_none() {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y, RECT { left, top, right, bottom });
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search | Field::Filter | Field::Clips | Field::Emoji | Field::Programs | Field::Zone => {}
            Field::Pages => {
                if let Some((.., act)) = crate::search::pages(&text).into_iter().next() {
                    self.act(act, self.keyboard());
                }
            }
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                // On another day's page a day has to be named only to mean a different one.
                let page = if f == Field::Agenda { self.st.day } else { today };
                let Some(e) = quickadd::parse(&text, today, page) else { return };
                let day = e.day;
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Pin => {
                clear(self);
                self.set_field(None);
                self.control(Ask::Answer(Some(text)));
            }
            Field::Place(m) => {
                let screen = self.st.control.screens.iter().flat_map(|s| &s.all).find(|s| s.monitor == m).map(|s| s.id.clone());
                if let Some((id, (x, y))) = screen.zip(smooth_core::screens::read_place(&text)) {
                    clear(self);
                    self.set_field(None);
                    self.control(Ask::Screen(smooth_platform::displays::Change::At(id, x, y)));
                }
            }
            Field::Night => {
                if let Some((from, to)) = smooth_platform::night::read_hours(&text) {
                    clear(self);
                    self.set_field(None);
                    self.control(Ask::Nights(smooth_platform::night::Plan::Hours(from, to)));
                }
            }
            Field::Reply => {
                let note = self.st.reply.and_then(|id| self.note(id));
                if let Some((n, r)) = note.as_ref().and_then(|n| Some((n, n.answer.reply.as_ref()?))).filter(|_| !text.is_empty()) {
                    self.answer(n, r.arguments.clone(), Some(text));
                }
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::Name | Field::Font | Field::Github => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.set(|c| c.feeds.github = name)
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            self.keep(StashKind::Text(hex.clone()));
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}

impl App {
    pub fn clear_programs(&mut self) {
        if self.st.basics.take().is_some() {
            self.cancel(Tick::Programs);
        }
    }

    fn program_action(&mut self, action: Act) {
        if self.panel() != Some(&What::Widget(smooth_core::config::Island::Memory)) {
            return;
        }
        self.dirty |= topic::PROGRAMS;
        if matches!(action, Act::Basics) && self.st.basics.is_none() {
            let b = self.st.programs();
            if b.memory.iter().any(Option::is_none) {
                self.later(Tick::Stats, 0);
            }
            self.st.basics = Some(b);
            self.show_focus(None);
            return;
        }
        let Some(b) = &mut self.st.basics else { return };
        match action {
            Act::SelectProgram(i) if b.before.is_none() => {
                if let Some(p) = b.rows.get_mut(i) {
                    p.toggle()
                }
            }
            Act::ConfirmPrograms if b.before.is_none() && b.rows.iter().any(|r| r.checked && !r.elevated) => {
                let Some(before) = smooth_platform::stats::available() else { return };
                b.before = Some(before);
                b.targets = None;
                b.memory = Vec::new();
                let changed = smooth_core::basics::remember(&mut self.st.cfg.basics, &b.rows);
                b.rows.retain(|r| r.checked && !r.elevated);
                let mut pending = false;
                for w in b.rows.iter().flat_map(|r| &r.windows) {
                    if wins::exists(w.hwnd) && wins::current(w, true) {
                        wins::close(w.hwnd);
                        pending = true;
                    }
                }
                self.show_focus(None);
                if changed {
                    self.unsaved.config = true;
                    self.after(Tick::Save, 400);
                }
                if pending {
                    self.later(Tick::Programs, 5000);
                } else {
                    self.refresh_programs(true);
                }
            }
            Act::ShowProgram(i) if b.after.is_some() => {
                if let Some(w) = b.rows.get(i).and_then(|p| p.windows.iter().find(|w| wins::current(w, false))).copied() {
                    self.close(false);
                    self.bring(w.hwnd);
                }
            }
            _ => {}
        }
    }

    /// The window watcher drives updates. One deadline exposes outstanding windows.
    /// A window goes before its process has given the memory back, so that is measured a moment later.
    pub fn refresh_programs(&mut self, deadline: bool) {
        let Some(b) = self.st.basics.as_mut().filter(|b| b.before.is_some()) else { return };
        if b.rows.is_empty() && !deadline {
            return;
        }
        let mut changed = b.rows.iter().any(|r| r.windows.is_empty());
        for row in &mut b.rows {
            let n = row.windows.len();
            row.windows.retain(|w| self.st.owner.contains_key(&w.hwnd) && wins::current(w, false));
            changed |= n != row.windows.len();
        }
        b.rows.retain(|r| !r.windows.is_empty());
        if !deadline && changed && (b.rows.is_empty() || b.after.is_some()) {
            self.dirty |= topic::PROGRAMS;
            self.later(Tick::Programs, 1500);
        } else if deadline {
            b.after = Some(smooth_platform::stats::available().unwrap_or(self.st.stats.mem_total.saturating_sub(self.st.stats.mem_used)));
            self.cancel(Tick::Programs);
            self.dirty |= topic::PROGRAMS;
        }
    }
}
