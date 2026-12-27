use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::{Path, PathBuf}};
use windows::{core::*, Win32::{Foundation::*, System::{Com::*, DataExchange::RegisterClipboardFormatW, Ole::*, SystemServices::MODIFIERKEYS_FLAGS}, UI::Shell::*}};
use winrust_common::{t, tf};
use super::{Op, Outcome, DeleteResult, Deleted, DeleteSink, failed, finish, perform, is_portable, portable::ITEMS, clip::{Pidls, preferred_drop_effect}, rename_sink::{self, RenameSink, Report}};

pub(super) fn wide(p: &PathBuf) -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() }

/// The shell item of a path: a file, or something on a phone (listed before).
pub(super) fn item(p: &PathBuf) -> Result<IShellItem> {
    match ITEMS.with_borrow(|m| m.get(p).cloned()) {
        Some(it) => Ok(it),
        None if crate::exact::beyond_shell(p) => Err(Error::new(E_INVALIDARG, t!("Имя кончается точкой или пробелом либо зарезервировано, и Windows не может работать с этим файлом. Переименуйте его (F2) или удалите насовсем (Shift+Delete).", "The name ends in a dot or a space, or is reserved, and Windows cannot work with this file. Rename it (F2) or delete it for good (Shift+Delete).", ar: "ينتهي الاسم بنقطة أو مسافة، أو أنه محجوز، ولا يستطيع Windows التعامل مع هذا الملف. أعد تسميته (F2) أو احذفه نهائيًا (Shift+Delete).", ja: "名前の末尾がピリオドか空白、または予約名のため、Windows はこのファイルを扱えません。名前を変更する (F2) か、完全に削除 (Shift+Delete) してください。", pt: "O nome termina com ponto ou espaço, ou é reservado, e o Windows não consegue usar este arquivo. Renomeie-o (F2) ou exclua-o definitivamente (Shift+Delete).", zh: "名称以句点或空格结尾，或为保留名称，Windows 无法处理此文件。请重命名 (F2) 或永久删除 (Shift+Delete)。", es: "El nombre termina en punto o espacio, o está reservado, y Windows no puede usar este archivo. Cámbiale el nombre (F2) o elimínalo definitivamente (Shift+Supr).", de: "Der Name endet mit einem Punkt oder Leerzeichen oder ist reserviert; Windows kann mit dieser Datei nicht arbeiten. Benennen Sie sie um (F2) oder löschen Sie sie endgültig (Umschalt+Entf).", fr: "Le nom se termine par un point ou une espace, ou il est réservé : Windows ne peut pas utiliser ce fichier. Renommez-le (F2) ou supprimez-le définitivement (Maj+Suppr).", tr: "Ad nokta veya boşlukla bitiyor ya da ayrılmış; Windows bu dosyayla çalışamaz. Yeniden adlandırın (F2) veya kalıcı olarak silin (Shift+Delete).", tw: "名稱以句點或空格結尾，或為保留名稱，Windows 無法處理此檔案。請重新命名 (F2) 或永久刪除 (Shift+Delete)。", uk: "Ім’я закінчується крапкою чи пробілом або зарезервоване, і Windows не може працювати з цим файлом. Перейменуйте його (F2) або видаліть назавжди (Shift+Delete).", pl: "Nazwa kończy się kropką lub spacją albo jest zastrzeżona i Windows nie może pracować z tym plikiem. Zmień jego nazwę (F2) lub usuń go trwale (Shift+Delete)."))),
        None => unsafe { SHCreateItemFromParsingName(PCWSTR(wide(p).as_ptr()), None) },
    }
}

