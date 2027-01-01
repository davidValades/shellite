//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::{calc, quickadd, search};

/// Where a page of settings is.
enum At {
    /// One of ours.
    Own(Page),
    /// That of Windows.
    Windows(&'static str),
}
use At::{Own, Windows};
/// What people look for in the settings, in the order of the pages.
const PAGES: &[(&str, At, char)] = &[
    ("General", Own(Page::General), g::SETTINGS),
    ("Language", Own(Page::General), g::GLOBE),
    ("Appearance", Own(Page::Look), g::BRUSH),
    ("Bar", Own(Page::Bar), g::APPS),
    ("Taskbar", Own(Page::Bar), g::APPS),
    ("Home panel", Own(Page::Home), g::HOME),
    ("Start and search", Own(Page::Search), g::SEARCH),
    ("Notifications", Own(Page::Alerts), g::BELL),
    ("Shortcuts", Own(Page::Keys), g::KEYBOARD),
    ("AI limits", Own(Page::Ai), g::BOLT),
    ("Weather and accounts", Own(Page::Feeds), g::GLOBE),
    ("Privacy", Own(Page::Privacy), g::SHIELD),
    ("About Shellite", Own(Page::About), g::INFO),
    ("Display", Own(Page::Display), g::SCREEN),
    ("Resolution", Own(Page::Display), g::SCREEN),
    ("Refresh rate", Own(Page::Display), g::SCREEN),
    ("Orientation", Own(Page::Display), g::SCREEN),
    ("Size of text and apps", Own(Page::Display), g::SCREEN),
    ("Brightness", Own(Page::Display), g::SUN),
    ("HDR", Own(Page::Display), g::SCREEN),
    ("Colour profile", Own(Page::Display), g::SCREEN),
    ("Several screens", Own(Page::Display), g::SCREEN),
    ("Night light", Own(Page::Display), g::NIGHT),
    ("Sound", Own(Page::Sound), g::SPEAKER),
    ("Volume", Own(Page::Sound), g::SPEAKER),
    ("Microphone", Own(Page::Sound), g::MIC),
    ("Network and internet", Own(Page::Network), g::NETWORK),
    ("Wi-Fi", Own(Page::Network), g::WIFI[4]),
    ("Saved networks", Own(Page::Network), g::WIFI[4]),
    ("Bluetooth and devices", Own(Page::Bluetooth), g::BLUETOOTH),
    ("Mouse and keyboard", Own(Page::Input), g::MOUSE),
    ("Mouse", Own(Page::Input), g::MOUSE),
    ("Touchpad", Own(Page::Input), g::MOUSE),
    ("Keyboard", Own(Page::Input), g::KEYBOARD),
    ("Personalisation", Own(Page::Wallpaper), g::PICTURE),
    ("Wallpaper", Own(Page::Wallpaper), g::PICTURE),
    ("Colours", Own(Page::Wallpaper), g::BRUSH),
    ("Dark mode", Own(Page::Wallpaper), g::BRUSH),
    ("Transparency", Own(Page::Wallpaper), g::BRUSH),
    ("Lock screen", Own(Page::Wallpaper), g::LOCK),
    ("Snap windows", Own(Page::Snap), g::WINDOW),
    ("Accessibility", Own(Page::Access), g::ACCESS),
    ("Contrast theme", Own(Page::Access), g::ACCESS),
    ("Sticky keys", Own(Page::Access), g::ACCESS),
    ("Filter keys", Own(Page::Access), g::ACCESS),
    ("Toggle keys", Own(Page::Access), g::ACCESS),
    ("Mouse keys", Own(Page::Access), g::ACCESS),
    ("Animations of Windows", Own(Page::Access), g::ACCESS),
    ("Magnifier", Own(Page::Access), g::ACCESS),
    ("Narrator", Own(Page::Access), g::ACCESS),
    ("On-screen keyboard", Own(Page::Access), g::ACCESS),
    ("Installed apps", Own(Page::Apps), g::APPS),
    ("Windows Search and Widgets", Own(Page::Apps), g::SEARCH),
    ("At startup", Own(Page::Startup), g::BOLT),
    ("Startup apps", Own(Page::Startup), g::BOLT),
    ("Power and sleep", Own(Page::Power), g::POWER),
    ("Date and time", Own(Page::Time), g::CLOCK),
    ("Time zone", Own(Page::Time), g::CLOCK),
    ("About this PC", Own(Page::System), g::COMPUTER),
    ("Default apps", Windows("ms-settings:defaultapps"), g::APPS),
    ("Windows Update", Windows("ms-settings:windowsupdate"), g::RESTART),
    ("Storage", Windows("ms-settings:storagesense"), g::DISK),
    ("Language and region", Windows("ms-settings:regionlanguage"), g::GLOBE),
    ("Printers and scanners", Windows("ms-settings:printers"), g::FILE),
    ("Accounts", Windows("ms-settings:yourinfo"), g::PERSON),
    ("Privacy and security", Windows("ms-settings:privacy"), g::SHIELD),
    ("Windows Security", Windows("windowsdefender:"), g::SHIELD),
];
fn score(q: &str, name: &'static str) -> Option<i32> {
    let of = |t: &'static str| search::score(q, tr(t)).max(search::score(q, t));
    // Rank a match on the name above a match on what the switch saves.
    match name {
        "Windows Search and Widgets" => of(name).max(of("Memory").map(|s| s - 10)),
        _ => of(name),
    }
}
/// Where the settings have what somebody typed, the best first: a sign, its name, the page if it is ours, and the way there.
pub fn pages(q: &str) -> Vec<(char, &'static str, Option<Page>, Act)> {
    let mut v: Vec<_> = PAGES.iter().filter_map(|(name, at, glyph)| Some((score(q, name)?, (*glyph, tr(name), at)))).collect();
    v.sort_by_key(|x| -x.0);
    v.into_iter()
        .map(|(_, (glyph, name, at))| match at {
            Own(p) => (glyph, name, Some(*p), Act::Open(What::Settings(*p))),
            Windows(url) => (glyph, name, None, Act::Url((*url).into())),
        })
        .collect()
}

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = with_app(st, id).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Settings(Page::Apps)))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    h
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let mut v = vec![];
    if let Some(x) = calc::eval(q, smooth_platform::util::decimal_comma()) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if let Some(s) = quickadd::timer(q) {
        v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::i18n::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    for a in &st.apps {
        if let Some(s) = search::score(q, &a.name) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(app_hit(st, &a.id, s + known));
        }
    }
    let commands: [(&'static str, char, Act); 15] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Emojis and symbols", g::EMOJI, Act::Open(What::Emoji)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Task Manager", g::SPEED, Act::TaskManager),
        ("Safely remove", g::USB, Act::Open(What::Quick(Quick::Drives))),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() || name == "Safely remove" && st.drives.is_empty() {
            continue;
        }
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30));
        }
    }
    for (name, at, glyph) in PAGES {
        if let Some(s) = score(q, name) {
            let (sub, act) = match at {
                // A part of a page says which one it is on.
                Own(p) => (Some(crate::views::settings::page(*p).1).filter(|t| *t != tr(name)).unwrap_or(tr("Settings")), Act::Open(What::Settings(*p))),
                Windows(url) => (tr("Windows settings"), Act::Url((*url).into())),
            };
            v.push(hit(tr(name), sub, IconRef::Glyph(*glyph), tr("Settings"), act, s - 45));
        }
    }
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    let e = st.cfg.search.engine;
    v.push(hit(q, &tr("Search with {}").replace("{}", e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), 40));
    sort(&mut v);
    v
}
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !v.is_empty() {
        v.extend(previous.iter().filter(|h| matches!(h.icon, IconRef::File(_))).cloned());
        sort(&mut v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("таймер 10"), "Timer 10m");
        assert_eq!(first("таймер 1ч 30м"), "Timer 1h 30m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn pages_of_our_own_come_before_those_of_windows() {
        let st = state();
        let opens = |q: &str, p: Page| results(&st, q).iter().any(|h| matches!(&h.act, Act::Open(What::Settings(x)) if *x == p));
        for p in Page::ALL.into_iter().chain(Page::WINDOWS) {
            let name = crate::views::settings::page(p).1;
            assert!(opens(name, p), "{name}");
            assert!(pages(name).iter().any(|x| x.2 == Some(p)), "{name}");
        }
        for (q, p) in [
            ("Wi-Fi", Page::Network),
            ("Taskbar", Page::Bar),
            ("dark", Page::Wallpaper),
            ("lock screen", Page::Wallpaper),
            ("hdr", Page::Display),
            ("sticky", Page::Access),
            ("mouse", Page::Input),
            ("widgets", Page::Apps),
            ("memory", Page::Apps),
        ] {
            assert!(opens(q, p) && pages(q)[0].2 == Some(p), "{q}");
        }
        assert!(pages("search").iter().any(|x| x.1 == "Windows Search and Widgets" && x.2 == Some(Page::Apps)));
        assert!(pages("qqqq").is_empty());
        // The pages come in the order of the menu, and each word is in every language.
        let own: Vec<_> = PAGES.iter().filter_map(|x| if let Own(p) = x.1 { Some(p) } else { None }).collect();
        let mut order = own.clone();
        order.dedup();
        assert_eq!(order, Page::ALL.into_iter().chain(Page::WINDOWS).collect::<Vec<_>>());
        assert!(
            PAGES.iter().all(|x| ["HDR", "Wi-Fi"].contains(&x.0) || smooth_core::i18n::known(x.0)),
            "{:?}",
            PAGES.iter().filter(|x| !smooth_core::i18n::known(x.0)).map(|x| x.0).collect::<Vec<_>>()
        );
        // The rest still leads to Windows.
        assert!(results(&st, "Printers").iter().any(|h| matches!(&h.act, Act::Url(u) if u == "ms-settings:printers")));
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    #[ignore = "changes the language of the process, run alone"]
    fn windows_features_in_spanish() {
        let st = state();
        let previous = smooth_core::i18n::language_code();
        smooth_core::i18n::set_language("es");
        for q in ["búsqueda", "widgets", "memoria"] {
            let title = "Búsqueda y widgets de Windows";
            assert!(pages(q).iter().any(|x| x.1 == title && x.2 == Some(Page::Apps)), "{q}");
            assert!(results(&st, q).iter().any(|h| h.title == title && matches!(h.act, Act::Open(What::Settings(Page::Apps)))), "{q}");
        }
        smooth_core::i18n::set_language(previous);
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}
