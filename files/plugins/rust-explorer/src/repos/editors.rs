//! The programs a project is worked on with: which ones are there, the one the user chose, and a terminal.
use crate::{menu, openwith, w};
use std::{env, fs, path::{Path, PathBuf}};
use windows_sys::Win32::{Foundation::HWND, UI::{Shell::ShellExecuteW, WindowsAndMessaging::{CreatePopupMenu, SW_SHOWNORMAL}}};
use winrust_common::t;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Editor { pub name: String, pub exe: PathBuf }

/// Name, the folder it is under, and the program there.
const KNOWN: [(&str, &str, &str); 14] = [
    ("VS Code", "LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
    ("VS Code", "ProgramFiles", r"Microsoft VS Code\Code.exe"),
    ("VS Code Insiders", "LOCALAPPDATA", r"Programs\Microsoft VS Code Insiders\Code - Insiders.exe"),
    ("VSCodium", "LOCALAPPDATA", r"Programs\VSCodium\VSCodium.exe"),
    ("VSCodium", "ProgramFiles", r"VSCodium\VSCodium.exe"),
    ("Cursor", "LOCALAPPDATA", r"Programs\cursor\Cursor.exe"),
    ("Cursor", "ProgramFiles", r"cursor\Cursor.exe"),
    ("Windsurf", "LOCALAPPDATA", r"Programs\Windsurf\Windsurf.exe"),
    ("Antigravity", "LOCALAPPDATA", r"Programs\Antigravity\Antigravity.exe"),
    ("Zed", "LOCALAPPDATA", r"Programs\Zed\Zed.exe"),
    ("Zed", "ProgramFiles", r"Zed\Zed.exe"),
    ("Sublime Text", "ProgramFiles", r"Sublime Text\sublime_text.exe"),
    ("Android Studio", "ProgramFiles", r"Android\Android Studio\bin\studio64.exe"),
    ("Notepad++", "ProgramFiles", r"Notepad++\notepad++.exe"),
];
const JETBRAINS: [(&str, &str); 9] = [("Rider", "rider64"), ("IntelliJ IDEA", "idea64"), ("PyCharm", "pycharm64"), ("WebStorm", "webstorm64"),
    ("RustRover", "rustrover64"), ("CLion", "clion64"), ("GoLand", "goland64"), ("PhpStorm", "phpstorm64"), ("RubyMine", "rubymine64")];

fn base(name: &str) -> Option<PathBuf> { env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()) }
fn folders(dir: Option<PathBuf>) -> Vec<PathBuf> {
    dir.and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()).collect()
}

/// The program's name, for one that is not known here.
fn plain_name(exe: &Path) -> String { exe.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned()) }

/// What is installed, and the place of the one to use. Looks at files only; on a worker all the same.
pub(super) fn find() -> (Vec<Editor>, usize) {
    let mut list: Vec<Editor> = Vec::new();
    let mut add = |name: &str, exe: PathBuf| if exe.is_file() && !list.iter().any(|e| e.name == name) { list.push(Editor { name: name.into(), exe }) };
    for (name, root, rest) in KNOWN {
        if let Some(root) = base(root) { add(name, root.join(rest)); }
    }
    for dir in [folders(base("ProgramFiles").map(|p| p.join("JetBrains"))), folders(base("LOCALAPPDATA").map(|p| p.join("Programs")))].concat() {
        for (name, exe) in JETBRAINS { add(name, dir.join("bin").join(exe).with_extension("exe")); }
    }
    let mut years = folders(base("ProgramFiles").map(|p| p.join("Microsoft Visual Studio")));
    years.sort_by(|a, b| b.cmp(a));
    for year in years {
        let name = format!("Visual Studio {}", year.file_name().unwrap_or_default().to_string_lossy());
        for edition in folders(Some(year)) { add(&name, edition.join(r"Common7\IDE\devenv.exe")); }
    }
    let place = chosen().map_or(0, |exe| list.iter().position(|e| e.exe == exe).unwrap_or_else(|| {
        list.push(Editor { name: plain_name(&exe), exe });
        list.len() - 1
    }));
    (list, place)
}

fn file() -> PathBuf { PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"WinRust\repo-editor.txt") }
fn chosen() -> Option<PathBuf> { parse(&fs::read_to_string(file()).ok()?).filter(|e| e.is_file()) }
/// The full path of a program. A relative one would be looked for in the project.
fn parse(text: &str) -> Option<PathBuf> {
    let exe = PathBuf::from(text.trim_start_matches('\u{feff}').lines().next()?.trim());
    (exe.is_absolute() && exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))).then_some(exe)
}
fn remember(exe: &Path) {
    let file = file();
    if let Some(dir) = file.parent() { let _ = fs::create_dir_all(dir); }
    let _ = winrust_common::style::write_atomic_bytes(&file, exe.to_string_lossy().as_bytes());
}

