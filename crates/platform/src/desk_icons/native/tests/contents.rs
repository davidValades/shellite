//! Small pictures, cut files and Ctrl+Z, with files of its own on a private desktop.
use super::*;
use crate::desk_undo::{self, Action};

/// The colour in the middle of this icon, as the list would draw it.
fn middle(list: &List, file: &str) -> Option<[u8; 4]> {
    let n = list.entries.borrow().iter().position(|(k, _)| k.ends_with(file))?;
    list.own.borrow().as_ref()?;
    let (px, mut item) = (list.icon.get().0, LVITEMW { mask: LVIF_IMAGE, iItem: n as i32, ..Default::default() });
    list.send(LVM_GETITEMW, 0, &raw mut item as isize);
    let images = HIMAGELIST(list.send(LVM_GETIMAGELIST, LVSIL_NORMAL as _, 0));
    let icon = unsafe { Owned::new(ImageList_GetIcon(images, item.iImage, ILD_TRANSPARENT)) };
    let p = crate::image::from_hicon(*icon)?;
    if (p.w, p.h) != (px as u32, px as u32) {
        return None; // the old size still
    }
    p.bgra.as_chunks::<4>().0.get(((px / 2) * px + px / 2) as usize).copied()
}
fn paint(file: &Path, bgra: [u8; 4]) {
    crate::image::save_png(file, &Pixels { w: 200, h: 100, bgra: bgra.repeat(20_000) }).unwrap();
}

