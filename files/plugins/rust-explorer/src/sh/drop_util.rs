use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::{Path, PathBuf}};
use windows::{core::*, Win32::{Foundation::*, System::{Com::*, DataExchange::RegisterClipboardFormatW, Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE}, Ole::*, SystemServices::{MK_CONTROL, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS}}, UI::{Shell::*, WindowsAndMessaging::*}}};
use super::clip::ui;
use winrust_common::t;

/// Starts an OLE drag of `paths`. A non-null `list` supplies the shell's default drag image; desktop icon drags
/// pass null and draw their own live, snapped target preview.
pub fn drag(h: *mut c_void, list: *mut c_void, paths: &[PathBuf]) -> Result<()> {
    unsafe {
        let hwnd = HWND(h);
        let data = drag_data(hwnd, paths)?;
        if !list.is_null() {
            if let Ok(helper) = CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) {
                let _ = helper.InitializeFromWindow(Some(HWND(list)), None, &data);
            }
        }
        SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK)?;
        Ok(())
    }
}

/// The names in it, one after the other. `DragQueryFileW` looks for each from the start: 2,000 files took it 65 ms. None for the old
/// kind without Unicode.
unsafe fn names(g: windows::Win32::Foundation::HGLOBAL) -> Option<Vec<PathBuf>> {
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    unsafe {
        let (size, at) = (GlobalSize(g), GlobalLock(g) as *const u8);
        if at.is_null() { return None; }
        let head = size_of::<DROPFILES>();
        let list = (size >= head).then(|| at.cast::<DROPFILES>().read_unaligned()).filter(|d| d.fWide.as_bool() && d.pFiles as usize >= head && d.pFiles as usize <= size);
        let out = list.map(|d| {
            let from = d.pFiles as usize;
            let text: Vec<u16> = (0..(size - from) / 2).map(|i| at.add(from + i * 2).cast::<u16>().read_unaligned()).collect();
            text.split(|c| *c == 0).take_while(|n| !n.is_empty()).map(|n| PathBuf::from(String::from_utf16_lossy(n))).collect()
        });
        let _ = GlobalUnlock(g);
        out
    }
}
pub(super) fn hdrop_paths(o: &IDataObject) -> Result<Vec<PathBuf>> {
    unsafe {
        let fmt = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let mut med = o.GetData(&fmt)?;
        let hd = HDROP(med.u.hGlobal.0);
        let out = names(med.u.hGlobal).unwrap_or_else(|| (0..DragQueryFileW(hd, u32::MAX, None)).map(|i| {
            let mut buf = vec![0u16; DragQueryFileW(hd, i, None) as usize + 1];
            let n = DragQueryFileW(hd, i, Some(&mut buf)) as usize;
            PathBuf::from(String::from_utf16_lossy(&buf[..n]))
        }).collect());
        ReleaseStgMedium(&mut med);
        Ok(out)
    }
}

/// A drag with the right button: the folder's own drop target shows Explorer's menu (copy, move or link here, and what other
/// programs add, such as "Extract here") and does what is chosen there. Calls `DragLeave` if `Drop` fails.
pub(super) fn ask(main: isize, o: &IDataObject, paths: &[PathBuf], pt: &POINTL, allowed: DROPEFFECT, to: &Path) -> Result<DROPEFFECT> {
    let h = HWND(main as *mut c_void);
    let mut eff = allowed;
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(to), None)?;
        let folder: IShellFolder = item.BindToHandler(None, &BHID_SFObject)?;
        let target: IDropTarget = folder.CreateViewObject(h)?;
        target.DragEnter(o, MK_RBUTTON, *pt, &mut eff)?;
        let _ = SetForegroundWindow(h); // a menu of a window in the background does not close by itself
        eff = allowed;
        if let Err(err) = target.Drop(o, MODIFIERKEYS_FLAGS(0), *pt, &mut eff) {
            let _ = target.DragLeave();
            return Err(err);
        }
        // a move within a drive answers "none", like Cancel: there the files are gone from their place
        if eff != DROPEFFECT_NONE || paths.iter().any(|p| p.symlink_metadata().is_err()) { crate::undo::record_unsupported(); }
        let _ = PostMessageW(Some(h), crate::WM_APP, WPARAM(0), LPARAM(0));
    }
    Ok(eff)
}

