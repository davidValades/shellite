//! Explicit Git operations. Inspection is local; only a confirmed plan may contact the remote.
use super::*;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action { Fetch, Pull, Push }

impl Action {
    pub fn name(self) -> &'static str { match self { Self::Fetch => "Fetch", Self::Pull => "Pull", Self::Push => "Push" } }
    pub fn glyph(self) -> &'static str { match self { Self::Fetch => "\u{E72C}", Self::Pull => "\u{E74B}", Self::Push => "\u{E74A}" } }
}

#[derive(PartialEq)]
struct Plan {
    git: PathBuf,
    branch: String,
    oid: String,
    remote: String,
    target: String,
    // Used only to detect changes between confirmation and dispatch. Never print credentials.
    endpoint: String,
}

#[derive(Debug, PartialEq)]
enum Failure { Git, Tracking, Remote, Changed, Pull, Push, Fetch, Worker }
impl Failure {
    fn message(&self) -> &'static str {
        match self {
            Self::Git => t!("Git недоступен", "Cannot open this repository with Git.", es: "Git no puede abrir este repositorio.", cs: "Git nemůže otevřít repozitář.", ja: "Git でリポジトリを開けません。", pt: "O Git não pode abrir o repositório.", zh: "Git 无法打开此仓库。", de: "Git kann das Repository nicht öffnen.", fr: "Git ne peut pas ouvrir ce dépôt.", tr: "Git depoyu açamadı.", tw: "Git 無法開啟此存放庫。", ko: "Git에서 저장소를 열 수 없습니다.", uk: "Git не може відкрити репозиторій.", ar: "تعذر فتح المستودع باستخدام Git.", pl: "Git nie może otworzyć repozytorium."),
            Self::Tracking => t!("Нет отслеживаемой ветки", "Check out a branch with an upstream first.", es: "Selecciona una rama con seguimiento remoto configurado.", cs: "Vyberte větev se sledováním.", ja: "追跡先のあるブランチを選択してください。", pt: "Selecione um ramo com upstream.", zh: "请选择设置了上游的分支。", de: "Branch mit Upstream auswählen.", fr: "Sélectionnez une branche avec suivi distant.", tr: "Uzak dalı izleyen bir dal seçin.", tw: "請選擇已設定上游的分支。", ko: "업스트림이 설정된 브랜치를 선택하세요.", uk: "Виберіть гілку з налаштованим відстеженням.", ar: "اختر فرعًا يتتبع فرعًا بعيدًا.", pl: "Wybierz gałąź ze śledzeniem."),
            Self::Remote => t!("Проверьте удалённый репозиторий", "Check the remote and its URL.", es: "Comprueba el remoto y su URL. Se necesita un único destino.", cs: "Zkontrolujte vzdálené úložiště a URL.", ja: "リモートと URL を確認してください。", pt: "Verifique o remoto e a URL.", zh: "请检查远程仓库和 URL。", de: "Remote und URL prüfen.", fr: "Vérifiez le dépôt distant et son URL.", tr: "Uzak depoyu ve URL'yi kontrol edin.", tw: "請檢查遠端和網址。", ko: "원격 저장소와 URL을 확인하세요.", uk: "Перевірте віддалений репозиторій і URL.", ar: "تحقق من المستودع البعيد وعنوانه.", pl: "Sprawdź zdalne repozytorium i URL."),
            Self::Changed => t!("Ветка изменилась", "The branch or remote changed. Try again.", es: "Ha cambiado la rama o el remoto. Vuelve a intentarlo.", cs: "Větev nebo cíl se změnily. Zkuste to znovu.", ja: "ブランチまたはリモートが変更されました。再試行してください。", pt: "O ramo ou remoto mudou. Tente novamente.", zh: "分支或远程仓库已更改，请重试。", de: "Branch oder Remote geändert. Erneut versuchen.", fr: "Branche ou dépôt distant modifié. Réessayez.", tr: "Dal veya uzak depo değişti. Yeniden deneyin.", tw: "分支或遠端已變更，請重試。", ko: "브랜치 또는 원격 저장소가 변경되었습니다. 다시 시도하세요.", uk: "Гілка або репозиторій змінилися. Повторіть спробу.", ar: "تغير الفرع أو المستودع. حاول مجددًا.", pl: "Gałąź lub repozytorium uległy zmianie. Spróbuj ponownie."),
            Self::Pull => t!("Ошибка Pull", "Check access, local edits and whether a fast-forward is possible.", es: "Comprueba el acceso y los cambios locales. Pull solo permite avance rápido.", cs: "Ověřte přístup, místní změny a možnost fast-forward.", ja: "アクセス権、ローカル変更、早送りの可否を確認してください。", pt: "Verifique o acesso, as alterações locais e o avanço rápido.", zh: "请检查权限、本地修改及能否快进。", de: "Zugriff, lokale Änderungen und Fast-Forward prüfen.", fr: "Vérifiez les droits, les changements locaux et la possibilité d’une avance rapide.", tr: "Erişimi, yerel değişiklikleri ve hızlı ilerlemeyi kontrol edin.", tw: "請檢查權限、本機變更及能否快轉。", ko: "권한, 로컬 변경 사항 및 빨리 감기 가능 여부를 확인하세요.", uk: "Перевірте доступ, локальні зміни й можливість fast-forward.", ar: "تحقق من الوصول والتعديلات المحلية وإمكانية التقديم السريع.", pl: "Sprawdź dostęp, lokalne zmiany i możliwość fast-forward."),
            Self::Push => t!("Ошибка Push", "Check write access and fetch the latest changes. No force push was requested.", es: "Comprueba los permisos de escritura y actualiza las referencias con Fetch. Push se ejecuta sin forzar.", cs: "Ověřte práva zápisu a spusťte Fetch.", ja: "書き込み権限を確認し、Fetch を実行してください。", pt: "Verifique a permissão de escrita e execute Fetch.", zh: "请检查写入权限并执行 Fetch。", de: "Schreibrechte prüfen und Fetch ausführen.", fr: "Vérifiez les droits d’écriture et lancez Fetch.", tr: "Yazma iznini kontrol edip Fetch çalıştırın.", tw: "請檢查寫入權限並執行 Fetch。", ko: "쓰기 권한을 확인하고 Fetch를 실행하세요.", uk: "Перевірте права запису та виконайте Fetch.", ar: "تحقق من صلاحية الكتابة ونفّذ Fetch.", pl: "Sprawdź uprawnienia zapisu i wykonaj Fetch."),
            Self::Fetch => t!("Ошибка Fetch", "Check the connection and your Git credentials.", es: "Comprueba la conexión y tus credenciales de Git.", cs: "Ověřte připojení a přihlašovací údaje Git.", ja: "接続と Git の認証情報を確認してください。", pt: "Verifique a conexão e as credenciais do Git.", zh: "请检查连接和 Git 凭据。", de: "Verbindung und Git-Anmeldedaten prüfen.", fr: "Vérifiez la connexion et les identifiants Git.", tr: "Bağlantıyı ve Git kimlik bilgilerini kontrol edin.", tw: "請檢查連線和 Git 認證。", ko: "연결 및 Git 자격 증명을 확인하세요.", uk: "Перевірте з’єднання та облікові дані Git.", ar: "تحقق من الاتصال وبيانات اعتماد Git.", pl: "Sprawdź połączenie i dane logowania Git."),
            Self::Worker => t!("Ошибка запуска", "Could not start the operation.", es: "No se pudo iniciar la operación.", cs: "Operaci nelze spustit.", ja: "操作を開始できません。", pt: "Não foi possível iniciar a operação.", zh: "无法启动操作。", de: "Vorgang konnte nicht gestartet werden.", fr: "Impossible de démarrer l’opération.", tr: "İşlem başlatılamadı.", tw: "無法啟動作業。", ko: "작업을 시작할 수 없습니다.", uk: "Не вдалося розпочати операцію.", ar: "تعذر بدء العملية.", pl: "Nie można rozpocząć operacji."),
        }
    }
}

