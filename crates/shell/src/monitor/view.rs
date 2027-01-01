use super::*;
use crate::ui::bytes;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_core::i18n::decimal_comma;
use smooth_core::rect;

use smooth_core::monitor::Layout;
const LABELS: [&str; 4] = ["CPU", "Memory", "Disk", "Network"];
const COLUMNS: [&str; 5] = ["Name", "CPU", "Memory", "I/O read", "I/O write"];

fn number(n: f64) -> String {
    let s = format!("{n:.1}");
    if decimal_comma() {
        s.replace('.', ",")
    } else {
        s
    }
}
fn reading(i: usize, value: Option<f64>) -> String {
    match value {
        None => "—".into(),
        Some(v) => match i {
            0 => format!("{} %", number(v * 100.)),
            1 => bytes(v as u64),
            _ => format!("{}/s", bytes(v as u64)),
        },
    }
}

struct View<'a, 'b> {
    p: &'a Painter<'b>,
    m: &'a Manager,
    c: Palette,
    animations: Option<&'a crate::ui::glyph::Animations>,
    spots: Vec<Spot>,
    glyphs: Vec<crate::ui::glyph::Glyph>,
}

impl Manager {
    pub(super) fn draw(&mut self, p: &Painter, animations: Option<&crate::ui::glyph::Animations>) {
        let layout = Layout::new(p.area(), self.tab != Tab::Processes);
        let Layout { title, footer, tabs, heading, labels, body: a, cards, .. } = layout;
        self.fit_page((a.h / layout.row).floor() as usize);
        p.edges.set(self.palette.edges.then_some(self.palette));
        let mut v = View { p, m: self, c: self.palette, animations, spots: Vec::new(), glyphs: Vec::new() };
        v.header(title, tabs);
        if let Some(cards) = cards {
            v.cards(cards, layout.stacked)
        }
        if self.tab == Tab::Performance {
            v.performance(heading, rect(a.x, labels.y, a.w, a.h + labels.h));
        } else {
            v.list(heading, labels, a, &layout);
        }
        v.footer(footer);
        if let Some(selection) = &self.selection {
            v.spots.clear();
            v.glyphs.clear();
            v.details(selection);
        }
        // A provider held by a screen reader must never start invoking the
        // next row after sorting, or the confirmation replacing a button.
        let (mut spots, glyphs) = (v.spots, v.glyphs);
        self.glyphs = glyphs;
        for spot in &mut spots {
            spot.id = self.spots.iter().find(|old| old.action == spot.action).map(|s| s.id).unwrap_or_else(|| {
                let id = self.next_id;
                self.next_id += 1;
                id
            });
        }
        self.focus = self.focus.filter(|a| spots.iter().any(|s| s.action == *a));
        self.spots = spots;
    }
}

