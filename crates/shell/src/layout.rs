//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, row, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN;

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let bar = st.metric_bar();
    let order = &bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order
        .iter()
        .filter(|i| !i.groupable() || bar.leader(**i) == **i && bar.members(**i).iter().any(|m| st.available(*m)))
        .map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } })
        .collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    let narrow = ctx.w < 1400. && order.contains(&Island::Game);
    let game = bar.leader(Island::Game);
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(if narrow { 3 } else { 4 }) && room >= least {
            break;
        }
        // Keep access to the game controls on a narrow secondary screen, even
        // when a wide widget nearer the pill would crowd out the entire group.
        let far = |i: &Item<Island>| {
            let distance = order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
            (narrow && i.kind != game, narrow && !i.kind.groupable(), distance)
        };
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    // At the end of the row, the button for the desktop goes to the corner, where Windows has its own. The rest stays in the middle.
    let corner = items.pop_if(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (ctx.w - MARGIN - i.w).floor(), w: i.w });
    let mut placed = row(&items, ctx.w, GAP);
    let corner = corner.filter(|c| {
        let room = placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
        if !room {
            items.push(Item { kind: c.kind, w: c.w });
            placed = row(&items, ctx.w, GAP);
        }
        room
    });
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    placed.extend(corner.filter(|c| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x)));
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::PILL_H,
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// Keep the whole row clear.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = MARGIN + bar::PILL_H + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// Whether a notification attaches flush to the top edge of the screen as a droplet notch.
pub fn toast_attached(st: &State, bar_at_top: bool) -> bool {
    !(bar_at_top && st.cfg.bar.edge == Edge::Top)
}

