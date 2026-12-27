//! The shut-down box behind Alt+F4 on the desktop (#189). Explorer shows one there, so our desktop shows its own:
//! one line per action.
use crate::{ask::{Ask, Kind, WARNING, cancel, show as put, tell}, w};
use std::{ptr, sync::atomic::{AtomicBool, Ordering::SeqCst}};
use winrust_common::{power::Action, t};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};

static OPEN: AtomicBool = AtomicBool::new(false); // one box at a time

/// Top to bottom. The first one has the focus, like in Explorer's box: Alt+F4, Enter shuts down.
const ACTIONS: [Action; 4] = [Action::ShutDown, Action::Restart, Action::Sleep, Action::SignOut];

fn label(a: Action) -> &'static str {
    match a {
        Action::ShutDown => t!("Завершение работы", "Shut down", ar: "إيقاف التشغيل", ja: "シャットダウン", pt: "Desligar", zh: "关机", es: "Apagar", de: "Herunterfahren", fr: "Arrêter", tr: "Bilgisayarı kapat", tw: "關機", uk: "Завершення роботи", pl: "Zamknij system"),
        Action::Restart => t!("Перезагрузка", "Restart", ar: "إعادة التشغيل", ja: "再起動", pt: "Reiniciar", zh: "重启", es: "Reiniciar", de: "Neu starten", fr: "Redémarrer", tr: "Yeniden başlat", tw: "重新啟動", uk: "Перезавантаження", pl: "Uruchom ponownie"),
        Action::Sleep => t!("Сон", "Sleep", ar: "السكون", ja: "スリープ", pt: "Suspender", zh: "睡眠", es: "Suspender", de: "Energie sparen", fr: "Mise en veille", tr: "Uyku", tw: "睡眠", uk: "Сон", pl: "Uśpij"),
        Action::SignOut => t!("Выйти из системы", "Sign out", ar: "تسجيل الخروج", ja: "サインアウト", pt: "Sair", zh: "注销", es: "Cerrar sesión", de: "Abmelden", fr: "Se déconnecter", tr: "Oturumu kapat", tw: "登出", uk: "Вийти із системи", pl: "Wyloguj się"),
    }
}

/// Shows the box and waits. None: cancelled.
pub(crate) fn show() -> Option<Action> {
    let heading = t!("Что должен сделать компьютер?", "What do you want the computer to do?", ar: "ماذا تريد أن يفعل الكمبيوتر؟", ja: "コンピューターの操作を選んでください", pt: "O que você deseja que o computador faça?", zh: "希望计算机做什么？", es: "¿Qué quieres que haga el equipo?", de: "Was soll der Computer tun?", fr: "Que voulez-vous faire avec l’ordinateur ?", tr: "Bilgisayar ne yapsın?", tw: "您要電腦執行什麼動作？", uk: "Що має зробити комп'ютер?", pl: "Co komputer ma zrobić?");
    let mut lines: Vec<_> = ACTIONS.iter().map(|a| (label(*a), Kind::Normal)).collect();
    lines[0].1 = Kind::Main;
    lines.push((cancel(), Kind::Normal));
    let a = Ask { head: heading, glyph: Some('\u{E7E8}'), buttons: &lines, list: true, ..Default::default() };
    ACTIONS.get(put(ptr::null_mut(), &a).button?).copied()
}

/// Opens the box, or brings the open one to the front. Returns at once: the box has its own thread, so the desktop keeps
/// working and Sleep (which returns only after wake-up) blocks nothing.
pub fn ask() {
    if OPEN.swap(true, SeqCst) {
        unsafe { SetForegroundWindow(FindWindowW(w("ShelliteAsk").as_ptr(), ptr::null())) };
        return;
    }
    std::thread::spawn(|| {
        let picked = show();
        OPEN.store(false, SeqCst); // before the action: after a sleep the box must open again at once
        let done = picked.map_or(Ok(()), |a| a.run().map_err(|e| e.to_string()));
        if let Err(e) = done {
            tell(ptr::null_mut(), &format!("{}\n{e}", t!("Не получилось.", "That did not work.", ar: "لم ينجح ذلك.", ja: "操作できませんでした。", pt: "Não foi possível concluir.", zh: "操作失败。", es: "No funcionó.", de: "Das hat nicht funktioniert.", fr: "Cette opération a échoué.", tr: "İşe yaramadı.", tw: "操作失敗。", uk: "Не вдалося.", pl: "Nie udało się.")), WARNING, true);
        }
    });
}