/// Handles a right-button drop: folders open the shell menu via `ask`, while Recycle Bin / program targets ask via a
/// small confirmation menu instead of deleting or launching silently. Returns `None` when the caller should proceed normally.
/// `keys`: what was chosen, as if these had been held with the left button.
#[allow(clippy::too_many_arguments)]
pub(super) fn handle_right_drop(main: isize, o: &IDataObject, dragged: &[PathBuf], pt: &POINTL, allowed: DROPEFFECT, to: &DropAt, keys: &mut MODIFIERKEYS_FLAGS, before_menu: impl FnOnce(DROPEFFECT)) -> Option<Result<DROPEFFECT>> {
    match to {
        DropAt::Folder(dir) if winrust_common::style::followed().is_some() && !dragged.is_empty() && !super::drop::from_bin(dragged) && dragged.iter().all(|p| p.is_absolute()) && dir.is_absolute() && dir.is_dir() => {
            before_menu(DROPEFFECT_COPY);
            match folder_menu(main, pt) {
                1 => *keys = MK_CONTROL,
                2 => *keys = MK_SHIFT,
                3 => *keys = MODIFIERKEYS_FLAGS(32), // MK_ALT, see `drop_effect::shortcut`
                4 => return Some(ask(main, o, dragged, pt, allowed, dir)),
                _ => return Some(Ok(DROPEFFECT_NONE)),
            }
            None
        }
        DropAt::Folder(dir) if dragged.is_empty() || !super::drop::from_bin(dragged) => {
            before_menu(DROPEFFECT_COPY); // clear the drag image before showing the menu
            Some(ask(main, o, dragged, pt, allowed, dir))
        }
        DropAt::Bin(_) => {
            before_menu(DROPEFFECT_MOVE);
            let act = winrust_common::t!("Переместить в корзину", "Move to Recycle Bin", ar: "النقل إلى سلة المحذوفات", zh: "移至回收站", tw: "移至資源回收筒", ja: "ごみ箱に移動", pt: "Mover para a Lixeira", es: "Mover a la Papelera", de: "In den Papierkorb verschieben", fr: "Déplacer vers la Corbeille", tr: "Geri Dönüşüm Kutusuna taşı", ko: "휴지통으로 이동", uk: "Перемістити в Кошик", pl: "Przenieś do Kosza");
            (!confirm_drop_menu(main, pt, act)).then_some(Ok(DROPEFFECT_NONE))
        }
        DropAt::File(target) => {
            before_menu(DROPEFFECT_LINK);
            let name = target.file_name().unwrap_or_default().to_string_lossy();
            let act = winrust_common::tf!("Открыть с помощью {name}", "Open with {name}", ar: "الفتح باستخدام {name}", zh: "使用 {name} 打开", tw: "以 {name} 開啟", ja: "{name} で開く", pt: "Abrir com {name}", es: "Abrir con {name}", de: "Mit {name} öffnen", fr: "Ouvrir avec {name}", tr: "{name} ile aç", ko: "{name}(으)로 열기", uk: "Відкрити за допомогою {name}", pl: "Otwórz za pomocą {name}");
            (!confirm_drop_menu(main, pt, &act)).then_some(Ok(DROPEFFECT_NONE))
        }
        _ => None,
    }
}