fn has_format(data: &IDataObject, name: PCWSTR) -> bool {
    unsafe {
        let fmt = FORMATETC { cfFormat: RegisterClipboardFormatW(name) as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        data.QueryGetData(&fmt) == S_OK
    }
}

pub(super) fn has_virtual_files(data: &IDataObject) -> bool {
    has_format(data, w!("FileGroupDescriptorW")) || has_format(data, w!("FileGroupDescriptor"))
}

/// Pastes clipboard items without filesystem paths: shell items from portable devices (#160)
/// and virtual files such as RDP clipboard transfers (`FileGroupDescriptorW` + `FileContents`, #617).
pub fn paste_items(h: *mut c_void, to: &PathBuf) -> Outcome {
    unsafe {
        let data = match OleGetClipboard() { Ok(d) => d, Err(e) => return Outcome::Failed(super::why(&e)) };
        match paste_data_object(HWND(h), &data, to) {
            Ok(true) => Outcome::Done,
            Ok(false) => Outcome::Cancelled,
            Err(e) => Outcome::Failed(super::why(&e)),
        }
    }
}

/// Ok(true) = done, Ok(false) = cancelled in a Shell prompt.
pub(super) fn paste_data_object(h: HWND, data: &IDataObject, to: &PathBuf) -> Result<bool> {
    unsafe {
        let dest = item(to)?;
        let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        fo.SetOwnerWindow(h)?;
        fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)?; // a taken name is asked about, like Explorer (#433)
        if fo.CopyItems(data, &dest).is_ok() {
            fo.PerformOperations()?;
            return Ok(!fo.GetAnyOperationsAborted()?.as_bool());
        }
        if has_virtual_files(data) {
            drop_onto_folder(h, data, &dest)?;
            return Ok(true);
        }
        Err(DV_E_FORMATETC.into())
    }
}

/// Delegates a virtual clipboard data object (e.g. `FileGroupDescriptorW` + `FileContents` from RDP)
/// to the destination folder's own shell `IDropTarget`, matching Explorer's Paste path.
pub(super) fn drop_onto_folder(h: HWND, data: &IDataObject, dest: &IShellItem) -> Result<()> {
    unsafe {
        let folder: IShellFolder = dest.BindToHandler(None, &BHID_SFObject)?;
        let target: IDropTarget = folder.CreateViewObject(h)?;
        let mut eff = preferred_drop_effect(data)
            .map(|v| DROPEFFECT(v & (DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0)))
            .filter(|&e| e != DROPEFFECT_NONE)
            .unwrap_or(DROPEFFECT_COPY | DROPEFFECT_MOVE);
        target.DragEnter(data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut eff)?;
        if eff == DROPEFFECT_NONE {
            let _ = target.DragLeave();
            return Err(E_FAIL.into());
        }
        target.Drop(data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut eff)
    }
}

// Use the provider's file names, not display labels (which can hide extensions) or parsing IDs.
fn provider_conflicts(folder: &IShellItem, paths: &[PathBuf]) -> Option<Vec<bool>> { unsafe {
    use std::collections::HashMap;
    use windows::Win32::System::SystemServices::SFGAO_FOLDER;
    const FILE_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x41cf5ae0_f75a_4806_bd87_59c7d9248eb9), pid: 100 }; // System.FileName
    let sources: Vec<_> = paths.iter().map(|p| {
        (p.is_absolute() && crate::copy_conflicts::regular(&std::fs::symlink_metadata(p).ok()?)).then_some(())?;
        p.file_name()?.to_str()
    }).collect::<Option<_>>()?;
    let sf: IShellFolder = folder.BindToHandler(None, &BHID_SFObject).ok()?;
    let flags = SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0 | SHCONTF_INCLUDEHIDDEN.0 | SHCONTF_INCLUDESUPERHIDDEN.0;
    let mut iter = None;
    let hr = sf.EnumObjects(HWND::default(), flags as u32, &mut iter);
    if hr == S_FALSE && iter.is_none() { return Some(vec![false; paths.len()]); }
    if hr != S_OK { return None; }
    let iter = iter?;
    let mut names = HashMap::with_capacity(sources.len());
    for &source in &sources {
        if names.insert(source.to_lowercase(), (source, false)).is_some() { return None; }
    }
    loop {
        let mut pidls = Pidls(vec![std::ptr::null_mut(); 32]);
        let mut n = 0;
        let hr = iter.Next(&mut pidls.0, Some(&mut n));
        let n = n as usize;
        // A Shell folder may return a short, nonempty S_OK batch. Only S_FALSE marks the end.
        if !((hr == S_OK && (1..=pidls.0.len()).contains(&n)) || (hr == S_FALSE && n < pidls.0.len())) { return None; }
        for &pidl in &pidls.0[..n] {
            if pidl.is_null() { return None; }
            let child: IShellItem2 = SHCreateItemWithParent(None, &sf, pidl).ok()?;
            let value = child.GetString(&FILE_NAME).ok()?;
            if value.is_null() { return None; }
            let name = value.to_string();
            CoTaskMemFree(Some(value.0.cast()));
            let name = name.ok()?;
            if Path::new(&name).file_name()?.to_str()? != name { return None; }
            if let Some((source, taken)) = names.get_mut(&name.to_lowercase()) {
                if *taken || *source != name || child.GetAttributes(SFGAO_FOLDER).ok()?.contains(SFGAO_FOLDER) { return None; }
                *taken = true;
            }
        }
        if hr == S_FALSE { break; } // Never use a partial result after an error.
    }
    Some(sources.into_iter().map(|source| names[&source.to_lowercase()].1).collect())
} }

