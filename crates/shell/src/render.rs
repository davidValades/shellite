//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{Agents, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::release::{Note, Release, Version};
use smooth_core::removal::{Entry, Remove};
use smooth_core::stash::{Picture, Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::{Plan, Window};
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

thread_local! {
    /// How far down the list of a panel is looked at.
    static SCROLL: Cell<f32> = const { Cell::new(0.0) };
}

/// `what out.png [light] [en|pl|ru|…] [scale=1.5] [wall=picture.jpg] [accent=#rrggbb] [contrast=dark|light] [scroll=300] [effect=drop]`
/// With an accent the picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_language(args.iter().find(|a| smooth_core::i18n::find(a).is_some()).map_or("en", |a| a.as_str()));
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(smooth_core::i18n::tag());
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        let contrast = match val("contrast") {
            Some("light") => Some([0xfffaef, 0x3d3d3d, 0x903909, 0xfff5e3]),
            Some(_) => Some([0x202020, 0xffffff, 0x8ee3f0, 0x263b50]),
            None => None,
        };
        if let Some(c) = contrast {
            st.pal = Palette::contrast(c.map(rgb));
        }
        SCROLL.set(val("scroll").and_then(|s| s.parse().ok()).unwrap_or(0.0));
        if let Some(e) = val("effect") {
            st.cfg.look.window_effect = Config::parse(&format!("[look]\nwindow_effect = \"{e}\"")).look.window_effect;
        }
        st.cfg.look.window_frames = has("frames");
        let name = args.first().map_or("bar", |s| s.as_str());
        if matches!(name, "tasks" | "tasks-processes" | "tasks-performance" | "tasks-detail") {
            return crate::monitor::render(&gfx, name, args.get(1).map_or("tasks.png", String::as_str), scale, st.pal, has("compact"));
        }
        if name == "icon-motion" {
            return icon_motion(&gfx, args.get(1).map_or(".", String::as_str), scale, has("calm"));
        }
        if name == "performance-seq" {
            return performance_seq(&gfx, args.get(1).map_or(".", String::as_str), scale, !has("light"), val("accent").and_then(Color::parse), has("with-bar"));
        }
        if name == "close-motion" {
            // Transparent hover layers for a private desktop, where Windows has no pointer.
            let dir = std::path::Path::new(args.get(1).map_or(".", String::as_str));
            std::fs::create_dir_all(dir)?;
            let size = (32. * scale).ceil() as u32;
            for i in 0..5 {
                let bgra = gfx.offscreen(size, size, scale, |p| {
                    let r = rect(0., 0., 32., 32.);
                    glyph::paint_close_disc(p, r, false);
                    let cross = glyph::Glyph { ch: g::CLOSE, r, size: 15., color: Color::WHITE };
                    cross.preview(p, i as f32 / 4., has("calm"));
                })?;
                os::image::save_png(&dir.join(format!("close{i}.png")), &Pixels { w: size, h: size, bgra })?;
            }
            return Ok(());
        }
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && smooth_core::i18n::find(a).is_none() && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    let tint = smooth_core::color::accent(&p.rgba());
                    st.cover = Some((Arc::new(p.clone()), Bitmap::new(p.w, p.h, p.bgra), tint));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(list) = pick(&mut st, &gfx.shared, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // DWM cannot supply live windows offscreen. Use only the requested sample directory.
        if let Some(dir) = val("previews").filter(|_| name == "overview") {
            for (&h, file) in st.switch.iter().zip(["folders", "tasks-performance", "changes", "desktop-calendar"]) {
                let path = std::path::Path::new(dir).join(format!("{file}.png"));
                let p = os::image::load(&path.to_string_lossy(), 1200)?;
                st.icons.borrow_mut().insert(format!("demo:{h}"), Some(Bitmap::new(p.w, p.h, p.bgra)));
            }
        }
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            gfx.shared.cut();
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        // Release the settings logo before the graphics device and dispatcher.
        views::welcome::forget_mark();
        for s in gfx.shared.cut() {
            eprintln!("does not fit: {s}");
        }
        Ok(())
    }
}

