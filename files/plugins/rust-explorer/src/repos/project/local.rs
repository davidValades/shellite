//! Only explicit user actions write the index. Keep Git and its hooks off the window thread.
use super::*;
use std::{io::Write, os::windows::process::CommandExt, process::{Command, Stdio}};

thread_local! {
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    static TRUSTED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}
pub(in crate::repos) fn busy() -> bool { RUNNING.get() }

#[derive(Debug)]
enum Action {
    Reference { hash: String, tag: bool, name: String },
    Stage { path: String, old: Option<String>, undo: bool },
    Commit { message: String, push: bool },
}
impl Action {
    fn file(item: &Item) -> Option<Self> {
        let Item::File { path, old, code, staged } = item else { return None };
        if *code == b'U' { return None; }
        Some(Self::Stage { path: path.clone(), old: old.clone().filter(|_| *code == b'R'), undo: *staged })
    }
    fn name(&self) -> &'static str {
        match self {
            Self::Reference { tag, .. } => operations::label(*tag),
            Self::Stage { undo: false, .. } => "Stage",
            Self::Stage { undo: true, .. } => "Unstage",
            Self::Commit { push: false, .. } => "Commit",
            Self::Commit { push: true, .. } => "Commit & Push",
        }
    }
}

#[derive(Debug, PartialEq)]
enum Failure { Reference, Git, Changed, State, Commit, Index }