#[cfg(test)]
pub fn test_provider_conflicts(dir: &PathBuf, files: &[PathBuf]) -> Option<Vec<bool>> { unsafe {
    OleInitialize(None).unwrap();
    let result = item(dir).ok().and_then(|d| provider_conflicts(&d, files));
    OleUninitialize();
    result
} }

/// Copy / move into `to`, or erase. Must not be called while ST is borrowed (the shell pumps messages).
/// A name that is taken in `to` gets Explorer's own box (replace, skip, decide for each); a copy into the folder it came
/// from still becomes "name - Copy". Renaming every clash on the quiet doubled folders and left the old file under the
/// name people open (#433).
pub fn fileop(h: *mut c_void, op: Op, from: &[PathBuf], to: &PathBuf) -> Outcome {
    tracked_fileop(h, op, from, to, None)
}

pub(crate) fn tracked_fileop(h: *mut c_void, op: Op, from: &[PathBuf], to: &PathBuf, tracker: Option<&crate::undo::copies::Tracker>) -> Outcome {
    unsafe {
        let run = || -> Result<IFileOperation> {
            let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            fo.SetOwnerWindow(HWND(h))?;
            fo.SetOperationFlags(match op {
                Op::Erase => FOF_NOCONFIRMATION, // no undo; whoever calls this has asked already
                _ => FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR,
            })?;
            let dest = if matches!(op, Op::Erase) { None } else { Some(item(to)?) };
            let mut selected = None;
            if let Some(d) = dest.as_ref().filter(|_| matches!(op, Op::Copy) && is_portable(to)) {
                if let Some(taken) = provider_conflicts(d, from) {
                    let keep = crate::copy_conflicts::prompt(h, from, to, &taken).map_err(|msg| {
                        crate::actions::warn(h, &msg);
                        Error::from(E_ABORT)
                    })?;
                    selected = Some(keep.filter(|k| !k.is_empty()).ok_or(E_ABORT)?);
                }
            }
            for (i, p) in from.iter().enumerate() {
                if selected.as_ref().is_some_and(|keep| keep.binary_search(&i).is_err()) { continue; }
                let it = item(p)?;
                match (op, &dest) {
                    (Op::Copy, Some(d)) => fo.CopyItem(&it, d, PCWSTR::null(), None)?,
                    (Op::Move, Some(d)) => fo.MoveItem(&it, d, PCWSTR::null(), None)?,
                    _ => fo.DeleteItem(&it, None)?,
                }
            }
            Ok(fo)
        };
        match run() {
            Ok(fo) => super::copy_sink::run(fo, to, tracker),
            Err(e) => failed(e),
        }
    }
}