fn plan(root: &Path, action: Action) -> Result<Plan, Failure> {
    let git = status::executable().ok_or(Failure::Git)?;
    let read = |args: &[&str]| {
        let bytes = status::run(&git, root, args, &|| false)?.0;
        Some(String::from_utf8(bytes).ok()?.trim_end_matches(['\r', '\n']).to_owned())
    };
    if read(&["rev-parse", "--show-prefix"]).as_deref() != Some("") { return Err(Failure::Git); }
    let branch = read(&["symbolic-ref", "--quiet", "--short", "HEAD"]).unwrap_or_default();
    let oid = read(&["rev-parse", "--verify", "HEAD"]).unwrap_or_default();
    let mut remote = String::new();
    let mut target = String::new();
    if !branch.is_empty() && !oid.is_empty() {
        let refs = read(&["for-each-ref", "--format=%(upstream:remotename)%00%(upstream:remoteref)", &format!("refs/heads/{branch}")]).ok_or(Failure::Git)?;
        if let Some((r, t)) = refs.split_once('\0') { remote = r.to_owned(); target = t.to_owned(); }
    }
    if action == Action::Fetch {
        if remote.is_empty() || remote == "." { remote = "origin".into(); }
    } else if remote.is_empty() || remote == "." || !target.starts_with("refs/heads/") {
        return Err(Failure::Tracking);
    }
    if remote.starts_with('-') || remote.contains(['\n', '\r']) { return Err(Failure::Remote); }
    let endpoint = if action == Action::Push {
        read(&["remote", "get-url", "--push", "--all", &remote])
    } else { read(&["remote", "get-url", &remote]) }.ok_or(Failure::Remote)?;
    if endpoint.is_empty() || endpoint.contains(['\n', '\r']) { return Err(Failure::Remote); }
    Ok(Plan { git, branch, oid, remote, target, endpoint })
}

