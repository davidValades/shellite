//! Exercise the registered OLE target from a second process without a cursor or clipboard.
use super::*;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON, MK_SHIFT};
use windows::Win32::UI::Accessibility::{LresultFromObject, ObjectFromLresult};

const TARGET: &str = "SHELLITE_TEST_DROP_TARGET";
const FOLDER: POINTL = POINTL { x: 112, y: 112 };

struct Peer(Child);
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn launch(owner: u32, token: isize) -> Peer {
    Peer(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "desk_icons::native::tests::transfers::files_between_processes", "--nocapture"])
            .env(TARGET, format!("{owner}:{token}"))
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .unwrap(),
    )
}

fn send(base: &Path, token: isize) {
    unsafe {
        let mut raw = std::ptr::null_mut();
        ObjectFromLresult(LRESULT(token), &IDropTarget::IID, WPARAM(0), &mut raw).unwrap();
        let door = IDropTarget::from_raw(raw);
        let data = |name: &str| -> IDataObject {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(base.join(name).as_path()), None).unwrap();
            item.BindToHandler(None, &BHID_DataObject).unwrap()
        };
        let preview = data("preview.txt");
        let file = data("file.txt");
        let at = POINTL { x: 450, y: 310 };
        let mut effect = DROPEFFECT_COPY;
        let keys = MK_CONTROL | MK_LBUTTON;
        door.DragEnter(&preview, keys, at, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_COPY);
        door.DragLeave().unwrap();
        let cancelled = data("cancelled.txt");
        door.Drop(&cancelled, MK_CONTROL, at, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_NONE);
        effect = DROPEFFECT_COPY;
        door.DragEnter(&cancelled, keys, at, &mut effect).unwrap();
        effect = DROPEFFECT_NONE;
        door.Drop(&cancelled, MK_CONTROL, at, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_NONE);

        effect = DROPEFFECT_COPY;
        door.DragEnter(&preview, keys, at, &mut effect).unwrap();
        door.DragOver(keys, at, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_COPY);
        door.Drop(&file, MK_CONTROL, at, &mut effect).unwrap();

        let moved = data("move.txt");
        effect = DROPEFFECT_MOVE;
        door.DragEnter(&preview, MK_SHIFT | MK_LBUTTON, FOLDER, &mut effect).unwrap();
        assert_eq!(effect, DROPEFFECT_MOVE);
        door.Drop(&moved, MK_SHIFT, FOLDER, &mut effect).unwrap();
    }
}

fn receive(base: &Path, owner: u32) {
    let path = base.join("target");
    let folder = path.join("folder");
    fs::create_dir_all(&folder).unwrap();
    fs::write(base.join("preview.txt"), b"preview").unwrap();
    fs::write(base.join("file.txt"), b"external").unwrap();
    fs::write(base.join("move.txt"), b"move").unwrap();
    fs::write(base.join("cancelled.txt"), b"cancelled").unwrap();
    unsafe {
        let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 800, 600, None, None, None, None).unwrap();
        let icons = create(root, Some(&path)).unwrap();
        desk_menu::begin(&icons);
        until(|| icons.places().len() == 1);
        let list = icons.native().unwrap();
        list.put(0, FOLDER.x - 12, FOLDER.y - 12);
        crate::desk_drop::shut(icons.window);
        let door = crate::desk_drop::door(&icons).unwrap();
        assert!(door.cast::<windows::Win32::System::Com::IAgileObject>().is_err());
        let token = LresultFromObject(&IDropTarget::IID, WPARAM(0), &door);
        assert!(token.0 > 0, "marshal IDropTarget: {token:?}");
        let mut peer = launch(owner, token.0);
        until(|| peer.0.try_wait().unwrap().is_some());
        assert!(peer.0.wait().unwrap().success());
        assert!(!list.receiving.get());
        assert_eq!(list.send(LVM_GETITEMSTATE, 0, LVIS_DROPHILITED.0 as _), 0);
        assert!(!path.join("cancelled.txt").exists());
        assert!(!path.join("preview.txt").exists());
        until(|| icons.places().len() == 2 && folder.join("move.txt").exists());
        assert_eq!(fs::read(path.join("file.txt")).unwrap(), b"external");
        let landed = icons.places().into_iter().find(|(key, _)| key.ends_with("file.txt")).unwrap().1;
        assert_eq!(landed, list.grid.borrow().nearest((450 - list.icon.get().0 / 2, 310 - list.icon.get().0 / 2)), "where it was dropped");
        assert_eq!(fs::read(base.join("file.txt")).unwrap(), b"external");
        assert_eq!(fs::read(folder.join("move.txt")).unwrap(), b"move");
        assert!(!base.join("move.txt").exists());
        assert_eq!(fs::read(base.join("preview.txt")).unwrap(), b"preview");
        assert_eq!(fs::read(base.join("cancelled.txt")).unwrap(), b"cancelled");
        let work = Arc::downgrade(&list.work);
        DestroyWindow(root).unwrap();
        drop(door);
        drop(icons);
        until(|| work.upgrade().is_none());
    }
}

#[test]
fn files_between_processes() {
    let target = std::env::var(TARGET).ok().map(|value| {
        let (pid, token) = value.split_once(':').unwrap();
        (pid.parse::<u32>().unwrap(), token.parse::<isize>().unwrap())
    });
    let owner = target.map_or_else(std::process::id, |(pid, _)| pid);
    let name = format!("ShelliteTransfer-{owner}");
    let dir = crate::util::long_temp().join(&name);
    let name = HSTRING::from(name);
    unsafe {
        if let Some((_, token)) = target {
            let desk = OpenDesktopW(&name, Default::default(), false, GENERIC_ALL.0).unwrap();
            SetThreadDesktop(desk).unwrap();
            assert!(GetShellWindow().is_invalid());
            OleInitialize(None).unwrap();
            if token == 0 {
                receive(&dir, owner)
            } else {
                send(&dir, token)
            }
            OleUninitialize();
            return;
        }
        // Shell extensions can retain a desktop until their process exits.
        // Only the two disposable children join it; the test runner owns it.
        fs::create_dir(&dir).unwrap();
        let desk = CreateDesktopW(&name, None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        let mut receiver = launch(owner, 0);
        let done = WaitForSingleObject(HANDLE(receiver.0.as_raw_handle()), 20_000) == WAIT_OBJECT_0;
        let ok = done && receiver.0.wait().unwrap().success() && dir.join("target/folder/move.txt").exists();
        drop(receiver);
        // Animations of Windows can hold it a little longer. It goes with this process.
        let _ = CloseDesktop(desk);
        fs::remove_dir_all(dir).unwrap();
        assert!(ok, "isolated transfer failed");
    }
}