/// Does what was decided about names that were taken.
pub fn carry_out(h: *mut c_void, plan: &shellite_look::clash::Plan, cut: bool) -> Outcome {
    match unsafe { shellite_look::clash::perform(plan, cut, h as isize, None) } {
        Ok(true) => Outcome::Done,
        Ok(false) => Outcome::Cancelled,
        Err(e) => failed(e),
    }
}

/// Moves one item to an exact destination path through the shell. Using the destination's name directly avoids
/// a staging move under the source's current name, which may already exist in the destination folder.
pub fn move_as(h: *mut c_void, from: &Path, to: &Path) -> Outcome {
    unsafe {
        let run = || -> Result<IFileOperation> {
            let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            fo.SetOwnerWindow(HWND(h))?;
            fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)?;
            let dest = item(&to.parent().ok_or_else(Error::empty)?.to_path_buf())?;
            let name = to.file_name().ok_or_else(Error::empty)?;
            let name: Vec<u16> = name.encode_wide().chain([0]).collect();
            fo.MoveItem(&item(&from.to_path_buf())?, &dest, PCWSTR(name.as_ptr()), None)?;
            Ok(fo)
        };
        match run() {
            Ok(fo) => perform(fo),
            Err(e) => Outcome::Failed(super::why(&e)),
        }
    }
}

/// Copies one item to an exact destination path through the shell (used when redoing a paste).
pub fn copy_as(h: *mut c_void, from: &Path, to: &Path) -> Outcome {
    tracked_copy_as(h, from, to, None)
}

pub(crate) fn tracked_copy_as(h: *mut c_void, from: &Path, to: &Path, tracker: Option<&crate::undo::copies::Tracker>) -> Outcome {
    unsafe {
        let run = || -> Result<IFileOperation> {
            let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            fo.SetOwnerWindow(HWND(h))?;
            fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)?;
            let dest = item(&to.parent().ok_or_else(Error::empty)?.to_path_buf())?;
            let name = to.file_name().ok_or_else(Error::empty)?;
            let name: Vec<u16> = name.encode_wide().chain([0]).collect();
            fo.CopyItem(&item(&from.to_path_buf())?, &dest, PCWSTR(name.as_ptr()), None)?;
            Ok(fo)
        };
        match run() {
            Ok(fo) => super::copy_sink::run(fo, to.parent().unwrap(), tracker),
            Err(e) => Outcome::Failed(super::why(&e)),
        }
    }
}

/// Delete to the Recycle Bin with a progress sink, so the undo record knows exactly which items succeeded and
/// where the shell put them without scanning every drive twice. What the bin does not take is asked about.
pub fn delete_recycle(h: *mut c_void, from: &PathBuf, job: std::sync::Arc<crate::jobs::Progress>) -> DeleteResult {
    use std::sync::atomic::Ordering::Relaxed;
    let mut result = DeleteResult { outcome: Outcome::Cancelled, new_paths: vec![], deleted: vec![], locked: None };
    if shellite_look::bin::takes(from) {
        let refused;
        (result, refused) = delete_once(h, from, job.clone(), false);
        if !refused { return result; }
    }
    if !job.for_good.load(Relaxed) {
        let name = from.file_name().unwrap_or(from.as_os_str()).to_string_lossy();
        let Some(all) = for_good(h, &name, job.total_files.load(Relaxed) > 1) else {
            return DeleteResult { outcome: Outcome::Cancelled, ..result };
        };
        job.for_good.store(all, Relaxed);
    }
    delete_once(h, from, job, true).0
}

