//! "SHA-256 checksum" of one file, to check a download against the value on its site. The box has its own thread and no
//! owner, so the folder window keeps working; a second thread reads the file.
use crate::{ask::{Ask, DONE, Kind, WARNING, cancel}, sh, warn};
use shellite_look::ask::{Event, Next, live};
use std::{cell::OnceCell, fs::File, io, os::windows::io::AsRawHandle, path::{Path, PathBuf}, ptr, sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, mpsc}, time::Duration};
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use winrust_common::{store::sha256_read, t};

const QUIET: Duration = Duration::from_millis(400); // a file done within this time shows its result at once, no progress first
const WIDTH: f32 = 620.0; // the 64 digits on one line
const SIGN: char = '\u{E928}';

pub(crate) fn label() -> &'static str { t!("Контрольная сумма SHA-256", "SHA-256 checksum", ar: "المجموع الاختباري SHA-256", ja: "SHA-256 チェックサム", pt: "Soma de verificação SHA-256", zh: "SHA-256 校验和", es: "Suma de comprobación SHA-256", de: "SHA-256-Prüfsumme", fr: "Somme de contrôle SHA-256", tr: "SHA-256 sağlama toplamı", tw: "SHA-256 總和檢查碼", ko: "SHA-256 체크섬", uk: "Контрольна сума SHA-256", pl: "Suma kontrolna SHA-256") }

/// The SHA-256 `text` consists of, in lower case. None for anything else, also for a checksum inside other text.
fn checksum_in(text: &str) -> Option<String> {
    let text = text.trim();
    (text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())).then(|| text.to_ascii_lowercase())
}

/// From 0 to 1.
fn part(read: u64, total: u64) -> f32 {
    (read as f64 / total.max(1) as f64).min(1.0) as f32 // a file can grow while it is read
}

#[derive(Default)]
struct Job { read: AtomicU64, total: AtomicU64, cancel: AtomicBool }

/// None: cancelled.
fn hash(path: &Path, job: &Job) -> io::Result<Option<String>> {
    let mut file = File::open(path)?;
    job.total.store(file.metadata()?.len(), Relaxed);
    sha256_read(&mut file, |read| {
        job.read.store(read, Relaxed);
        !job.cancel.load(Relaxed)
    })
}

