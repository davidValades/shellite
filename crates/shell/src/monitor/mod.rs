//! A normal top-level window in its own process. It neither owns the desktop nor installs hooks.
mod view;
mod window;
pub use window::{handle, logo, run};

use crate::ui::g;
use smooth_compose::Bitmap;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::monitor::{applications, Id, Order, Row};
use smooth_core::Rect;
use smooth_platform::stats::monitor::{self, Sample};
use smooth_platform::{util, wins};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Overview,
    Processes,
    Performance,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Tab(Tab),
    Metric(usize),
    Sort(usize),
    Details(Id),
    Search,
    Clear,
    Theme,
    Minimise,
    Maximise,
    Close,
    Pause,
    Back,
    Dismiss,
    Ask,
    Confirm,
    Show,
    Prev,
    Next,
    Return,
}

impl Action {
    fn is_close(self) -> bool {
        matches!(self, Self::Close | Self::Dismiss)
    }
}

struct Spot {
    id: usize,
    rect: Rect,
    action: Action,
    label: String,
}

struct Selection {
    row: Row,
    confirm: bool,
    failed: bool,
}

struct Manager {
    logo: Option<Rc<Bitmap>>,
    palette: Palette,
    accent: Color,
    tint: f32,
    tab: Tab,
    metric: usize,
    sample: Sample,
    history: VecDeque<(Instant, [Option<f32>; 4])>,
    rows: Vec<Row>,
    order: Order,
    search: TextBox,
    offset: usize,
    page: usize,
    spots: Vec<Spot>,
    glyphs: Vec<crate::ui::glyph::Glyph>,
    next_id: usize,
    hover: Option<Action>,
    focus: Option<Action>,
    pressed: Option<Action>,
    selection: Option<Selection>,
    paused: bool,
    maximised: bool,
    icons: HashMap<String, Option<Rc<Bitmap>>>,
    root: String,
}

impl Manager {
    fn new(dark: bool, accent: Color, tint: f32) -> Self {
        Self {
            logo: logo().map(|p| Bitmap::new(p.w, p.h, p.bgra)),
            palette: Palette::new(dark, accent, tint),
            accent,
            tint,
            tab: Tab::Overview,
            metric: 0,
            sample: Sample::default(),
            history: VecDeque::new(),
            rows: vec![],
            order: Order::default(),
            search: TextBox::default(),
            offset: 0,
            page: 1,
            spots: vec![],
            glyphs: vec![],
            next_id: 1,
            hover: None,
            focus: None,
            pressed: None,
            selection: None,
            paused: false,
            maximised: false,
            icons: HashMap::new(),
            root: monitor::windows_dir(),
        }
    }

    fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.offset = 0;
        self.search = TextBox::default();
        self.focus = None;
        self.hover = None;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let query = self.search.text.trim().to_lowercase();
        self.rows = match self.tab {
            Tab::Overview => applications(&self.sample.rows),
            Tab::Processes => self.sample.rows.clone(),
            Tab::Performance => vec![],
        };
        self.rows.retain(|r| r.matches(&query));
        self.order.sort(&mut self.rows);
        self.offset = self.offset.min(self.rows.len().saturating_sub(self.page));
    }

    fn accept(&mut self, mut sample: Sample, now: Instant) {
        let s = &sample.stats;
        let values = [sample.ready.then_some(s.cpu), (s.mem_total != 0).then_some(s.mem_used as f32 / s.mem_total as f32), sample.disk, sample.ready.then_some(((s.down + s.up) * 8. / 1e6) as f32)];
        if self.history.back().is_some_and(|(t, _)| now.duration_since(*t).as_secs() > 2) {
            self.history.clear()
        }
        self.history.push_back((now, values));
        while self.history.len() > 61 || self.history.front().is_some_and(|(t, _)| now.duration_since(*t).as_secs() > 60) {
            self.history.pop_front();
        }
        // The performance page samples the system only. Keep the last list
        // available for a return to the other tabs, including while paused.
        if !sample.listed {
            sample.rows = std::mem::take(&mut self.sample.rows);
            sample.failed = self.sample.failed;
        }
        self.sample = sample;
        self.rebuild();
    }

    fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.spots.iter().rev().find(|s| s.rect.contains(x, y)).map(|s| s.action)
    }
    fn fit_page(&mut self, page: usize) {
        self.page = page.max(1);
        self.offset = self.offset.min(self.rows.len().saturating_sub(self.page));
        if let Some(Action::Details(id)) = self.focus {
            if let Some(i) = self.rows.iter().position(|row| row.id == id) {
                self.offset = self.offset.clamp((i + 1).saturating_sub(self.page), i);
            } else {
                self.focus = None;
            }
        }
    }

    fn scroll(&mut self, delta: isize) {
        if self.selection.is_none() {
            self.offset = self.offset.saturating_add_signed(delta).min(self.rows.len().saturating_sub(self.page));
            if matches!(self.focus, Some(Action::Details(_))) {
                self.focus = None
            }
        }
    }
    fn cycle(&mut self, back: bool) {
        if self.spots.is_empty() {
            return;
        }
        let n = self.spots.len();
        let next = self.spots.iter().position(|s| Some(s.action) == self.focus).map_or(if back { n - 1 } else { 0 }, |i| if back { (i + n - 1) % n } else { (i + 1) % n });
        self.focus = Some(self.spots[next].action);
    }

    fn perform(&mut self, action: Action) {
        use Action::*;
        self.focus = None;
        self.hover = None;
        match action {
            Tab(t) => self.set_tab(t),
            Metric(i) => {
                self.metric = i;
                self.set_tab(self::Tab::Performance)
            }
            Sort(i) => {
                self.order.select(i);
                self.offset = 0;
                self.rebuild()
            }
            Search => self.focus = Some(Search),
            Clear => {
                self.search.set("");
                self.offset = 0;
                self.rebuild();
                self.focus = Some(Search)
            }
            // That of a contrast theme is not ours to change.
            Theme if self.palette.edges => {}
            Theme => self.palette = Palette::new(!self.palette.dark, self.accent, self.tint),
            Pause => self.paused = !self.paused,
            Details(id) => {
                if let Some(row) = self.rows.iter().find(|r| r.id == id) {
                    self.selection = Some(Selection { row: row.clone(), confirm: false, failed: false });
                    self.focus = Some(Back);
                }
            }
            Back | Dismiss => {
                self.selection = None;
            }
            Ask => {
                if let Some(s) = self.selection.as_mut() {
                    s.confirm = true;
                    self.focus = Some(Back);
                }
            }
            Show => {
                if let Some(s) = self.selection.as_mut() {
                    if let Some(w) = s.row.windows.iter().find(|w| wins::current(w, false)) {
                        wins::activate(w.hwnd);
                        self.selection = None;
                    } else {
                        s.failed = true;
                    }
                }
            }
            Confirm => {
                if let Some(s) = self.selection.as_mut().filter(|s| s.confirm) {
                    let row = &s.row;
                    let ok = if self.tab == self::Tab::Processes {
                        monitor::end(row)
                    } else if row.can_end(&self.root) && !row.windows.is_empty() && row.windows.iter().all(|w| wins::current(w, true)) {
                        for w in &row.windows {
                            if wins::current(w, true) {
                                wins::close(w.hwnd)
                            }
                        }
                        true
                    } else {
                        false
                    };
                    if ok {
                        self.selection = None;
                    } else {
                        s.failed = true;
                        s.confirm = false;
                    }
                }
            }
            Prev => self.scroll(-(self.page as isize)),
            Next => self.scroll(self.page as isize),
            Return => self.set_tab(if self.tab == self::Tab::Overview { self::Tab::Processes } else { self::Tab::Overview }),
            Minimise | Maximise | Close => {}
        }
    }
}