/// The question about something that the bin does not take. Some: yes, and whether that is meant for the others too.
fn for_good(h: *mut c_void, name: &str, many: bool) -> Option<bool> {
    use crate::ask::{Ask, BIN, Kind, cancel, delete, show};
    let head = tf!("Удалить «{name}» насовсем?", "Delete “{name}” for good?", ar: "هل تريد حذف «{name}» نهائيًا؟", ja: "「{name}」を完全に削除しますか?", pt: "Excluir “{name}” definitivamente?", zh: "永久删除“{name}”？", cs: "Trvale odstranit „{name}“?", es: "¿Eliminar «{name}» para siempre?", de: "„{name}“ endgültig löschen?", fr: "Supprimer définitivement « {name} » ?", tr: "“{name}” kalıcı olarak silinsin mi?", tw: "永久刪除「{name}」？", ko: "“{name}”을(를) 영구적으로 삭제할까요?", uk: "Видалити «{name}» назавжди?", pl: "Usunąć „{name}” na zawsze?");
    let text = t!("Корзина его не примет: он слишком велик, или на этом диске её нет.", "The Recycle Bin does not take it: it is too large, or this drive has none.", ar: "لا تقبله سلة المحذوفات: إنه كبير جدًا، أو لا توجد سلة على محرك الأقراص هذا.", ja: "ごみ箱に入れられません。大きすぎるか、このドライブにごみ箱がありません。", pt: "A Lixeira não o aceita: é grande demais, ou esta unidade não tem Lixeira.", zh: "回收站无法接收它：它太大，或此驱动器没有回收站。", cs: "Koš ji nepřijme: je příliš velká, nebo tato jednotka koš nemá.", es: "La papelera no lo admite: es demasiado grande, o esta unidad no tiene.", de: "Der Papierkorb nimmt es nicht: Es ist zu groß, oder dieses Laufwerk hat keinen.", fr: "La Corbeille ne l’accepte pas : il est trop volumineux, ou ce lecteur n’en a pas.", tr: "Geri Dönüşüm Kutusu bunu almıyor: çok büyük ya da bu sürücüde kutu yok.", tw: "資源回收筒無法接收它：它太大，或此磁碟機沒有資源回收筒。", ko: "휴지통에 넣을 수 없습니다. 너무 크거나 이 드라이브에 휴지통이 없습니다.", uk: "Кошик його не прийме: він завеликий, або на цьому диску його немає.", pl: "Kosz go nie przyjmie: jest za duży albo ten dysk nie ma kosza.");
    let same = t!("Так же для остальных", "Do the same for the others", ar: "تطبيق ذلك على البقية", ja: "残りにも適用", pt: "Fazer o mesmo com os outros", zh: "对其余项目执行相同操作", cs: "Stejně i pro ostatní", es: "Hacer lo mismo con los demás", de: "Für die übrigen ebenso", fr: "Faire de même pour les autres", tr: "Diğerleri için de aynısını yap", tw: "對其餘項目執行相同動作", ko: "나머지에도 똑같이 적용", uk: "Так само для решти", pl: "Tak samo dla pozostałych");
    let a = show(h as _, &Ask { head: &head, text, glyph: Some(BIN), grave: true, buttons: &[(delete(), Kind::Danger), (cancel(), Kind::Normal)], first: 1, tick: many.then_some(same), ..Default::default() });
    (a.button == Some(0)).then_some(a.ticked)
}

/// The second answer: the bin would not have taken it, and it is still there.
fn delete_once(h: *mut c_void, from: &PathBuf, job: std::sync::Arc<crate::jobs::Progress>, for_good: bool) -> (DeleteResult, bool) {
    let items = std::sync::Arc::new(std::sync::Mutex::new(Deleted::default()));
    unsafe {
        let run = || -> Result<IFileOperation> {
            let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            fo.SetOwnerWindow(HWND(h))?;
            // The job owns errors and progress, but never approves elevation. Whatever has to be asked, we have asked.
            // Whatever we have overlooked, Windows still asks about itself.
            let undo = if for_good { FILEOPERATION_FLAGS(0) } else { FOF_ALLOWUNDO | FOF_WANTNUKEWARNING };
            fo.SetOperationFlags(undo | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOFX_EARLYFAILURE | FOFX_SHOWELEVATIONPROMPT)?;
            fo.DeleteItem(&item(from)?, None)?;
            let sink: IFileOperationProgressSink = DeleteSink { items: items.clone(), job, for_good }.into();
            let cookie = fo.Advise(&sink)?;
            let result = fo.PerformOperations();
            let _ = fo.Unadvise(cookie);
            result?;
            Ok(fo)
        };
        let result = run();
        let Deleted { deleted, new_paths, failure, refused } = std::mem::take(&mut *items.lock().unwrap());
        // PerformOperations may return S_OK despite a failing PostDeleteItem.
        let (outcome, locked) = match (failure, result) {
            (Some((hr, path)), _) if crate::in_use::locked(hr.0) =>
                (failed(Error::from_hresult(hr)), Some(path.unwrap_or_else(|| from.clone()))),
            (_, Err(e)) if crate::in_use::locked(e.code().0) => (failed(e), Some(from.clone())),
            (Some((hr, _)), _) => (failed(Error::from_hresult(hr)), None),
            (_, Err(e)) => (failed(e), None),
            (_, Ok(fo)) => (finish(&fo, Ok(())), None),
        };
        (DeleteResult { outcome, new_paths, deleted, locked }, refused)
    }
}