/// Visual Studio and Rider work on a solution: with exactly one in the project they get that, else the folder.
fn target(exe: &Path, project: &Path) -> PathBuf {
    let dotnet = exe.file_stem().is_some_and(|n| n.eq_ignore_ascii_case("devenv") || n.eq_ignore_ascii_case("rider64"));
    let mut solutions = folders(dotnet.then(|| project.to_path_buf()));
    solutions.retain(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("sln") || e.eq_ignore_ascii_case("slnx")));
    if let [one] = solutions.as_slice() { one.clone() } else { project.to_path_buf() }
}

unsafe fn start(h: HWND, exe: &Path, args: &str, dir: &Path) -> bool {
    let (exe, args, dir) = (w(&exe.to_string_lossy()), w(args), w(&dir.to_string_lossy()));
    unsafe { ShellExecuteW(h, w("open").as_ptr(), exe.as_ptr(), args.as_ptr(), dir.as_ptr(), SW_SHOWNORMAL) as usize > 32 }
}

pub(super) unsafe fn open(h: HWND, editor: &Editor, project: &Path) {
    let args = openwith::file_arg(&target(&editor.exe, project).to_string_lossy());
    if !unsafe { start(h, &editor.exe, &args, project) } { openwith::cant_start(h, &editor.name); }
}

/// Windows Terminal, or PowerShell without it. The project is where they start, so its name is never part of a command.
pub(super) unsafe fn terminal(h: HWND, project: &Path) {
    let wt = base("LOCALAPPDATA").map(|p| p.join(r"Microsoft\WindowsApps\wt.exe")).filter(|p| p.symlink_metadata().is_ok());
    let shell = base("SystemRoot").map(|p| p.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    let started = unsafe { wt.is_some_and(|wt| start(h, &wt, "-d .", project)) || shell.is_some_and(|ps| start(h, &ps, "-NoLogo", project)) };
    if !started { openwith::cant_start(h, terminal_name()); }
}
pub(super) fn terminal_name() -> &'static str { t!("Терминал", "Terminal", es: "Terminal", cs: "Terminál", ja: "ターミナル", pt: "Terminal", zh: "终端", de: "Terminal", fr: "Terminal", tr: "Terminal", tw: "終端機", ko: "터미널", uk: "Термінал", ar: "الطرفية", pl: "Terminal") }

/// The menu to pick another one. It is remembered from then on.
pub(super) unsafe fn pick(h: HWND, list: &[Editor], place: usize) -> Option<(Vec<Editor>, usize)> {
    const OTHER: usize = 900;
    unsafe {
        let m = CreatePopupMenu();
        if m.is_null() { return None; }
        for (i, editor) in list.iter().enumerate() { menu::item(m, i + 1, "\u{E943}", &editor.name, i == place); }
        if !list.is_empty() { menu::sep(m); }
        menu::item(m, OTHER, "\u{E8E5}", t!("Другая программа…", "Another program…", es: "Otro programa…", cs: "Jiný program…", ja: "別のプログラム…", pt: "Outro programa…", zh: "其他程序…", de: "Anderes Programm…", fr: "Autre programme…", tr: "Başka bir program…", tw: "其他程式…", ko: "다른 프로그램…", uk: "Інша програма…", ar: "برنامج آخر…", pl: "Inny program…"), false);
        let mut list = list.to_vec();
        let place = match menu::track(h, m) as usize {
            0 => return None,
            OTHER => {
                let exe = openwith::pick_program(h)?;
                if parse(&exe.to_string_lossy()).is_none() { openwith::cant_start(h, &exe.to_string_lossy()); return None; }
                list.iter().position(|e| e.exe == exe).unwrap_or_else(|| { list.push(Editor { name: plain_name(&exe), exe }); list.len() - 1 })
            }
            i => i - 1,
        };
        remember(&list.get(place)?.exe);
        Some((list, place))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_full_path_of_a_program_is_taken() {
        assert_eq!(parse("C:\\Tools\\My Editor.exe\r\n"), Some(PathBuf::from(r"C:\Tools\My Editor.exe")));
        for bad in ["", "code.exe", r"..\code.exe", r"C:\Tools\code.cmd", r"C:\Tools"] { assert_eq!(parse(bad), None, "{bad}"); }
        assert_eq!(plain_name(Path::new(r"C:\Tools\My Editor.exe")), "My Editor");
    }

    #[test]
    fn a_single_solution_is_what_visual_studio_gets() {
        let dir = env::temp_dir().join(format!("shellite-sln-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let (vs, other) = (Path::new(r"C:\x\devenv.exe"), Path::new(r"C:\x\Code.exe"));
        let none = target(vs, &dir);
        fs::write(dir.join("App.sln"), "").unwrap();
        let (one, folder) = (target(vs, &dir), target(other, &dir));
        fs::write(dir.join("Tests.slnx"), "").unwrap();
        let two = target(vs, &dir);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!([none, one, folder, two], [dir.clone(), dir.join("App.sln"), dir.clone(), dir.clone()]);
    }

    #[test]
    fn what_is_found_is_there_and_named_once() {
        let (list, place) = find();
        assert!(list.is_empty() || place < list.len());
        assert!(list.iter().all(|e| e.exe.is_absolute() && e.exe.is_file()));
        for (i, e) in list.iter().enumerate() { assert!(!list[..i].iter().any(|b| b.name == e.name), "{}", e.name); }
    }
}