impl Failure {
    fn text(&self) -> &'static str {
        match self {
            Self::Reference => t!("Не удалось создать ссылку. Проверьте имя.", "Could not create the reference. Check the name.", es: "No se pudo crear la referencia. Comprueba el nombre.", cs: "Nelze vytvořit odkaz. Ověřte název.", ja: "参照を作成できません。名前を確認してください。", pt: "Não foi possível criar a referência. Verifique o nome.", zh: "无法创建引用，请检查名称。", de: "Referenz konnte nicht erstellt werden. Namen prüfen.", fr: "Création impossible. Vérifiez le nom.", tr: "Referans oluşturulamadı. Adı kontrol edin.", tw: "無法建立參照，請檢查名稱。", ko: "참조를 만들 수 없습니다. 이름을 확인하세요.", uk: "Не вдалося створити посилання. Перевірте назву.", ar: "تعذر إنشاء المرجع. تحقق من الاسم.", pl: "Nie można utworzyć referencji. Sprawdź nazwę."),
            Self::Git => t!("Ошибка Git", "Cannot read the repository.", es: "No se puede leer el repositorio.", cs: "Nelze přečíst repozitář.", ja: "リポジトリを読み取れません。", pt: "Não foi possível ler o repositório.", zh: "无法读取仓库。", de: "Repository kann nicht gelesen werden.", fr: "Impossible de lire le dépôt.", tr: "Depo okunamadı.", tw: "無法讀取存放庫。", ko: "저장소를 읽을 수 없습니다.", uk: "Не вдалося прочитати репозиторій.", ar: "تعذرت قراءة المستودع.", pl: "Nie można odczytać repozytorium."),
            Self::Changed => t!("Изменения обновлены", "The changes have moved. Review the refreshed list.", es: "Han cambiado los archivos o la rama. Revisa la lista actualizada.", cs: "Změnily se soubory nebo větev. Zkontrolujte seznam.", ja: "ファイルまたはブランチが変わりました。一覧を確認してください。", pt: "Os ficheiros ou o ramo mudaram. Reveja a lista.", zh: "文件或分支已更改。请检查更新后的列表。", de: "Dateien oder Branch geändert. Liste erneut prüfen.", fr: "Les fichiers ou la branche ont changé. Vérifiez la liste.", tr: "Dosyalar veya dal değişti. Listeyi kontrol edin.", tw: "檔案或分支已變更。請檢查更新後的清單。", ko: "파일 또는 브랜치가 바뀌었습니다. 목록을 확인하세요.", uk: "Файли або гілка змінилися. Перевірте список.", ar: "تغيّرت الملفات أو الفرع. راجع القائمة المحدّثة.", pl: "Zmieniono pliki lub gałąź. Sprawdź listę."),
            Self::State => t!("Проверьте ветку и конфликты", "Check the branch, conflicts and pending Git operations.", es: "Comprueba la rama, los conflictos y las operaciones de Git pendientes.", cs: "Zkontrolujte větev, konflikty a probíhající operace Git.", ja: "ブランチ、競合、進行中の Git 操作を確認してください。", pt: "Verifique o ramo, os conflitos e as operações Git pendentes.", zh: "请检查分支、冲突和待完成的 Git 操作。", de: "Branch, Konflikte und laufende Git-Vorgänge prüfen.", fr: "Vérifiez la branche, les conflits et les opérations Git en cours.", tr: "Dalı, çakışmaları ve bekleyen Git işlemlerini kontrol edin.", tw: "請檢查分支、衝突和未完成的 Git 操作。", ko: "브랜치, 충돌 및 진행 중인 Git 작업을 확인하세요.", uk: "Перевірте гілку, конфлікти й незавершені операції Git.", ar: "تحقق من الفرع والتعارضات وعمليات Git المعلقة.", pl: "Sprawdź gałąź, konflikty i trwające operacje Git."),
            Self::Commit => t!("Ошибка commit", "Commit failed. Check identity, signing and hooks.", es: "No se pudo crear el commit. Revisa tu identidad de Git, la firma y los hooks.", cs: "Commit se nezdařil. Zkontrolujte identitu, podpis a hooky.", ja: "コミットできません。ユーザー情報、署名、フックを確認してください。", pt: "Falha no commit. Verifique a identidade, a assinatura e os hooks.", zh: "提交失败。请检查身份、签名和钩子。", de: "Commit fehlgeschlagen. Identität, Signatur und Hooks prüfen.", fr: "Échec du commit. Vérifiez votre identité, la signature et les hooks.", tr: "Commit başarısız. Kimliği, imzayı ve kancaları kontrol edin.", tw: "提交失敗。請檢查身分、簽章與掛鉤。", ko: "커밋에 실패했습니다. 사용자 정보, 서명 및 훅을 확인하세요.", uk: "Не вдалося створити коміт. Перевірте дані автора, підпис і хуки.", ar: "فشل الإيداع. تحقق من الهوية والتوقيع وخطافات Git.", pl: "Nie udało się utworzyć commitu. Sprawdź tożsamość, podpis i hooki."),
            Self::Index => t!("Ошибка индекса", "Cannot update the index. Check permissions and locks.", es: "No se pudo actualizar el índice. Comprueba los permisos y bloqueos.", cs: "Nelze aktualizovat index. Ověřte oprávnění a zámky.", ja: "インデックスを更新できません。権限とロックを確認してください。", pt: "Não foi possível atualizar o índice. Verifique permissões e bloqueios.", zh: "无法更新索引。请检查权限和锁。", de: "Index kann nicht aktualisiert werden. Berechtigungen und Sperren prüfen.", fr: "Mise à jour de l’index impossible. Vérifiez les droits et les verrous.", tr: "Dizin güncellenemedi. İzinleri ve kilitleri kontrol edin.", tw: "無法更新索引。請檢查權限與鎖定。", ko: "인덱스를 업데이트할 수 없습니다. 권한과 잠금을 확인하세요.", uk: "Не вдалося оновити індекс. Перевірте дозволи й блокування.", ar: "تعذّر تحديث الفهرس. تحقق من الأذونات والأقفال.", pl: "Nie można zaktualizować indeksu. Sprawdź uprawnienia i blokady."),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Done { Reference, Index, Commit(Option<(String, String)>) }

fn run(root: &Path, snapshot: &[u8], action: &Action) -> Result<Done, Failure> {
    let git = status::executable().ok_or(Failure::Git)?;
    let read = |args: &[&str]| {
        let bytes = status::run(&git, root, args, &|| false)?.0;
        Some(String::from_utf8(bytes).ok()?.trim_end_matches(['\r', '\n']).to_owned())
    };
    if read(&["rev-parse", "--show-prefix"]).as_deref() != Some("") { return Err(Failure::Git); }
    let mut cmd = Command::new(&git);
    cmd.arg("-C").arg(root).args(["--literal-pathspecs", "--no-pager"])
        .env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0").env("GCM_INTERACTIVE", "never")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x08000000);
    let unchanged = || {
        let current = data::snapshot(&git, root, &|| false).ok_or(Failure::Git)?;
        if current == snapshot { Ok(()) } else { Err(Failure::Changed) }
    };
    match action {
        Action::Reference { hash, tag, name } => {
            if !refs::valid(hash) || name.starts_with('-') || name == "HEAD" || name.contains("@{") { return Err(Failure::Reference); }
            let namespace = if *tag { "tags" } else { "heads" };
            if read(&["check-ref-format", &format!("refs/{namespace}/{name}")]).is_none() { return Err(Failure::Reference); }
            if *tag { cmd.args(["tag", "--no-sign"]); } else { cmd.args(["branch", "--no-track"]); }
            if !cmd.args(["--", name, hash]).status().is_ok_and(|s| s.success()) { return Err(Failure::Reference); }
            Ok(Done::Reference)
        }
        Action::Stage { path, old, undo } => {
            if path.is_empty() || path.ends_with('/') || root.join(path).is_dir() { return Err(Failure::Index); }
            if *undo {
                // A path-limited reset leaves the working file intact, including before the first commit.
                cmd.args(["reset", "-q", "--"]);
            } else {
                cmd.args(["add", "--"]);
            }
            cmd.arg(path);
            if let Some(from) = old { cmd.arg(from); }
            unchanged()?;
            if !cmd.status().is_ok_and(|s| s.success()) { return Err(Failure::Index); }
            Ok(Done::Index)
        }
        Action::Commit { message, .. } => {
            if message.trim().is_empty() { return Err(Failure::Commit); }
            let dir = PathBuf::from(read(&["rev-parse", "--absolute-git-dir"]).ok_or(Failure::Git)?);
            if ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply", "sequencer"]
                .iter().any(|name| dir.join(name).try_exists().unwrap_or(true)) { return Err(Failure::State); }
            let branch = read(&["symbolic-ref", "--quiet", "--short", "HEAD"]).ok_or(Failure::State)?;
            unchanged()?;
            let mut child = cmd.args(["commit", "--file=-"]).stdin(Stdio::piped()).spawn().map_err(|_| Failure::Git)?;
            let sent = child.stdin.take().is_some_and(|mut input| input.write_all(message.as_bytes()).is_ok());
            if !child.wait().is_ok_and(|s| s.success()) || !sent { return Err(Failure::Commit); }
            // Never report a successful commit as failed just because a subsequent push is unavailable.
            let oid = read(&["rev-parse", "--verify", "HEAD"]);
            Ok(Done::Commit(oid.map(|id| (branch, id))))
        }
    }
}

pub(crate) struct Reply {
    root: PathBuf,
    action: Action,
    result: Result<Done, Failure>,
    selection: usize,
}

pub(super) fn start(win: HWND, button: compose::Button) {
    if busy() || remote::busy().is_some() { return; }
    let h = unsafe { GetParent(win) };
    let task = PROJECT.with_borrow(|p| {
        if !compose::shown(p) || p.loading || p.failed { return None; }
        let (action, selection) = match button {
            compose::Button::Toggle(i) => (Action::file(p.rows.get(i)?)?, i),
            compose::Button::Commit(push) => {
                if !p.composer.ready() { return None; }
                let message = compose::message();
                if message.trim().is_empty() { return None; }
                (Action::Commit { message, push }, 0)
            }
        };
        Some((p.root.clone(), p.branch.clone(), p.snapshot.clone(), action, selection, p.composer.staged))
    });
    let Some((root, branch, snapshot, action, selection, staged)) = task else { return };
    let trusted = TRUSTED.with_borrow(|dir| dir.as_ref() == Some(&root));
    if !trusted || matches!(action, Action::Commit { .. }) {
        let info = match &action {
            Action::Reference { .. } => return,
            Action::Stage { path, .. } => path.clone(),
            Action::Commit { message, .. } => format!("{} · {staged}\n{}", compose::staged_label(), message.lines().next().unwrap_or("").chars().take(120).collect::<String>()),
        };
        let question = format!("{}?\n{} · {branch}\n{info}\n\n{}", action.name(), root.display(), remote::trust());
        if !ask::sure(h, &question, action.name(), '\u{E73E}', true) { return; }
        if !PROJECT.with_borrow(|p| p.root == root && compose::shown(p) && !p.loading) { return; }
        TRUSTED.set(Some(root.clone()));
    }
    dispatch(win, root, snapshot, action, selection);
}

pub(super) fn create_ref(win: HWND, root: PathBuf, hash: String, tag: bool, name: String) {
    if busy() || remote::busy().is_some() { return; }
    let label = operations::label(tag);
    let question = format!("{label}?\n{}\n{hash}\n{name}\n\n{}", root.display(), remote::trust());
    if !ask::sure(unsafe { GetParent(win) }, &question, label, '\u{E73E}', false) { return; }
    if window() != win || !PROJECT.with_borrow(|p| p.root == root && view::has_bar(p)) { return; }
    dispatch(win, root, Arc::default(), Action::Reference { hash, tag, name }, 0);
}

fn dispatch(win: HWND, root: PathBuf, snapshot: Arc<Vec<u8>>, action: Action, selection: usize) {
    let h = unsafe { GetParent(win) };
    RUNNING.set(true);
    unsafe { view::sync(win); }
    let hwnd = h as isize;
    if std::thread::Builder::new().name("repo-index".into()).spawn(move || {
        let result = run(&root, &snapshot, &action);
        let reply = Reply { root, action, result, selection };
        let _ = wm::ROWS.post(hwnd, listing::Answer::Repos(Update::Local(Box::new(reply))));
    }).is_err() {
        RUNNING.set(false);
        unsafe { view::sync(win); }
        ask::tell(h, Failure::Git.text(), ask::WARNING, false);
    }
}

pub(in crate::repos) fn received(h: HWND, reply: Reply) {
    RUNNING.set(false);
    let Reply { root, action, result, selection } = reply;
    let here = super::root().is_some_and(|(path, _)| path == root);
    if here {
        if let (Ok(Done::Commit(_)), Action::Commit { message, .. }) = (&result, &action) {
            if compose::message() == *message { compose::clear(); }
        }
        if PROJECT.with_borrow(compose::shown) {
            PROJECT.with_borrow_mut(|p| p.composer.restore = Some((selection, p.top)));
        }
        refresh(h);
        side::refresh_graph(&root);
    } else if inside() { unsafe { view::sync(window()); } }
    match result {
        Err(err) => ask::tell(h, &format!("{} · {}\n{}", action.name(), root.display(), err.text()), ask::WARNING, false),
        Ok(Done::Reference) => {
            if let Action::Reference { name, .. } = &action {
                ask::tell(h, &format!("{} · {name} ✓\n{}", action.name(), root.display()), ask::DONE, false);
            }
        }
        Ok(Done::Index) => {}
        Ok(Done::Commit(id)) => {
            if let Some((branch, oid)) = id.filter(|_| here && matches!(action, Action::Commit { push: true, .. })) {
                remote::push_commit(h, root, branch, oid);
            } else {
                ask::tell(h, &format!("{}\n{}", created(), root.display()), ask::DONE, false);
            }
        }
    }
}

pub(in crate::repos) fn created() -> &'static str {
    t!("Коммит создан", "Local commit created", es: "Commit local creado", cs: "Místní commit vytvořen", ja: "ローカルコミットを作成しました", pt: "Commit local criado", zh: "已创建本地提交", de: "Lokaler Commit erstellt", fr: "Commit local créé", tr: "Yerel commit oluşturuldu", tw: "已建立本機提交", ko: "로컬 커밋 생성됨", uk: "Створено локальний коміт", ar: "تم إنشاء إيداع محلي", pl: "Utworzono lokalny commit")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn graph_actions_preserve_head_index_and_worktree() {
        let Some(git) = status::executable() else { return };
        let root = env::temp_dir().join(format!("shellite-graph-{}-{}", std::process::id(), now()));
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let own = |args: &[&str]| {
            let out = Command::new(&git).arg("-C").arg(&root).args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "-c", "commit.gpgSign=false", "-c", "core.hooksPath=NUL"]).args(args).creation_flags(0x08000000).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        own(&["init", "-b", "main"]);
        let file = root.join("guía con espacios.txt");
        for text in ["uno dos\n", "uno  dos\n", "nuevo\n"] {
            fs::write(&file, text).unwrap();
            own(&["add", "."]);
            own(&["commit", "-m", text.trim()]);
        }
        let first = own(&["rev-parse", "HEAD~2"]);
        let last = own(&["rev-parse", "HEAD"]);
        fs::write(&file, "index").unwrap();
        own(&["add", "."]);
        fs::write(&file, "local").unwrap();
        let create = |tag, name: &str, hash: &str| run(&root, &[], &Action::Reference { tag, name: name.into(), hash: hash.into() });
        for (tag, name) in [(true, "v1.0"), (false, "fix/guía")] {
            assert_eq!(create(tag, name, &first), Ok(Done::Reference));
            assert_eq!(create(tag, name, &last), Err(Failure::Reference));
            assert_eq!(create(tag, "-f", &last), Err(Failure::Reference));
            assert_eq!(create(tag, "../main", &last), Err(Failure::Reference));
            assert_eq!(own(&["rev-parse", name]), first);
        }
        let Some(Content::List(rows)) = data::read(&root, Request::History(0, None), &|| false) else { panic!() };
        let compare = |i: usize, ignore, from: &String| {
            let req = Request::Preview(rows[i].clone(), ignore, Some(from.clone()));
            let Some(Content::Patch(patch)) = data::read(&root, req, &|| false) else { panic!() };
            patch
        };
        assert!(compare(1, true, &first).lines.is_empty());
        assert_eq!(compare(1, false, &first).files[0].path, "guía con espacios.txt");
        assert!(compare(0, false, &first).lines.iter().any(|l| l.text == "+nuevo"));
        assert!(compare(2, false, &last).lines.iter().any(|l| l.text == "-nuevo"));
        assert_eq!(own(&["branch", "--show-current"]), "main");
        assert_eq!(own(&["rev-parse", "HEAD"]), last);
        assert_eq!(own(&["show", ":guía con espacios.txt"]), "index");
        assert_eq!(fs::read_to_string(file).unwrap(), "local");
    }

