//! Emojis, faces made of letters and signs: a search, a list in groups, and the name of what is chosen.
use crate::state::*;
use crate::ui::*;
use smooth_core::emoji::{Line, Shelf, GROUPS, TONES};
use smooth_core::i18n::tr;
use smooth_core::{color::rgb, rect, Rect};

const PAD: f32 = 16.0;
const TOP: f32 = 40.0;
const STRIP: f32 = 34.0;
const LIST: f32 = 308.0;
const FOOT: f32 = 24.0;
const HEAD: f32 = 30.0;
/// The colours Unicode shows them in.
const SKIN: [u32; TONES] = [0xffcc4d, 0xf7dece, 0xf3d2a2, 0xd5ab88, 0xaf7e57, 0x7c533e];

pub fn size(ctx: Ctx) -> (f32, f32) {
    (532.0f32.min(ctx.w - 24.0), (PAD + TOP + 10.0 + STRIP + 8.0 + LIST + 10.0 + FOOT + PAD).min(ctx.h - 24.0))
}
pub fn height(l: &Line, s: Shelf) -> f32 {
    match l {
        Line::Head(_) => HEAD,
        Line::Row(_) if s == Shelf::Kaomoji => 42.0,
        Line::Row(_) => 44.0,
    }
}
fn shelf_name(s: Shelf) -> &'static str {
    match s {
        Shelf::Emoji => tr("Emojis"),
        Shelf::Kaomoji => tr("Kaomojis"),
        Shelf::Signs => tr("Symbols"),
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    // Gone while the panel folds.
    let Some(e) = &st.emoji else { return };
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(TOP);
    let shelves: Vec<_> = Shelf::ALL.iter().map(|s| (shelf_name(*s).to_string(), *s == e.shelf, Act::Shelf(*s))).collect();
    let w: f32 = shelves.iter().map(|s| ui.p.measure(&s.0, 12.5, 600) + 20.0).fold(0.0, f32::max) * 3.0;
    let side = top.cut_right(w.min(top.w * 0.62));
    top.cut_right(10.0);
    ui.field(top, Field::Emoji, tr("Search"), Some(g::SEARCH), 15.0);
    ui.segments(side, &shelves);
    a.cut_top(10.0);

    let mut foot = a.cut_bottom(FOOT);
    a.cut_bottom(10.0);
    for (key, what) in [("Shift", tr("Keep open")), ("Enter", tr("Insert"))] {
        ui.text(what, foot.cut_right(ui.p.measure(what, 11.5, 400) + 4.0), 11.5, 400, c.faint);
        foot.cut_right(6.0);
        let k = foot.cut_right(ui.p.measure(key, 11.0, 600) + 12.0);
        ui.p.fill(k.center(k.w, 20.0), 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_right(12.0);
    }
    ui.text(e.name(e.at), foot, 12.5, 600, c.dim);

    let searching = !st.draft(Field::Emoji).trim().is_empty();
    if e.shelf == Shelf::Emoji {
        let mut row = a.cut_top(STRIP);
        a.cut_top(8.0);
        for t in (0..TONES as u8).rev() {
            let r = row.cut_right(24.0);
            let on = e.memory.tone == t;
            if on {
                ui.p.fill(r.center(22.0, 22.0), 11.0, c.accent);
            }
            ui.p.circle(r.cx(), r.cy(), if on { 8.0 } else { 7.5 }, rgb(SKIN[t as usize]));
            let label = if t == 0 { tr("No skin tone") } else { e.book.tone_name(t) };
            let s = ui.spot(r.center(24.0, 24.0), label, 12.0, Act::Tone(t));
            s.role = Role::Radio(on);
            s.tip = Some(label.into());
        }
        row.cut_right(10.0);
        let here = e.grid.group(e.at).filter(|_| !searching);
        let groups: Vec<_> = GROUPS.iter().enumerate().filter(|(_, g)| g.shelf == Shelf::Emoji).collect();
        for ((i, group), r) in groups.iter().zip(row.columns(groups.len(), 2.0)) {
            let (on, r) = (here == Some(*i as u8), r.center(r.w.min(34.0), 32.0));
            if on {
                ui.p.fill(r, 10.0, c.raised);
            }
            ui.p.emoji(group.sign, r, 16.0, c.text);
            if searching {
                continue;
            }
            let s = ui.spot(r, tr(group.title), 10.0, Act::EmojiGroup(*i as u8));
            s.role = Role::Radio(on);
            s.tip = Some(tr(group.title).into());
        }
    }
    if e.grid.items.is_empty() {
        return ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Emoji));
    }
    ui.out.body = Some((a, e.high));
}

pub fn body(ui: &mut Ui) {
    let c = ui.c;
    let Some(e) = &ui.st.emoji else { return };
    let area = ui.p.area();
    let (size, radius) = match e.shelf {
        Shelf::Emoji => (23.0, 12.0),
        Shelf::Kaomoji => (13.5, 12.0),
        Shelf::Signs => (19.0, 12.0),
    };
    for (l, y) in &e.lines {
        let r = rect(area.x, area.y + y, area.w, height(l, e.shelf));
        match l {
            Line::Head(g) => ui.text(tr(g.map_or("Recent", |g| GROUPS[g as usize].title)), r.inset(6.0, 0.0), 12.0, 600, c.faint),
            Line::Row(places) => {
                let seen = ui.p.sees(r);
                for (at, cell) in places.clone().zip(r.columns(e.grid.columns, 0.0)) {
                    let q: Rect = cell.inset(1.5, 1.5);
                    let on = at == e.at;
                    if on {
                        ui.out.ring = Some((q, radius));
                    }
                    if seen {
                        if e.shelf == Shelf::Kaomoji {
                            ui.p.fill(q, radius, c.card);
                        }
                        match e.shelf {
                            Shelf::Emoji => ui.p.emoji(&e.text(at), q, size, c.text),
                            _ => ui.center(&e.text(at), q, size, 400, c.text),
                        }
                    }
                    ui.spot(q, e.name(at), radius, Act::Emoji(at)).role = Role::Radio(on);
                }
            }
        }
    }
}