mod extension;

/// Flags for single-item Shell renames. `FOF_SILENT` suppresses the progress dialog (like Explorer) so
/// Windows 11 26H2 shows the native "Rename File" confirmation on name collisions instead of failing inside
/// `OperationStatusWindow` with `0x80070057` (`E_INVALIDARG`, #3014), while keeping "File In Use", folder merge
/// and UAC prompts intact.
const RENAME_FLAGS: FILEOPERATION_FLAGS = FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 | FOF_SILENT.0 | FOFX_SHOWELEVATIONPROMPT.0);

/// Rename through the shell: a file in use gets its "Try again" box and a taken name is asked about (#385).
/// Returns the name the item has now, which can be another one than `new` (see `rename_sink::result`).
/// Like `fileop`, not while ST is borrowed.
pub fn rename(h: *mut c_void, from: &PathBuf, new: &str) -> (Outcome, Option<String>) {
    // Without a window there is nobody to ask, and what the shell does not take as a name it has to say itself.
    if h.is_null() || !from.is_absolute() || crate::exact::beyond_shell(from) || Path::new(new).file_name() != Some(new.as_ref()) || new.ends_with(['.', ' ']) {
        return rename_with(h, from, new, RENAME_FLAGS);
    }
    let Ok(is) = std::fs::symlink_metadata(from) else { return rename_with(h, from, new, RENAME_FLAGS) };
    use crate::ask::{WARNING, sure};
    let (mut new, to) = (new.to_string(), from.with_file_name(new));
    if std::fs::symlink_metadata(&to).is_ok() && !crate::jobs::is_itself(from, &to) {
        let other = shellite_look::clash::free(to.parent().unwrap_or(&to), &new, is.is_dir(), &Default::default());
        let text = tf!("«{new}» уже есть. Назвать «{other}»?", "“{new}” is already there. Call it “{other}”?", ar: "«{new}» موجود بالفعل. هل تريد تسميته «{other}»؟", ja: "「{new}」は既にあります。「{other}」にしますか?", pt: "“{new}” já existe. Chamar de “{other}”?", zh: "“{new}”已存在。改为“{other}”？", cs: "„{new}“ už existuje. Pojmenovat „{other}“?", es: "«{new}» ya existe. ¿Lo llamo «{other}»?", de: "„{new}“ gibt es schon. „{other}“ nennen?", fr: "« {new} » existe déjà. L’appeler « {other} » ?", tr: "“{new}” zaten var. Adı “{other}” olsun mu?", tw: "「{new}」已存在。改為「{other}」？", ko: "“{new}”이(가) 이미 있습니다. “{other}”(으)로 할까요?", uk: "«{new}» вже є. Назвати «{other}»?", pl: "„{new}” już istnieje. Nazwać „{other}”?");
        if !sure(h as _, &text, t!("Переименовать", "Rename", ar: "إعادة تسمية", ja: "名前の変更", pt: "Renomear", zh: "重命名", cs: "Přejmenovat", es: "Cambiar nombre", de: "Umbenennen", fr: "Renommer", tr: "Yeniden adlandır", tw: "重新命名", ko: "이름 바꾸기", uk: "Перейменувати", pl: "Zmień nazwę"), WARNING, false) {
            return (Outcome::Cancelled, None);
        }
        new = other;
    }
    let end = |p: &Path| p.extension().map(|e| e.to_ascii_lowercase());
    let mut flags = RENAME_FLAGS;
    if is.is_file() && from.extension().is_some() && end(from) != end(Path::new(&new)) && winrust_common::reg::get_dword(r"HKCU\Software\WinRust\Enhancements", "SkipExtensionWarning").unwrap_or(0) == 0 {
        let text = t!("Изменить расширение? Возможно, файл потом не откроется.", "Change the extension? The file may not open afterwards.", ar: "هل تريد تغيير الامتداد؟ قد لا يُفتح الملف بعد ذلك.", ja: "拡張子を変更しますか? ファイルが開けなくなることがあります。", pt: "Alterar a extensão? O arquivo pode não abrir depois.", zh: "更改扩展名？文件之后可能无法打开。", cs: "Změnit příponu? Soubor se pak nemusí otevřít.", es: "¿Cambiar la extensión? Puede que el archivo luego no se abra.", de: "Die Endung ändern? Die Datei lässt sich danach vielleicht nicht öffnen.", fr: "Modifier l’extension ? Le fichier pourrait ne plus s’ouvrir.", tr: "Uzantı değiştirilsin mi? Dosya sonra açılmayabilir.", tw: "變更副檔名？檔案之後可能無法開啟。", ko: "확장명을 바꿀까요? 파일이 열리지 않을 수 있습니다.", uk: "Змінити розширення? Файл потім може не відкритися.", pl: "Zmienić rozszerzenie? Plik może się potem nie otworzyć.");
        if !sure(h as _, text, t!("Изменить", "Change", ar: "تغيير", ja: "変更", pt: "Alterar", zh: "更改", cs: "Změnit", es: "Cambiar", de: "Ändern", fr: "Modifier", tr: "Değiştir", tw: "變更", ko: "바꾸기", uk: "Змінити", pl: "Zmień"), WARNING, false) {
            return (Outcome::Cancelled, None);
        }
        if extension::change_extension(from, &new) { return (Outcome::Done, Some(new)); }
        flags |= FOF_NOCONFIRMATION;
    }
    rename_with(h, from, &new, flags)
}