/// What a drag with the right button can do with a folder: 1 copy, 2 move, 3 shortcuts, 4 what the shell and other programs offer.
pub(crate) fn folder_menu(main: isize, pt: &POINTL) -> usize {
    use crate::menu::{item, sep, track_at};
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::{CreatePopupMenu, SetForegroundWindow as SysSetFg}};
    unsafe {
        let m = CreatePopupMenu();
        if m.is_null() { return 0; }
        item(m, 1, "\u{E8C8}", t!("Копировать сюда", "Copy here", ar: "نسخ هنا", ja: "ここにコピー", pt: "Copiar aqui", zh: "复制到此处", cs: "Kopírovat sem", es: "Copiar aquí", de: "Hierher kopieren", fr: "Copier ici", tr: "Buraya kopyala", tw: "複製到這裡", ko: "여기에 복사", uk: "Копіювати сюди", pl: "Kopiuj tutaj"), false);
        item(m, 2, "\u{E8DE}", t!("Переместить сюда", "Move here", ar: "نقل إلى هنا", ja: "ここに移動", pt: "Mover para cá", zh: "移动到此处", cs: "Přesunout sem", es: "Mover aquí", de: "Hierher verschieben", fr: "Déplacer ici", tr: "Buraya taşı", tw: "移動到這裡", ko: "여기로 이동", uk: "Перемістити сюди", pl: "Przenieś tutaj"), false);
        item(m, 3, "\u{E71B}", t!("Создать ярлыки", "Create shortcuts here", ar: "إنشاء اختصارات هنا", ja: "ショートカットをここに作成", pt: "Criar atalhos aqui", zh: "在此处创建快捷方式", cs: "Vytvořit zde zástupce", es: "Crear accesos directos aquí", de: "Verknüpfungen hier erstellen", fr: "Créer les raccourcis ici", tr: "Kısayolları burada oluştur", tw: "在這裡建立捷徑", ko: "여기에 바로 가기 만들기", uk: "Створити ярлики тут", pl: "Utwórz tutaj skróty"), false);
        sep(m);
        item(m, 4, "\u{E712}", t!("Другие действия…", "More options…", ar: "خيارات أخرى…", ja: "その他のオプション…", pt: "Mais opções…", zh: "更多选项…", cs: "Další možnosti…", es: "Más opciones…", de: "Weitere Optionen…", fr: "Plus d’options…", tr: "Diğer seçenekler…", tw: "其他選項…", ko: "추가 옵션…", uk: "Інші дії…", pl: "Więcej opcji…"), false);
        item(m, 5, "\u{E711}", crate::ask::cancel(), false);
        SysSetFg(main as _); // a menu of a window in the background does not close by itself
        track_at(main as _, m, Some(POINT { x: pt.x, y: pt.y })) as usize
    }
}

/// Shows a minimal right-drag action menu for non-folder targets (Recycle Bin, executables) so right-dragging never acts silently.
pub(super) fn confirm_drop_menu(main: isize, pt: &POINTL, action: &str) -> bool {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::{CreatePopupMenu, SetForegroundWindow as SysSetFg}};
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() { return false; }
        crate::menu::item(menu, 1, "\u{E8E5}", action, false);
        crate::menu::item(menu, 2, "\u{E711}", crate::ask::cancel(), false);
        SysSetFg(main as _);
        let cmd = crate::menu::track_at(main as _, menu, Some(POINT { x: pt.x, y: pt.y }));
        cmd == 1
    }
}

/// What lies under a drop: a folder (its folder), the Recycle Bin, or a file to run with the dropped files (#1055).
pub(super) enum DropAt { Folder(PathBuf), Bin(PathBuf), File(PathBuf) }

impl DropAt {
    pub(super) fn path(&self) -> &Path {
        match self { DropAt::Folder(p) | DropAt::Bin(p) | DropAt::File(p) => p }
    }
}

/// Only programs take dropped files (Explorer's rule): a slip onto a document or a script must not open it.
pub fn takes_files(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["exe", "com", "bat", "cmd", "lnk"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

pub(super) fn drop_args(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join(" ")
}

/// Runs `target` with the dropped files as its command line, like Explorer's drop on a file (#1055).
pub fn open_with_files(h: HWND, target: &Path, paths: &[PathBuf]) {
    let params = drop_args(paths);
    let target = target.to_path_buf();
    let hw = h.0 as usize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run_as = crate::actions::link_runas(&target);
        crate::actions::shell_execute_path(hw as windows_sys::Win32::Foundation::HWND, &target, Some(&params), run_as);
    });
}


/// Creates a `.lnk` shortcut to `src` in folder `dest` and returns the file it made (#1017).
pub fn create_shortcut(src: &Path, dest: &Path) -> std::result::Result<PathBuf, String> {
    let name = src.file_name().ok_or_else(|| "no file name".to_string())?.to_string_lossy();
    write_shortcut(src, "", crate::jobs::free_name(dest, &format!("{name} - Shortcut.lnk"), false))
}