fn execute(root: &Path, action: Action, p: &Plan) -> Result<(), Failure> {
    if plan(root, action)? != *p { return Err(Failure::Changed); }
    // A user-initiated operation honours normal Git hooks and credential helpers.
    let mut cmd = Command::new(&p.git);
    cmd.arg("-C").arg(root).args(["--no-pager", "-c", "http.lowSpeedLimit=1", "-c", "http.lowSpeedTime=60"])
        .env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0").env("GCM_INTERACTIVE", "never")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x08000000);
    let error = match action {
        Action::Fetch => {
            cmd.args(["fetch", "--no-recurse-submodules", "--no-prune", "--", &p.remote]);
            Failure::Fetch
        }
        Action::Pull => {
            cmd.args(["pull", "--ff-only", "--no-rebase", "--no-autostash", "--no-recurse-submodules", "--", &p.remote, &p.target]);
            Failure::Pull
        }
        Action::Push => {
            cmd.args(["-c", &format!("remote.{}.mirror=false", p.remote), "push", "--no-force", "--no-follow-tags",
                      "--recurse-submodules=no", "--", &p.remote, &format!("{}:{}", p.oid, p.target)]);
            Failure::Push
        }
    };
    if cmd.status().map_err(|_| Failure::Git)?.success() { Ok(()) } else { Err(error) }
}

thread_local! {
    static BUSY: Cell<Option<Action>> = const { Cell::new(None) };
}
pub(super) fn busy() -> Option<Action> { BUSY.get() }

pub(crate) struct Reply {
    root: PathBuf,
    action: Action,
    result: Result<Option<Plan>, Failure>,
    summary: Option<status::Summary>,
    commit: Option<(String, String)>,
}

fn repaint() {
    side::dirty();
    let win = project::window();
    if !win.is_null() { unsafe { InvalidateRect(win, ptr::null(), 0); } }
}

pub(super) fn start(h: HWND, root: PathBuf, action: Action) {
    if busy().is_some() || project::local::busy() { return; }
    BUSY.set(Some(action));
    repaint();
    dispatch(h, root, action, None, None);
}

pub(super) fn push_commit(h: HWND, root: PathBuf, branch: String, oid: String) {
    BUSY.set(Some(Action::Push));
    repaint();
    dispatch(h, root, Action::Push, None, Some((branch, oid)));
}