/// Five instants of the actual icon and easing, at a scale suitable
/// for inspection without needing to capture the user's desktop.
fn icon_motion(gfx: &Gfx, dir: &str, scale: f32, calm: bool) -> Result<()> {
    use smooth_motion::{Motion, Style};
    let duration = Motion { style: if calm { Style::Calm } else { Style::Springy }, ..Motion::default() }.glyph(false);
    let themes = [demo(false, None, None), demo(true, None, None)];
    let (w, h) = ((400. * scale) as u32, (176. * scale) as u32);
    let _ = std::fs::create_dir_all(dir);
    for (name, ch) in [
        ("01-ajustes", g::SETTINGS),
        ("02-actualizar", g::REFRESH),
        ("03-campana", g::BELL),
        ("04-flecha", g::RIGHT),
        ("05-cerrar", g::CLOSE),
        ("06-papelera", g::DELETE),
        ("07-fijar", g::PIN),
        ("08-volumen", g::VOLUME[3]),
        ("09-mando", g::GAME),
        ("10-rayo", g::BOLT),
        ("11-unidad", g::DISK),
        ("12-repos", g::CODE),
        ("13-calculadora", g::CALC),
        ("14-termometro", '\u{E9CA}'),
    ] {
        let bgra = gfx.offscreen(w, h, scale, |p| {
            for (row, st) in themes.iter().enumerate() {
                let top = row as f32 * 88.;
                let c = st.pal;
                p.fill(rect(0., top, 400., 88.), 0., if c.dark { rgb(0x171526) } else { rgb(0xf3f2fb) });
                for i in 0..5 {
                    let t = i as f32 / 4.;
                    let r = rect(18. + i as f32 * 80., top + 10., 44., 44.);
                    p.fill(r, 14., c.accent.alpha(if c.dark { 0.22 } else { 0.12 }));
                    let glyph = glyph::Glyph { ch, r, size: 22., color: c.text };
                    glyph.preview(p, t, calm);
                    p.text(&format!("{} ms", (duration.as_secs_f32() * t * 1000.).round() as u32), rect(r.x - 12., top + 56., 68., 23.), Ui::style(11., 500, c.dim, smooth_compose::Align::Center));
                }
            }
        })?;
        os::image::save_png(&std::path::Path::new(dir).join(format!("{name}.png")), &Pixels { w, h, bgra })?;
    }
    Ok(())
}