pub(super) fn rename_with(h: *mut c_void, from: &PathBuf, new: &str, flags: FILEOPERATION_FLAGS) -> (Outcome, Option<String>) {
    if crate::exact::beyond_shell(from) {
        return match crate::exact::rename_in_place(from, new) {
            Ok(name) => (Outcome::Done, Some(name)),
            Err(e) => (Outcome::Failed(e.to_string()), None),
        };
    }
    if winrust_common::reg::get_dword(r"HKCU\Software\WinRust\Enhancements", "SkipExtensionWarning").unwrap_or(0) != 0
        && extension::change_extension(from, new) {
        return (Outcome::Done, Some(new.to_string()));
    }
    let report = Report::default();
    let sink: IFileOperationProgressSink = RenameSink(report.clone()).into();
    unsafe {
        let run = || -> Result<IFileOperation> {
            let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            fo.SetOwnerWindow(HWND(h))?;
            fo.SetOperationFlags(flags)?;
            fo.RenameItem(&item(from)?, PCWSTR(wide(&PathBuf::from(new)).as_ptr()), &sink)?;
            Ok(fo)
        };
        match run() {
            Ok(fo) => rename_sink::result(perform(fo), new, report.take()),
            Err(e) => (Outcome::Failed(super::why(&e)), None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(format!(r"\\?\{}", self.0.display())); }
    }

    #[test]
    fn rename_with_propagates_trimmed_name_and_errors_for_beyond_shell() {
        let d = TempDir(std::env::temp_dir().join(format!("winrust-fileop-exact-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(format!(r"\\?\{}", d.0.display()));
        std::fs::create_dir_all(&d.0).unwrap();

        let src = d.0.join("foo.");
        let taken = d.0.join("taken");
        std::fs::write(crate::exact::exact(&src), "dot").unwrap();
        std::fs::write(&taken, "kept").unwrap();

        let (outcome, name) = rename_with(std::ptr::null_mut(), &src, "taken. ", FOF_NO_UI);
        assert!(matches!(outcome, Outcome::Failed(ref e) if !e.is_empty()), "expected Failed, got {outcome:?}");
        assert_eq!(name, None);
        assert_eq!(crate::exact::read(&src).unwrap(), b"dot");
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "kept");

        let (outcome, name) = rename_with(std::ptr::null_mut(), &src, "bar. ", FOF_NO_UI);
        assert_eq!((outcome, name), (Outcome::Done, Some("bar".to_string())));
        assert!(crate::exact::symlink_metadata(&src).is_err());
        assert_eq!(std::fs::read_to_string(d.0.join("bar")).unwrap(), "dot");
    }

    #[test]
    fn rename_flags_avoid_progress_window_while_keeping_prompts() {
        assert_ne!(RENAME_FLAGS.0 & FOF_ALLOWUNDO.0, 0);
        assert_ne!(RENAME_FLAGS.0 & FOF_SILENT.0, 0);
        assert_ne!(RENAME_FLAGS.0 & FOFX_SHOWELEVATIONPROMPT.0, 0);
        assert_eq!(RENAME_FLAGS.0 & FOF_NOCONFIRMATION.0, 0);
        assert_eq!(RENAME_FLAGS.0 & FOF_NOERRORUI.0, 0);
    }

    #[test]
    fn bat_file_rename_handles_free_case_extension_and_collision() {
        unsafe { OleInitialize(None).unwrap() };
        let d = TempDir(std::env::temp_dir().join(format!("winrust-fileop-bat-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&d.0);
        std::fs::create_dir_all(&d.0).unwrap();

        let bat = d.0.join("Grammar Correct (2).bat");
        let start = d.0.join("Start.bat");
        std::fs::write(&bat, "@echo off\r\necho a\r\n").unwrap();
        std::fs::write(&start, "@echo off\r\necho start\r\n").unwrap();

        // Free rename with production RENAME_FLAGS (no dialog shown)
        let renamed = d.0.join("script.bat");
        assert_eq!(rename(std::ptr::null_mut(), &bat, "script.bat"), (Outcome::Done, Some("script.bat".into())));
        assert!(!bat.exists() && renamed.is_file());

        // Case-only rename with production RENAME_FLAGS
        assert_eq!(rename(std::ptr::null_mut(), &renamed, "Script.bat"), (Outcome::Done, Some("Script.bat".into())));
        let actual: Vec<_> = std::fs::read_dir(&d.0).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(actual.iter().any(|n| n == "Script.bat"), "{actual:?}");

        // Colliding rename against Start.bat (headless auto-confirm via FOF_RENAMEONCOLLISION | FOF_NO_UI)
        assert_eq!(
            rename_with(std::ptr::null_mut(), &d.0.join("Script.bat"), "start.bat", RENAME_FLAGS | FOF_RENAMEONCOLLISION | FOF_NO_UI),
            (Outcome::Done, Some("start (2).bat".into()))
        );
        assert_eq!(std::fs::read_to_string(&start).unwrap(), "@echo off\r\necho start\r\n");
        assert_eq!(std::fs::read_to_string(d.0.join("start (2).bat")).unwrap(), "@echo off\r\necho a\r\n");

        // Extension change with production RENAME_FLAGS
        assert_eq!(rename(std::ptr::null_mut(), &d.0.join("start (2).bat"), "start (2).txt"), (Outcome::Done, Some("start (2).txt".into())));
        assert!(d.0.join("start (2).txt").is_file());
        unsafe { OleUninitialize() };
    }
}