#[test]
fn contents_on_private_desktop() {
    if !crate::away::away("contents_on_private_desktop") {
        return;
    }
    let base = util::long_temp().join(format!("ShelliteContents-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let dir = base.clone();
    let end = std::thread::spawn(move || unsafe {
        OleInitialize(None).unwrap();
        contents(&dir);
    })
    .join();
    fs::remove_dir_all(base).unwrap();
    end.unwrap();
}

unsafe fn contents(dir: &Path) {
    const RED: [u8; 4] = [0, 0, 255, 255];
    const BLUE: [u8; 4] = [255, 0, 0, 255];
    let (photo, note) = (dir.join("photo.png"), dir.join("note.txt"));
    paint(&photo, RED);
    fs::write(&note, "note").unwrap();
    fs::write(dir.join("broken.png"), "no picture").unwrap();
    let root = unsafe { CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 1100, 800, None, None, None, None) }.unwrap();
    let icons = create(root, Some(dir)).unwrap();
    desk_menu::begin(&icons);
    let list = icons.native().unwrap();
    until(|| list.places().len() == 3);

    // What is in it, in every size, and what it was changed to without another name.
    let made = unsafe { thumbs::picture(&photo.to_string_lossy(), 96, false) }.map(|p| p.map(|p| (p.w, p.h)));
    eprintln!("icons only: {}, Windows makes: {made:?}", thumbs::unwanted());
    until(|| middle(list, "photo.png") == Some(RED));
    assert!(middle(list, "note.txt").is_some(), "the others keep their icons");
    for size in smooth_core::icons::Size::ALL {
        list.set_look(Look { size, ..list.look.get() });
        until(|| middle(list, "photo.png") == Some(RED));
    }
    paint(&photo, BLUE);
    until(|| middle(list, "photo.png") == Some(BLUE));

    // Cut, which is only looked at here. The clipboard belongs to the whole session.
    let faint = || (0..3).filter(|n| list.send(LVM_GETITEMSTATE, *n, LVIS_CUT.0 as _) != 0).count();
    let n = list.entries.borrow().iter().position(|(k, _)| k.ends_with("note.txt")).unwrap();
    icons.choose(n as i32).unwrap();
    list.cut(&icons);
    assert_eq!((faint(), list.send(LVM_GETITEMSTATE, n as _, LVIS_CUT.0 as _) != 0), (1, true));
    list.clipboard(&icons, Some(vec![note.clone()]));
    assert_eq!(faint(), 1, "it is still that on the clipboard");
    list.clipboard(&icons, Some(vec![photo.clone()]));
    assert_eq!(faint(), 0);

    // Another name, and back. The list hears of it like of any other change.
    let other = dir.join("other.txt");
    fs::rename(&note, &other).unwrap();
    desk_undo::add(Action::Moved(vec![(note.clone(), other.clone())]));
    let has = |file: &Path| list.places().iter().any(|(k, _)| Path::new(k) == file);
    until(|| has(&other));
    assert_eq!(desk_undo::ready(), (true, false));
    desk_undo::go(false);
    until(|| has(&note) && desk_undo::ready() == (false, true));
    desk_undo::go(true);
    until(|| has(&other) && desk_undo::ready() == (true, false));

    // Without a picture left the icons of Windows are back.
    fs::remove_file(&photo).unwrap();
    until(|| list.places().len() == 2);
    if list.work.art.load(Ordering::Acquire) == 0 {
        assert!(list.own.borrow().is_none());
    }
    unsafe { DestroyWindow(root).unwrap() };
}

/// The pointer, for this process alone. Another desktop than that of the user has none.
#[cfg(target_arch = "x86_64")]
mod pointer {
    use super::*;
    use windows::Win32::System::LibraryLoader::*;
    static AT: AtomicI32 = AtomicI32::new(0);

    unsafe extern "system" fn place(p: *mut POINT) -> i32 {
        let at = AT.load(Ordering::SeqCst);
        unsafe { *p = POINT { x: at & 0xffff, y: at >> 16 } };
        1
    }
    unsafe extern "system" fn packed() -> u32 {
        AT.load(Ordering::SeqCst) as u32
    }
    windows::core::link!("kernel32.dll" "system" fn VirtualProtect(p: *mut u8, n: usize, how: u32, old: *mut u32) -> BOOL);

    /// From now on Windows' own controls ask us as well.
    pub unsafe fn invent() {
        unsafe {
            let user = GetModuleHandleW(w!("user32.dll")).unwrap();
            let place = place as *const () as usize;
            for (name, f) in [(s!("GetCursorPos"), place), (s!("GetPhysicalCursorPos"), place), (s!("GetMessagePos"), packed as *const () as usize)] {
                // mov rax, f; jmp rax
                let mut code = [0x48, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xe0];
                code[2..10].copy_from_slice(&f.to_le_bytes());
                let at = GetProcAddress(user, name).unwrap() as *mut u8;
                VirtualProtect(at, code.len(), 0x40, &mut 0).unwrap();
                std::ptr::copy_nonoverlapping(code.as_ptr(), at, code.len());
            }
        }
    }
    pub unsafe fn to(list: HWND, x: i32, y: i32) {
        unsafe {
            let mut p = POINT { x, y };
            assert!(windows::Win32::Graphics::Gdi::ClientToScreen(list, &mut p).as_bool());
            AT.store(p.x | p.y << 16, Ordering::SeqCst);
            let _ = PostMessageW(Some(list), WM_MOUSEMOVE, WPARAM(0), LPARAM((x | y << 16) as isize));
        }
    }
}

/// A list as in Windows 11, and a pointer that rests on an icon while another window is the active one.
#[test]
#[cfg(target_arch = "x86_64")]
fn a_file_is_described_on_a_private_desktop() {
    if !crate::away::away("a_file_is_described_on_a_private_desktop") {
        return;
    }
    let dir = util::long_temp().join(format!("ShelliteTip-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.clone();
    let end = std::thread::spawn(move || unsafe {
        OleInitialize(None).unwrap();
        crate::away::newer_controls();
        fs::write(path.join("note.txt"), [b'x'; 2048]).unwrap();
        fs::create_dir(path.join("folder")).unwrap();
        let window = || CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 1100, 800, None, None, None, None).unwrap();
        let other = window();
        let root = window();
        let icons = create(root, Some(&path)).unwrap();
        desk_menu::begin(&icons);
        let list = icons.native().unwrap();
        until(|| list.places().len() == 2);
        let _ = SetActiveWindow(other);
        SetWindowPos(other, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap();
        assert_ne!(GetActiveWindow(), root);
        pointer::invent();
        let tips = HWND(list.send(LVM_GETTOOLTIPS, 0, 0) as _);
        let shown = || IsWindowVisible(tips).as_bool();
        let text = || {
            let mut b = [0u16; 400];
            SendMessageW(tips, WM_GETTEXT, Some(WPARAM(b.len())), Some(LPARAM(b.as_mut_ptr() as isize)));
            util::text(&b)
        };
        let tr = smooth_core::i18n::tr;
        for (file, sized) in [("note.txt", true), ("folder", false)] {
            let (_, p) = list.places().into_iter().find(|(key, _)| key.ends_with(file)).unwrap();
            pointer::to(list.list, p.0 + 20, p.1 + 20);
            until(shown);
            let lines = text();
            assert_eq!([tr("Item type"), tr("Size"), tr("Date modified")].map(|what| lines.contains(&format!("{what}: "))), [true, sized, true], "{lines:?}");
            pointer::to(list.list, 900, 700);
            until(|| !shown());
        }
        // Gone before anybody has looked at it: there is nothing to say, and nothing shows.
        assert!(tip::Asked::of(&path.join("gone.txt")).answer().is_none());
        DestroyWindow(root).unwrap();
    })
    .join();
    fs::remove_dir_all(dir).unwrap();
    end.unwrap();
}

/// Files from a program that lets Windows take its time, as its own file manager does.
pub(super) mod slow {
    use super::*;
    use windows::Win32::System::Com::*;

    #[implement(IDataObject, IDataObjectAsyncCapability)]
    pub struct Slow(pub IDataObject, pub AtomicBool);
    impl IDataObject_Impl for Slow_Impl {
        fn GetData(&self, f: *const FORMATETC) -> Result<STGMEDIUM> {
            unsafe { self.0.GetData(f) }
        }
        fn GetDataHere(&self, f: *const FORMATETC, m: *mut STGMEDIUM) -> Result<()> {
            unsafe { self.0.GetDataHere(f, m) }
        }
        fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
            unsafe { self.0.QueryGetData(f) }
        }
        fn GetCanonicalFormatEtc(&self, f: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
            unsafe { self.0.GetCanonicalFormatEtc(f, out) }
        }
        fn SetData(&self, f: *const FORMATETC, m: *const STGMEDIUM, release: BOOL) -> Result<()> {
            unsafe { self.0.SetData(f, m, release.as_bool()) }
        }
        fn EnumFormatEtc(&self, way: u32) -> Result<IEnumFORMATETC> {
            unsafe { self.0.EnumFormatEtc(way) }
        }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
            Err(OLE_E_ADVISENOTSUPPORTED.into())
        }
        fn DUnadvise(&self, _: u32) -> Result<()> {
            Err(OLE_E_ADVISENOTSUPPORTED.into())
        }
        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
            Err(OLE_E_ADVISENOTSUPPORTED.into())
        }
    }
    impl IDataObjectAsyncCapability_Impl for Slow_Impl {
        fn SetAsyncMode(&self, _: BOOL) -> Result<()> {
            Ok(())
        }
        fn GetAsyncMode(&self) -> Result<BOOL> {
            Ok(true.into())
        }
        fn StartOperation(&self, _: Ref<IBindCtx>) -> Result<()> {
            self.1.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn InOperation(&self) -> Result<BOOL> {
            Ok(self.1.load(Ordering::SeqCst).into())
        }
        fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> Result<()> {
            self.1.store(false, Ordering::SeqCst);
            Ok(())
        }
    }
}

/// The real copy of Windows, and Ctrl+Z in the middle of it.
#[test]
fn a_copy_that_goes_on_is_not_passed_over() {
    use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON};
    const FILES: usize = 300;
    if !crate::away::away("a_copy_that_goes_on_is_not_passed_over") {
        return;
    }
    let dir = util::long_temp().join(format!("ShelliteSlow-{}", std::process::id()));
    let (desk, from) = (dir.join("desk"), dir.join("many"));
    fs::create_dir_all(&desk).unwrap();
    fs::create_dir(&from).unwrap();
    (0..FILES).for_each(|n| fs::write(from.join(format!("{n}.bin")), vec![1; 20_000]).unwrap());
    let end = std::thread::spawn(move || unsafe {
        OleInitialize(None).unwrap();
        let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 1100, 800, None, None, None, None).unwrap();
        let icons = create(root, Some(&desk)).unwrap();
        desk_menu::begin(&icons);
        crate::desk_drop::shut(icons.window);
        let door = crate::desk_drop::door(&icons).unwrap();
        let before = Action::Made(vec!["before".into()]);
        desk_undo::add(before.clone());
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(from.as_path()), None).unwrap();
        let data: windows::Win32::System::Com::IDataObject = slow::Slow(item.BindToHandler(None, &BHID_DataObject).unwrap(), AtomicBool::new(false)).into();
        let (at, mut effect) = (POINTL { x: 700, y: 600 }, DROPEFFECT_COPY);
        door.DragEnter(&data, MK_LBUTTON | MK_CONTROL, at, &mut effect).unwrap();
        door.Drop(&data, MK_CONTROL, at, &mut effect).unwrap();
        let to = desk.join("many");
        let there = || fs::read_dir(&to).map_or(0, |d| d.count());
        assert!(there() < FILES, "Windows was done at once, so this shows nothing");
        assert_eq!(desk_undo::next_for_test(), Err(to.clone()));
        let mut next = Ok(None);
        until(|| {
            next = desk_undo::next_for_test();
            next.is_ok()
        });
        assert_eq!((next, there()), (Ok(Some(Action::Made(vec![to.clone()]))), FILES));
        assert_eq!(desk_undo::next_for_test(), Ok(Some(before)));
        DestroyWindow(root).unwrap();
    })
    .join();
    fs::remove_dir_all(dir).unwrap();
    end.unwrap();
}
