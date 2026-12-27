//! Discover local Git roots without walking build trees or following junctions.
use winrust_common::t;
use crate::{listing::git::{repo_branch, repo_git}, w};
use std::{collections::VecDeque, env, fs, io::{Read, Seek, SeekFrom}, os::windows::fs::MetadataExt, path::{Component, Path, PathBuf, Prefix}};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW};

pub(crate) fn title() -> &'static str { t!("Репозитории", "Repositories", es: "Repositorios", cs: "Úložiště", ja: "リポジトリ", pt: "Repositórios", zh: "仓库", de: "Repositorys", fr: "Dépôts", tr: "Depolar", tw: "存放庫", ko: "저장소", uk: "Репозиторії", ar: "المستودعات", pl: "Repozytoria") }

pub(crate) fn root() -> PathBuf {
    env::var_os("SHELLITE_REPOS").filter(|v| !v.is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!(r"{}\repos", env::var("SystemDrive").unwrap_or_else(|_| "C:".into()))))
}

pub(super) struct Repo {
    pub path: PathBuf,
    pub name: String,
    pub parent: String,
    pub branch: String,
    /// When something last happened here (seconds since 1970, 0: not known), and what the last commit made here says.
    pub when: i64,
    pub note: String,
    search: String,
}

/// Out of Git's own diary of the branch in use: no process is needed for it.
fn last(project: &Path) -> (i64, String) {
    let read = || {
        let path = repo_git(project)?.join("logs").join("HEAD");
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) != 0 { return None; }
        let mut file = fs::File::open(path).ok()?;
        file.seek(SeekFrom::Start(meta.len().saturating_sub(16 * 1024))).ok()?;
        let mut tail = Vec::new();
        file.take(16 * 1024).read_to_end(&mut tail).ok()?;
        Some(diary(&String::from_utf8_lossy(&tail)))
    };
    read().unwrap_or_default()
}

/// `old new Name <mail> seconds zone<TAB>commit (amend): What it says`
fn diary(text: &str) -> (i64, String) {
    let mut when = 0;
    for line in text.lines().rev() {
        let Some((who, what)) = line.split_once('\t') else { continue };
        if when == 0 { when = who.rsplit(' ').nth(1).and_then(|s| s.parse().ok()).unwrap_or(0); }
        if let Some((_, note)) = what.split_once(": ").filter(|_| what.starts_with("commit")) { return (when, note.to_owned()); }
    }
    (when, String::new())
}

#[cfg(test)]
impl Repo {
    pub fn for_test(name: &str) -> Self {
        Self { path: name.into(), name: name.into(), parent: String::new(), branch: "main".into(), when: 0, note: String::new(), search: name.into() }
    }
}

pub(crate) struct Catalog {
    pub root: PathBuf,
    pub(super) rows: Vec<Repo>,
    pub available: bool,
    pub partial: bool,
}

impl Catalog {
    pub fn new(root: PathBuf) -> Self { Self { root, rows: vec![], available: false, partial: false } }

    pub fn filter(&self, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        self.rows.iter().enumerate().filter(|(_, row)| row.search.contains(&q)).map(|(i, _)| i).collect()
    }

    pub fn empty_message(&self) -> &'static str {
        if !self.available {
            t!("Папка недоступна", "Local folder unavailable", es: "Carpeta local no disponible", cs: "Místní složka není k dispozici", ja: "ローカル フォルダーを利用できません", pt: "Pasta local indisponível", zh: "本地文件夹不可用", de: "Lokaler Ordner nicht verfügbar", fr: "Dossier local indisponible", tr: "Yerel klasör kullanılamıyor", tw: "無法使用本機資料夾", ko: "로컬 폴더를 사용할 수 없음", uk: "Локальна тека недоступна", ar: "المجلد المحلي غير متاح", pl: "Folder lokalny niedostępny")
        } else if self.rows.is_empty() {
            t!("Нет репозиториев Git", "No Git repositories found", es: "No se encontraron repositorios Git", cs: "Nenalezena žádná úložiště Git", ja: "Git リポジトリが見つかりません", pt: "Nenhum repositório Git encontrado", zh: "未找到 Git 仓库", de: "Keine Git-Repositorys gefunden", fr: "Aucun dépôt Git trouvé", tr: "Git deposu bulunamadı", tw: "找不到 Git 存放庫", ko: "Git 저장소를 찾을 수 없음", uk: "Репозиторіїв Git не знайдено", ar: "لم يُعثر على مستودعات Git", pl: "Nie znaleziono repozytoriów Git")
        } else {
            t!("Нет совпадений", "No matches", es: "Sin coincidencias", cs: "Žádné shody", ja: "一致なし", pt: "Nenhum resultado", zh: "无匹配项", de: "Keine Treffer", fr: "Aucun résultat", tr: "Eşleşme yok", tw: "沒有相符項目", ko: "일치 항목 없음", uk: "Немає збігів", ar: "لا توجد نتائج", pl: "Brak wyników")
        }
    }
}

fn local_folder(root: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = root.components().next() else { return false };
    let Prefix::Disk(letter) = prefix.kind() else { return false };
    if !root.is_absolute() || root.parent().is_none() || unsafe { GetDriveTypeW(w(&format!("{}:\\", letter as char)).as_ptr()) } != 3 { return false; }
    let mut path = PathBuf::new();
    for part in root.components() {
        path.push(part);
        if matches!(part, Component::ParentDir) { return false; }
        if matches!(part, Component::Normal(_)) && !fs::symlink_metadata(&path).is_ok_and(|m| usable(&m)) { return false; }
    }
    true
}