impl View<'_, '_> {
    fn text(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color, align: Align) {
        self.p.text(s, r, TextStyle { size, weight, color, align, wrap: false });
    }
    fn label(&self, s: &str, r: Rect, size: f32, weight: u16, color: Color) {
        self.text(s, r, size, weight, color, Align::Left);
    }
    fn spot(&mut self, r: Rect, action: Action, label: &str) {
        if self.m.hover == Some(action) && !action.is_close() {
            let radius = if matches!(action, Action::Clear | Action::Pause | Action::Prev | Action::Next | Action::Theme | Action::Minimise | Action::Maximise) { r.h / 2. } else { 10. };
            self.p.fill(r, radius, self.c.glow);
        }
        if self.m.focus == Some(action) {
            self.p.stroke(r.inset(1., 1.), 9., 1.5, self.c.accent);
        }
        self.spots.push(Spot { id: 0, rect: r, action, label: label.into() });
    }
    fn icon(&mut self, r: Rect, ch: char, label: &str, action: Action) {
        self.spot(r, action, label);
        let color = if matches!(action, Action::Dismiss | Action::Clear) { self.c.dim } else { self.c.text };
        if action.is_close() || matches!(action, Action::Minimise | Action::Maximise) {
            crate::ui::glyph::Glyph { ch, r, size: 15., color }.still(self.p);
        } else if let Some(animations) = self.animations {
            let g = crate::ui::glyph::Glyph { ch, r, size: 15., color };
            self.glyphs.push(g);
            animations.draw(self.p, g);
        } else {
            crate::ui::glyph::Glyph { ch, r, size: 15., color }.still(self.p);
        }
    }
    fn header(&mut self, mut a: Rect, tabs: Rect) {
        let c = self.c;
        let logo = a.cut_left(26.).center(25., 25.);
        if let Some(icon) = &self.m.logo {
            self.p.image_fit(icon, logo, 1.);
        } else {
            self.p.icon(g::SPEED, logo, 20., c.accent);
        }
        a.cut_left(11.);
        let zoom = self.m.maximised;
        for (glyph, name, action) in [
            (g::CLOSE, "Close", Action::Close),
            (if zoom { '\u{e923}' } else { '\u{e922}' }, if zoom { "Restore" } else { "Maximise" }, Action::Maximise),
            ('\u{e921}', "Minimise", Action::Minimise),
            (if c.dark { g::SUN } else { g::NIGHT }, if c.dark { "Light" } else { "Dark" }, Action::Theme),
        ] {
            if action == Action::Theme && c.edges {
                continue;
            }
            self.icon(a.cut_right(36.).center(31., 31.), glyph, tr(name), action);
            if action == Action::Minimise && !c.edges {
                self.p.fill(a.cut_right(13.).center(1., 17.), 0., c.line);
            }
        }
        self.label(tr("Task Manager"), a, if a.w < 250. { 14. } else { 17. }, 600, c.text);
        self.p.fill(tabs, 12., c.card);
        let w = (tabs.w - 8.) / 3.;
        for (i, (tab, s, ch)) in [(Tab::Overview, "Overview", g::APPS), (Tab::Processes, "Processes", g::TODO), (Tab::Performance, "Performance", g::SPEED)].into_iter().enumerate() {
            let name = tr(s);
            let r = rect(tabs.x + 4. + i as f32 * w, tabs.y + 4., w - 1., tabs.h - 8.);
            let active = self.m.tab == tab;
            if active {
                self.p.fill(r, 9., if c.dark { c.text.alpha(0.16) } else { Color::WHITE.alpha(0.86) })
            }
            self.spot(r, Action::Tab(tab), name);
            let width = self.p.measure(name, 13.5, 600) + 26.;
            let mut item = r.center(width.min(r.w), r.h);
            if width <= r.w {
                self.p.icon(ch, item.cut_left(23.), 16., if active { c.accent } else { c.dim });
            }
            self.text(name, item, if width - 23. > r.w { 11.5 } else { 13.5 }, if active { 600 } else { 400 }, if active { c.text } else { c.dim }, Align::Center);
        }
    }
    fn tone(&self, i: usize) -> Color {
        let hex = if self.c.dark { [0xab9aff, 0x6ccaff, 0xffbf69, 0x5ce2bc] } else { [0x6546d2, 0x0077b7, 0xac5706, 0x038262] };
        rgb(hex[i])
    }
    fn value(&self, i: usize) -> (String, &'static str) {
        let v = self.m.history.back().and_then(|(_, values)| values[i]);
        if i == 3 {
            (v.map_or("—".into(), |v| number(v as f64)), "Mbps")
        } else {
            (v.map_or("—".into(), |v| format!("{:.0}", v * 100.)), "%")
        }
    }
    fn maximum(&self, i: usize) -> f32 {
        if i != 3 {
            return 1.;
        }
        self.m.history.iter().filter_map(|(_, values)| values[i]).fold(1., f32::max).ceil()
    }
    fn plot(&self, area: Rect, i: usize) {
        let max = self.maximum(i);
        let Some((now, _)) = self.m.history.back() else { return };
        let mut values = Vec::with_capacity(self.m.history.len());
        let mut start = *now;
        for (t, sample) in self.m.history.iter().rev() {
            let Some(v) = sample[i] else { break };
            values.push(v / max);
            start = *t;
        }
        if values.is_empty() {
            return;
        }
        values.reverse();
        let width = area.w * now.duration_since(start).as_secs_f32() / 60.;
        let r = rect(area.right() - width, area.y, width, area.h);
        self.p.chart(r, &values, 1.9, self.tone(i), true);
        self.p.circle(area.right(), area.bottom() - values.last().unwrap().clamp(0., 1.) * area.h, 2., self.tone(i));
    }
    fn cards(&mut self, cards: [Rect; 4], stacked: bool) {
        for (i, ch) in [g::CPU, g::MEMORY, g::DISK, g::NETWORK].into_iter().enumerate() {
            let r = cards[i];
            self.p.fill(r, 16., self.c.card);
            if self.m.tab == Tab::Performance && self.m.metric == i {
                self.p.stroke(r.inset(0.75, 0.75), 16., 1.5, self.tone(i));
            }
            let name = tr(LABELS[i]);
            let (value, unit) = self.value(i);
            self.spot(r, Action::Metric(i), &format!("{name}, {value} {unit}"));
            let mut a = r.inset(if r.w < 150. { 9. } else { 13. }, if stacked { 5. } else { 8. });
            let mut top = a.cut_top(if stacked { 19. } else { 25. });
            self.p.icon(ch, top.cut_left(18.), 17., self.tone(i));
            top.cut_left(6.);
            self.label(name, top, 13., 500, self.c.dim);
            let mut size = if stacked {
                20.
            } else if r.w < 170. || r.h < 94. {
                22.
            } else {
                28.
            };
            let unit_w = self.p.measure(unit, 12., 500) + 3.;
            let limit = a.w - unit_w - if stacked { 46. } else { 6. };
            while size > 13. && self.p.measure(&value, size, 600) > limit {
                size -= 1.;
            }
            let w = self.p.measure(&value, size, 600) + 5.;
            let mut line = if stacked { a.cut_left(w + unit_w) } else { a.cut_top(size + 7.) };
            self.label(&value, line.cut_left(w), size, 600, self.c.text);
            self.label(unit, line.offset(0., 2.), 12., 500, self.c.dim);
            if stacked {
                a.cut_left(8.);
                self.plot(a.inset(0., 3.), i);
            } else {
                self.plot(rect(r.x + 5., a.y + 2., r.w - 10., a.h), i);
            }
        }
    }
    fn columns(&self, mut area: Rect, inline_io: bool) -> [Rect; 5] {
        let w = (area.w * 0.146).clamp(88., 145.);
        area.cut_right(34.);
        if inline_io {
            let memory = area.cut_right(w);
            let cpu = area.cut_right(w * 0.76);
            // Keep both I/O sort buttons above the second line of each row.
            let write = area.cut_right(27.);
            let read = area.cut_right(27.);
            return [area, cpu, memory, read, write];
        }
        let write = area.cut_right(w);
        let read = area.cut_right(w);
        let memory = area.cut_right(w);
        let cpu = area.cut_right(w * 0.76);
        [area, cpu, memory, read, write]
    }
    fn search(&mut self, mut r: Rect) {
        let c = self.c;
        self.p.fill(r, 11., c.card);
        self.spot(r, Action::Search, tr("Search"));
        self.p.icon('\u{e721}', r.cut_left(36.), 15., c.dim);
        let edit = &self.m.search;
        if !edit.is_empty() {
            self.icon(r.cut_right(32.).center(26., 26.), g::CLOSE, tr("Remove"), Action::Clear);
        }
        let focused = self.m.focus == Some(Action::Search);
        if !focused && edit.is_empty() {
            self.label(&format!("{} · PID", tr("Search")), r, 13., 400, c.dim);
            return;
        }
        let mut visible = edit.text.as_str();
        let mut x = self.p.measure(&edit.before(edit.caret), 13., 400);
        while x > r.w - 8. && !visible.is_empty() {
            let n = visible.chars().next().unwrap().len_utf8();
            x -= self.p.measure(&visible[..n], 13., 400);
            visible = &visible[n..];
        }
        if focused {
            let anchor = x + self.p.measure(&edit.before(edit.anchor), 13., 400) - self.p.measure(&edit.before(edit.caret), 13., 400);
            let a = anchor.clamp(0., r.w);
            self.p.fill(rect(r.x + x.min(a), r.cy() - 9., (x - a).abs(), 18.), 1., c.accent.alpha(0.28));
            self.p.fill(rect(r.x + x, r.cy() - 9., 1.4, 18.), 0., c.accent);
        }
        self.label(visible, r, 13., 400, c.text);
    }
    fn list(&mut self, mut head: Rect, labels: Rect, area: Rect, layout: &Layout) {
        let c = self.c;
        let processes = self.m.tab == Tab::Processes;
        let width = (head.w * 0.34).max(172.);
        self.search(head.cut_right(width).center(width, (head.h - 6.).min(35.)));
        let title = tr(if processes { "Processes" } else { "Apps" });
        let name_w = self.p.measure(title, 17., 600) + 12.;
        self.label(title, head.cut_left(name_w), 17., 600, c.text);
        let count = head.cut_left(42.).center(40., 22.);
        self.p.fill(count, 11., c.card);
        self.text(&self.m.rows.len().to_string(), count, 12., 600, c.dim, Align::Center);
        for (i, mut r) in self.columns(labels, layout.inline_io).into_iter().enumerate() {
            let active = self.m.order.column == i;
            let name = tr(COLUMNS[i]);
            self.spot(r, Action::Sort(i), name);
            if layout.inline_io && i >= 3 {
                self.p.icon(if i == 3 { g::DOWN } else { g::UP }, r, 13., if active { c.accent } else { c.dim });
                if active {
                    self.p.fill(rect(r.cx() - 6., r.bottom() - 3., 12., 2.), 1., c.accent);
                }
                continue;
            }
            if active {
                let arrow = if i == 0 { r.offset(self.p.measure(name, 12.5, 600) + 12., 0.).cut_left(17.) } else { r.cut_right(17.) };
                self.p.icon(if self.m.order.reverse { g::DOWN } else { g::UP }, arrow, 11., c.accent);
            }
            if i == 0 {
                r.cut_left(9.);
            }
            self.text(name, r, 12.5, if active { 600 } else { 400 }, if active { c.text } else { c.dim }, if i == 0 { Align::Left } else { Align::Right });
        }
        self.p.fill(rect(area.x, area.y, area.w, 1.), 0., c.line);
        let m = self.m;
        if m.rows.is_empty() {
            let text = if m.sample.failed {
                tr("Windows did not allow it")
            } else if m.history.is_empty() {
                "…"
            } else {
                tr("Nothing matches")
            };
            self.text(text, area, 14., 400, c.dim, Align::Center);
        }
        for (i, row) in m.rows.iter().skip(m.offset).take(m.page).enumerate() {
            let r = rect(area.x, area.y + layout.row * i as f32 + 1., area.w, layout.row - 1.);
            let mut cols = self.columns(r, layout.inline_io);
            let values: Vec<_> = row.values.iter().enumerate().map(|(i, v)| reading(i, *v)).collect();
            let desc = values.iter().zip(&COLUMNS[1..]).map(|(v, k)| format!("{} {v}", tr(k))).collect::<Vec<_>>().join(", ");
            self.spot(r, Action::Details(row.id), &format!("{}, PID {}, {desc}", row.name, row.id.pid));
            let icon = cols[0].cut_left(42.).center(24., 24.);
            self.app_icon(row, icon);
            cols[0].cut_right(6.);
            if layout.inline_io {
                let top = rect(cols[0].x, r.y, cols[1].x - cols[0].x - 6., r.h * 0.54);
                for col in &mut cols[1..=2] {
                    col.h = top.h;
                }
                let suffix = if !processes && row.count > 1 { format!(" ({})", row.count) } else { String::new() };
                self.label(&format!("{}{suffix}", row.name), top, 13., 500, c.text);
                let pid = if processes { format!("PID {}   ", row.id.pid) } else { String::new() };
                let io = rect(top.x, top.bottom(), cols[2].right() - top.x, r.h - top.h);
                self.label(&format!("{pid}↓ {}   ↑ {}", values[2], values[3]), io, 11., 400, c.dim);
            } else if processes {
                self.label(&row.name, cols[0].cut_top(r.h * 0.55), 13., 500, c.text);
                self.label(&format!("PID {}", row.id.pid), cols[0].offset(0., -2.), 11.5, 400, c.dim);
            } else {
                let suffix = if row.count > 1 { format!(" ({})", row.count) } else { String::new() };
                let width = self.p.measure(&row.name, 13.5, 500) + 2.;
                let w = width.min(cols[0].w - self.p.measure(&suffix, 12., 400) - 3.);
                self.label(&row.name, cols[0].cut_left(w), 13.5, 500, c.text);
                self.label(&suffix, cols[0], 12., 400, c.dim);
            }
            for (j, text) in values.iter().take(if layout.inline_io { 2 } else { 4 }).enumerate() {
                let hot = m.order.column == j + 1 && m.offset + i == 0 && m.order.reverse && row.values[j].is_some_and(|x| x > 0.);
                self.text(text, cols[j + 1], 13., if hot { 600 } else { 400 }, if hot { c.accent } else { c.text }, Align::Right);
            }
            self.p.icon(g::MORE, rect(r.right() - 24., r.y, 24., r.h), 16., c.dim);
        }
        if m.rows.len() > m.page {
            let size = (area.h * m.page as f32 / m.rows.len() as f32).max(18.);
            let y = area.y + (area.h - size) * m.offset as f32 / (m.rows.len() - m.page) as f32;
            self.p.fill(rect(area.right() + 8., y, 3., size), 1.5, c.faint);
        }
    }
    fn app_icon(&self, row: &Row, r: Rect) {
        if let Some(Some(b)) = self.m.icons.get(&row.exe) {
            self.p.image_fit(b, r, 1.);
        } else {
            self.p.icon(g::WINDOW, r, 19., self.c.dim)
        }
    }
    fn performance(&self, mut head: Rect, mut area: Rect) {
        let i = self.m.metric;
        let c = self.c;
        let s = &self.m.sample.stats;
        let title = if i == 2 { "Busiest drive" } else { LABELS[i] };
        self.label(tr(title), head.cut_left(head.w * 0.65), 17., 600, c.text);
        let (v, unit) = self.value(i);
        self.text(&format!("{v} {unit}"), head, 15., 600, self.tone(i), Align::Right);
        let foot = if area.h < 170. { area.cut_bottom(58.).inset(0., 4.) } else { area.cut_bottom(76.).inset(0., 8.) };
        let axis = area.cut_bottom(27.);
        area.cut_left(52.);
        area.cut_right(5.);
        let max = self.maximum(i);
        for line in 0..=4 {
            let frac = line as f32 / 4.;
            let y = area.y + frac * area.h;
            self.p.fill(rect(area.x, y, area.w, 1.), 0., c.line);
            let text = if i == 3 { number((max * (1. - frac)) as f64) } else { format!("{:.0}%", 100. * (1. - frac)) };
            self.text(&text, rect(area.x - 54., y - 10., 46., 20.), 11., 400, c.dim, Align::Right);
        }
        for tick in 0..=12 {
            self.p.fill(rect(area.x + area.w * tick as f32 / 12., area.y, 1., area.h), 0., c.line);
        }
        self.plot(area, i);
        self.label("−60 s", axis.offset(52., 0.), 12., 400, c.dim);
        self.text(tr("Now"), axis, 12., 400, c.dim, Align::Right);
        let details = match i {
            0 => vec![("Processor", format!("{} %", v)), ("Logical processors", std::thread::available_parallelism().map_or_else(|_| "—".into(), |n| n.to_string()))],
            1 => vec![("in use", bytes(s.mem_used)), ("free", bytes(s.mem_total.saturating_sub(s.mem_used))), ("Total", bytes(s.mem_total))],
            2 => vec![("Disk", s.disks.iter().max_by(|a, b| a.busy.total_cmp(&b.busy)).map_or("—".into(), |d| format!("{}:", d.letter))), ("Activity", format!("{v} %"))],
            _ => vec![("Download", format!("{}/s", bytes(s.down as u64))), ("Upload", format!("{}/s", bytes(s.up as u64)))],
        };
        let w = (foot.w + 10.) / details.len() as f32;
        for (j, (label, text)) in details.iter().enumerate() {
            let r = rect(foot.x + j as f32 * w, foot.y, w - 10., foot.h);
            self.stat(r, tr(label), text);
        }
    }

