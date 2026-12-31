//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// Leaves the place of the icon empty.
const NONE: char = '\0';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
fn items(st: &State, ctx: Ctx, m: &Menu) -> Vec<Option<Item>> {
    let monitor = ctx.monitor;
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
    match m {
        Menu::MoveWindow(h, start) => {
            use smooth_core::desktops::Command;
            let Some(view) = &st.overview else { return vec![] };
            let mut rows = vec![];
            let page = ((ctx.h - 100.0) / ROW - 4.0).max(1.0) as usize;
            let end = (start + page).min(view.groups.len());
            let more = |at| Act::Open(What::Menu(Menu::MoveWindow(*h, at)));
            if *start > 0 {
                rows.push(i(g::LEFT, tr("Previous"), more(start.saturating_sub(page))));
            }
            for n in *start..end {
                if n != view.source(*h) {
                    let label = format!("{} · {} {}", tr("Move"), tr("Desktop"), n + 1);
                    rows.push(i(g::WINDOW, &label, Act::Workspace(Command::Move(*h, n))));
                }
            }
            if end < view.groups.len() {
                rows.push(i(g::RIGHT, tr("Next"), more(end)));
            }
            rows.push(i(g::ADD, tr("New desktop"), Act::Workspace(Command::MoveNew(*h))));
            rows.push(None);
            rows.push(bad(g::CLOSE, tr("Close"), Act::CloseWindow(*h)));
            rows
        }
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Bar => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Shellite"), Act::Open(What::Update)), None];
            }
            v.extend([
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
                i(g::WINDOW, tr("Desktop widgets"), Act::Open(What::Menu(Menu::DesktopWidgets))),
                None,
                i(g::SPEED, tr("Task Manager"), Act::TaskManager),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::DesktopWidgets => {
            use smooth_core::widgets::{ServiceKind, TileSize, TileStyle};
            use smooth_platform::desk_widgets::{self, Command as WCmd};
            let mut v = vec![];
            if !st.cfg.general.desktop_widgets {
                v.push(i(g::ADD, tr("Desktop widgets"), Act::Set(std::rc::Rc::new(|c: &mut smooth_core::config::Config| c.general.desktop_widgets = true))));
                return v;
            }
            let w = desk_widgets::summary();
            for (kind, on) in [(ServiceKind::Mail, w.mail), (ServiceKind::GitHub, w.github), (ServiceKind::Calendar, w.calendar)] {
                v.push(i(if on { g::CHECK } else { NONE }, kind.label(), Act::DesktopWidget(WCmd::ToggleKind(kind, !on))));
            }
            v.push(None);
            for sz in TileSize::ALL {
                v.push(i(if w.size == sz { g::CHECK } else { NONE }, &format!("{} · {}", tr("Size"), sz.label()), Act::DesktopWidget(WCmd::SetSize(sz))));
            }
            v.push(None);
            for st_opt in TileStyle::ALL {
                v.push(i(if w.style == st_opt { g::CHECK } else { NONE }, &format!("{} · {}", tr("Style"), st_opt.label()), Act::DesktopWidget(WCmd::SetStyle(st_opt))));
            }
            v.push(None);
            v.push(i(if w.show_label { g::CHECK } else { NONE }, tr("Show names"), Act::DesktopWidget(WCmd::SetLabels(!w.show_label))));
            v.push(None);
            v.push(i(g::CLOSE, tr("Hide icons"), Act::Set(std::rc::Rc::new(|c: &mut smooth_core::config::Config| c.general.desktop_widgets = false))));
            v
        }
        Menu::Language => {
            let now = st.cfg.general.language.as_str();
            let line = |code: &str, label: &str| {
                let chosen = code.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut smooth_core::config::Config| c.general.language = chosen.clone()));
                i(if now == code { g::CHECK } else { NONE }, label, act)
            };
            let mut v = vec![line(smooth_core::i18n::AUTO, tr("Auto"))];
            v.extend(smooth_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, ui.ctx, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if i.glyph != NONE {
            ui.glyph(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_moves_from_a_to_c_while_b_stays_active() {
        use smooth_core::desktops::Command::*;
        use smooth_platform::{desktops::Workspaces, util::id};
        use windows::core::{w, HSTRING};
        use windows::Win32::{Foundation::GENERIC_ALL, System::StationsAndDesktops::*, UI::WindowsAndMessaging::*};
        let name = "overview_moves_from_a_to_c_while_b_stays_active";
        if std::env::var_os("SHELLITE_TEST_AWAY").is_none() {
            let home = std::env::temp_dir().join(format!("ShelliteMove-{}", std::process::id()));
            std::fs::create_dir(&home).unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap()).arg(name).env("SMOOTH_HOME", &home).env("SHELLITE_TEST_AWAY", "1").status().unwrap();
            std::fs::remove_dir_all(home).unwrap();
            assert!(result.success());
            return;
        }
        let desk = std::thread::spawn(|| unsafe {
            let name = HSTRING::from(format!("ShelliteMove-{}", std::process::id()));
            let desk = CreateDesktopW(&name, None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
            SetThreadDesktop(desk).unwrap();
            let make = |owner| CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!("Test"), WS_POPUP | WS_VISIBLE, 0, 0, 200, 100, owner, None, None, None).unwrap();
            let root = make(None);
            let dialog = make(Some(root));
            let nested = make(Some(dialog));
            let h = id(root);
            let mut spaces = Workspaces::default();
            spaces.change(Create, &[h]).unwrap();
            spaces.change(Create, &[]).unwrap();
            spaces.change(Select(1), &[]).unwrap();
            let look = smooth_platform::util::SystemLook { dark: false, transparency: false, animations: false, h24: true, language: "en", accent: None };
            let mut st = State::new(Default::default(), look);
            st.switch.push(h);
            let mut view = Overview { current: 1, groups: vec![vec![]; 3], ..Default::default() };
            view.away.insert(h, AwayWindow { desktop: 0, pid: 0, title: "Test".into(), app: "test".into() });
            st.overview = Some(view);
            let rows = items(&st, Ctx { apps: 0, monitor: 0, w: 800.0, h: 600.0 }, &Menu::MoveWindow(h, 0));
            let commands: Vec<_> = rows
                .into_iter()
                .flatten()
                .filter_map(|row| match row.act {
                    Act::Workspace(command) => Some(command),
                    _ => None,
                })
                .collect();
            assert_eq!(commands, [Move(h, 1), Move(h, 2), MoveNew(h)]);
            crate::app::change_workspace(&st, &mut spaces, commands[1], &[]).unwrap();
            assert_eq!(spaces.groups()[0].len(), 3);
            st.overview.as_mut().unwrap().away.get_mut(&h).unwrap().pid = std::process::id();
            crate::app::change_workspace(&st, &mut spaces, commands[1], &[]).unwrap();
            assert_eq!(spaces.current(), 1);
            assert_eq!(spaces.groups()[2].len(), 3);
            assert!([root, dialog, nested].iter().all(|&w| !IsWindowVisible(w).as_bool()));
            spaces.change(Select(2), &[]).unwrap();
            assert!([root, dialog, nested].iter().all(|&w| IsWindowVisible(w).as_bool()));
            DestroyWindow(root).unwrap();
            desk.0 as usize
        })
        .join()
        .unwrap();
        // Animations of Windows can hold it a little longer. It goes with this process.
        let _ = unsafe { CloseDesktop(HDESK(desk as _)) };
    }

    #[test]
    fn move_pages_offer_every_other_desktop_exactly_once() {
        let look = smooth_platform::util::SystemLook { dark: false, transparency: false, animations: false, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.overview = Some(Overview { current: 3, groups: vec![vec![]; 32], ..Default::default() });
        let ctx = Ctx { apps: 0, monitor: 0, w: 640.0, h: 480.0 };
        let mut found = vec![];
        let mut start = 0;
        loop {
            let rows = items(&st, ctx, &Menu::MoveWindow(7, start));
            assert!(rows.len() as f32 * ROW < ctx.h);
            let mut next = None;
            for item in rows.into_iter().flatten() {
                match item.act {
                    Act::Workspace(smooth_core::desktops::Command::Move(7, i)) => found.push(i),
                    Act::Open(What::Menu(Menu::MoveWindow(7, i))) if i > start => next = Some(i),
                    _ => {}
                }
            }
            let Some(i) = next else { break };
            start = i;
        }
        assert_eq!(found, (0..32).filter(|i| *i != 3).collect::<Vec<_>>());
    }
}