fn usable(m: &fs::Metadata) -> bool {
    m.is_dir() && m.file_attributes() & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) == 0
}

fn skip(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "target" | "vendor" | "build" | "dist" | "out" | "bin" | "obj" | "__pycache__")
}

// Breadth first: check every group before its children, including groups which are
// themselves repositories. Never enumerate a project's dependency tree.
pub(super) fn scan(root: PathBuf, closed: &dyn Fn() -> bool) -> Catalog {
    let mut cat = Catalog::new(root);
    if closed() || !local_folder(&cat.root) { return cat; }
    let mut queue = VecDeque::from([(cat.root.clone(), 0)]);
    let mut budget = 20_000;
    let mut dirs = 0;
    'scan: while let Some((dir, depth)) = queue.pop_front() {
        let Ok(entries) = fs::read_dir(&dir) else { cat.partial = true; continue };
        cat.available = true;
        for entry in entries {
            if closed() { return cat; }
            if budget == 0 || dirs == 1024 { cat.partial = true; break 'scan; }
            budget -= 1;
            let Ok(entry) = entry else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            if skip(&name) || !entry.metadata().is_ok_and(|m| usable(&m)) { continue; }
            dirs += 1;
            let path = entry.path();
            let branch = repo_branch(&path);
            if depth == 0 || (depth == 1 && branch.is_none()) { queue.push_back((path.clone(), depth + 1)); }
            if let Some(branch) = branch {
                let parent = dir.to_string_lossy().into_owned();
                let relative = path.strip_prefix(&cat.root).unwrap_or(&path);
                let search = format!("{}\n{branch}", relative.display()).to_lowercase();
                let (when, note) = last(&path);
                cat.rows.push(Repo { name, parent, branch, path, when, note, search });
            }
        }
    }
    cat.rows.sort_by_cached_key(|r| (std::cmp::Reverse(r.when), r.name.to_lowercase()));
    cat
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_can_have_their_own_git_and_nested_projects() {
        let root = env::temp_dir().join(format!("shellite-repos-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for folder in ["personal", "personal/App", "work/client/app", "work/node_modules/dep", "work/client/app/deeper"] {
            let git = root.join(folder).join(".git");
            fs::create_dir_all(&git).unwrap();
            fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        fs::create_dir(root.join("tree")).unwrap();
        fs::create_dir(root.join(".worktree")).unwrap();
        fs::write(root.join(".worktree/HEAD"), "ref: refs/heads/feature/diseño\n").unwrap();
        fs::write(root.join("tree/.git"), "gitdir: ../.worktree\n").unwrap();
        let cat = scan(root.clone(), &|| false);
        assert!(cat.available && !cat.partial);
        assert_eq!(cat.rows.len(), 4);
        assert_eq!(cat.filter(" APP ").len(), 2);
        assert_eq!(cat.filter("feature/DISEÑO").len(), 1);
        assert_eq!(cat.filter("client").len(), 1);
        assert_eq!(cat.filter("main").len(), 3);
        assert!(cat.filter("unrelated").is_empty());
        assert!(scan(root.clone(), &|| true).rows.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    /// `cargo test --release -- --ignored --nocapture the_real_folder`: only reads.
    #[test]
    #[ignore = "a measurement of the projects of whoever runs it"]
    fn the_real_folder() {
        let start = std::time::Instant::now();
        let cat = scan(root(), &|| false);
        println!("{} projects in {:?}", cat.rows.len(), start.elapsed());
        let Some(git) = super::super::status::executable() else { return };
        let start = std::time::Instant::now();
        std::thread::scope(|s| for n in 0..4 {
            let (cat, git) = (&cat, &git);
            s.spawn(move || for r in cat.rows.iter().skip(n).step_by(4) { let _ = super::super::status::inspect(git, &r.path, &|| false); });
        });
        println!("their state in {:?}", start.elapsed());
        let mut graphs: Vec<_> = cat.rows.iter().map(|r| { let start = std::time::Instant::now(); let _ = super::super::project::graph_of(&r.path, &|| false); start.elapsed() }).collect();
        graphs.sort();
        println!("a graph in {:?}, the slowest in {:?}", graphs[graphs.len() / 2], graphs[graphs.len() - 1]);
    }

    #[test]
    fn the_diary_tells_the_last_commit_and_the_last_move() {
        let line = |s: i64, what: &str| format!("{0} {0} Ada <ada@example.invalid> {s} +0100\t{what}\n", "a".repeat(40));
        let log = line(10, "commit (initial): Start: here") + &line(20, "commit (amend): Fix: the total") + &line(30, "checkout: moving from a to b");
        assert_eq!(diary(&log), (30, "Fix: the total".into()));
        assert_eq!(diary(&log[200..]), (30, "Fix: the total".into())); // cut off at the front
        assert_eq!(diary(&line(5, "clone: from https://example.invalid/x")), (5, String::new()));
        assert_eq!(diary("nothing\n"), (0, String::new()));
    }

    #[test]
    fn local_catalog_does_not_scan_shares_or_a_whole_drive() {
        for path in [r"\\example.invalid\share", "relative", r"C:\", r"C:\repos\.."] {
            assert!(!local_folder(Path::new(path)));
        }
    }
}
