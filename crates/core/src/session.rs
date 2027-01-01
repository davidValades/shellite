//! What has to be decided when Smooth is the shell itself and Explorer is not running.
use crate::Rect;
use std::collections::{BTreeMap, HashMap};

/// What the one who watches does once the shell has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Again,
    /// Better the desktop of Windows than none.
    Explorer,
}

const PATIENCE: usize = 3;
const WINDOW_MS: u64 = 60_000;

/// Remembers how often the shell has failed lately.
#[derive(Default)]
pub struct Rescue {
    failures: Vec<u64>,
}
impl Rescue {
    /// The shell ended at `now` (milliseconds of any clock). Ended on purpose means that somebody wants Windows back.
    pub fn ended(&mut self, code: u32, now: u64) -> Next {
        if code == 0 {
            return Next::Explorer;
        }
        self.failures.retain(|t| now.saturating_sub(*t) < WINDOW_MS);
        self.failures.push(now);
        if self.failures.len() >= PATIENCE {
            Next::Explorer
        } else {
            Next::Again
        }
    }
}

/// Whether the `Shell` value of the user names this program, wherever it is.
pub fn is_ours(value: &str) -> bool {
    let (program, args) = split(value);
    args == "--sign-in" && program.rsplit(['\\', '/']).next().is_some_and(|f| f.eq_ignore_ascii_case("shellite.exe"))
}
/// Signing in failed that often in a row. After the second time it is over.
pub fn trusted(failed: u32) -> bool {
    failed < 2
}
/// Sets up the task that looks after signing in. It ends by itself when either desktop is there.
pub fn check_task(name: &str, command: &str) -> String {
    // A stale task must never remove a replacement shell.
    let look = rescue_script(command);
    // Encoded, so that no quotation mark can get lost on the way.
    let bytes: Vec<u8> = look.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let code = base64(&bytes);
    // Hidden by PowerShell itself, its window is seen first. With Windows Terminal as the default it even stays.
    format!(
        "$ErrorActionPreference = 'Stop'; $me = [Security.Principal.WindowsIdentity]::GetCurrent().Name; \
         $a = New-ScheduledTaskAction -Execute \"$env:SystemRoot\\System32\\conhost.exe\" -Argument ('--headless \"' + $env:SystemRoot + '\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoProfile -NonInteractive -EncodedCommand {code}'); \
         $t = New-ScheduledTaskTrigger -AtLogOn -User $me; \
         $p = New-ScheduledTaskPrincipal -UserId $me -LogonType Interactive -RunLevel Limited; \
         $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 5); \
         Register-ScheduledTask '{name}' -Action $a -Trigger $t -Principal $p -Settings $s -Force | Out-Null"
    )
}

fn rescue_script(command: &str) -> String {
    r#"Start-Sleep 30
$key = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon'
$s = (Get-Process -Id $PID).SessionId
$filter = 'SessionId=' + $s + ' AND (Name=''explorer.exe'' OR Name=''shellite.exe'')'
$apps = Get-CimInstance Win32_Process -Filter $filter
if ($apps | Where-Object { $_.Name -eq 'shellite.exe' -and $_.CommandLine -match '(?:^|\s)--shell-run(?:\s|$)' }) { return }
$explorer = $apps | Where-Object Name -eq 'explorer.exe'
if ($explorer) {
    # A folder window alone does not provide a desktop.
    Add-Type -Name Desktop -Namespace Shellite -MemberDefinition '
        [System.Runtime.InteropServices.DllImport("user32.dll")] public static extern System.IntPtr GetShellWindow();
        [System.Runtime.InteropServices.DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint pid);' -ErrorAction Stop
    [uint32]$owner = 0
    [void][Shellite.Desktop]::GetWindowThreadProcessId([Shellite.Desktop]::GetShellWindow(), [ref]$owner)
    if ($explorer.ProcessId -contains $owner) { return }
}
$shell = Get-ItemPropertyValue $key Shell -ErrorAction SilentlyContinue
if ($shell -eq 'COMMAND') {
    Remove-ItemProperty $key Shell -ErrorAction SilentlyContinue
    try { Start-Process explorer.exe -ErrorAction Stop; $action = 'explorer-requested' }
    catch { $action = 'explorer-launch-failed' }
    try {
        $dir = [IO.Directory]::CreateDirectory((Join-Path $env:LOCALAPPDATA 'Shellite'))
        $log = Join-Path $dir.FullName 'recovery.log'
        $line = "$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds()) desktop-absent $action -`n"
        if ([IO.File]::Exists($log) -and [IO.FileInfo]::new($log).Length + $line.Length -gt 65536) {
            Move-Item -LiteralPath $log -Destination (Join-Path $dir.FullName 'recovery.previous.log') -Force -ErrorAction Stop
        }
        [IO.File]::AppendAllText($log, $line)
    } catch {}
    $exe = $shell.Split([char]34)[1]
    $old = [IO.Path]::ChangeExtension($exe, 'old.exe')
    $new = [IO.Path]::ChangeExtension($exe, 'new.exe')
    if (![IO.File]::Exists($exe) -and [IO.File]::Exists($old) -and [IO.File]::Exists($new)) {
        [IO.File]::Move($old, $exe)
    }
}"#
    .replace("COMMAND", &command.replace('\'', "''"))
}
fn base64(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(move |i| if i <= c.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
        })
        .collect()
}

