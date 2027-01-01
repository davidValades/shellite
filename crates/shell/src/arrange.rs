//! The drop while moving a window, the same choices from the keyboard, and the empty places afterwards.
use crate::app::App;
use crate::overlay::Panel;
use crate::state::*;
use crate::ui::{Ctx, Kind, Ui};
use crate::views::topic;
use smooth_core::i18n::tr;
use smooth_core::zones::{self, Drop, Layout, Zone};
use smooth_core::{rect, Rect};
use smooth_platform::{tiles, util, wins};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Bar(Option<isize>, Drop),
    Fill(Vec<isize>, Vec<Zone>, usize),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    win: isize,
    zone: Zone,
    rest: Vec<Zone>,
    used: Vec<isize>,
}

pub fn ear(what: &What, k: f32) -> f32 {
    if matches!(what, What::Arrange(Pick::Bar(..))) {
        12. * k
    } else {
        0.
    }
}

impl Pick {
    pub fn size(&self, st: &State, c: Ctx) -> (f32, f32) {
        match self {
            Self::Bar(_, Drop::Handle) => (92., 14.),
            Self::Bar(..) => {
                let r = zones::drop_bar(rect(0., 0., c.w, c.h), 1. / st.cfg.general.size.factor());
                (r.w, r.h)
            }
            Self::Fill(used, ..) => ((c.w - 20.).min(320.), 60. + 36. * candidates(st, used).count().min(6) as f32),
        }
    }
    pub fn rect(&self, c: Ctx, (w, h): (f32, f32), at: Rect) -> Rect {
        match self {
            Self::Bar(..) => rect(((c.w - w) * 0.5).round(), 0., w, h),
            Self::Fill(..) => rect((at.x - w / 2.).clamp(0., (c.w - w).max(0.)), (at.y - h / 2.).clamp(0., (c.h - h).max(0.)), w, h),
        }
    }
    pub fn draw(&self, ui: &mut Ui) {
        let area = ui.p.area();
        match self {
            Self::Bar(_, Drop::Handle) => ui.p.fill(area.center(44., 4.), 2., ui.c.accent),
            Self::Bar(win, Drop::Open(hot)) => {
                for (z, r) in zones::choices(area) {
                    let color = if *hot == Some(z) { ui.c.accent } else { ui.c.text.alpha(0.20) };
                    ui.p.fill(r.inset(1.5, 1.5), 4., color);
                    if let Some(h) = win {
                        let label = format!("{} · {} / {}", tr("Arrange windows"), z.number(), z.layout.zones().len());
                        ui.spot(r, &label, 4., Act::PlaceWindow(choice(*h, z)));
                    }
                }
            }
            Self::Fill(used, remaining, page) => {
                let mut a = area.inset(10., 10.);
                let mut top = a.cut_top(40.);
                let close = top.cut_right(36.);
                ui.button(close, None, "×", Kind::Quiet, Act::None).detail = tr("Close").into();
                let count = candidates(ui.st, used).count();
                if count > 6 {
                    ui.button(top.cut_right(92.), None, tr("Next"), Kind::Quiet, Act::Open(What::Arrange(Self::Fill(used.clone(), remaining.clone(), (page + 1) % count.div_ceil(6)))));
                }
                ui.text(tr("Fill the empty space"), top.inset(6., 0.), 13., 600, ui.c.text);
                for w in candidates(ui.st, used).skip(page * 6).take(6) {
                    let r = a.cut_top(36.);
                    ui.text(&w.title, r.inset(8., 0.), 13., 400, ui.c.text);
                    let c = Choice { win: w.hwnd, zone: remaining[0], rest: remaining[1..].to_vec(), used: used.clone() };
                    ui.spot(r, &w.title, 8., Act::PlaceWindow(c));
                }
            }
        }
    }
}