    fn stat(&self, r: Rect, label: &str, value: &str) {
        self.p.fill(r, 12., self.c.card);
        let mut a = r.inset(if r.w < 165. { 7. } else { 13. }, if r.h < 55. { 3. } else { 6. });
        self.label(label, a.cut_top(20.), 12., 400, self.c.dim);
        self.label(value, a, 16., 600, self.c.text);
    }
    fn footer(&mut self, mut a: Rect) {
        let c = self.c;
        if !self.m.maximised {
            let bounds = self.p.area();
            let pivot = (bounds.right() - 13., bounds.bottom() - 13.);
            self.p.transformed(pivot, -45., 1., || {
                for (width, dy) in [(13., 0.), (7., 4.)] {
                    self.p.fill(rect(pivot.0 - width / 2., pivot.1 + dy, width, 1.5), 0.75, c.accent);
                }
            });
            a.cut_right(7.);
        }
        self.p.fill(rect(a.x, a.y, a.w, 1.), 0., c.line);
        let paused = self.m.paused;
        let status = tr(if paused { "Paused" } else { "Live" });
        self.p.circle(a.x + 6., a.cy(), 3.5, if paused { c.warn } else { c.good });
        a.cut_left(17.);
        self.label(status, a.cut_left(self.p.measure(status, 12., 500) + 7.), 12., 500, c.dim);
        self.icon(a.cut_left(30.).center(28., 28.), if paused { g::PLAY } else { g::PAUSE }, tr(if paused { "Resume" } else { "Pause" }), Action::Pause);
        let name = if self.m.tab == Tab::Overview { "Processes" } else { "Overview" };
        let name = tr(name);
        let mut r = a.cut_right(self.p.measure(name, 13., 600) + 36.).inset(0., 9.);
        self.spot(r, Action::Return, name);
        self.p.icon(g::RIGHT, r.cut_right(24.), 12., c.accent);
        self.text(name, r, 13., 600, c.accent, Align::Right);
        if self.m.tab != Tab::Performance && self.m.rows.len() > self.m.page {
            let mut paging = a.center(a.w.min(170.), 32.);
            self.icon(paging.cut_left(30.), g::LEFT, tr("Previous"), Action::Prev);
            self.icon(paging.cut_right(30.), g::RIGHT, tr("Next"), Action::Next);
            let m = self.m;
            self.text(&format!("{}–{} / {}", m.offset + 1, (m.offset + m.page).min(m.rows.len()), m.rows.len()), paging, 12., 400, c.dim, Align::Center);
        }
    }
    fn button(&mut self, r: Rect, text: &str, action: Action, danger: bool) {
        let c = self.c;
        self.p.fill(r, 11., if danger { c.bad.alpha(0.13) } else { c.card });
        self.spot(r, action, text);
        self.text(text, r, 13., 600, if danger { c.bad } else { c.text }, Align::Center);
    }
    fn details(&mut self, s: &Selection) {
        let c = self.c;
        let app = self.m.tab == Tab::Overview;
        let row = &s.row;
        self.p.fill(self.p.area(), 0., Color::BLACK.alpha(0.5));
        let box_r = self.p.area().center(470_f32.min(self.p.area().w - 16.), if s.confirm { 220. } else { 335. });
        self.p.fill(box_r, 20., c.solid);
        self.p.stroke(box_r, 20., 1., c.line);
        let mut a = box_r.inset(22., 20.);
        let mut head = a.cut_top(37.);
        self.app_icon(row, head.cut_left(42.).center(30., 30.));
        self.icon(head.cut_right(30.).center(30., 30.), g::CLOSE, tr("Close"), Action::Dismiss);
        self.label(&row.name, head, 17., 600, c.text);
        let subtitle = if app { format!("{} · {} {}", row.exe.rsplit('\\').next().unwrap_or(""), row.count, tr("Processes")) } else { format!("PID {} · {}", row.id.pid, row.exe) };
        self.label(&subtitle, a.cut_top(30.), 12.5, 400, c.dim);
        let mut buttons = a.cut_bottom(38.);
        let can_end = row.can_end(&self.m.root);
        if s.confirm {
            self.label(tr(if app { "Close these windows?" } else { "End this process?" }), a.cut_top(32.), 15., 600, c.text);
            if !app {
                self.label(tr("Unsaved progress will be lost"), a, 13., 500, c.bad)
            }
        } else {
            let step = (a.w + 10.) / 2.;
            for i in 0..4 {
                self.stat(rect(a.x + step * (i % 2) as f32, a.y + 69. * (i / 2) as f32, step - 10., 62.), tr(COLUMNS[i + 1]), &reading(i, row.values[i]));
            }
            a.cut_top(139.);
            if s.failed || !can_end {
                self.label(tr(if s.failed { "Windows did not allow it" } else { "Read-only" }), a, 13., 500, c.dim)
            }
        }
        if can_end {
            let label = tr(if app { "Close" } else { "End task" });
            self.button(buttons.cut_right((a.w * 0.37).min(160.)), label, if s.confirm { Action::Confirm } else { Action::Ask }, true);
            buttons.cut_right(9.);
        }
        if !s.confirm && !row.windows.is_empty() {
            self.button(buttons.cut_right((a.w * 0.34).min(140.)), tr("Show program"), Action::Show, false);
            buttons.cut_right(9.);
        }
        self.button(buttons, tr(if s.confirm { "Cancel" } else { "Back" }), Action::Back, false);
    }
}