/// A custom Winlogon Shell and a running ShellAppRuntime do not establish that
/// Windows Shell Launcher processed the Run keys. Check the actual parent.
pub fn shell_launcher(parent: &str, system: &str) -> bool {
    let Some((dir, exe)) = parent.rsplit_once('\\') else { return false };
    !system.is_empty() && dir.eq_ignore_ascii_case(system) && (exe.eq_ignore_ascii_case("eshell.exe") || exe.eq_ignore_ascii_case("CustomShellHost.exe"))
}

/// What Task Manager keeps about a startup entry. Without anything there it is on.
pub fn approved(bytes: Option<&[u8]>) -> bool {
    bytes.is_none_or(|b| b.first().is_some_and(|flag| flag & 1 == 0))
}

/// Only leading markers affect a RunOnce entry, in either order.
pub fn run_once_deferred(name: &str, safe_mode: bool) -> Option<bool> {
    let prefix = &name[..name.len() - name.trim_start_matches(['!', '*']).len()];
    (!safe_mode || prefix.contains('*')).then(|| prefix.contains('!'))
}

/// Program and arguments of a command line as it stands in the registry, where many forget the quotes.
pub fn split(line: &str) -> (String, String) {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (program, args) = rest.split_once('"').unwrap_or((rest, ""));
        return (program.into(), args.trim().into());
    }
    let lower = line.to_ascii_lowercase();
    let end = [".exe", ".com", ".bat", ".cmd"]
        .iter()
        .filter_map(|e| lower.match_indices(e).map(|(i, _)| i + e.len()).find(|i| lower[*i..].chars().next().is_none_or(char::is_whitespace)))
        .min()
        .or_else(|| line.find(char::is_whitespace))
        .unwrap_or(line.len());
    (line[..end].into(), line[end..].trim().into())
}

/// What "Show desktop" does: minimize open windows without asking Explorer to raise its
/// desktop over the bar, or restore the ones it put away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShowDesktop {
    Minimize(Vec<isize>),
    Restore(Vec<isize>),
}

pub fn show_desktop_plan(open: Vec<isize>, away: &mut Vec<isize>) -> ShowDesktop {
    if open.is_empty() || (!away.is_empty() && open.iter().all(|h| away.contains(h))) {
        ShowDesktop::Restore(restore_plan(away))
    } else {
        *away = open.clone();
        ShowDesktop::Minimize(open)
    }
}

/// What Win+Shift+M brings back: all that was put away, whatever has been opened since. The last one ends up in front.
pub fn restore_plan(away: &mut Vec<isize>) -> Vec<isize> {
    away.drain(..).rev().collect()
}

/// Whether resting the pointer on "Show desktop" should trigger a live desktop peek.
pub fn should_peek(over_show_desktop: bool, panel_open: bool, menu_open: bool, dragging: bool, has_open_windows: bool) -> bool {
    over_show_desktop && !panel_open && !menu_open && !dragging && has_open_windows
}