fn candidates<'a>(st: &'a State, used: &'a [isize]) -> impl Iterator<Item = &'a wins::Win> {
    st.wins.iter().filter(move |w| !used.contains(&w.hwnd) && tiles::available(w.hwnd))
}
fn choice(win: isize, zone: Zone) -> Choice {
    Choice { win, zone, rest: zone.layout.zones().filter(|z| *z != zone).collect(), used: vec![] }
}
impl App {
    pub fn show_drop(&mut self, drop: Option<(isize, Drop)>) {
        let next = drop.map(|(monitor, d)| Panel { monitor, what: What::Arrange(Pick::Bar(None, d)), from: Rect::default() });
        if self.shown.drop_bar == next {
            return;
        }
        let outlined = |p: &Option<Panel>| matches!(p, Some(Panel { what: What::Arrange(Pick::Bar(_, Drop::Open(Some(_)))), .. }));
        let before = outlined(&self.shown.drop_bar);
        // The outline of an edge is not ours to take away.
        if before || outlined(&next) {
            self.shown.edge = drop.and_then(|(m, d)| match d {
                Drop::Open(Some(z)) => Some((m, z.place(tiles::work(m)?))),
                _ => None,
            });
        }
        self.shown.drop_bar = next;
        self.dirty |= topic::VIEW;
    }
    pub fn carry_drop(&mut self, (x, y): (i32, i32)) {
        if !tiles::ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let drop = self.screens.iter().find_map(|s| {
            let m = &s.m;
            let r = rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32);
            r.contains(x as f32, y as f32).then(|| (m.id, zones::point(r, m.scale, x as f32, y as f32)))
        });
        self.show_drop(drop);
    }
    pub fn finish_drop(&mut self) -> bool {
        let d = self.shown.drop_bar.clone();
        self.show_drop(None);
        let Some(Panel { what: What::Arrange(Pick::Bar(_, Drop::Open(Some(z)))), monitor, .. }) = d else { return false };
        if let Some(c) = self.shown.cargo.take() {
            self.close(false);
            self.place_window(monitor, choice(c.win, z));
        }
        true
    }
    pub fn arrange_front(&mut self) {
        let h = wins::foreground();
        let Some(m) = self.st.wins.iter().find(|w| w.hwnd == h).map(|w| w.monitor) else { return };
        if !tiles::available(h) || self.screen(m).is_none() {
            return;
        }
        self.close(false);
        self.choose_zone(h, m, Layout::Halves.zones().next().unwrap());
    }
    fn choose_zone(&mut self, h: isize, m: isize, z: Zone) {
        let Some(work) = tiles::work(m) else { return };
        self.open_menu(What::Arrange(Pick::Bar(Some(h), Drop::Open(Some(z)))), m, 0., 0.);
        self.shown.edge = Some((m, z.place(work)));
    }
    pub fn arrange_key(&mut self, k: VIRTUAL_KEY, shift: bool) -> bool {
        let Some(Panel { what: What::Arrange(Pick::Bar(Some(h), Drop::Open(Some(z)))), monitor: m, .. }) = self.shown.menu.clone() else { return false };
        let all: Vec<_> = Layout::ALL.into_iter().flat_map(Layout::zones).collect();
        let i = all.iter().position(|a| *a == z).unwrap();
        let n = all.len();
        let next = match k {
            VK_LEFT | VK_UP => all[(i + n - 1) % n],
            VK_RIGHT | VK_DOWN => all[(i + 1) % n],
            VK_TAB => {
                let mut it = Layout::ALL.into_iter().cycle().skip_while(|l| *l != z.layout);
                it.nth(if shift { 4 } else { 1 }).unwrap().zones().next().unwrap()
            }
            VK_RETURN | VK_SPACE => {
                self.close_menu();
                self.place_window(m, choice(h, z));
                return true;
            }
            VK_ESCAPE => {
                self.close_menu();
                if !self.run.hands_off {
                    wins::front(h);
                }
                return true;
            }
            _ => return false,
        };
        self.choose_zone(h, m, next);
        true
    }
    pub fn place_window(&mut self, m: isize, c: Choice) {
        if !self.st.wins.iter().any(|w| w.hwnd == c.win && w.pid == wins::pid(util::hwnd(c.win))) {
            return;
        }
        if tiles::arrange(c.win, m, c.zone) {
            let win = c.win;
            self.fill(m, c);
            if self.shown.menu.is_none() && !self.run.hands_off {
                wins::front(win);
            }
        }
    }
    pub fn offer_slots(&mut self, h: isize, m: isize, z: Zone) {
        self.fill(m, choice(h, z));
    }
    fn fill(&mut self, m: isize, mut c: Choice) {
        c.used.push(c.win);
        // What has a window already is no hole.
        for w in &self.st.wins {
            if !c.used.contains(&w.hwnd) && c.rest.iter().any(|z| tiles::stands(w.hwnd, m, *z)) {
                c.rest.retain(|z| !tiles::stands(w.hwnd, m, *z));
                c.used.push(w.hwnd);
            }
        }
        if candidates(&self.st, &c.used).next().is_none() {
            return;
        }
        let Some(z) = c.rest.first() else { return };
        let (Some(s), Some(work)) = (self.screen(m), tiles::work(m)) else { return };
        let r = z.place(work);
        let (x, y) = s.desktop_point(r.cx() as i32, r.cy() as i32);
        self.open_menu(What::Arrange(Pick::Fill(c.used, c.rest, 0)), m, x, y);
        self.shown.edge = Some((m, r));
    }
}