    #[test]
    fn only_the_displayed_index_is_committed() {
        let Some(git) = status::executable() else { return };
        let dir = env::temp_dir().join(format!("shellite-index-{}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(dir.clone());
        let repo = dir.join("work");
        fs::create_dir(&repo).unwrap();
        let own = |args: &[&str]| {
            let out = Command::new(&git).arg("-C").arg(&repo).args(args).creation_flags(0x08000000).output().unwrap();
            assert!(out.status.success(), "{args:?} {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        own(&["init", "-b", "main"]);
        own(&["config", "user.name", "Test"]);
        own(&["config", "user.email", "test@example.invalid"]);
        own(&["config", "commit.gpgSign", "false"]);
        own(&["config", "core.hooksPath", "NUL"]);
        let snapshot = || data::snapshot(&git, &repo, &|| false).unwrap();
        let toggle = |file: &str, staged: bool| {
            let Some(Content::Changes(rows, raw)) = data::read(&repo, Request::Changes, &|| false) else { panic!("no status") };
            let row = rows.iter().find(|r| matches!(r, Item::File { path, staged: s, .. } if path == file && *s == staged)).unwrap();
            assert_eq!(run(&repo, &raw, &Action::file(row).unwrap()), Ok(Done::Index));
        };
        let commit = |msg: &str| Action::Commit { message: msg.to_owned(), push: false };
        let file = "-guía [1].txt";
        fs::write(repo.join(file), "one").unwrap();
        fs::write(repo.join("-guía 1.txt"), "not staged").unwrap();
        toggle(file, false);
        assert_eq!(own(&["diff", "--cached", "--numstat"]).lines().count(), 1);
        toggle(file, true);
        assert!(own(&["diff", "--cached", "--name-only"]).is_empty());
        assert_eq!(fs::read_to_string(repo.join(file)).unwrap(), "one");
        toggle(file, false);
        fs::write(repo.join(file), "two").unwrap();
        assert_eq!(run(&repo, &snapshot(), &commit("   ")), Err(Failure::Commit));
        let result = run(&repo, &snapshot(), &commit("Título\n\nMás detalles")).unwrap();
        assert_eq!(result, Done::Commit(Some(("main".into(), own(&["rev-parse", "HEAD"])))));
        assert_eq!(own(&["show", &format!("HEAD:{file}")]), "one");
        assert_eq!(own(&["log", "-1", "--format=%B"]), "Título\n\nMás detalles");
        assert_eq!(fs::read_to_string(repo.join(file)).unwrap(), "two");
        toggle(file, false);
        let before = snapshot();
        fs::write(repo.join(file), "three").unwrap();
        toggle(file, false);
        assert_eq!(run(&repo, &before, &commit("stale")), Err(Failure::Changed));
        toggle(file, true);
        fs::write(repo.join(file), "one").unwrap();
        own(&["mv", "--", file, "renamed"]);
        toggle("renamed", true);
        assert_eq!(own(&["diff", "--cached", "--name-only"]), "");
        assert!(repo.join("renamed").is_file());
        toggle(file, false);
        assert!(!repo.join(file).exists());
        toggle(file, true);
        assert!(!repo.join(file).exists());
        toggle("renamed", false);
        fs::write(repo.join(".git/MERGE_HEAD"), own(&["rev-parse", "HEAD"])).unwrap();
        assert_eq!(run(&repo, &snapshot(), &commit("merge")), Err(Failure::State));
        assert_eq!(own(&["rev-list", "--count", "HEAD"]), "1");
    }
}
