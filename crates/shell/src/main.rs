#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod alone;
mod app;
mod arrange;
mod clips;
mod companion;
mod control;
mod drop;
mod effects;
mod emoji;
mod entry;
mod features;
mod frames;
mod guard;
mod icons;
mod input;
mod install;
mod jobs;
mod landing;
mod lasso;
mod layout;
mod marks;
mod monitor;
mod overlay;
mod pick;
use smooth_platform::recovery;
mod render;
mod search;
mod sheet;
mod state;
mod surface;
mod take;
mod telemetry;
mod ui;
mod uia;
mod update;
mod usb;
mod views;
mod win;

use smooth_platform::{desktop, taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "shellite [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --tasks       open the standalone Shellite Task Manager
  --desktop-demo [light] [es]   isolated desktop window with offline sample accounts
  --desktop-snapshot    copy current Explorer icon positions to Shellite
  --desktop-demo render <view> <out.png> [light] [es]   icons, mail, message, github, reviews, calendar, event
  --quit        end the running copy
  --restore     bring the Windows taskbar back and recover docking left off by Shellite
  --install [--desktop]   copy to your programs, with a shortcut; also take the place of Explorer, now and when signing in
  --uninstall   remove that copy
  --shell       be the desktop yourself, where Explorer is not running (an experiment)
  --desktop on|off   sign in to that instead of Explorer; Shift while signing in brings Explorer
  --desktop explorer-once|cancel-once   use Explorer at the next sign-in only, or cancel that request
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

/// What has something to say to whoever typed it, and then ends. Never `--shell`: Windows ends every program of a console
/// whose window is closed, and that one has to outlive the terminal it was installed from.
fn speaks(option: &str) -> bool {
    matches!(option, "--render" | "--desktop" | "--install" | "--help" | "-h" | "/?" | "--version")
}
/// A program without a console can still write to the one it was started from.
fn use_console() {
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

#[cfg(temperature_package)]
const READER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/reader.z"));
#[cfg(not(temperature_package))]
const READER: &[u8] = &[];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--install-temperature" | "--remove-temperature") {
        let result = if first == "--install-temperature" {
            // Validate the packaged reader before touching the service directory.
            smooth_core::pack::inflate(READER).ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidData)).and_then(|bytes| smooth_platform::thermal_setup::install(&bytes))
        } else {
            smooth_platform::thermal_setup::remove()
        };
        std::process::exit(result.err().map_or(0, |e| e.raw_os_error().unwrap_or(1)))
    }
    if let Some(ask) = smooth_platform::search_policy::asked(first) {
        let result = smooth_platform::search_policy::set(ask);
        std::process::exit(result.err().map_or(0, |e| e.raw_os_error().unwrap_or(1)))
    }
    if first == "--probe-temperature" {
        use_console();
        println!("reader packaged={} installed={}", !READER.is_empty(), smooth_platform::thermal_service::installed());
        println!("PawnIO installed={} supported={}", smooth_platform::pawnio::installed(), smooth_platform::pawnio::supported());
        if arg(1) == "--read" {
            if let Some(t) = smooth_platform::thermal_service::sample() {
                println!("CPU {t:.1} °C");
                return;
            }
            match smooth_platform::pawnio::Client::start().and_then(|c| c.sample()) {
                Ok(t) => println!("CPU {t:.1} °C"),
                Err(e) => {
                    eprintln!("PawnIO: {e}");
                    std::process::exit(1);
                }
            }
        }
        return;
    }
    if first == "--cpu-temperature" {
        if let (Ok(pid), Ok(key)) = (arg(1).parse(), arg(2).parse()) {
            let _ = smooth_platform::pawnio::serve(pid, key);
        }
        return;
    }
    if speaks(first) {
        use_console();
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_language(util::system_look().language);
    match first {
        "" | "--try" => run(first == "--try"),
        "--tasks" => end(monitor::run()),
        "--desktop-demo" => end(smooth_platform::desk_widgets::demo(&args[1..])),
        "--desktop-snapshot" => end(smooth_platform::desk_icons::snapshot()),
        "--shell" => std::process::exit(alone::watch(alone::Start::Resume)),
        entry::SIGN_IN => std::process::exit(alone::watch(alone::Start::sign_in())),
        "--test-sign-in" if smooth_platform::desktop::testing() && std::env::var_os("SMOOTH_HOME").is_some() => std::process::exit(alone::watch(alone::Start::SignIn)),
        "--desktop" => {
            let result = match arg(1) {
                "on" => entry::enable(&std::env::current_exe().unwrap_or_default()).map(|()| entry::turn_off_replaced_and_print()),
                "off" => entry::choose_explorer().map(|policies| {
                    // Explorer is back whatever came of these.
                    let now = smooth_platform::search_policy::current();
                    if let Some((title, body)) = features::outcome(false, now, now, policies) {
                        eprintln!("{title} {body}");
                    }
                }),
                "explorer-once" => entry::explorer_once(true),
                "cancel-once" => entry::explorer_once(false),
                _ => Ok(()),
            };
            if let Err(e) = result {
                eprintln!("{e}");
                std::process::exit(1);
            }
            let enabled = entry::enabled();
            if enabled && entry::explorer_pending() {
                println!("next sign-in: Explorer; subsequent sign-ins: Shellite");
                return;
            }
            println!("signing in starts {}", if enabled { smooth_core::APP } else { "Explorer" });
        }
        alone::SHELL => alone::shell(),
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => {
            guard::restore("manual", None);
            smooth_platform::arranging::recover("snapping-manual");
        }
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                if !guard::ended(pid, Duration::from_secs(10)) {
                    alone::request_rescue(pid);
                }
            }
        }
        "--install" => end(install::install(if arg(1) == install::DESKTOP { install::Then::Desktop } else { install::Then::Bar })),
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", smooth_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool) {
    let since = Instant::now();
    while !guard::alone() {
        // The other copy may be about to end. Then this one takes its place.
        match win::call(win::Call::Show) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    // Only the instance that owns the data folder may undo a previous hide.
    if !trial {
        smooth_platform::desktops::recover();
        smooth_platform::still::recover("effects-start");
        smooth_platform::frames::recover("frames-start");
        smooth_platform::arranging::recover("snapping-start");
        smooth_platform::displays::returned();
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("SMOOTH_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, hands_off: var("SMOOTH_TEST").is_some(), screens };
    if !trial && var("SMOOTH_HOME").is_none() {
        win::quit_smooth();
    }
    if !trial && !desktop::alone() {
        // A copy that did not end properly may have left the taskbar hidden.
        taskbar::give_back(PATIENCE);
        guard::start();
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = format!("{} {}\n{p}\n{}\n", smooth_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
        if cfg!(panic = "abort") {
            taskbar::give_back(PATIENCE);
            std::process::exit(guard::PANIC as i32);
        }
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            taskbar::give_back(PATIENCE);
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => {
            taskbar::give_back(PATIENCE);
            std::process::exit(guard::PANIC as i32);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn who_stays_does_not_belong_to_a_terminal() {
        for stays in ["", "--shell", super::alone::SHELL, super::entry::SIGN_IN, "--guard", "--watch", "--handover"] {
            assert!(!super::speaks(stays), "{stays}");
        }
        assert!(super::speaks("--install") && super::speaks("--help"));
    }
}