fn prepare(root: &Path, action: Action, commit: Option<&(String, String)>) -> Result<Plan, Failure> {
    let p = plan(root, action)?;
    if commit.is_some_and(|(branch, oid)| branch != &p.branch || oid != &p.oid) { return Err(Failure::Changed); }
    Ok(p)
}

fn dispatch(h: HWND, root: PathBuf, action: Action, confirmed: Option<Plan>, commit: Option<(String, String)>) {
    let hwnd = h as isize;
    let after_commit = commit.is_some();
    if std::thread::Builder::new().name("repo-remote".into()).spawn(move || {
        let (result, summary) = match confirmed {
            None => (prepare(&root, action, commit.as_ref()).map(Some), None),
            Some(p) => {
                let result = execute(&root, action, &p).map(|_| None);
                (result, status::inspect(&p.git, &root, &|| false))
            }
        };
        let reply = Reply { root, action, result, summary, commit };
        let _ = wm::ROWS.post(hwnd, listing::Answer::Repos(Update::Remote(Box::new(reply))));
    }).is_err() {
        BUSY.set(None);
        repaint();
        ask::tell(h, &format!("{}{}", prefix(after_commit), Failure::Worker.message()), '\u{E7BA}', false);
    }
}

pub(super) fn trust() -> &'static str {
    t!("Только для доверенных репозиториев.", "Only continue if you trust this repository and its Git configuration.", es: "Continúa solo si confías en el repositorio y su configuración de Git.", cs: "Pokračujte pouze u důvěryhodného repozitáře a konfigurace Git.", ja: "リポジトリと Git 設定を信頼できる場合のみ続行してください。", pt: "Continue apenas se confiar no repositório e na configuração do Git.", zh: "仅当信任此仓库及其 Git 配置时才继续。", de: "Nur fortfahren, wenn Sie dem Repository und seiner Git-Konfiguration vertrauen.", fr: "Continuez seulement si vous faites confiance au dépôt et à sa configuration Git.", tr: "Yalnızca depoya ve Git yapılandırmasına güveniyorsanız devam edin.", tw: "僅在信任此存放庫及其 Git 設定時繼續。", ko: "저장소와 Git 설정을 신뢰할 때만 계속하세요.", uk: "Продовжуйте лише якщо довіряєте репозиторію та його конфігурації Git.", ar: "تابع فقط إذا كنت تثق بالمستودع وإعدادات Git الخاصة به.", pl: "Kontynuuj tylko wtedy, gdy ufasz repozytorium i jego konfiguracji Git.")
}

fn prefix(after_commit: bool) -> String {
    if after_commit { format!("{}\n", project::local::created()) } else { String::new() }
}