/// Writes the shortcut file `lnk` to `src`, started with `args`, and returns it.
pub fn write_shortcut(src: &Path, args: &str, lnk: PathBuf) -> std::result::Result<PathBuf, String> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let src_w = wide(src);
    let dir_w = src.parent().map(wide);
    let lnk_w = wide(&lnk);
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        link.SetPath(PCWSTR(src_w.as_ptr())).map_err(|e| e.message())?;
        if let Some(d) = dir_w.as_ref() {
            let _ = link.SetWorkingDirectory(PCWSTR(d.as_ptr()));
        }
        if !args.is_empty() { link.SetArguments(&HSTRING::from(args)).map_err(|e| e.message())?; }
        link.cast::<IPersistFile>().map_err(|e| e.message())?.Save(PCWSTR(lnk_w.as_ptr()), true).map_err(|e| e.message())?;
    }
    Ok(lnk)
}

fn drag_data(hwnd: HWND, paths: &[PathBuf]) -> Result<IDataObject> {
    let data: IDataObject = ui(hwnd, paths)?;
    // A preference, not a restriction. Shell targets can still negotiate a move or an explicit link.
    if !paths.is_empty() && paths.iter().all(|p| p.is_absolute()) {
        // A read-only shell provider can reject SetData. Keep its original drag usable.
        let _ = super::clip::set_preference(&data, DROPEFFECT_COPY.0);
    }
    Ok(data)
}
#[repr(C)]
struct DropDesc { kind: i32, message: [u16; 260], insert: [u16; 260] }

fn drop_desc_format() -> FORMATETC {
    unsafe { FORMATETC { cfFormat: RegisterClipboardFormatW(w!("DropDescription")) as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 } }
}

/// Remember the source's own drag caption (for example 移动) so it can be restored after leaving an insertion gap.
pub(super) fn take_drop_description(o: &IDataObject) -> Option<Vec<u8>> {
    unsafe {
        let mut m = o.GetData(&drop_desc_format()).ok()?;
        let p = GlobalLock(m.u.hGlobal) as *const u8;
        if p.is_null() { ReleaseStgMedium(&mut m); return None; }
        let n = GlobalSize(m.u.hGlobal);
        let out = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(m.u.hGlobal);
        ReleaseStgMedium(&mut m);
        Some(out)
    }
}

fn put_drop_desc(o: &IDataObject, bytes: &[u8]) -> bool {
    unsafe {
        let Ok(hg) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false; };
        let p = GlobalLock(hg) as *mut u8;
        if p.is_null() { let _ = GlobalFree(Some(hg)); return false; }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(hg);
        let mut med = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: hg }, pUnkForRelease: std::mem::ManuallyDrop::new(None) };
        let ok = o.SetData(&drop_desc_format(), &med, true).is_ok();
        if !ok { ReleaseStgMedium(&mut med); }
        ok
    }
}

/// Set the shell's little drag caption to "插入" while the pointer is in an insertion gap; restore the original
/// caption elsewhere. Only the target has the live pointer position, so it updates this on the drag IDataObject.
pub(super) fn set_drop_description(o: &IDataObject, inserting: bool, original: Option<&[u8]>) -> bool {
    if !inserting {
        if let Some(bytes) = original { return put_drop_desc(o, bytes); }
    }
    let msg = if inserting {
        t!("Вставить", "Insert", ar: "إدراج", ja: "挿入", pt: "Inserir", zh: "插入", es: "Insertar", de: "Einfügen", fr: "Insérer", tr: "Ekle", tw: "插入", ko: "삽입", uk: "Вставити", pl: "Wstaw")
    } else {
        t!("Переместить", "Move", ja: "移動", pt: "Mover", zh: "移动", es: "Mover", de: "Verschieben", fr: "Déplacer", tr: "Taşı", tw: "移動", ko: "이동", uk: "Перемістити", pl: "Przenieś")
    };
    let mut d = DropDesc { kind: 2, message: [0; 260], insert: [0; 260] };
    for (slot, ch) in d.message.iter_mut().zip(msg.encode_utf16()) { *slot = ch; }
    let bytes = unsafe { std::slice::from_raw_parts(&d as *const _ as *const u8, std::mem::size_of::<DropDesc>()) };
    put_drop_desc(o, bytes)
}

