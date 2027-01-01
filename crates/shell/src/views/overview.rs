//! Win+Tab. Only the visible page owns DWM thumbnails.
use crate::state::*;
use crate::ui::*;
use smooth_core::desktops::Command;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub fn size(ctx: Ctx) -> (f32, f32) {
    ((ctx.w * 0.9).min(1680.0), (ctx.h * 0.86).min(1120.0))
}

fn grid(room: Rect, count: usize) -> (usize, f32, f32) {
    let width = |cols: usize| {
        let height = room.h / count.div_ceil(cols) as f32;
        (room.w / cols as f32).min((height - 46.0) * 1.65).min(560.0)
    };
    // At equal size prefer full rows, e.g. two pairs instead of three windows and one.
    let cols = (1..=count.min(6))
        .max_by(|&a, &b| {
            let empty = |n: usize| count.div_ceil(n) * n - count;
            width(a).total_cmp(&width(b)).then_with(|| empty(b).cmp(&empty(a)))
        })
        .unwrap_or(1);
    let w = width(cols);
    (cols, w, w / 1.65 + 46.0)
}

pub fn draw(ui: &mut Ui, view: &Overview) {
    let (st, c) = (ui.st, ui.c);
    let mut room = ui.p.area().inset(18.0, 14.0);
    dock(ui, view, room.cut_bottom(116.0));
    room.cut_bottom(12.0);
    if !st.draft(Field::Filter).is_empty() {
        let mut f = room.cut_top(36.0);
        ui.glyph(g::SEARCH, f.cut_left(28.0), 14.0, c.dim);
        ui.edit(f, Field::Filter, "", 14.0);
    }
    let count = st.switch.len();
    if count == 0 {
        return ui.empty(room, g::WINDOW, tr("No windows"), if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    }
    let capacity = ((room.w / 210.0) as usize).clamp(1, 6) * ((room.h / 170.0) as usize).clamp(1, 4);
    let start = st.selected.min(count - 1) / capacity * capacity;
    let end = (start + capacity).min(count);
    if count > capacity {
        let mut bar = room.cut_bottom(28.0).center(144.0, 28.0);
        let (left, right) = (bar.cut_left(28.0), bar.cut_right(28.0));
        if start > 0 {
            ui.icon_button(left, g::LEFT, tr("Previous"), Act::OverviewPage(start - capacity));
        }
        if end < count {
            ui.icon_button(right, g::RIGHT, tr("Next"), Act::OverviewPage(end));
        }
        ui.center(&format!("{} / {}", start / capacity + 1, count.div_ceil(capacity)), bar, 12.0, 500, c.dim);
    }
    let n = end - start;
    let (cols, w, h) = grid(room, n);
    let bounds = room.center(cols as f32 * w, n.div_ceil(cols) as f32 * h);
    let mut controls = None;
    for (i, &hwnd) in st.switch[start..end].iter().enumerate() {
        let away = view.away.get(&hwnd);
        let (title, app, minimized) = if let Some(win) = away {
            (win.label(), win.app.clone(), true)
        } else if let Some(win) = st.wins.iter().find(|x| x.hwnd == hwnd) {
            (win.title.clone(), st.owner.get(&hwnd).cloned().unwrap_or_default(), win.minimized)
        } else {
            continue;
        };
        let (x, y) = super::switcher::cell(i, n, cols);
        let r = rect(bounds.x + x * w, bounds.y + y * h, w, h).inset(10.0, 7.0);
        let on = start + i == st.selected;
        let spot = ui.spot(r, &title, 12.0, Act::Window(hwnd));
        spot.role = Role::Radio(on);
        spot.glow = None;
        spot.alt = Act::Open(What::Menu(Menu::MoveWindow(hwnd, 0)));
        let mut shot = r;
        let mut header = shot.cut_top(32.0);
        let icon = IconRef::App(st.window_icon(hwnd, app));
        ui.picture(&icon, header.cut_left(26.0).center(18.0, 18.0));
        if on {
            controls = Some((hwnd, header.cut_right(56.0)));
            ui.out.ring = Some((shot.inset(-4.0, -4.0), 14.0));
        }
        ui.text(&title, header, 13.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        ui.p.fill(shot, 11.0, c.card);
        if minimized {
            ui.picture(&icon, shot.center(40.0, 40.0));
        }
        if away.is_none() {
            ui.out.thumbs.push((hwnd, shot));
        }
    }
    // Keep window hit indices stable as selection moves under a stationary pointer.
    if let Some((hwnd, mut r)) = controls {
        if view.drag.is_some() {
            ui.center(tr("Move"), r, 12.0, 600, c.accent);
        } else {
            ui.icon_button(r.cut_right(28.0), g::CLOSE, tr("Close"), Act::CloseWindow(hwnd));
            ui.icon_button(r, g::MORE, tr("Move"), Act::Open(What::Menu(Menu::MoveWindow(hwnd, 0))));
        }
    }
}

fn dock(ui: &mut Ui, view: &Overview, room: Rect) {
    let c = ui.c;
    let count = view.groups.len();
    if count == 0 {
        return;
    }
    let overflow = (count + 1) as f32 * 110.0 + 24.0 > room.w;
    let padding = if overflow { 80.0 } else { 24.0 };
    let shown = count.min((((room.w - padding) / 110.0) as usize).saturating_sub(1).max(1));
    let first = view.current.saturating_sub(shown / 2).min(count - shown);
    let width = ((room.w - padding) / (shown + 1) as f32).min(148.0);
    let island = room.center(width * (shown + 1) as f32 + padding, room.h);
    ui.p.fill(island, 22.0, c.card);
    let mut row = island.inset(12.0, 10.0);
    if overflow {
        let left = row.cut_left(28.0).center(28.0, 32.0);
        let right = row.cut_right(28.0).center(28.0, 32.0);
        if first > 0 {
            ui.icon_button(left, g::LEFT, tr("Previous"), Act::Workspace(Command::Select(first - 1)));
        }
        if first + shown < count {
            ui.icon_button(right, g::RIGHT, tr("Next"), Act::Workspace(Command::Select(first + shown)));
        }
    }
    for i in (first..first + shown).chain(std::iter::once(count)) {
        let mut tile = row.cut_left(width).inset(6.0, 0.0);
        let label = tile.cut_bottom(25.0);
        let new = i == count;
        let active = i == view.current;
        let name = if new { tr("New desktop").to_owned() } else { format!("{} {}", tr("Desktop"), i + 1) };
        let action = if new { Command::Create } else { Command::Select(i) };
        let spot = ui.spot(rect(tile.x, tile.y, tile.w, tile.h + label.h), &name, 12.0, Act::Workspace(action));
        if !new {
            spot.role = Role::Radio(active);
        }
        let target = view.drag.as_ref().is_some_and(|d| d.target == Some(i));
        ui.p.fill(tile, 11.0, if target { c.accent.alpha(0.35) } else { c.track });
        if target || active {
            ui.p.stroke(tile, 11.0, if target { 3.0 } else { 2.0 }, c.accent);
        }
        if new {
            ui.glyph(g::ADD, tile, 23.0, c.dim);
        } else {
            let icons = &view.groups[i];
            for (j, id) in icons.iter().enumerate() {
                let offset = j as f32 - (icons.len() as f32 - 1.0) * 0.5;
                let mut card = tile.center(tile.w * 0.42, 34.0);
                card.x += offset * tile.w * 0.18;
                card.y += offset * 7.0;
                ui.p.fill(card, 5.0, c.card);
                ui.picture(&IconRef::App(id.clone()), card.center(19.0, 19.0));
            }
            if count > 1 {
                ui.icon_button(rect(tile.right() - 24.0, tile.y, 24.0, 24.0), g::CLOSE, &format!("{} · {name}", tr("Close")), Act::Workspace(Command::CloseAt(i)));
            }
        }
        ui.center(&name, label, 12.0, if active { 600 } else { 400 }, if active { c.text } else { c.dim });
        if active {
            ui.p.circle(label.cx(), label.bottom() + 2.0, 2.5, c.accent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::WinRT::*;

    #[test]
    fn four_windows_stay_in_two_pairs_on_a_laptop() {
        let (w, h) = size(Ctx { apps: 0, monitor: 0, w: 1366.0, h: 768.0 });
        assert_eq!(grid(rect(0.0, 0.0, w - 36.0, h - 156.0), 4).0, 2);
    }

    #[test]
    fn overview_limits_thumbnails_and_keeps_desktop_controls_reachable() {
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let gfx = smooth_compose::Gfx::new().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for (w, h, count, desktops, selected) in [(640.0, 480.0, 0, 1, 0), (1920.0, 1080.0, 4, 3, 0), (800.0, 600.0, 56, 20, 29), (540.0, 960.0, 56, 12, 55)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            let (w, h) = size(ctx);
            st.overview = Some(Overview { current: desktops / 2, groups: vec![vec![]; desktops], ..Default::default() });
            st.switch = (1..=count).collect();
            st.selected = selected;
            st.wins = st
                .switch
                .iter()
                .map(|&hwnd| smooth_platform::wins::Win { hwnd, title: format!("Window {hwnd}"), aumid: String::new(), exe: String::new(), pid: 1, minimized: hwnd % 2 == 0, monitor: 0 })
                .collect();
            if count == 4 {
                st.wins.pop();
                st.overview.as_mut().unwrap().away.insert(4, AwayWindow { desktop: 2, pid: 1, app: "notes".into(), title: "Notes".into() });
            }
            gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
                p.inner(rect(0.0, 0.0, w, h), |p| {
                    let mut ui = Ui::new(p, &st, ctx);
                    super::super::switcher::draw(&mut ui);
                    let out = ui.out;
                    let spots = &out.spots;
                    assert!(spots.iter().all(|s| s.r.x >= 0.0 && s.r.y >= 0.0 && s.r.right() <= w + 0.1 && s.r.bottom() <= h + 0.1));
                    assert!(spots.iter().any(|s| matches!(s.act, Act::Workspace(Command::Create))));
                    assert!(spots.iter().any(|s| matches!(s.act, Act::Workspace(Command::Select(i)) if i == desktops / 2)));
                    assert_eq!(spots.iter().any(|s| matches!(s.act, Act::Workspace(Command::CloseAt(_)))), desktops > 1);
                    assert!(out.thumbs.len() <= 24);
                    if count == 4 {
                        assert!(spots.iter().any(|s| matches!(s.act, Act::Window(4)) && s.label.contains("3 · Notes")));
                        assert!(!out.thumbs.iter().any(|(id, _)| *id == 4));
                    }
                    if count == 0 {
                        assert!(out.thumbs.is_empty() && out.ring.is_none());
                    } else {
                        let h = st.switch[selected];
                        assert!(out.thumbs.iter().any(|(id, r)| *id == h && r.w > 0.0 && r.h > 0.0));
                        assert!(spots.iter().any(|s| matches!(s.alt, Act::Open(What::Menu(Menu::MoveWindow(id, 0))) if id == h)));
                        assert!(spots.iter().any(|s| matches!(s.act, Act::CloseWindow(id) if id == h)));
                        assert_eq!(spots.iter().any(|s| matches!(s.act, Act::OverviewPage(_))), count > 24);
                    }
                })
            })
            .unwrap();
        }
    }
}
