//! Asks what to do about names that are taken, before the first file is touched. See `shellite_look::clash`.
use super::*;
use crate::ui::friendly_date;
use shellite_look::clash::{Planned, Say, plan};

pub(super) fn regular(m: &fs::Metadata) -> bool {
    m.is_file() && m.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT == 0
}

/// What goes where. Not on the thread of the window: a folder in a folder can take a while.
pub(super) fn decide(h: HWND, paths: &[PathBuf], dir: &Path, cut: bool) -> Planned {
    plan(paths, dir, cut, &mut |c| ask(h, c.new, c.old, true, c.many))
}

/// Return the indexes to copy in source order. None aborts the whole batch, not just the current file.
pub(super) fn select(taken: &[bool], mut ask: impl FnMut(usize) -> Result<Option<(bool, bool)>, String>) -> Result<Option<Vec<usize>>, String> {
    let mut all = None;
    let mut keep = Vec::new();
    for (i, &clash) in taken.iter().enumerate() {
        if clash && !match all {
            Some(copy) => copy,
            None => {
                let Some((copy, remaining)) = ask(i)? else { return Ok(None) };
                if remaining { all = Some(copy); }
                copy
            }
        } { continue; }
        keep.push(i);
    }
    Ok(Some(keep))
}

pub(super) fn prompt(h: HWND, paths: &[PathBuf], dir: &Path, taken: &[bool]) -> Result<Option<Vec<usize>>, String> {
    select(taken, |i| {
        let p = &paths[i];
        Ok(ask(h, p, &dir.join(p.file_name().expect("preflight requires file names")), false, true).map(|(say, all)| (say == Say::Replace, all)))
    })
}

/// `both`: the new one may get another name. `many`: there can be more of them.
fn ask(h: HWND, source: &Path, target: &Path, both: bool, many: bool) -> Option<(Say, bool)> {
    let keep = t!("Сохранить оба", "Keep both", ar: "الاحتفاظ بكليهما", ja: "両方を残す", pt: "Manter os dois", zh: "保留两者", cs: "Ponechat oba", es: "Conservar los dos", de: "Beide behalten", fr: "Conserver les deux", tr: "İkisini de sakla", tw: "保留兩者", ko: "둘 다 유지", uk: "Зберегти обидва", pl: "Zachowaj oba");
    let labels = [
        t!("Пропустить", "Skip", ar: "تخطي", ja: "スキップ", pt: "Ignorar", zh: "跳过", cs: "Přeskočit", es: "Omitir", de: "Überspringen", fr: "Ignorer", tr: "Atla", tw: "略過", ko: "건너뛰기", uk: "Пропустити", pl: "Pomiń"),
        t!("Заменить", "Replace", ar: "استبدال", ja: "置き換える", pt: "Substituir", zh: "替换", cs: "Nahradit", es: "Reemplazar", de: "Ersetzen", fr: "Remplacer", tr: "Değiştir", tw: "取代", ko: "바꾸기", uk: "Замінити", pl: "Zastąp"),
    ];
    let verify = t!("Применить ко всем оставшимся конфликтам", "Apply to all remaining conflicts", ar: "تطبيق على كل التعارضات المتبقية", ja: "残りの競合すべてに適用", pt: "Aplicar a todos os conflitos restantes", zh: "应用于所有剩余冲突", cs: "Použít pro všechny zbývající konflikty", es: "Aplicar a todos los conflictos restantes", de: "Auf alle verbleibenden Konflikte anwenden", fr: "Appliquer à tous les conflits restants", tr: "Kalan tüm çakışmalara uygula", tw: "套用至所有剩餘衝突", ko: "남은 모든 충돌에 적용", uk: "Застосувати до всіх решти конфліктів", pl: "Zastosuj do wszystkich pozostałych konfliktów");
    let title = t!("Файл уже существует", "File already exists", ar: "الملف موجود مسبقًا", ja: "ファイルは既に存在します", pt: "O arquivo já existe", zh: "文件已存在", cs: "Soubor již existuje", es: "El archivo ya existe", de: "Datei ist bereits vorhanden", fr: "Le fichier existe déjà", tr: "Dosya zaten var", tw: "檔案已存在", ko: "파일이 이미 있습니다", uk: "Файл уже існує", pl: "Plik już istnieje");
    // The size and the date tell which of them is the one to keep.
    let about = |p: &Path| fs::metadata(p).map(|m| format!("{}, {}", size_text(m.len()), friendly_date(m.last_write_time()))).unwrap_or_default();
    let info = format!("{}\n\n{}\n{}\n\n→ {}\n{}", source.file_name().unwrap_or_default().to_string_lossy(), source.parent().unwrap_or(source).display(), about(source), target.parent().unwrap_or(target).display(), about(target));
    use crate::ask::{Ask, Kind, WARNING, cancel, show};
    let mut buttons = vec![(labels[0], Kind::Main), (labels[1], Kind::Normal)];
    let mut says = vec![Say::Skip, Say::Replace];
    if both {
        buttons.push((keep, Kind::Normal));
        says.push(Say::Both);
    }
    buttons.push((cancel(), Kind::Normal));
    let a = show(h, &Ask { head: title, text: &info, glyph: Some(WARNING), buttons: &buttons, list: true, tick: many.then_some(verify), width: 520.0, ..Default::default() });
    a.button.and_then(|i| says.get(i).copied()).map(|say| (say, a.ticked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_every_decision_before_copying_any_file() {
        // Through the Shell folder path. No global clipboard or explorer window.
        let base = env::temp_dir().join(format!("winrust-copy-conflicts-{}", std::process::id()));
        fs::create_dir(&base).unwrap(); // never reuse or clear a directory from a prior run
        let dest = base.join("Destination");
        fs::create_dir(&dest).unwrap();
        let files = [base.join("cover.txt"), base.join("cover.log")];
        for p in &files { fs::write(p, "new").unwrap(); }
        let old = dest.join("cover.log");
        fs::write(&old, "old").unwrap();
        let shell = sh::test_provider_conflicts(&dest, &files);
        let old_bytes = fs::read(&old).unwrap();
        for p in files.iter().chain([&old]) { fs::remove_file(p).unwrap(); }
        fs::remove_dir(&dest).unwrap();
        fs::remove_dir(&base).unwrap();
        assert_eq!(shell, Some(vec![false, true]));
        assert_eq!(old_bytes, b"old");
        let taken = [false, true, true, false, true];
        for (choice, expected) in [(false, vec![0, 3]), (true, vec![0, 1, 2, 3, 4])] {
            assert_eq!(select(&taken, |i| { assert_eq!(i, 1); Ok(Some((choice, true))) }).unwrap(), Some(expected));
        }
        assert_eq!(select(&taken, |i| Ok(Some((i == 2, false)))).unwrap(), Some(vec![0, 2, 3]));
        assert_eq!(select(&taken, |i| Ok((i != 4).then_some((true, false)))).unwrap(), None);
    }
}