#[cfg(test)]
use super::{clip::preferred_drop_effect, fileop::{drop_onto_folder, item}};
#[test]
fn chat_drag_real_paths_and_copy_preference() {
    unsafe { OleInitialize(None).unwrap() };
    let root = std::env::temp_dir().join(format!("wr-drag-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let paths = [root.join("照片 測試.txt"), root.join("second.txt")];
    for p in &paths { std::fs::write(p, b"drag fixture").unwrap(); }
    let (actual, effect) = {
        let data = drag_data(HWND::default(), &paths).unwrap();
        (hdrop_paths(&data).unwrap(), preferred_drop_effect(&data))
    };
    let same = actual.len() == paths.len() && actual.iter().zip(&paths).all(|(a,b)| a.canonicalize().unwrap() == b.canonicalize().unwrap());
    for p in &paths { std::fs::remove_file(p).unwrap(); }
    std::fs::remove_dir(root).unwrap();
    unsafe { OleUninitialize() };
    assert!(same);
    assert_eq!(effect, Some(DROPEFFECT_COPY.0));
}

#[test]
fn chat_drag_shell_receiver_keeps_sources_and_copies_exact_files() {
    unsafe { OleInitialize(None).unwrap() };
    let root = std::env::temp_dir().join(format!("wr-chat-copy-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let dest = root.join("收件區");
    std::fs::create_dir(&dest).unwrap();
    let paths = [root.join("測試 中文.txt"), root.join("second.bin")];
    for (i, p) in paths.iter().enumerate() { std::fs::write(p, [i as u8, 0, 255]).unwrap(); }
    {
        let data = drag_data(HWND::default(), &paths).unwrap();
        let folder = item(&dest).unwrap();
        drop_onto_folder(HWND::default(), &data, &folder).unwrap();
    }
    for _ in 0..100 {
        if paths.iter().all(|p| dest.join(p.file_name().unwrap()).is_file()) { break; }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 2);
    for (i, p) in paths.iter().enumerate() {
        let copy = dest.join(p.file_name().unwrap());
        assert_eq!(std::fs::read(p).unwrap(), [i as u8, 0, 255]);
        assert_eq!(std::fs::read(&copy).unwrap(), std::fs::read(p).unwrap());
        std::fs::remove_file(copy).unwrap();
        std::fs::remove_file(p).unwrap();
    }
    std::fs::remove_dir(dest).unwrap();
    std::fs::remove_dir(root).unwrap();
    unsafe { OleUninitialize() };
}

#[test]
fn drop_description_turns_into_insert_and_restores() {
    unsafe { OleInitialize(None).unwrap() };
    let p = std::env::temp_dir().join(format!("wr-dropdesc-{}.txt", std::process::id()));
    std::fs::write(&p, b"x").unwrap();
    let data = drag_data(HWND::default(), std::slice::from_ref(&p)).unwrap();
    let orig = take_drop_description(&data);
    assert!(set_drop_description(&data, true, orig.as_deref()));
    let raw = take_drop_description(&data).unwrap();
    let d = unsafe { &*(raw.as_ptr() as *const DropDesc) };
    let want: Vec<u16> = t!("Вставить", "Insert", ar: "إدراج", ja: "挿入", pt: "Inserir", zh: "插入", es: "Insertar", de: "Einfügen", fr: "Insérer", tr: "Ekle", tw: "插入", ko: "삽입", uk: "Вставити", pl: "Wstaw").encode_utf16().collect();
    assert_eq!(d.kind, 2);
    assert_eq!(&d.message[..want.len()], &want[..]);
    assert!(set_drop_description(&data, false, orig.as_deref()));
    let after = take_drop_description(&data).unwrap();
    assert!(orig.as_ref().is_none_or(|o| *o == after));
    let _ = std::fs::remove_file(&p);
    unsafe { OleUninitialize() };
}