/// Fictional measurements for --render only. Never enumerate running programs in a screenshot.
pub fn render(gfx: &smooth_compose::Gfx, name: &str, out: &str, k: f32, pal: Palette, compact: bool) -> windows::core::Result<()> {
    use smooth_core::basics::Window;
    use smooth_platform::image::{save_png, Pixels};
    use std::time::Duration;
    let mut m = Manager::new(pal.dark, rgb(if pal.dark { 0x998aff } else { 0x7157d8 }), 0.68);
    if pal.edges {
        m.palette = pal;
    }
    m.tab = match name {
        "tasks-performance" => Tab::Performance,
        "tasks-processes" => Tab::Processes,
        _ => Tab::Overview,
    };
    let now = Instant::now();
    for seconds in 0..=60 {
        let f = seconds as f32;
        m.history.push_back((
            now - Duration::from_secs(60 - seconds),
            [
                Some(0.31 + 0.12 * (f * 0.68).sin() + 0.12 * (f * 0.4).cos() + 0.08 * (f * 4.).sin()),
                Some(0.51 + 0.07 * (f * 0.1).cos() + 0.012 * (f * 7.).sin()),
                Some(0.05 + 0.55 * (f * 0.35).sin().powi(12)),
                Some(4.1 + 2.9 * (f * 0.2).sin() + 1.1 * (f * 3.3).sin()),
            ],
        ));
    }
    for (i, (app, file, cpu, mb)) in [
        ("Microsoft Edge", "msedge.exe", 0.102, 2100),
        ("Visual Studio Code", "Code.exe", 0.081, 1450),
        ("Terminal", "cmd.exe", 0.036, 230),
        ("Notepad", "notepad.exe", 0.021, 120),
        ("Calculator", "calc.exe", 0.005, 54),
        ("Shellite", "shellite.exe", 0.002, 34),
    ]
    .into_iter()
    .enumerate()
    {
        let pid = 4000 + i as u32 * 4;
        let exe = format!(r"C:\Demo\{file}");
        let path = if i == 5 { std::env::current_exe().unwrap_or_default() } else { std::path::Path::new(r"C:\Windows\System32").join(file) };
        if path.is_file() {
            m.icons.insert(exe.clone(), crate::icons::load(&path.to_string_lossy(), None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
        }
        m.sample.rows.push(Row {
            id: Id { pid, started: 1 },
            exe,
            name: app.into(),
            windows: vec![Window { pid, started: 1, hwnd: 0 }],
            count: 1,
            values: [Some(cpu), Some(mb as f64 * 1048576.), Some(2e7 * cpu), Some(8e6 * cpu)],
        });
    }
    m.rebuild();
    if name == "tasks-detail" {
        m.perform(Action::Details(m.rows[0].id));
    }
    let (width, height) = if compact { (smooth_core::monitor::MIN_WIDTH, smooth_core::monitor::MIN_HEIGHT) } else { (900., 710.) };
    let (w, h) = ((width * k).ceil() as u32, (height * k).ceil() as u32);
    gfx.shared.cut();
    let bgra = gfx.offscreen(w, h, k, |p| {
        let c = m.palette;
        let a = p.area();
        let base = if c.dark { [0x262050, 0x151525, 0x3f2235] } else { [0xf5dfda, 0xe9e6f4, 0xdbe0ff] };
        p.fill_gradient(a, 22., &[(0., rgb(base[0])), (0.5, rgb(base[1])), (1., rgb(base[2]))], true);
        p.fill_gradient(a, 22., &[(0., c.tint.0.alpha(0.35)), (1., c.tint.1.alpha(0.45))], false);
        m.draw(p, None);
    })?;
    for text in gfx.shared.cut() {
        eprintln!("does not fit: {text}");
    }
    save_png(std::path::Path::new(out), &Pixels { w, h, bgra })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shrinking_keeps_the_focused_process_visible() {
        let mut m = Manager::new(true, rgb(0x9586ff), 0.8);
        m.rows = (1..=7).map(|pid| Row { id: Id { pid, started: 1 }, ..Row::default() }).collect();
        let action = Action::Details(m.rows[6].id);
        m.focus = Some(action);
        m.fit_page(7);
        m.fit_page(3);
        assert_eq!((m.offset, m.focus), (4, Some(action)));
        m.fit_page(7);
        assert_eq!(m.offset, 0);
        m.rows.pop();
        m.fit_page(3);
        assert_eq!(m.focus, None);
    }

    #[test]
    fn process_detail_does_not_follow_the_sort_order_or_recycled_pids() {
        let mut m = Manager::new(true, rgb(0x9586ff), 0.8);
        m.set_tab(Tab::Processes);
        let id = Id { pid: 77, started: 1 };
        let row = Row { id, name: "First".into(), ..Row::default() };
        m.accept(Sample { listed: true, rows: vec![row], ..Default::default() }, Instant::now());
        m.perform(Action::Details(id));
        m.perform(Action::Ask);
        assert_eq!(m.focus, Some(Action::Back));
        m.accept(Sample { listed: true, rows: vec![Row { id: Id { pid: 77, started: 2 }, ..Row::default() }], ..Default::default() }, Instant::now());
        assert_eq!(m.selection.as_ref().unwrap().row.id, id);
        m.perform(Action::Back);
        m.perform(Action::Details(id));
        assert!(m.selection.is_none());
    }

    #[test]
    fn charts_do_not_drop_a_paused_list_or_bridge_long_gaps() {
        use std::time::Duration;
        let mut m = Manager::new(true, rgb(0x9586ff), 0.8);
        let start = Instant::now();
        let row = Row { name: "Terminal".into(), ..Default::default() };
        m.accept(Sample { listed: true, rows: vec![row], ..Default::default() }, start);
        m.perform(Action::Metric(2));
        for i in 1..=90 {
            m.accept(Sample::default(), start + Duration::from_secs(i));
        }
        assert_eq!(m.history.len(), 61);
        m.perform(Action::Pause);
        m.perform(Action::Tab(Tab::Processes));
        assert_eq!(m.rows[0].name, "Terminal");
        m.perform(Action::Pause);
        m.accept(Sample::default(), start + Duration::from_secs(110));
        assert_eq!(m.history.len(), 1);
    }
}