/// Real frame-by-frame capture of the unified performance-island editor:
/// Enter Edit, drag GPU out and back, drag Memory out, then finish editing.
fn performance_seq(gfx: &Rc<Gfx>, dir: &str, scale: f32, dark: bool, accent: Option<Color>, with_bar: bool) -> Result<()> {
    let dir = std::path::Path::new(dir);
    std::fs::create_dir_all(dir)?;
    let mut st = demo(dark, None, accent);
    // Keep the sample indicators adjacent when filming the bar alongside the editor.
    if with_bar {
        st.cfg.bar.order = vec![Island::Cpu, Island::Memory, Island::Temperature, Island::Graphics, Island::Game];
    } else {
        st.cfg.bar.order.extend([Island::Graphics, Island::Game]);
    }
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920., h: 1080. };
    let what = What::Settings(Page::Bar);
    let (pw, ph) = views::size(&st, &gfx.shared, ctx, &what);
    let (w, h) = ((pw * scale).ceil() as u32, (ph * scale).ceil() as u32);
    let radius = views::radius(&what, ph);

    let ease = |t: f32| {
        let t = t.clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let mut frame_idx = 0usize;
    let mut meta_frames: Vec<serde_json::Value> = Vec::new();

    let mut snap = |st: &mut State, cx: f32, cy: f32, click: bool, save: bool| -> Result<Out> {
        st.sync_metric_preview();
        let mut out = Out::default();
        let bgra = gfx.offscreen(w, h, scale, |p| {
            p.inner(rect(0., 0., pw, ph), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::draw(&mut ui, &what);
                out = ui.out;
            });
            if let Some((a, bh)) = out.body {
                p.clip(a);
                p.inner(rect(a.x, a.y, a.w, bh), |p| {
                    let mut ui = Ui::new(p, st, ctx);
                    views::body(&mut ui, &what);
                    for s in ui.out.spots {
                        out.spots.push(Spot { r: s.r.offset(a.x, a.y), ..s });
                    }
                });
                p.unclip();
            }
        })?;
        if save {
            let fname = format!("f{frame_idx:03}.png");
            os::image::save_png(&dir.join(&fname), &Pixels { w, h, bgra })?;
            if with_bar {
                let (w, h, bgra) = paint(gfx, st, &[], scale)?;
                os::image::save_png(&dir.join(format!("bar{frame_idx:03}.png")), &Pixels { w, h, bgra })?;
            }
            meta_frames.push(serde_json::json!({
                "file": fname,
                "cx": cx * scale,
                "cy": cy * scale,
                "click": click,
            }));
            frame_idx += 1;
        }
        Ok(out)
    };

    // Helper to locate a spot center by predicate.
    let find_spot = |out: &Out, pred: &dyn Fn(&Spot) -> bool| -> (f32, f32) { out.spots.iter().find(|s| pred(s)).map_or((pw * 0.5, ph * 0.35), |s| (s.r.cx(), s.r.cy())) };

    // Probe initial layout to discover exact button coordinates without saving.
    let probe = snap(&mut st, pw * 0.5, ph * 0.5, false, false)?;
    let edit_btn = find_spot(&probe, &|s| matches!(s.act, Act::EditMetrics(_)));

    // 1) Calm read-only preview -> glide cursor to Edit button and click (18 frames)
    for i in 0..18 {
        let u = ease(i as f32 / 14.);
        let cx = lerp(pw * 0.52, edit_btn.0, u);
        let cy = lerp(ph * 0.55, edit_btn.1, u);
        snap(&mut st, cx, cy, i == 16, true)?;
    }

    // Enter unified Edit mode
    let edit_w = 612.;
    st.metric_edit = Some(MetricEdit::new(&st.cfg.bar, edit_w, false));
    let out_edit = snap(&mut st, edit_btn.0, edit_btn.1, false, true)?;
    let gpu_pos = find_spot(&out_edit, &|s| s.metric == Some(Island::Graphics));

    // 2) Glide cursor to GPU icon and click to select ONLY GPU (18 frames)
    for i in 1..18 {
        let u = ease(i as f32 / 13.);
        let cx = lerp(edit_btn.0, gpu_pos.0, u);
        let cy = lerp(edit_btn.1, gpu_pos.1, u);
        if i == 14 {
            st.metric_edit.as_mut().unwrap().selected = Some(Island::Graphics);
        }
        snap(&mut st, cx, cy, i == 14, true)?;
    }

    // Drag beyond the last indicator to create a standalone island.
    let away = (gpu_pos.0 + 92., gpu_pos.1);
    for i in 0..18 {
        let u = ease((i as f32 - 3.) / 14.);
        let dx = (away.0 - gpu_pos.0) * u;
        let dy = -9. * (std::f32::consts::PI * u).sin();
        if i >= 3 {
            st.metric_drag = Some(MetricDrag { source: Island::Graphics, dx, dy, over: None });
        }
        snap(&mut st, gpu_pos.0 + dx, gpu_pos.1 + dy, i == 3, true)?;
    }

    let drag = st.metric_drag.take().unwrap();
    let edit = st.metric_edit.as_mut().unwrap();
    let from_detach = edit.drag_positions(drag);
    edit.drop_at(drag, Some(drag), false);
    for i in 0..16 {
        let frac = (i as f32 / 13.).min(1.);
        if frac < 1. {
            let elapsed = Duration::from_secs_f32(frac * 0.26);
            st.metric_edit.as_mut().unwrap().motion = Some((Instant::now() - elapsed, DropMotion::Morph { from: from_detach.clone() }));
        } else {
            st.metric_edit.as_mut().unwrap().motion = None;
        }
        snap(&mut st, away.0, away.1, false, true)?;
    }

    // Find new detached GPU position and CPU/Memory midpoint for drag-to-merge
    let out_det = snap(&mut st, away.0, away.1, false, true)?;
    let gpu_det = find_spot(&out_det, &|s| s.metric == Some(Island::Graphics));
    let cpu_pos = find_spot(&out_det, &|s| s.metric == Some(Island::Cpu));
    let mem_pos = find_spot(&out_det, &|s| s.metric == Some(Island::Memory));
    let merge_x = (cpu_pos.0 + mem_pos.0) * 0.5 + 4.;
    let dx_merge = merge_x - gpu_det.0;

    // 5) Move cursor back onto detached GPU, drag it smoothly into [CPU | MEM | TEMP] to show real liquid bridge (42 frames)
    for i in 0..10 {
        let u = ease(i as f32 / 9.);
        snap(&mut st, lerp(away.0, gpu_det.0, u), lerp(away.1, gpu_det.1, u), i == 9, true)?;
    }
    for i in 0..24 {
        let u = ease(i as f32 / 22.);
        let dx = dx_merge * u;
        let dy = -6. * (std::f32::consts::PI * u).sin();
        st.metric_drag = Some(MetricDrag { source: Island::Graphics, dx, dy, over: None });
        snap(&mut st, gpu_det.0 + dx, gpu_det.1 + dy, false, true)?;
    }
    // Drop GPU into group and morph smoothly into settled capsule
    let last_drag = st.metric_drag.take().unwrap();
    let from_merge = st.metric_edit.as_ref().unwrap().drag_positions(last_drag);
    st.metric_edit.as_mut().unwrap().drop_at(last_drag, Some(last_drag), false);
    for i in 0..12 {
        let frac = (i as f32 / 10.).min(1.);
        if frac < 1. {
            st.metric_edit.as_mut().unwrap().motion = Some((Instant::now() - Duration::from_secs_f32(frac * 0.26), DropMotion::Morph { from: from_merge.clone() }));
        } else {
            st.metric_edit.as_mut().unwrap().motion = None;
        }
        snap(&mut st, merge_x, gpu_det.1, false, true)?;
    }

    // 6) Grab Memory and drag it smoothly out into the open gap past Temperature -> real liquid neck stretches & snaps! (44 frames)
    let out_m = snap(&mut st, merge_x, gpu_det.1, false, true)?;
    let mem_now = find_spot(&out_m, &|s| s.metric == Some(Island::Memory));
    let dx_split = 108.;
    for i in 0..10 {
        let u = ease(i as f32 / 9.);
        snap(&mut st, lerp(merge_x, mem_now.0, u), lerp(gpu_det.1, mem_now.1, u), i == 9, true)?;
    }
    for i in 0..24 {
        let u = ease(i as f32 / 22.);
        let dx = dx_split * u;
        let dy = -5. * (std::f32::consts::PI * u).sin();
        st.metric_drag = Some(MetricDrag { source: Island::Memory, dx, dy, over: None });
        snap(&mut st, mem_now.0 + dx, mem_now.1 + dy, false, true)?;
    }
    let last_split = st.metric_drag.take().unwrap();
    let from_split = st.metric_edit.as_ref().unwrap().drag_positions(last_split);
    st.metric_edit.as_mut().unwrap().drop_at(last_split, Some(last_split), false);
    for i in 0..12 {
        let frac = (i as f32 / 10.).min(1.);
        if frac < 1. {
            st.metric_edit.as_mut().unwrap().motion = Some((Instant::now() - Duration::from_secs_f32(frac * 0.26), DropMotion::Morph { from: from_split.clone() }));
        } else {
            st.metric_edit.as_mut().unwrap().motion = None;
        }
        snap(&mut st, mem_now.0 + dx_split, mem_now.1, false, true)?;
    }

    // 7) Glide to Finish editing (Listo) and commit cleanly to the calm read-only bar preview (20 frames)
    let out_done = snap(&mut st, mem_now.0 + dx_split, mem_now.1, false, true)?;
    let done_btn = find_spot(&out_done, &|s| matches!(s.act, Act::FinishMetrics(true)));
    for i in 0..12 {
        let u = ease(i as f32 / 10.);
        snap(&mut st, lerp(mem_now.0 + dx_split, done_btn.0, u), lerp(mem_now.1, done_btn.1, u), i == 11, true)?;
    }
    if let Some(edit) = st.metric_edit.take() {
        edit.commit(&mut st.cfg.bar);
    }
    for _ in 0..10 {
        snap(&mut st, done_btn.0, done_btn.1, false, true)?;
    }

    let doc = serde_json::json!({
        "width": w,
        "height": h,
        "radius": radius * scale,
        "frames": meta_frames,
    });
    std::fs::write(dir.join("seq.json"), doc.to_string())?;
    views::welcome::forget_mark();
    Ok(())
}