/// What is left of a screen for maximised windows.
pub fn work_area(screen: Rect, top: bool, bar: f32) -> Rect {
    let bar = bar.clamp(0.0, screen.h / 2.0);
    crate::rect(screen.x, screen.y + if top { bar } else { 0.0 }, screen.w, screen.h - bar)
}

const RECYCLE_BIN: &str = "{645FF040-5081-101B-9F08-00AA002F954E}";
const USER_FILES: &str = "{59031a47-3f72-44a7-89c5-5595fe6b30ee}";

/// Whether something belongs on the desktop. `name` is its path, or `::{…}` for things that are not files. Everything
/// starts at the desktop, libraries and networks too, so most of that has to be left out: apart from files there is only
/// the recycle bin, and what the user has switched on. `hidden` is what Windows keeps about that.
pub fn on_desktop(name: &str, folders: &[String], home: &str, hidden: impl Fn(&str) -> Option<u32>) -> bool {
    let same = |a: &str, b: &str| !b.is_empty() && a.trim_end_matches('\\').to_lowercase() == b.trim_end_matches('\\').to_lowercase();
    if let Some(id) = name.strip_prefix("::") {
        return match hidden(id) {
            Some(n) => n == 0,
            None => id.eq_ignore_ascii_case(RECYCLE_BIN),
        };
    }
    if same(name, home) {
        return hidden(USER_FILES) == Some(0);
    }
    name.rsplit_once('\\').is_some_and(|(folder, _)| folders.iter().any(|f| same(folder, f)))
}

/// Whether a command line starts that program.
pub fn same_program(line: &str, exe: &str) -> bool {
    split(line).0.eq_ignore_ascii_case(exe)
}