/// What there is to say once the file has been read.
struct Said { head: &'static str, text: String, sign: char, grave: bool, hash: Option<String> }

impl Said {
    fn new(head: &'static str, text: String, sign: char, grave: bool, hash: Option<String>) -> Said { Said { head, text, sign, grave, hash } }
}

fn said(name: &str, expected: Option<&str>, result: io::Result<String>) -> Said {
    let hash = match result {
        Ok(hash) => hash,
        Err(e) => return Said::new(t!("Не удалось вычислить контрольную сумму", "The checksum could not be calculated", ar: "تعذر حساب المجموع الاختباري", ja: "チェックサムを計算できませんでした", pt: "Não foi possível calcular a soma de verificação", zh: "无法计算校验和", es: "No se pudo calcular la suma de comprobación", de: "Die Prüfsumme konnte nicht berechnet werden", fr: "Impossible de calculer la somme de contrôle", tr: "Sağlama toplamı hesaplanamadı", tw: "無法計算總和檢查碼", ko: "체크섬을 계산할 수 없습니다", uk: "Не вдалося обчислити контрольну суму", pl: "Nie udało się obliczyć sumy kontrolnej"), format!("{name}\n\n{e}"), WARNING, true, None),
    };
    let own = format!("{name}\n\n{hash}");
    match expected {
        None => Said::new(label(), format!("{own}\n\n{}", t!("Чтобы проверить загрузку, скопируйте контрольную сумму с её сайта и выберите эту команду ещё раз.", "To check a download, copy the checksum from its site, then choose this command again.", ar: "للتحقق من تنزيل، انسخ المجموع الاختباري من موقعه، ثم اختر هذا الأمر مرة أخرى.", ja: "ダウンロードを確認するには、サイトのチェックサムをコピーしてから、このコマンドをもう一度選んでください。", pt: "Para verificar um download, copie a soma de verificação do site e escolha este comando novamente.", zh: "要检查下载的文件，请从其网站复制校验和，然后再次选择此命令。", es: "Para comprobar una descarga, copia la suma de comprobación de su sitio y vuelve a elegir este comando.", de: "Um einen Download zu prüfen, die Prüfsumme von der Website kopieren und diesen Befehl erneut wählen.", fr: "Pour vérifier un téléchargement, copiez la somme de contrôle depuis son site, puis choisissez à nouveau cette commande.", tr: "Bir indirmeyi denetlemek için sitesindeki sağlama toplamını kopyalayın, sonra bu komutu yeniden seçin.", tw: "若要檢查下載的檔案，請從其網站複製總和檢查碼，然後再次選擇此命令。", ko: "다운로드를 확인하려면 사이트에서 체크섬을 복사한 다음 이 명령을 다시 선택하세요.", uk: "Щоб перевірити завантаження, скопіюйте контрольну суму з його сайту й виберіть цю команду ще раз.", pl: "Aby sprawdzić pobrany plik, skopiuj sumę kontrolną z jego strony, a potem ponownie wybierz to polecenie.")), SIGN, false, Some(hash)),
        Some(e) if e == hash => Said::new(t!("Совпадает с контрольной суммой в буфере обмена", "Matches the checksum on the clipboard", ar: "يطابق المجموع الاختباري الموجود في الحافظة", ja: "クリップボードのチェックサムと一致します", pt: "Corresponde à soma de verificação na área de transferência", zh: "与剪贴板中的校验和一致", es: "Coincide con la suma de comprobación del portapapeles", de: "Stimmt mit der Prüfsumme in der Zwischenablage überein", fr: "Correspond à la somme de contrôle du Presse-papiers", tr: "Panodaki sağlama toplamıyla eşleşiyor", tw: "與剪貼簿中的總和檢查碼相符", ko: "클립보드의 체크섬과 일치합니다", uk: "Збігається з контрольною сумою в буфері обміну", pl: "Zgodna z sumą kontrolną w schowku"), own, DONE, false, Some(hash)),
        Some(e) => Said::new(t!("Не совпадает с контрольной суммой в буфере обмена", "Does not match the checksum on the clipboard", ar: "لا يطابق المجموع الاختباري الموجود في الحافظة", ja: "クリップボードのチェックサムと一致しません", pt: "Não corresponde à soma de verificação na área de transferência", zh: "与剪贴板中的校验和不一致", es: "No coincide con la suma de comprobación del portapapeles", de: "Stimmt nicht mit der Prüfsumme in der Zwischenablage überein", fr: "Ne correspond pas à la somme de contrôle du Presse-papiers", tr: "Panodaki sağlama toplamıyla eşleşmiyor", tw: "與剪貼簿中的總和檢查碼不符", ko: "클립보드의 체크섬과 일치하지 않습니다", uk: "Не збігається з контрольною сумою в буфері обміну", pl: "Niezgodna z sumą kontrolną w schowku"),
            format!("{own}\n\n{}\n{e}", t!("В буфере обмена:", "On the clipboard:", ar: "في الحافظة:", ja: "クリップボード:", pt: "Na área de transferência:", zh: "剪贴板中：", es: "En el portapapeles:", de: "In der Zwischenablage:", fr: "Dans le Presse-papiers :", tr: "Panoda:", tw: "剪貼簿中：", ko: "클립보드:", uk: "У буфері обміну:", pl: "W schowku:")), WARNING, true, Some(hash)),
    }
}

/// Returns at once: the box comes up by itself.
pub(crate) fn start(path: PathBuf) {
    std::thread::spawn(move || run(path));
}

fn run(path: PathBuf) {
    let expected = sh::clip_text_get().and_then(|text| checksum_in(&text));
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (job, (tx, done)) = (Arc::new(Job::default()), mpsc::channel());
    let reader = std::thread::spawn({
        let job = job.clone();
        move || if let Some(result) = hash(&path, &job).transpose() { let _ = tx.send(result); }
    });
    let end = OnceCell::new();
    if let Ok(r) = done.recv_timeout(QUIET) { let _ = end.set(said(&name, expected.as_deref(), r)); }

    let close = t!("Закрыть", "Close", ar: "إغلاق", ja: "閉じる", pt: "Fechar", zh: "关闭", es: "Cerrar", de: "Schließen", fr: "Fermer", tr: "Kapat", tw: "關閉", ko: "닫기", uk: "Закрити", pl: "Zamknij");
    let both = [(t!("Копировать", "Copy", ar: "نسخ", ja: "コピー", pt: "Copiar", zh: "复制", es: "Copiar", de: "Kopieren", fr: "Copier", tr: "Kopyala", tw: "複製", ko: "복사", uk: "Копіювати", pl: "Kopiuj"), Kind::Main), (close, Kind::Normal)];
    let stop = [(cancel(), Kind::Normal)];
    // Enter must not put this file's checksum over the one it was compared with: the next try would then match
    let first = usize::from(expected.is_some());
    macro_rules! page {
        ($s:expr) => {{
            let s: &Said = $s;
            let copies = s.hash.is_some();
            Ask { head: s.head, text: &s.text, glyph: Some(s.sign), grave: s.grave, buttons: if copies { &both } else { &both[1..] }, first: if copies { first } else { 0 }, width: WIDTH, ..Default::default() }
        }};
    }
    let begin = match end.get() {
        Some(s) => page!(s),
        None => Ask { head: t!("Вычисление контрольной суммы…", "Calculating the checksum…", ar: "جارٍ حساب المجموع الاختباري…", ja: "チェックサムを計算しています…", pt: "Calculando a soma de verificação…", zh: "正在计算校验和…", es: "Calculando la suma de comprobación…", de: "Prüfsumme wird berechnet…", fr: "Calcul de la somme de contrôle…", tr: "Sağlama toplamı hesaplanıyor…", tw: "正在計算總和檢查碼…", ko: "체크섬 계산 중…", uk: "Обчислення контрольної суми…", pl: "Obliczanie sumy kontrolnej…"), text: &name, glyph: Some(SIGN), buttons: &stop, progress: Some(0.0), width: WIDTH, ..Default::default() },
    };
    live(0, crate::ask::look(), crate::ui::ui_face(), &begin, false, |e| match (e, end.get()) {
        (Event::Moment, None) => match done.try_recv() {
            Ok(r) => Next::Turn(page!(end.get_or_init(|| said(&name, expected.as_deref(), r)))),
            Err(_) => Next::Progress(part(job.read.load(Relaxed), job.total.load(Relaxed))),
        },
        (Event::Moment, Some(_)) => Next::Stay,
        (Event::Button(0), Some(Said { hash: Some(hash), .. })) => match sh::clip_text(ptr::null_mut(), hash) {
            Ok(_) => Next::Close,
            Err(e) => {
                warn(ptr::null_mut(), &e.message());
                Next::Stay
            }
        },
        _ => Next::Close,
    });
    // closed before the end: stop after this piece, and do not wait for a slow drive or a cloud download to give it
    job.cancel.store(true, Relaxed);
    unsafe { CancelSynchronousIo(reader.as_raw_handle() as _) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lone_checksum_on_the_clipboard_counts() {
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(checksum_in(sum).as_deref(), Some(sum));
        assert_eq!(checksum_in(&format!(" \t{}\r\n", sum.to_uppercase())).as_deref(), Some(sum));
        for other in ["", &sum[1..], &format!("{sum}0"), &format!("{sum}  file.zip"), &sum.replace('b', "g"), &"é".repeat(32)] {
            assert_eq!(checksum_in(other), None, "{other}");
        }
    }

    #[test]
    fn progress_stays_between_0_and_1() {
        assert_eq!(part(0, 0), 0.0); // nothing read yet, size unknown
        assert_eq!(part(1, 4), 0.25);
        assert_eq!(part(u64::MAX, u64::MAX), 1.0);
        assert_eq!(part(20, 10), 1.0);
    }

    #[test]
    fn a_checksum_can_be_cancelled_and_reports_a_missing_file() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(hash(&exe, &Job::default()).unwrap().unwrap().len(), 64);
        assert_eq!(hash(&exe, &Job { cancel: true.into(), ..Default::default() }).unwrap(), None);
        assert_eq!(hash(&exe.join("missing"), &Job::default()).unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