fn pick(st: &mut State, fonts: &smooth_compose::painter::Shared, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().chain(Page::WINDOWS).find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        "performance-bar" => {
            st.game_title = Some("Silksong".into());
            st.cfg.bar.order.extend([Island::Graphics, Island::GpuTemperature]);
            st.temperatures.clear();
            st.gpu_temperatures = (0..60).map(|i| 0.68 + 0.03 * (i as f32 * 0.4).cos()).collect();
            What::Island(Island::Cpu)
        }
        "home" => What::Home,
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes" => {
            st.tab = Tab::Notes;
            What::Home
        }
        "notes-reply" => {
            (st.tab, st.reply) = (Tab::Notes, Some(1));
            What::Home
        }
        "start" => What::Start,
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            What::Start
        }
        "code" => What::Code,
        "update" | "updating" | "updated" | "stuck" => {
            st.update = new_version(name != "updated");
            match name {
                "updating" => st.update.stage = Stage::Fetching(0.46),
                "stuck" => st.update.stage = Stage::Failed(tr("What arrived is not what was published").into()),
                _ => {}
            }
            What::Update
        }
        "clips" | "clips-pictures" | "clips-search" | "clips-empty" | "shot" | "pill-shot" => {
            copy(st);
            if name.ends_with("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            match name {
                "shot" => What::Shot,
                "pill-shot" => {
                    (st.track, st.code) = (None, None);
                    What::Island(Island::Pill)
                }
                _ => What::Clips,
            }
        }
        "emoji" | "emoji-search" | "emoji-kaomoji" | "emoji-signs" | "emoji-empty" => {
            use smooth_core::emoji::{Book, Grid, Memory, Shelf};
            let query = match name {
                "emoji-search" => "heart",
                "emoji-empty" => "qwertz",
                _ => "",
            };
            let recent = ["👍", "😂", "❤️", "🎉", "€", "→", "¯\\_(ツ)_/¯"].map(String::from).to_vec();
            let shelf = match name {
                "emoji-kaomoji" => Shelf::Kaomoji,
                "emoji-signs" => Shelf::Signs,
                _ => Shelf::Emoji,
            };
            let book = Book::open(smooth_core::i18n::language_code(), |s| fonts.has_emoji(s));
            let mut e = Emoji { book, memory: Memory { recent, tone: 3 }, shelf, grid: Grid::default(), lines: vec![], high: 0.0, at: 0, to: 0 };
            e.look(query);
            st.emoji = Some(Box::new(e));
            st.drafts.insert(Field::Emoji, TextBox::new(query));
            st.field = Some(Field::Emoji);
            What::Emoji
        }
        "memory" | "basics" | "basics-result" => {
            let result = name == "basics-result";
            if name != "memory" {
                let rows = ["VLC", "Notepad", "Firefox", "Steam", "WezTerm-GUI", "Admin"]
                    .into_iter()
                    .zip(&st.top)
                    .enumerate()
                    .filter(|(i, _)| !result || *i == 1)
                    .map(|(i, (app, t))| smooth_core::basics::Program {
                        name: app.into(),
                        icon: t.exe.clone(),
                        exe: format!("{}.exe", app.to_lowercase()),
                        windows: vec![],
                        checked: i < 2,
                        elevated: i == 5,
                        game: false,
                        elsewhere: false,
                    })
                    .collect();
                let memory = st.top.iter().map(|p| Some(p.memory)).collect();
                st.basics = Some(Basics { rows, memory, targets: None, before: result.then_some(4_400_000_000), after: result.then_some(st.stats.mem_total - st.stats.mem_used) });
            }
            What::Widget(Island::Memory)
        }
        "pawnio-install" | "pawnio-ready" | "pawnio-service" => {
            st.service_installed = name == "pawnio-service";
            st.pawn_installed = name == "pawnio-ready";
            What::Settings(Page::Bar)
        }
        "performance-edit" | "performance-selected" | "performance-drag" => {
            st.cfg.bar.order.extend([Island::Graphics, Island::Game]);
            let mut edit = MetricEdit::new(&st.cfg.bar, 612., false);
            if name == "performance-selected" {
                edit.selected = Some(Island::Graphics);
            }
            st.metric_edit = Some(edit);
            st.metric_drag = (name == "performance-drag").then_some(MetricDrag { source: Island::Cpu, dx: 96., dy: -4., over: None });
            What::Settings(Page::Bar)
        }
        "performance-merge" | "performance-separated" => {
            st.cfg.bar.order.extend([Island::Graphics, Island::GpuTemperature, Island::Game]);
            st.gpu_temperatures.push_back(0.65);
            st.cfg.bar.groups.clear();
            let edit = MetricEdit::new(&st.cfg.bar, 612., false);
            st.metric_edit = Some(edit);
            st.metric_drag = (name == "performance-merge").then_some(MetricDrag { source: Island::Cpu, dx: 26., dy: -2., over: None });
            What::Settings(Page::Bar)
        }
        "performance-single" => {
            st.cfg.bar.groups.clear();
            What::Performance(Island::Graphics)
        }
        "performance" | "gamepad" => {
            st.cfg.bar.order.extend([Island::Graphics, Island::GpuTemperature, Island::Game]);
            st.gpu_temperatures = (0..60).map(|i| 0.68 + 0.03 * (i as f32 * 0.4).cos()).collect();
            st.game_title = Some("Hollow Knight: Silksong".into());
            st.mode = Some(os::power::Mode::Performance);
            st.cfg.games.boost = true;
            if name == "gamepad" {
                What::Widget(Island::Game)
            } else {
                What::Performance(Island::Cpu)
            }
        }
        "about" => {
            st.update = new_version(true);
            What::Settings(Page::About)
        }
        "newer" => {
            st.update = new_version(true);
            What::Home
        }
        "switcher" => What::Switcher,
        "overview" | "overview-empty" => {
            let current = if name == "overview" { 0 } else { 2 };
            let app = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
            let files = st.apps[0].id.clone();
            let groups = vec![vec![files.clone(), app.clone(), files.clone()], vec![st.apps[4].id.clone()], vec![]];
            st.switch.clear();
            let samples = [(files, tr("Pictures")), (app.clone(), tr("Task Manager")), (st.apps[0].id.clone(), "Shellite"), (app, tr("Calendar"))];
            for (win, (icon, title)) in st.wins.iter_mut().zip(samples) {
                win.title = title.into();
                st.owner.insert(win.hwnd, icon);
                if current == 0 {
                    st.switch.push(win.hwnd);
                }
            }
            let mut view = Overview { current, groups, ..Default::default() };
            if name == "overview" {
                st.switch.push(-1);
                view.away.insert(-1, AwayWindow { desktop: 1, pid: 1, title: "Notes".into(), app: st.apps[4].id.clone() });
            }
            st.overview = Some(view);
            st.selected = 0;
            What::Switcher
        }
        "windows" => What::Windows("Notes".into()),
        // What programs put on their buttons: every kind of progress and a picture; and buttons in the previews.
        "marks" | "marks-windows" => {
            use smooth_core::badges::{Button, Phase, Progress};
            let picture = |color: [u8; 4], inside: fn(i32, i32) -> bool| Bitmap::new(32, 32, (0..1024).flat_map(|i| if inside(i % 32 - 16, i / 32 - 16) { color } else { [0; 4] }).collect());
            let red = picture([60, 60, 230, 255], |x, y| x * x + y * y < 240);
            let play = picture([240; 4], |x, y| x > -9 && x + 2 * y.abs() < 12);
            let bars = picture([240; 4], |x, y| y.abs() < 11 && (3..9).contains(&x.abs()));
            let kinds = [(Phase::Normal, 60), (Phase::Paused, 70), (Phase::Error, 40), (Phase::Busy, 0)];
            let open: Vec<isize> = st.tasks.iter().filter_map(|t| t.windows.first().copied()).collect();
            for (i, h) in open.into_iter().enumerate() {
                let (phase, percent) = kinds[i % kinds.len()];
                let badge = (i % 2 == 0).then(|| red.clone());
                st.marks.insert(h, crate::marks::Mark { progress: Some(Progress { phase, percent }), badge, ..Default::default() });
            }
            if name == "marks" {
                return Some(vec![]);
            }
            st.marks.entry(61).or_default().buttons = vec![Button::new(1, "Play", Some(play.clone()), 0), Button::new(2, "Pause", Some(bars), 0), Button::new(3, "Next", Some(play), 1)];
            What::Windows("Notes".into())
        }
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "quick" => What::Quick(Quick::Main),
        "tray-quick" | "tray-pins" | "tray-bar" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id, None) else { continue };
                let i = st.tray.len();
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| !matches!(i, Island::Wallpaper | Island::Github | Island::Ai));
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" | "wifi-refreshing" => {
            st.net.scanning = name == "wifi-refreshing";
            What::Quick(Quick::Wifi)
        }
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "mixer" | "mixer-empty" => {
            st.mixer = true;
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "drives" | "quick-drives" => {
            let drive = |id: &str, name: &str, letters: &str| smooth_core::usb::Drive { id: id.into(), name: name.into(), letters: letters.chars().collect() };
            st.drives = vec![drive("a", "Kingston DataTraveler 3.0", "E"), drive("b", "Samsung Portable SSD T7", "FG")];
            st.removing.insert("b".into());
            What::Quick(if name == "drives" { Quick::Drives } else { Quick::Main })
        }
        "weather" => What::Weather,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-jump" => {
            use smooth_core::jumps::{Group, Title};
            let group = |title, names: &[&str]| Group {
                title,
                items: names.iter().map(|n| Arc::new(os::jumps::Jump { title: n.to_string(), path: n.to_string(), folder: !n.contains('.'), ..Default::default() })).collect(),
            };
            st.jumps.pins = Some(String::new());
            st.jumps.groups =
                vec![group(Title::Pinned, &["Ideas.txt"]), group(Title::Recent, &["Letter to the landlord, second version.txt", "Shopping.txt", "Holidays"]), group(Title::Tasks, &["New note"])];
            let items = st.jumps.groups.iter().flat_map(|g| &g.items);
            st.jump_icons = items.filter_map(|j| Some((j.key(), os::jumps::icon(j, "", 64)?))).map(|(k, p)| (k, Bitmap::new(p.w, p.h, p.bgra))).collect();
            What::Menu(Menu::App("Notes".into()))
        }
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-language" => What::Menu(Menu::Language),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "toast" => {
            let soon = Instant::now() + Duration::from_secs(60);
            st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender });
            What::Toast
        }
        "toast-network" => {
            let (title, body) = crate::app::network_words(&os::net::Joined { name: "Harbour Guest".into(), public: true });
            let note =
                os::notify::Note { app: smooth_core::APP.into(), title, body: body.into(), aumid: String::new(), face: None, link: None, answer: Default::default(), ..st.notes.first()?.clone() };
            st.toast = Some(Toast { note, until: Instant::now() + Duration::from_secs(60), to: To::Network });
            What::Toast
        }
        "tip" => What::Tip("Visual Studio Code".into()),
        "menu-confirm" => What::Menu(Menu::Confirm(crate::control::Ask::Forget("Attic 5G".into()))),
        "menu-filter" => What::Menu(Menu::Confirm(crate::control::Ask::Access(smooth_platform::access::Change::Aid(smooth_platform::access::Aid::Filter, true)))),
        "menu-lock" => What::Menu(Menu::Confirm(crate::control::Ask::Lock { path: None, confirmed: false })),
        "menu-pick" => What::Menu(Menu::Pick([("1920 × 1200", true), ("1280 × 720", false)].map(|(name, on)| (name.into(), on, crate::control::Ask::Search)).into())),
        "settings-features" => {
            use os::search_policy::{Choice, Value};
            (st.desktop, st.features) = (true, Choice { search: Value::Absent, widgets: Value::Absent });
            What::Settings(Page::Apps)
        }
        "settings-trial" => {
            st.trial = Some(crate::control::Trial::demo());
            What::Settings(Page::Display)
        }
        "settings-display-drag" => {
            let all = st.control.screens.as_ref().map_or(vec![], |s| s.all.clone());
            st.control.moving = crate::control::Moving::new(&all, "2", 72.0, (0.0, 0.0)).map(|mut m| {
                m.to(&all, -170.0, 5.0);
                m
            });
            What::Settings(Page::Display)
        }
        "settings-ai-drag" => {
            st.account_move = Some(AccountMove { id: "claude".into(), target: Some("codex".into()), drag: Some(AccountDrag { grip: 28.0, top: 492.0 }) });
            What::Settings(Page::Ai)
        }
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("pill", mode)) => {
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" => {
                        st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender });
                        return Some(vec![What::Toast]);
                    }
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "volume" => st.volume_until = Some(soon),
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("#2f7cf6".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, sh, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::draw(&mut ui, &what);
                        out = ui.out;
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        p.inner(rect(a.x, a.y, a.w, h), |p| views::body(&mut Ui::new(p, &st, ctx), &what));
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&what, r.h), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn new_version(newer: bool) -> Update {
    let own = Version::own();
    let item = |t: &str| Note::Item(t.into());
    let notes = vec![
        Note::Head("New".into()),
        item("Shellite updates itself: the pill tells when there is a new version, one click brings it."),
        item("Windows can be moved to another screen by dragging their preview."),
        Note::Head("Better".into()),
        item("Alt+Tab lays windows out wider than tall."),
        item("Notifications show the picture of whoever wrote."),
    ];
    let version = if newer { Version(own.0, own.1 + 1, 0) } else { own };
    let release = Release { version, notes, url: String::new(), api: String::new(), size: 1, sum: String::new(), page: String::new() };
    Update { release: Some(release), stage: Stage::Rest, looked: Some(Date::new(2026, 5, 14).at(16 * 60)) }
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    for i in (1..=14).rev() {
        let g = i as f32 * 1.6;
        p.fill(rect(r.x - g, r.y - g + 5.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.007 }));
    }
    p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
    p.stroke(r, radius, 1.0, st.pal.rim);
}
fn notch_glass(p: &mut Painter, st: &State, r: Rect, radius: f32, ear: f32) {
    for i in (1..=14).rev() {
        let g = i as f32 * 1.6;
        let a = Color::BLACK.alpha(if st.pal.dark { 0.018 } else { 0.007 });
        p.notch_fill(rect(r.x - g, r.y, r.w + 2.0 * g, r.h + g + 4.0), radius + g, ear, &[(0.0, a), (1.0, a)]);
    }
    p.notch_fill(r, radius, ear, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)]);
    p.notch_rim(r, radius, ear, 1.0, st.pal.rim);
}