/// What a window of Explorer shows. `real` is a folder on a disk, not one like the control panel.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub folder: String,
    pub chosen: Option<String>,
    pub real: bool,
}
/// What to do about it.
#[derive(Clone, Debug, PartialEq)]
pub enum Guest {
    Wait,
    /// Show this folder instead.
    Folder(String),
    /// Or this file in its folder.
    Reveal(String),
    /// Only Explorer can show that.
    Keep,
}
/// Something is selected only a moment after the window is there.
const CHOICE_MS: u64 = 1500;
/// Whatever does not say what it shows by then hangs, or is something else.
const SILENT_MS: u64 = 5000;
/// A window of Explorer came up `ms` ago although Explorer is not the shell.
pub fn guest(s: Option<&Shown>, ms: u64) -> Guest {
    const OURS: [&str; 3] = ["::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "::{645FF040-5081-101B-9F08-00AA002F954E}"];
    match s {
        None if ms < SILENT_MS => Guest::Wait,
        None => Guest::Keep,
        Some(Shown { real: true, chosen: Some(f), .. }) => Guest::Reveal(f.clone()),
        Some(Shown { real: true, .. }) if ms < CHOICE_MS => Guest::Wait,
        Some(Shown { real: true, folder, .. }) => Guest::Folder(folder.clone()),
        Some(Shown { folder, .. }) => OURS.iter().find(|o| o.eq_ignore_ascii_case(folder)).map_or(Guest::Keep, |o| Guest::Folder(o.to_string())),
    }
}

/// Where each icon stands, by name.
pub type Places = BTreeMap<String, (i32, i32)>;
/// One arrangement for every way the screens have been set up, so that a screen that is away for a while disturbs nothing.
pub type Arrangements = BTreeMap<String, Places>;

/// Keep the icon and its label inside the nearest monitor's work area.
pub fn fit_icon(areas: &[crate::widgets::Area], (x, y): (i32, i32), (w, h): (i32, i32)) -> (i32, i32) {
    areas
        .iter()
        .filter(|a| a.w >= w && a.h >= h)
        .map(|a| (x.clamp(a.x, a.x + a.w - w), y.clamp(a.y, a.y + a.h - h)))
        .min_by_key(|&(u, v)| u128::from(x.abs_diff(u)).pow(2) + u128::from(y.abs_diff(v)).pow(2))
        .unwrap_or((x, y))
}

/// Which icons have to go where to stand as they were left. Those that would end up outside stay where Windows put them.
pub fn put_back(now: &[(String, (i32, i32))], kept: &Places, size: (i32, i32)) -> Vec<(usize, (i32, i32))> {
    let kept: HashMap<String, (i32, i32)> = kept.iter().map(|(n, p)| (n.to_lowercase(), *p)).collect();
    let inside = |p: (i32, i32)| (0..size.0).contains(&p.0) && (0..size.1).contains(&p.1);
    now.iter().enumerate().filter_map(|(i, (n, at))| kept.get(&n.to_lowercase()).filter(|p| *p != at && inside(**p)).map(|p| (i, *p))).collect()
}

/// What to write down: where the icons are, and where those were that are not there now. A synced folder may be late or away.
pub fn remember(now: &[(String, (i32, i32))], kept: Option<&Places>) -> Places {
    let here: std::collections::HashSet<String> = now.iter().map(|(n, _)| n.to_lowercase()).collect();
    let away = kept.into_iter().flatten().filter(|(n, _)| !here.contains(&n.to_lowercase())).map(|(n, p)| (n.clone(), *p));
    now.iter().cloned().chain(away).collect()
}

/// The screen beside one, on its right or on its left. Around the edge it goes on at the other end.
pub fn beside(screens: &[Rect], now: usize, right: bool) -> Option<usize> {
    let mut order: Vec<usize> = (0..screens.len()).collect();
    order.sort_by(|a, b| (screens[*a].x, screens[*a].y).partial_cmp(&(screens[*b].x, screens[*b].y)).unwrap_or(std::cmp::Ordering::Equal));
    let (n, i) = (order.len(), order.iter().position(|i| *i == now)?);
    (n > 1).then(|| order[(i + if right { 1 } else { n - 1 }) % n])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rect;

    #[test]
    fn comes_back_after_a_crash_but_not_in_circles() {
        let mut r = Rescue::default();
        assert_eq!([r.ended(101, 0), r.ended(101, 1000), r.ended(101, 2000)], [Next::Again, Next::Again, Next::Explorer]);
        let mut r = Rescue::default();
        for minute in 0..10 {
            assert_eq!(r.ended(0xC000_0005, minute * 61_000), Next::Again, "one a minute is bad, but there still is a desktop");
        }
    }
    #[test]
    fn leaving_brings_windows_back() {
        assert_eq!(Rescue::default().ended(0, 5), Next::Explorer);
    }
    #[test]
    fn task_manager_has_the_last_word() {
        assert!(approved(None) && approved(Some(&[2, 0, 0, 0])) && approved(Some(&[6])));
        assert!(!approved(Some(&[])));
        assert!(!approved(Some(&[3, 0, 0, 0])) && !approved(Some(&[1])));
    }
    #[test]
    fn startup_safe_mode_requires_an_explicit_run_once_prefix() {
        assert_eq!(run_once_deferred("job", false), Some(false));
        assert_eq!(run_once_deferred("!job", false), Some(true));
        assert_eq!(run_once_deferred("!job", true), None);
        assert_eq!(run_once_deferred("job*", true), None);
        assert_eq!(run_once_deferred("*job", true), Some(false));
        assert_eq!(run_once_deferred("*!job", true), Some(true));
        assert_eq!(run_once_deferred("!*job", true), Some(true));
    }

    #[test]
    fn command_lines() {
        let s = |l: &str| split(l);
        let is = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(s(r#""C:\A b\x.exe" --tray "c d""#), is(r"C:\A b\x.exe", r#"--tray "c d""#));
        assert_eq!(s(r"C:\Program Files\A b\x.EXE /bg"), is(r"C:\Program Files\A b\x.EXE", "/bg"));
        assert_eq!(s(r"C:\my.exe files\y.exe -a"), is(r"C:\my.exe", r"files\y.exe -a"));
        assert_eq!(s(r"C:\a.executor\y.exe -a"), is(r"C:\a.executor\y.exe", "-a"));
        assert_eq!(s("rundll32 a.dll,Run"), is("rundll32", "a.dll,Run"));
        assert_eq!(s("  "), is("", ""));
        assert_eq!(s(r#""C:\open.exe"#), is(r"C:\open.exe", ""));
        assert_eq!(s("ñ.exe é"), is("ñ.exe", "é"));
    }
    #[test]
    fn only_a_system_shell_launcher_parent_delegates_startup() {
        let delegated = |parent| shell_launcher(parent, r"C:\Windows\System32");
        assert!(delegated(r"c:\windows\SYSTEM32\EShell.exe"));
        assert!(delegated(r"C:\Windows\System32\CustomShellHost.exe"));
        for parent in ["", "eshell.exe", r"D:\Tools\CustomShellHost.exe", r"C:\Windows\System32\userinit.exe", r"C:\Windows\System32\ShellAppRuntime.exe"] {
            assert!(!delegated(parent));
        }
    }

    #[test]
    fn only_what_belongs_on_the_desktop() {
        let folders = [r"C:\Users\Ada\Desktop".to_string(), r"C:\Users\Public\Desktop".into()];
        let show = |name: &str, set: &[(&str, u32)]| on_desktop(name, &folders, r"C:\Users\Ada", |id| set.iter().find(|s| s.0.eq_ignore_ascii_case(id)).map(|s| s.1));
        assert!(show(r"c:\users\ada\desktop\a.txt", &[]) && show(r"C:\Users\Public\Desktop\b.lnk", &[]));
        assert!(!show(r"C:\Users\Ada\OneDrive", &[]) && !show(r"C:\Users\Ada", &[]) && show(r"C:\Users\Ada", &[(USER_FILES, 0)]));
        let computer = "{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
        let name = format!("::{computer}");
        assert!(!show(&name, &[]) && !show(&name, &[(computer, 1)]) && show(&name, &[(computer, 0)]));
        let bin = format!("::{RECYCLE_BIN}");
        assert!(show(&bin, &[]) && !show(&bin, &[(RECYCLE_BIN, 1)]));
    }
    #[test]
    fn redirected_desktops_only_include_direct_children() {
        let folders = [r"\\server\users\Ada\Escritorio".to_string(), r"D:\Compartido\Escritorio\".into()];
        let show = |name| on_desktop(name, &folders, r"C:\Users\Ada", |_| None);
        assert!(show(r"\\SERVER\users\ada\Escritorio\a.txt"));
        assert!(show(r"D:\Compartido\Escritorio\a.txt"));
        assert!(!show(r"\\server\users\Ada\Escritorio anterior\a.txt"));
        assert!(!show(r"\\server\users\Ada\Escritorio\Carpeta\a.txt"));
        assert!(!show(r"C:\Users\Ada\Desktop\a.txt"));
    }
    #[test]
    fn icons_go_back_to_their_places() {
        let now = [("C:\\A.txt".to_string(), (10, 10)), ("b".into(), (10, 110)), ("new".into(), (10, 210)), ("far".into(), (10, 310))];
        let kept: Places = [("c:\\a.TXT", (500, 40)), ("b", (10, 110)), ("far", (5000, 40)), ("gone", (1, 1))].map(|(n, p)| (n.to_string(), p)).into();
        assert_eq!(put_back(&now, &kept, (2560, 1440)), [(0, (500, 40))]);
        assert_eq!(put_back(&now, &kept, (6000, 1440)).len(), 2);
        assert!(put_back(&now, &Places::new(), (2560, 1440)).is_empty());
    }
    #[test]
    fn icons_that_are_away_keep_their_places() {
        let kept: Places = [("C:\\A.txt", (1, 1)), ("late", (2, 2))].map(|(n, p)| (n.to_string(), p)).into();
        let now = [("c:\\a.txt".to_string(), (5, 5)), ("new".into(), (6, 6))];
        let all: Places = [("c:\\a.txt", (5, 5)), ("late", (2, 2)), ("new", (6, 6))].map(|(n, p)| (n.to_string(), p)).into();
        assert_eq!(remember(&now, Some(&kept)), all);
        assert_eq!(remember(&now, None).len(), 2);
    }
    #[test]
    fn icons_avoid_screen_gaps_and_taskbars() {
        use crate::widgets::Area;
        let screens = [Area { x: 0, y: 0, w: 1280, h: 960, dpi: 96 }, Area { x: 1280, y: 240, w: 1920, h: 1000, dpi: 144 }];
        let fit = |p| fit_icon(&screens, p, (48, 80));
        assert_eq!(fit((1500, 100)), (1500, 240));
        assert_eq!(fit((1290, 100)), (1232, 100));
        assert_eq!(fit((3200, 1240)), (3152, 1160));
        assert_eq!(fit((-30, 190)), (0, 190));
        assert_eq!(fit((2000, 400)), (2000, 400));
    }
    #[test]
    fn whose_shell() {
        assert!(is_ours(r#""C:\Users\a b\Programs\Shellite\Shellite.exe" --sign-in"#));
        assert!(![r"explorer.exe", r"C:\x\shellite.exe", r#""C:\x\notshellite.exe" --sign-in"#, "", "--sign-in"].iter().any(|v| is_ours(v)));
        assert_eq!([0, 1, 2, 3].map(trusted), [true, true, false, false]);
    }
    #[test]
    fn text_as_letters() {
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|t| base64(t.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
        let t = check_task("x", r#""C:\Apps\shellite.exe" --sign-in"#);
        assert!(t.contains("-EncodedCommand UwB0AGEAcgB0AC0AUwBsAGUAZQBwACAAMwAwA") && !t.contains("Remove-ItemProperty"));
        assert!(t.contains(r"System32\conhost.exe") && t.contains("'--headless "), "no window at every sign-in");
    }
    #[test]
    fn rescue_only_removes_the_registered_command() {
        let script = rescue_script(r#""C:\O'Brien\shellite.exe" --sign-in"#);
        assert!(script.contains(r#"-eq '"C:\O''Brien\shellite.exe" --sign-in'"#));
    }
    #[cfg(windows)]
    #[test]
    fn a_folder_process_cannot_suppress_desktop_recovery() {
        // Stop before any registry or file operation. The fake PID cannot own a desktop window.
        let script = rescue_script("ours");
        let (probe, _) = script.split_once("$shell = Get-ItemPropertyValue").unwrap();
        let test = format!(
            r#"$ErrorActionPreference = 'Stop'
function Get-CimInstance {{ param($ClassName, $Filter) $candidate }}
function NeedsRescue {{
{probe}
return $true
}}
$candidate = [pscustomobject]@{{Name='shellite.exe';CommandLine='shellite.exe --shell-run'}}
if (NeedsRescue) {{ throw 'live desktop' }}
$candidate = [pscustomobject]@{{Name='explorer.exe';ProcessId=4294967294}}
if (!(NeedsRescue)) {{ throw 'folder' }}"#,
            probe = probe.strip_prefix("Start-Sleep 30").unwrap()
        );
        assert!(std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &test]).status().unwrap().success());
    }

    #[cfg(windows)]
    #[test]
    fn interrupted_swap_restores_only_a_missing_binary() {
        let dir = std::env::temp_dir().join(format!("Shellite O'Brien {}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("shellite.exe");
        let old = exe.with_extension("old.exe");
        let new = exe.with_extension("new.exe");
        let command = format!(r#""{}" --sign-in"#, exe.display());
        let script = rescue_script(&command);
        // Run only the file operations. Never touch Winlogon or launch Explorer.
        let (_, files) = script.split_once("    $exe = ").unwrap();
        let repair = || {
            let code = format!("$ErrorActionPreference='Stop'; $shell=$env:TEST_SHELL; $exe = {}", files.trim_end_matches('}'));
            assert!(std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &code]).env("TEST_SHELL", &command).status().unwrap().success());
        };
        std::fs::write(&old, "previous").unwrap();
        repair();
        assert!(!exe.exists());
        std::fs::write(&new, "next").unwrap();
        repair();
        assert_eq!(std::fs::read(&exe).unwrap(), b"previous");
        std::fs::write(&old, "stale").unwrap();
        repair();
        assert_eq!(std::fs::read(&exe).unwrap(), b"previous");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn windows_of_explorer() {
        let see = |folder: &str, chosen: Option<&str>, real| Shown { folder: folder.into(), chosen: chosen.map(String::from), real };
        let plain = see("C:\\x", None, true);
        assert_eq!([guest(None, 0), guest(None, 5000), guest(Some(&plain), 100)], [Guest::Wait, Guest::Keep, Guest::Wait]);
        assert_eq!(guest(Some(&plain), 1500), Guest::Folder("C:\\x".into()));
        assert_eq!(guest(Some(&see("C:\\x", Some("C:\\x\\a.txt"), true)), 0), Guest::Reveal("C:\\x\\a.txt".into()));
        assert_eq!(guest(Some(&see("::{20d04fe0-3aea-1069-a2d8-08002b30309d}", None, false)), 0), Guest::Folder("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}".into()));
        // The control panel, with something selected or not.
        assert_eq!(guest(Some(&see("::{26EE0668-A00A-44D7-9371-BEB064C98683}", Some("x"), false)), 0), Guest::Keep);
    }
    #[test]
    fn whose_command() {
        let exe = r"C:\Program Files\Shellite\shellite-files.exe";
        assert!(same_program(&format!("\"{}\" \"%1\"", exe.to_uppercase()), exe));
        assert!(!same_program("\"C:\\dopus.exe\" \"%1\"", exe) && !same_program("", exe));
    }
    #[test]
    fn the_next_screen() {
        // As on the desk: the main one, and one on its right.
        let s = [rect(0.0, 0.0, 2560.0, 1440.0), rect(2560.0, -197.0, 1080.0, 1920.0), rect(-800.0, 0.0, 800.0, 600.0)];
        assert_eq!([beside(&s, 0, true), beside(&s, 0, false), beside(&s, 1, true), beside(&s, 2, false)], [Some(1), Some(2), Some(2), Some(1)]);
        assert_eq!((beside(&s[..1], 0, true), beside(&s, 9, true)), (None, None));
    }
    #[test]
    fn room_for_the_bar() {
        let m = rect(2560.0, -197.0, 1080.0, 1920.0);
        assert_eq!(work_area(m, false, 60.0), rect(2560.0, -197.0, 1080.0, 1860.0));
        assert_eq!(work_area(m, true, 60.0), rect(2560.0, -137.0, 1080.0, 1860.0));
        assert_eq!(work_area(m, false, 9999.0).h, 960.0);
    }
    #[test]
    fn show_desktop_minimizes_and_restores_without_getting_stuck() {
        let mut away = vec![];
        assert_eq!(show_desktop_plan(vec![10, 20, 30], &mut away), ShowDesktop::Minimize(vec![10, 20, 30]));
        assert_eq!(show_desktop_plan(vec![], &mut away), ShowDesktop::Restore(vec![30, 20, 10]));
        assert!(away.is_empty());
        assert_eq!(show_desktop_plan(vec![10, 20], &mut away), ShowDesktop::Minimize(vec![10, 20]));
        // If one window refused to minimize, the second click still restores the rest.
        assert_eq!(show_desktop_plan(vec![20], &mut away), ShowDesktop::Restore(vec![20, 10]));
        assert_eq!(show_desktop_plan(vec![10], &mut away), ShowDesktop::Minimize(vec![10]));
        // A newly opened window is minimized instead of restoring the earlier set.
        assert_eq!(show_desktop_plan(vec![99], &mut away), ShowDesktop::Minimize(vec![99]));
    }
    #[test]
    fn windows_put_away_come_back_although_another_was_opened() {
        let mut away = vec![];
        show_desktop_plan(vec![10, 20], &mut away);
        // Window 99 is open now, and it stays: the same keys as before would have put it away as well.
        assert_eq!(restore_plan(&mut away), [20, 10]);
        assert!(restore_plan(&mut away).is_empty(), "only once");
    }
    #[test]
    fn desktop_peek_requires_idle_hover_over_show_desktop_with_open_windows() {
        assert!(should_peek(true, false, false, false, true));
        assert!(!should_peek(false, false, false, false, true));
        assert!(!should_peek(true, true, false, false, true));
        assert!(!should_peek(true, false, true, false, true));
        assert!(!should_peek(true, false, false, true, true));
        assert!(!should_peek(true, false, false, false, false));
    }
}