/// A notification centred at the top of the screen, attached to the top edge like a droplet notch.
/// Clears the bar when the user placed the bar at the top edge and it is visible.
pub fn toast(st: &State, ctx: Ctx, size: (f32, f32), bar_at_top: bool) -> Rect {
    let attached = toast_attached(st, bar_at_top);
    let pad = if attached { MARGIN + bar::TOAST_EAR } else { MARGIN };
    let w = size.0.min((ctx.w - 2.0 * pad).max(1.0));
    let h = size.1.min((ctx.h - MARGIN).max(1.0));
    let x = ((ctx.w - w) / 2.0).round().clamp(pad, (ctx.w - w - pad).max(pad));
    let y = if attached { 0.0 } else { MARGIN + bar::PILL_H + 10.0 };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn reserved_strip_ends_at_the_tallest_island() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let row = islands(&st, &sh, &mut ctx, None);
            let depth = row.iter().map(|(_, r)| if edge == Edge::Top { r.bottom() } else { ctx.h - r.y }).fold(0.0, f32::max);
            for scale in [1.0, 1.25, 1.5, 2.0] {
                assert_eq!((STRIP * scale).round(), (depth * scale).round());
            }
        }
    }

    #[test]
    fn metric_drag_updates_the_bar_before_drop_and_cancel_restores_it() {
        use crate::state::{MetricDrag, MetricEdit};
        use Island::*;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920., 1080.);
        st.cfg.bar.order = vec![Pill, Cpu, Memory, Apps, Status];
        st.cfg.bar.groups = vec![vec![Cpu, Memory]];
        let saved = st.cfg.bar.clone();
        let before = islands(&st, &sh, &mut ctx, None);
        st.metric_edit = Some(MetricEdit::new(&saved, 612., false));
        let drag = MetricDrag { source: Memory, dx: 120., dy: 0., over: None };
        st.metric_drag = Some(drag);
        assert!(st.sync_metric_preview());
        let split = islands(&st, &sh, &mut ctx, None);
        assert!(split.iter().any(|(i, _)| *i == Memory));
        assert!(!before.iter().any(|(i, _)| *i == Memory));
        assert_eq!(st.cfg.bar, saved);
        assert!(!st.sync_metric_preview());
        st.metric_drag = None;
        assert!(st.sync_metric_preview());
        assert_eq!(islands(&st, &sh, &mut ctx, None), before);
        st.metric_edit.as_mut().unwrap().drop_at(drag, Some(drag), false);
        assert!(st.sync_metric_preview());
        assert_eq!(islands(&st, &sh, &mut ctx, None), split);
        st.metric_edit = None;
        assert_eq!(islands(&st, &sh, &mut ctx, None), before);
        assert_eq!(st.cfg.bar, saved);
    }
    #[test]
    fn hiding_and_keyboard_reordering_use_the_same_bar_as_finish() {
        use crate::state::MetricEdit;
        use Island::*;
        let (_, mut st) = screen(1920., 1080.);
        st.cfg.bar.order = vec![Pill, Cpu, Memory, Game, Apps, Status];
        st.cfg.bar.groups = vec![vec![Cpu, Memory, Game]];
        let saved = st.cfg.bar.clone();
        let mut edit = MetricEdit::new(&saved, 612., false);
        assert!(edit.move_step(Game, -1, false));
        st.metric_edit = Some(edit);
        assert!(st.sync_metric_preview());
        assert_eq!(st.metric_bar().members(Cpu), [Cpu, Game, Memory]);
        assert!(st.metric_edit.as_mut().unwrap().hide(Cpu, false));
        assert!(st.sync_metric_preview());
        assert_eq!(st.metric_bar().members(Memory), [Game, Memory]);
        assert_eq!(st.metric_bar().leader(Game), Memory);
        assert!(!st.metric_bar().order.contains(&Cpu));
        assert_eq!(st.cfg.bar, saved);
        let expected = st.metric_bar().clone();
        st.metric_edit.take().unwrap().commit(&mut st.cfg.bar);
        assert_eq!(st.cfg.bar, expected);
    }

    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Anywhere else, and without room to stand apart, it is one of the row.
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
        st.cfg.bar.order.rotate_left(1);
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn narrow_screen_keeps_gamepad_and_metrics_when_separated() {
        use Island::*;
        let sh = shared();
        let (mut ctx, mut st) = screen(1080., 1920.);
        st.cfg.bar.order = vec![Pill, Apps, Tray, Status, Ai, GpuTemperature, Cpu, Memory, Temperature, Graphics, Game, ShowDesktop];
        st.cfg.bar.groups.clear();
        st.graphics.push_back(0.7);
        st.temperatures.push_back(0.68);
        st.gpu_temperatures.push_back(0.54);
        let v = islands(&st, &sh, &mut ctx, None);
        for i in [GpuTemperature, Cpu, Memory, Temperature, Graphics, Game] {
            assert!(v.iter().any(|(m, _)| *m == i), "{i:?} missing");
        }
        assert!(v.windows(2).all(|p| p[0].1.right() <= p[1].1.x));
    }

    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
    #[test]
    fn notifications_sit_at_the_top_centre() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        assert!(toast_attached(&st, true));
        let r = toast(&st, ctx, (360.0, bar::TOAST_H), true);
        assert_eq!(r, rect(780.0, 0.0, 360.0, bar::TOAST_H));
        // When the bar is at the top and visible, clear it; when hidden, attach to the top edge.
        st.cfg.bar.edge = Edge::Top;
        assert!(!toast_attached(&st, true));
        let below = toast(&st, ctx, (360.0, bar::TOAST_H), true);
        assert_eq!(below, rect(780.0, MARGIN + bar::PILL_H + 10.0, 360.0, bar::TOAST_H));
        assert!(toast_attached(&st, false));
        let hidden = toast(&st, ctx, (360.0, bar::TOAST_H), false);
        assert_eq!(hidden, rect(780.0, 0.0, 360.0, bar::TOAST_H));
        // Narrow screens leave room for the concave notch shoulders.
        let pad = MARGIN + bar::TOAST_EAR;
        let narrow = toast(&st, screen(300.0, 600.0).0, (440.0, bar::TOAST_H), false);
        assert_eq!(narrow, rect(pad, 0.0, 300.0 - 2.0 * pad, bar::TOAST_H));
    }
}