/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        out = ui.out;
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        for s in &out.sprites {
            draw_sprite(p, &st.pal, &s.draw, s.r);
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (h, r) in &out.thumbs {
            if let Some(Some(image)) = st.icons.borrow().get(&format!("demo:{h}")) {
                let k = (r.w / image.w as f32).min(r.h / image.h as f32);
                p.image(image, r.center(image.w as f32 * k, image.h as f32 * k), 9.0, 1.0);
            } else {
                p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
            }
        }
        if let Some((r, h)) = out.body {
            p.clip(r);
            p.inner(rect(r.x, r.y - SCROLL.get().min((h - r.h).max(0.0)), r.w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
            });
            if let Some((i, top)) = views::settings::dragged_account(st) {
                let card = views::settings::preview_rect(r, top).offset(r.x, r.y);
                p.inner(card, |p| views::settings::account_preview(&mut Ui::new(p, st, ctx), i));
            }
            p.unclip();
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    let (w, h) = match list.first() {
        None => (1920.0, 130.0),
        Some(What::Toast) => {
            let s = views::size(st, sh, ctx, &What::Toast);
            (s.0 + 140.0, s.1 + 56.0)
        }
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            (s.0 + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list.first() {
            None => {
                let all = layout::islands(st, sh, &mut ctx, None);
                for (i, r) in all {
                    let r = r.offset(0.0, h - ctx.h);
                    let what = What::Island(i);
                    glass(p, st, r, views::radius(&what, r.h));
                    view(p, st, ctx, &what, r);
                }
            }
            Some(x @ What::Toast) => {
                let r = rect(70.0, 0.0, w - 140.0, h - 56.0);
                notch_glass(p, st, r, views::radius(x, r.h), views::bar::TOAST_EAR);
                view(p, st, ctx, x, r);
            }
            Some(x) => {
                let r = rect(40.0, 40.0, w - 80.0, h - 80.0);
                glass(p, st, r, views::radius(x, r.h));
                view(p, st, ctx, x, r);
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order =
        vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Ai, Island::Disk, Island::ShowDesktop, Island::Temperature];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, language: "en", accent: None });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.pal = Palette::new(dark, st.accent, st.cfg.look.tint);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    let tint = smooth_core::color::accent(&cover.rgba());
    st.cover = Some((cover.clone(), Bitmap::new(96, 96, cover.bgra.clone()), tint));
    st.track = Some(os::media::Track {
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
        sources: 2,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), headphones: h };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        sessions: vec![ses(r"C:\Windows\explorer.exe", 0.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
        inputs: vec![dev("c", "Headset microphone", true), dev("d", "Camera", false)],
        input: "c".into(),
        input_volume: 0.85,
        input_muted: false,
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, connected, battery| os::net::Bluetooth { name: n.into(), connected, battery, sound: connected, ids: vec![n.into()], container: Some(Default::default()) };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        scanning: false,
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        joined: None,
        devices: vec![bt("Headphones", true, Some(80)), bt("Keyboard", false, None)],
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    st.memory = (0..60).map(|i| 0.58 + 0.02 * (i as f32 * 0.4).sin()).collect();
    st.temperatures = (0..60).map(|i| 0.62 + 0.07 * (i as f32 * 0.21).sin()).collect();
    st.graphics = (0..60).map(|i| 0.8 + 0.1 * (i as f32 * 0.4).cos()).collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
        answer: Default::default(),
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.notes[0].answer = smooth_core::toast::answer(
        r#"<toast><actions><input id="r" type="text" placeHolderContent="Write to Olek"/><action content="Send" arguments="r" hint-inputId="r"/><action content="Mark as read" arguments="m"/></actions></toast>"#,
    );
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    let win = |label: &str, used, left, length| Window { label: label.into(), used, resets_at: utc + left, length };
    let plan = |id: &str, name: &str, maker: &str, windows, ago| Plan { id: id.into(), name: name.into(), maker: maker.into(), windows, seen: utc - ago, spare: 0 };
    st.accounts = vec![
        plan("claude", "Claude", "Claude", vec![win("", 58.0, 7200, 18000), win("", 34.0, 4 * 86400, 7 * 86400)], 0),
        plan("codex", "Codex", "Codex", vec![win("", 81.0, 9000, 18000), win("", 61.0, 2 * 86400, 7 * 86400)], 4000),
    ];
    st.found = crate::jobs::Found { t3: Some(2), claude: true, ..Default::default() };
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.wallpapers = os::wallpaper::choices(12);
    st.towns = vec![];
    st.control = crate::control::demo();
    st.trial = None;
    st
}