pub(super) fn received(h: HWND, reply: Reply) {
    let Reply { root, action, result, summary, commit } = reply;
    let done = prefix(commit.is_some());
    let name = action.name();
    let here = || if project::browsing() { project::root().is_some_and(|(path, _)| path == root) } else { side::graph_root().as_ref() == Some(&root) };
    if let Ok(Some(p)) = result {
        let target = p.target.strip_prefix("refs/heads/").unwrap_or("");
        let route = match action {
            Action::Fetch => p.remote.clone(),
            Action::Pull => format!("{} ← {}/{}  (fast-forward)", p.branch, p.remote, target),
            Action::Push => format!("{} → {}/{}", p.branch, p.remote, target),
        };
        let trust = trust();
        let question = format!("{done}{name}?\n{}\n{route}\n\n{trust}", root.display());
        if here() && ask::sure(h, &question, name, action.glyph().chars().next().unwrap(), action == Action::Push) && here() {
            return dispatch(h, root, action, Some(p), commit);
        }
        BUSY.set(None);
        return repaint();
    }
    BUSY.set(None);
    repaint();
    let panel = PANEL.get();
    if !panel.is_null() {
        PAGE.with_borrow_mut(|page| {
            let Some(i) = page.catalog.as_ref().and_then(|c| c.rows.iter().position(|r| r.path == root)) else { return };
            if let Some(state) = summary {
                page.checks[i] = Check::Done(state);
                unsafe { view::status_changed(panel, page, i); }
            }
        });
    } else if project::root().is_some_and(|(path, _)| path == root) {
        project::refresh(h);
    }
    side::refresh_graph(&root);
    let (msg, glyph) = match result {
        Err(err) => (err.message(), '\u{E7BA}'),
        _ => (t!("Готово", "Completed", es: "Operación completada", cs: "Hotovo", ja: "完了", pt: "Concluído", zh: "已完成", de: "Abgeschlossen", fr: "Terminé", tr: "Tamamlandı", tw: "已完成", ko: "완료", uk: "Виконано", ar: "اكتملت العملية", pl: "Ukończono"), '\u{E73E}'),
    };
    ask::tell(h, &format!("{done}{name} · {msg}\n{}", root.display()), glyph, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_only_the_confirmed_branch_and_refuse_divergence() {
        let Some(git) = status::executable() else { return };
        let dir = env::temp_dir().join(format!("shellite sync {}-{}", std::process::id(), now()));
        fs::create_dir(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(dir.clone());
        let local = dir.join("work");
        let peer = dir.join("peer");
        let origin = dir.join("origin.git");
        let run = |cwd: &Path, args: &[&str]| {
            let out = Command::new(&git).arg("-C").arg(cwd).args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "-c", "commit.gpgSign=false", "-c", "core.hooksPath=NUL"]).args(args).creation_flags(0x08000000).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap()
        };
        run(&dir, &["init", "--bare", "-b", "main", "origin.git"]);
        run(&dir, &["clone", "origin.git", "work"]);
        run(&local, &["commit", "--allow-empty", "-m", "base"]);
        run(&local, &["push", "-u", "origin", "main"]);
        run(&dir, &["clone", "origin.git", "peer"]);
        run(&local, &["branch", "-m", "local"]);
        let sync = |a| execute(&local, a, &plan(&local, a).unwrap());
        let head = |cwd: &Path| run(cwd, &["rev-parse", "HEAD"]);
        let initial = head(&local);
        run(&peer, &["commit", "--allow-empty", "-m", "upstream"]);
        run(&peer, &["push"]);
        sync(Action::Fetch).unwrap();
        assert_eq!(head(&local), initial);
        assert_eq!(run(&local, &["rev-parse", "origin/main"]), head(&peer));
        sync(Action::Pull).unwrap();
        assert_eq!(head(&local), head(&peer));
        let previous = plan(&local, Action::Push).unwrap();
        let pin = (previous.branch.clone(), previous.oid.clone());
        assert!(prepare(&local, Action::Push, Some(&pin)).is_ok());
        let other = ("other".to_string(), previous.oid.clone());
        assert!(matches!(prepare(&local, Action::Push, Some(&other)), Err(Failure::Changed)));
        run(&local, &["commit", "--allow-empty", "-m", "outgoing"]);
        assert!(matches!(prepare(&local, Action::Push, Some(&pin)), Err(Failure::Changed)));
        assert_eq!(execute(&local, Action::Push, &previous), Err(Failure::Changed));
        sync(Action::Push).unwrap();
        assert_eq!(head(&origin), head(&local));
        run(&peer, &["pull", "--ff-only"]);
        run(&peer, &["commit", "--allow-empty", "-m", "other"]);
        run(&peer, &["push"]);
        run(&local, &["commit", "--allow-empty", "-m", "diverged"]);
        let old = head(&local);
        assert_eq!(sync(Action::Pull), Err(Failure::Pull));
        assert_eq!(head(&local), old);
        assert_eq!(sync(Action::Push), Err(Failure::Push));
        assert_eq!(head(&local), old);
        assert_eq!(head(&origin), head(&peer));
        run(&local, &["checkout", "--detach"]);
        assert!(matches!(plan(&local, Action::Push), Err(Failure::Tracking)));
        assert!(matches!(plan(&local, Action::Pull), Err(Failure::Tracking)));
    }
}
