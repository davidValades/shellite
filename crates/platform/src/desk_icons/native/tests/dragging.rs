//! What is seen while icons are dragged: where they are going to stand, and their pictures below the pointer.
use super::*;
use crate::desk_landing;
use smooth_core::icons::Size;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemServices::*;

/// Two screens as they can stand on a desk: a wide one, and an upright one to its right that begins higher.
const SCREENS: [RECT; 2] = [RECT { left: 0, top: 197, right: 2560, bottom: 1637 }, RECT { left: 2560, top: 0, right: 3640, bottom: 1920 }];

/// A desktop of its own with these files and a folder, without anything of the real one.
fn with(test: &str, files: usize, f: impl FnOnce(&Icons, &List, &Path) + Send + 'static) {
    if !crate::away::away(test) {
        return;
    }
    let base = crate::util::long_temp().join(format!("ShelliteDrag-{}", std::process::id()));
    let dir = base.clone();
    let end = std::thread::spawn(move || unsafe {
        OleInitialize(None).unwrap();
        crate::away::newer_controls();
        fs::create_dir_all(dir.join("desk").join("folder")).unwrap();
        for n in 0..files {
            fs::write(dir.join("desk").join(format!("file {n:03}.txt")), "x").unwrap();
        }
        let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 3640, 1920, None, None, None, None).unwrap();
        let icons = create(root, Some(&dir.join("desk"))).unwrap();
        desk_menu::begin(&icons);
        let list = icons.native().unwrap();
        until(|| icons.places().len() == files + 1);
        list.dpi.set(96);
        list.measure();
        list.place(&SCREENS, String::new());
        f(&icons, list, &dir);
        DestroyWindow(root).unwrap();
    })
    .join();
    let _ = fs::remove_dir_all(base);
    end.unwrap();
}
fn select(list: &List, rows: &[usize]) {
    for n in 0..list.entries.borrow().len() {
        let state = LVITEMW { stateMask: LVIS_SELECTED, state: if rows.contains(&n) { LVIS_SELECTED } else { Default::default() }, ..Default::default() };
        list.send(LVM_SETITEMSTATE, n as _, &raw const state as isize);
    }
    assert_eq!(list.selected().collect::<Vec<_>>(), rows);
}
fn row(list: &List, file: &str) -> usize {
    list.entries.borrow().iter().position(|(k, _)| k.ends_with(file)).unwrap()
}
fn hold(list: &List, code: u32, held: usize, at: POINT) -> NMLISTVIEW {
    let about = NMLISTVIEW { hdr: NMHDR { hwndFrom: list.list, code, ..Default::default() }, iItem: held as i32, ptAction: at, ..Default::default() };
    assert!(unsafe { crate::desk_drop::dragging(LPARAM(&raw const about as isize)) });
    about
}
fn door(icons: &Icons) -> IDropTarget {
    crate::desk_drop::shut(icons.window);
    crate::desk_drop::door(icons).unwrap()
}
/// The places that are shown, as the list counts them.
fn shown(list: &List) -> Vec<(i32, i32)> {
    let Some(now) = desk_landing::now() else { return vec![] };
    let none = list.shown(vec![(0, 0)], false);
    assert_eq!((now.size, now.desktop), (list.cell.get(), none.desktop));
    let mut all: Vec<_> = now.places.iter().map(|p| (p.0 - none.places[0].0, p.1 - none.places[0].1)).collect();
    all.sort();
    all
}
fn stand(list: &List, rows: &[usize]) -> Vec<(i32, i32)> {
    let all = list.points();
    let mut out: Vec<_> = rows.iter().map(|n| all[*n]).collect();
    out.sort();
    out
}
fn looks() -> [(&'static str, Look); 3] {
    let look = |grid, auto| Look { size: Size::Medium, grid, auto };
    [("free", look(false, false)), ("grid", look(true, false)), ("auto", look(true, true))]
}

#[test]
fn icons_land_where_it_is_shown() {
    with("icons_land_where_it_is_shown", 16, |icons, list, _| unsafe {
        check_landings(icons, list);
        let root = GetParent(icons.window).unwrap();
        crate::desk_widgets::begin_for_test(root, icons);
        assert!(crate::desk_widgets::active());
        check_landings(icons, list);
        crate::desk_widgets::end(root);
    });
}

fn check_landings(icons: &Icons, list: &List) {
    unsafe {
        let door = door(icons);
        select(list, &[]);
        assert!(icons.data().is_err(), "nothing is selected");
        let folder = row(list, "folder");
        let files: Vec<usize> = (0..17).filter(|n| *n != folder).collect();
        let mut tried = 0;
        for (name, look) in looks() {
            for (what, rows) in [("one", &files[..1]), ("together", &files[..4]), ("apart", &[files[0], files[4], files[8]][..]), ("pile", &files[..13])] {
                // From the picture of the first one: a free place, one that is taken, edges, the other screen and beside the screens.
                for (to, x, y) in [
                    ("free", 900, 800),
                    ("taken", 0, 0),
                    ("left edge", 3, 900),
                    ("bottom", 1200, 1630),
                    ("right edge", 2555, 700),
                    ("other screen", 2900, 60),
                    ("its end", 3630, 1910),
                    ("no screen", 1000, 20),
                ] {
                    list.look.set(Look { grid: true, auto: false, ..look });
                    let all = list.entries.borrow().len();
                    let cells = list.grid.borrow().row(all);
                    list.put_all(&cells);
                    list.look.set(look);
                    if what == "apart" && !look.auto {
                        list.put(files[8], 1500, 1100);
                        list.put(files[4], 700, 300);
                    }
                    select(list, rows);
                    let before = list.points();
                    let data = icons.data().unwrap();
                    let p = before[rows[0]];
                    let from = POINT { x: p.0 + 20, y: p.1 + 30 };
                    if to == "free" {
                        assert_eq!(list.pieces(rows[0], from).len(), if what == "pile" { 1 } else { rows.len() });
                    }
                    hold(list, LVN_BEGINDRAG, rows[0], from);
                    let taken = before[files[15]];
                    let at = if to == "taken" { POINTL { x: taken.0 + 20, y: taken.1 + 30 } } else { POINTL { x, y } };
                    let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
                    door.DragEnter(&data, MK_LBUTTON, POINTL { x: from.x, y: from.y }, &mut e).unwrap();
                    e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
                    door.DragOver(MK_LBUTTON, at, &mut e).unwrap();
                    assert_eq!(e, DROPEFFECT_MOVE);
                    assert!(desk_landing::moving());
                    let promised = shown(list);
                    assert_eq!(list.points(), before, "nothing moves before it is dropped");
                    e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
                    door.Drop(&data, Default::default(), at, &mut e).unwrap();
                    crate::desk_drop::dragged();
                    if crate::desk_widgets::active() {
                        crate::desk_widgets::sync_for_test();
                    }
                    assert_eq!(promised.len(), rows.len());
                    assert_eq!(promised, stand(list, rows), "{name}, {what}, {to}");
                    assert!(desk_landing::now().is_none());
                    for (x, y) in promised {
                        assert!(SCREENS.iter().any(|s| x >= s.left && y >= s.top && x + 48 <= s.right && y + 48 <= s.bottom), "{name}, {what}, {to}: off the screens at {x},{y}");
                    }
                    tried += 1;
                }
            }
        }
        assert_eq!(tried, 96);
    }
}

#[test]
fn a_folder_is_shown_instead_of_a_place_and_escape_changes_nothing() {
    with("a_folder_is_shown_instead_of_a_place_and_escape_changes_nothing", 3, |icons, list, _| unsafe {
        let door = door(icons);
        let (folder, file) = (row(list, "folder"), row(list, "000.txt"));
        let before = list.points();
        select(list, &[file]);
        let data = icons.data().unwrap();
        hold(list, LVN_BEGINDRAG, file, POINT { x: before[file].0 + 20, y: before[file].1 + 20 });
        let (on, off) = (POINTL { x: before[folder].0 + 24, y: before[folder].1 + 24 }, POINTL { x: 900, y: 800 });
        let over = |at| {
            let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            door.DragOver(MK_LBUTTON, at, &mut e).unwrap();
            desk_landing::now()
        };
        let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        door.DragEnter(&data, MK_LBUTTON, off, &mut e).unwrap();
        assert!(!over(off).unwrap().onto);
        assert!(over(on).unwrap().onto && !desk_landing::moving());
        assert_eq!(shown(list), [before[folder]]);
        assert_eq!(crate::desk_glass::target_now(), folder as i32);
        assert!(!over(off).unwrap().onto);
        // What Escape does, and leaving for a window of another program.
        door.DragLeave().unwrap();
        crate::desk_drop::dragged();
        assert!(desk_landing::now().is_none());
        assert_eq!(list.points(), before);
        // Ctrl makes copies, and those get names and places that are not known before.
        hold(list, LVN_BEGINDRAG, file, POINT::default());
        let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        door.DragEnter(&data, MK_LBUTTON | MK_CONTROL, off, &mut e).unwrap();
        assert!(desk_landing::now().is_none());
        door.DragLeave().unwrap();
        crate::desk_drop::dragged();
    });
}

/// Exercise real shell drop targets without launching a program or sending anything to the user's bin.
#[test]
fn a_program_and_the_bin_take_the_drop_instead_of_a_place() {
    with("a_program_and_the_bin_take_the_drop_instead_of_a_place", 2, |icons, list, dir| unsafe {
        let desk = dir.join("desk");
        fs::copy(std::env::current_exe().unwrap(), desk.join("receiver.exe")).unwrap();
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        let id = ILCreateFromPathW(&HSTRING::from(crate::desktop::BIN));
        assert!(!id.is_null());
        link.SetIDList(id).unwrap();
        ILFree(Some(id));
        link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(desk.join("bin.lnk").as_path()), true).unwrap();
        until(|| icons.places().len() == 5);
        let root = GetParent(icons.window).unwrap();
        crate::desk_widgets::begin_for_test(root, icons);
        let door = door(icons);
        let file = row(list, "000.txt");
        select(list, &[file]);
        let before = list.points();
        let data = icons.data().unwrap();
        hold(list, LVN_BEGINDRAG, file, POINT { x: before[file].0 + 20, y: before[file].1 + 20 });
        let allowed = DROPEFFECT_MOVE | DROPEFFECT_COPY | DROPEFFECT_LINK;
        let font = HFONT(list.send(WM_GETFONT, 0, 0) as _);
        // The label stays on the real screen, which may be as small as 1024 by 768.
        let (ghost, source) = crate::desk_ghost::begin(vec![], false, font, 1.0, || Some(POINT { x: 500, y: 400 }));
        for name in ["receiver.exe", "bin.lnk"] {
            let n = row(list, name);
            let at = POINTL { x: before[n].0 + 24, y: before[n].1 + 24 };
            let mut effect = allowed;
            door.DragEnter(&data, MK_LBUTTON, at, &mut effect).unwrap();
            assert!(desk_landing::now().is_some_and(|s| s.onto), "{name}, {effect:?}");
            assert_eq!(shown(list), [before[n]]);
            assert!(crate::desk_drop::special_target(), "{name}");
            let _ = source.GiveFeedback(effect);
            assert!(windows_of_ghost().is_empty());
            door.DragLeave().unwrap();
            assert!(!crate::desk_drop::special_target());
            assert!(desk_landing::now().is_none());
        }
        let at = POINTL { x: 900, y: 800 };
        for (keys, want, label) in [
            (MK_CONTROL, DROPEFFECT_COPY, "Copy here"),
            (MK_SHIFT, DROPEFFECT_MOVE, "Move here"),
            (MODIFIERKEYS_FLAGS(0x20), DROPEFFECT_LINK, "Create shortcuts here"),
            (MK_CONTROL | MK_SHIFT, DROPEFFECT_LINK, "Create shortcuts here"),
        ] {
            let mut effect = allowed;
            door.DragEnter(&data, MK_LBUTTON | keys, at, &mut effect).unwrap();
            assert_eq!(effect, want);
            assert_eq!(crate::desk_ghost::label(effect), Some(smooth_core::i18n::tr(label)));
            let _ = source.GiveFeedback(effect);
            until(|| windows_of_ghost().len() == 1);
            let r = windows_of_ghost()[0];
            assert_eq!((r.left, r.top), (520, 430));
            assert!(r.right - r.left > 40 && r.bottom - r.top > 15);
            door.DragLeave().unwrap();
            let _ = source.GiveFeedback(DROPEFFECT_NONE);
            until(|| windows_of_ghost().is_empty());
        }
        drop(ghost);
        crate::desk_drop::dragged();
        assert_eq!(list.points(), before);
        crate::desk_widgets::end(root);
    });
}

#[test]
fn pending_drops_keep_both_places() {
    with("pending_drops_keep_both_places", 2, |icons, list, dir| check_pending(icons, list, dir, false));
}

#[test]
fn pending_drop_is_not_a_rename() {
    with("pending_drop_is_not_a_rename", 2, |icons, list, dir| check_pending(icons, list, dir, true));
}

fn check_pending(icons: &Icons, list: &List, dir: &Path, delete: bool) {
    let root = unsafe { GetParent(icons.window) }.unwrap();
    crate::desk_widgets::begin_for_test(root, icons);
    list.receiving(true);
    let desk = dir.join("desk");
    let old = desk.join("file 000.txt");
    if delete {
        fs::remove_file(&old).unwrap();
    }
    let mut promised = vec![];
    for (name, x) in [("A.txt", 900), ("B.txt", 1700)].into_iter().take(if delete { 1 } else { 2 }) {
        let at = POINT { x, y: 800 };
        promised.push((name, list.arriving(1, at)[0]));
        list.expect(&[dir.join(name)], at);
        fs::write(desk.join(name), "incoming").unwrap();
    }
    list.work.refresh();
    until(|| {
        let ready = list.work.ready.lock().unwrap();
        let Some(r) = ready.as_ref() else { return false };
        r.entries.keys().any(|k| Path::new(k) == old) != delete && promised.iter().all(|(name, _)| r.entries.keys().any(|k| k.ends_with(name)))
    });
    list.receiving(false);
    crate::desk_widgets::sync_for_test();
    crate::desk_widgets::end(root);
    for (name, place) in promised {
        assert_eq!(list.points()[row(list, name)], place, "{name}");
    }
    assert!(list.expected.borrow().is_empty());
}

/// A desktop that takes files and brings none of them, as when the user stops it or the disk is full.
#[implement(IDropTarget, Agile = false)]
struct Nowhere(HRESULT);
impl IDropTarget_Impl for Nowhere_Impl {
    fn DragEnter(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e = DROPEFFECT_COPY };
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { *e = DROPEFFECT_COPY };
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        Ok(())
    }
    fn Drop(&self, _: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, _: *mut DROPEFFECT) -> Result<()> {
        self.0.ok()
    }
}
/// Drop this file where nothing comes of it. Where it was promised to go.
fn in_vain(icons: &Icons, list: &List, file: &Path, end: HRESULT, goes_on: bool) -> (i32, i32) {
    unsafe {
        fs::write(file, "x").unwrap();
        crate::desk_drop::shut(icons.window);
        let door = crate::desk_drop::door_to(icons, Nowhere(end).into()).unwrap();
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file), None).unwrap();
        let data: IDataObject = contents::slow::Slow(item.BindToHandler(None, &BHID_DataObject).unwrap(), AtomicBool::new(goes_on)).into();
        let (at, mut e) = (POINTL { x: 1300, y: 900 }, DROPEFFECT_COPY);
        door.DragEnter(&data, MK_LBUTTON | MK_CONTROL, at, &mut e).unwrap();
        let promised = shown(list);
        assert_eq!(door.Drop(&data, MK_CONTROL, at, &mut e).is_ok(), end.is_ok());
        assert_eq!(promised.len(), 1);
        promised[0]
    }
}

#[test]
fn a_drop_that_came_to_nothing_leaves_no_place_behind() {
    with("a_drop_that_came_to_nothing_leaves_no_place_behind", 3, |icons, list, dir| {
        let desk = dir.join("desk");
        let appears = |name: &str| until(|| list.entries.borrow().iter().any(|(k, _)| k.ends_with(name)));
        // Stopped. Another icon that gets this name keeps its place.
        let promised = in_vain(icons, list, &dir.join("stopped.txt"), S_OK, false);
        let before = list.points()[row(list, "file 000.txt")];
        assert_ne!(before, promised);
        fs::rename(desk.join("file 000.txt"), desk.join("stopped.txt")).unwrap();
        appears("stopped.txt");
        assert_eq!(list.points()[row(list, "stopped.txt")], before);
        // Failed. A later file of this name is a new one.
        let promised = in_vain(icons, list, &dir.join("failed.txt"), E_FAIL, false);
        fs::write(desk.join("failed.txt"), "later").unwrap();
        appears("failed.txt");
        assert_ne!(list.points()[row(list, "failed.txt")], promised);
        // Windows goes on by itself, and may have been stopped since. Each file that comes shows that it was not.
        let at = |name: &str| list.points()[row(list, name)];
        let heard = || list.expected.borrow().values().next().unwrap().heard.clone();
        let ago = |t: Duration| heard().set(Instant::now().checked_sub(t).unwrap());
        let promised = in_vain(icons, list, &dir.join("slow.txt"), S_OK, true);
        ago(arrange::PATIENCE - Duration::from_secs(20));
        fs::write(desk.join("slow.txt"), "x").unwrap();
        appears("slow.txt");
        assert_eq!(at("slow.txt"), promised);
        list.expect(&[dir.join("one.txt"), dir.join("two.txt")], POINT { x: 1300, y: 300 });
        ago(arrange::PATIENCE - Duration::from_secs(20));
        fs::write(desk.join("one.txt"), "x").unwrap();
        appears("one.txt");
        assert!(heard().get().elapsed() < Duration::from_secs(20));
        ago(arrange::PATIENCE);
        let gap = list.arriving(1, POINT { x: 1300, y: 300 })[0];
        fs::write(desk.join("two.txt"), "x").unwrap();
        appears("two.txt");
        assert_ne!(at("two.txt"), gap);
        assert!(list.expected.borrow().is_empty());
    });
}

/// New files wait until the drag is over, but an icon can still be moved by something else.
#[test]
fn a_place_that_is_taken_meanwhile_is_not_shown_any_more() {
    with("a_place_that_is_taken_meanwhile_is_not_shown_any_more", 3, |icons, list, _| unsafe {
        let door = door(icons);
        let (file, other) = (row(list, "000.txt"), row(list, "001.txt"));
        list.look.set(Look { size: Size::Medium, grid: true, auto: false });
        list.line_up();
        select(list, &[file]);
        let data = icons.data().unwrap();
        let p = list.points()[file];
        hold(list, LVN_BEGINDRAG, file, POINT { x: p.0 + 20, y: p.1 + 20 });
        let at = POINTL { x: 1000, y: 900 };
        let over = || {
            let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            door.DragOver(MK_LBUTTON, at, &mut e).unwrap();
            shown(list)
        };
        let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        door.DragEnter(&data, MK_LBUTTON, at, &mut e).unwrap();
        let first = over();
        list.put(other, first[0].0, first[0].1);
        let second = over();
        assert_ne!(first, second, "another icon has gone there");
        e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        door.Drop(&data, Default::default(), at, &mut e).unwrap();
        crate::desk_drop::dragged();
        assert_eq!(second, stand(list, &[file]));
    });
}

#[test]
fn files_from_elsewhere_land_where_it_is_shown() {
    with("files_from_elsewhere_land_where_it_is_shown", 5, |icons, list, dir| unsafe {
        let door = door(icons);
        check_arrivals(icons, list, dir, &door, "plain");
        let root = GetParent(icons.window).unwrap();
        crate::desk_widgets::begin_for_test(root, icons);
        check_arrivals(icons, list, dir, &door, "widgets");
        crate::desk_widgets::end(root);
    });
}

fn check_arrivals(icons: &Icons, list: &List, dir: &Path, door: &IDropTarget, mode: &str) {
    unsafe {
        for (name, look) in looks() {
            list.look.set(look);
            list.line_up();
            let files: Vec<PathBuf> = (0..3).map(|n| dir.join(format!("{mode} {name} {n}.txt"))).collect();
            files.iter().for_each(|f| fs::write(f, "x").unwrap());
            let ids: Vec<_> = files.iter().map(|f| ILCreateFromPathW(&HSTRING::from(f.as_path())) as *const ITEMIDLIST).collect();
            let data: IDataObject = SHCreateShellItemArrayFromIDLists(&ids).unwrap().BindToHandler(None, &BHID_DataObject).unwrap();
            let at = POINTL { x: 1300, y: if mode == "widgets" { 1150 } else { 900 } };
            let mut e = DROPEFFECT_COPY;
            door.DragEnter(&data, MK_LBUTTON | MK_CONTROL, at, &mut e).unwrap();
            let promised = shown(list);
            assert_eq!(promised.len(), 3, "{mode}, {name}");
            assert!(promised.windows(2).all(|p| p[0] != p[1]), "stacked: {mode}, {name}");
            e = DROPEFFECT_COPY;
            let before = icons.places().len();
            door.Drop(&data, MK_CONTROL, at, &mut e).unwrap();
            until(|| icons.places().len() == before + 3);
            let rows: Vec<usize> = files.iter().map(|f| row(list, &f.file_name().unwrap().to_string_lossy())).collect();
            if mode == "widgets" {
                crate::desk_widgets::sync_for_test();
            }
            assert_eq!(promised, stand(list, &rows), "{mode}, {name}");
            // Once more: now there is something with these names, and the user is going to be asked.
            e = DROPEFFECT_COPY;
            door.DragEnter(&data, MK_LBUTTON | MK_CONTROL, at, &mut e).unwrap();
            assert!(desk_landing::now().is_none());
            door.DragLeave().unwrap();
            ids.into_iter().for_each(|id| ILFree(Some(id)));
        }
    }
}

#[test]
fn pictures_are_held_where_the_icon_was_taken() {
    with("pictures_are_held_where_the_icon_was_taken", 20, |_, list, _| {
        let opaque =
            |p: &Pixels, l: i32, t: i32, w: i32, h: i32| (t..t + h).flat_map(|y| (l..l + w).map(move |x| (x, y))).filter(|(x, y)| p.bgra[((y * p.w as i32 + x) * 4 + 3) as usize] > 128).count();
        let all = list.points();
        let (a, b) = (all[1], all[15]);
        let from = POINT { x: a.0 + 31, y: a.1 + 12 };
        select(list, &[1, 15]);
        let pieces = list.pieces(1, from);
        assert_eq!(pieces.len(), 2);
        for (piece, p) in pieces.iter().zip([a, b]) {
            // The picture of the icon is where it stands, in its own size, and the name is below it.
            let (x, y) = (p.0 - from.x - piece.at.0, p.1 - from.y - piece.at.1);
            assert!(x >= 0 && y >= 0 && x + 48 <= piece.picture.w as i32 && y + 48 < piece.picture.h as i32, "{x},{y} in {:?}", piece.picture);
            assert!(opaque(&piece.picture, x, y, 48, 48) > 400, "no icon");
            let icon = list.picture_of(1).unwrap();
            let same = |(i, q): (usize, &[u8; 4])| q[3] != 255 || piece.picture.bgra[((y as usize + i / 48) * piece.picture.w as usize + x as usize + i % 48) * 4..][..4] == *q;
            assert!(icon.w == 48 && icon.bgra.as_chunks::<4>().0.iter().enumerate().all(same), "the icon is beside the point it is held at");
            assert!(opaque(&piece.picture, 0, y + 50, piece.picture.w as i32, piece.picture.h as i32 - y - 50) > 60, "no name");
            assert_eq!(opaque(&piece.picture, 0, 0, piece.picture.w as i32, y.max(1)), 0, "something above the icon");
        }
        // Many are one pile, still held at the same point.
        select(list, &(0..14).collect::<Vec<_>>());
        let pile = list.pieces(1, from);
        assert_eq!(pile.len(), 1);
        let (x, y) = (a.0 - from.x - pile[0].at.0, a.1 - from.y - pile[0].at.1);
        assert_eq!((x, y + 48), (0, pile[0].picture.h as i32));
        assert!(pile[0].picture.w < 100 && opaque(&pile[0].picture, pile[0].picture.w as i32 - 20, 2, 16, 16) > 200, "no number");
    });
}

fn windows_of_ghost() -> Vec<RECT> {
    unsafe {
        let (mut h, mut out) = (HWND::default(), vec![]);
        while let Ok(next) = FindWindowExW(None, Some(h), w!("ShelliteDragged"), None) {
            h = next;
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_ok() {
                out.push(r);
            }
        }
        out
    }
}
#[test]
fn pictures_follow_the_pointer_and_go_with_the_drag() {
    use crate::desk_ghost::{empty, Ghost, Piece};
    with("pictures_follow_the_pointer_and_go_with_the_drag", 1, |_, _, _| {
        let at = Arc::new(Mutex::new(POINT { x: 100, y: 100 }));
        let pointer = at.clone();
        let pieces = vec![Piece { at: (-10, -20), picture: empty(48, 70) }, Piece { at: (300, 40), picture: empty(50, 60) }];
        let ghost = Ghost::new(pieces, move || Some(*pointer.lock().unwrap()));
        let corners = || {
            let mut all: Vec<_> = windows_of_ghost().iter().map(|r| (r.left, r.top, r.right - r.left, r.bottom - r.top)).collect();
            all.sort();
            all
        };
        until(|| corners() == [(90, 80, 48, 70), (400, 140, 50, 60)]);
        // Also beyond the edges and on a screen to the left: nothing is cut or held back.
        for (x, y) in [(1000, 500), (-300, -50), (5000, 3000)] {
            *at.lock().unwrap() = POINT { x, y };
            until(|| corners() == [(x - 10, y - 20, 48, 70), (x + 300, y + 40, 50, 60)]);
        }
        drop(ghost);
        assert!(windows_of_ghost().is_empty());
    });
}

/// The whole way from what the list says to the end of the drag, which Escape brings about here.
#[test]
fn the_view_drags_its_own_pictures() {
    with("the_view_drags_its_own_pictures", 3, |icons, list, _| unsafe {
        select(list, &[1, 2]);
        list.faint.replace(vec![list.entries.borrow()[0].0.clone()]);
        list.faint();
        let faint = |list: isize| (0..4).map(|n| SendMessageW(util::hwnd(list), LVM_GETITEMSTATE, Some(WPARAM(n)), Some(LPARAM(LVIS_CUT.0 as _))).0 != 0).collect::<Vec<_>>();
        let (to, desk) = (GetCurrentThreadId(), GetThreadDesktop(GetCurrentThreadId()).unwrap().0 as usize);
        let (over, done) = std::sync::mpsc::channel::<()>();
        let window = util::id(list.list);
        let watcher = std::thread::spawn(move || {
            SetThreadDesktop(HDESK(desk as _)).unwrap();
            let (mut most, mut lifted) = (0, vec![]);
            while done.recv_timeout(Duration::from_millis(50)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                most = most.max(windows_of_ghost().len());
                if most < 2 {
                    continue;
                }
                let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
                let _ = GetGUIThreadInfo(to, &mut g);
                if lifted.is_empty() {
                    lifted = faint(window);
                }
                for (m, w) in [(WM_KEYDOWN, VK_ESCAPE.0 as usize), (WM_MOUSEMOVE, MK_LBUTTON.0 as usize)] {
                    let _ = PostMessageW(Some(g.hwndCapture), m, WPARAM(w), LPARAM(0));
                }
            }
            (most, lifted)
        });
        let before = list.points();
        let about = NMLISTVIEW { hdr: NMHDR { hwndFrom: list.list, code: LVN_BEGINDRAG, ..Default::default() }, iItem: 1, ptAction: POINT { x: 20, y: 220 }, ..Default::default() };
        SendMessageW(icons.window, WM_NOTIFY, None, Some(LPARAM(&raw const about as isize)));
        drop(over);
        let (most, lifted) = watcher.join().unwrap();
        assert_eq!((most, lifted), (2, vec![true, true, true, false]), "the pictures, and what is faint meanwhile");
        assert_eq!(faint(util::id(list.list)), [true, false, false, false], "only what was cut before");
        assert!(windows_of_ghost().is_empty());
        assert_eq!(list.points(), before);
    });
}

/// Dragged icons have left their glass: it is around their new place, and nowhere else. A folder below them has that of the
/// landing, and not the blue of Windows below it.
#[test]
fn there_is_one_glass_for_what_is_dragged() {
    with("there_is_one_glass_for_what_is_dragged", 6, |icons, list, _| unsafe {
        // Magenta: nothing else here has that colour.
        desk_menu::dress("Segoe UI", Some("light=0\nopacity=100\nbg=101010\nline=202020\nhover=202020\nactive=303030\naccent=ff00ff\ntext=ffffff\ndim=b0b0b0\n"));
        let folder = row(list, "folder");
        // Around each icon: how many points have the accent, and how many another strong colour that is neither it nor the folder's yellow.
        let seen = || {
            let screen = GetDC(Some(list.list));
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, 600, 1200);
            let old = SelectObject(dc, bitmap.into());
            list.send(LVM_SETBKCOLOR, 0, 0x202020);
            SendMessageW(list.list, WM_PRINTCLIENT, Some(WPARAM(dc.0 as _)), Some(LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as _)));
            SelectObject(dc, old);
            let picture = crate::image::from_hbitmap(bitmap).unwrap();
            let _ = (DeleteDC(dc), DeleteObject(bitmap.into()), ReleaseDC(Some(list.list), screen));
            (0..list.entries.borrow().len())
                .map(|n| {
                    let mut r = RECT { left: LVIR_BOUNDS as i32, ..Default::default() };
                    list.send(LVM_GETITEMRECT, n as _, &raw mut r as isize);
                    let inside = |i: usize| (r.left..r.right).contains(&((i % 600) as i32)) && (r.top..r.bottom).contains(&((i / 600) as i32));
                    let of = |f: fn(i32, i32, i32) -> bool| picture.bgra.as_chunks::<4>().0.iter().enumerate().filter(|(i, q)| inside(*i) && f(q[0] as i32, q[1] as i32, q[2] as i32)).count() > 100;
                    (of(|b, g, r| b > g + 25 && r > g + 25), of(|b, g, r| b > r + 60 && g > r + 20))
                })
                .collect::<Vec<_>>()
        };
        let door = door(icons);
        for widgets in [false, true] {
            if widgets {
                crate::desk_widgets::begin_for_test(GetParent(icons.window).unwrap(), icons);
                assert!(crate::desk_widgets::active());
            }
            select(list, &[1, 2]);
            let none = vec![(false, false); 7];
            let mut chosen = none.clone();
            (chosen[1].0, chosen[2].0) = (true, true);
            assert_eq!(seen(), chosen, "chosen, widgets: {widgets}");
            let (data, all) = (icons.data().unwrap(), list.points());
            hold(list, LVN_BEGINDRAG, 1, POINT { x: all[1].0 + 20, y: all[1].1 + 20 });
            list.lifted(true);
            let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            door.DragEnter(&data, MK_LBUTTON, POINTL { x: 1000, y: 900 }, &mut e).unwrap();
            assert_eq!(seen(), none, "dragged, widgets: {widgets}");
            e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            door.DragOver(MK_LBUTTON, POINTL { x: all[folder].0 + 24, y: all[folder].1 + 24 }, &mut e).unwrap();
            assert!(desk_landing::now().unwrap().onto);
            assert_eq!(shown(list), [all[folder]]);
            assert_eq!(seen(), none, "over the folder, widgets: {widgets}");
            door.DragLeave().unwrap();
            list.lifted(false);
            crate::desk_drop::dragged();
            assert_eq!(list.points(), all);
            assert!(desk_landing::now().is_none());
            assert_eq!(seen(), chosen, "after Escape, widgets: {widgets}");
            // The same from elsewhere, over a folder that is chosen itself.
            select(list, &[folder]);
            e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            door.DragEnter(&data, MK_LBUTTON, POINTL { x: all[folder].0 + 24, y: all[folder].1 + 24 }, &mut e).unwrap();
            assert!(desk_landing::now().unwrap().onto);
            assert_eq!(seen(), none, "over a chosen folder, widgets: {widgets}");
            door.DragLeave().unwrap();
            assert!(seen()[folder].0, "it is still chosen");
        }
        crate::desk_widgets::end(GetParent(icons.window).unwrap());
    });
}

/// Pictures to look at. `QA_OUT` is the folder for them; `landing::tests::picture` of the bar puts them together.
#[test]
#[ignore = "writes pictures to QA_OUT"]
fn pictures_of_a_drag() {
    let Some(out) = std::env::var_os("QA_OUT").map(PathBuf::from) else { return };
    with("pictures_of_a_drag --ignored", 20, move |icons, list, _| unsafe {
        let door = door(icons);
        let (folder, before) = (row(list, "folder"), list.points());
        let (w, h) = (900, 700);
        // Without a wallpaper nothing would clean what the list drew before.
        list.send(LVM_SETBKCOLOR, 0, 0x6e4628);
        for (name, rows, to) in [
            ("one", vec![1], (520, 620)),
            ("taken", vec![1], (before[17].0 + 24, before[17].1 + 24)),
            ("several", vec![1, 2, 14], (420, 560)),
            ("many", (0..16).collect(), (560, 600)),
            ("folder", vec![1, 2], (before[folder].0 + 30, before[folder].1 + 40)),
        ] {
            select(list, &rows);
            let data = icons.data().unwrap();
            let p = before[rows[0]];
            let from = POINT { x: p.0 + 24, y: p.1 + 24 };
            hold(list, LVN_BEGINDRAG, rows[0], from);
            let at = POINTL { x: to.0, y: to.1 };
            let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            door.DragEnter(&data, MK_LBUTTON, at, &mut e).unwrap();
            let now = desk_landing::now().unwrap();
            let pieces = list.pieces(rows[0], from);
            list.lifted(true);
            let screen = GetDC(Some(list.list));
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, w, h + 197);
            let old = SelectObject(dc, bitmap.into());
            SendMessageW(list.list, WM_PRINTCLIENT, Some(WPARAM(dc.0 as _)), Some(LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as _)));
            SelectObject(dc, old);
            let all = crate::image::from_hbitmap(bitmap).unwrap();
            let mut desk = crate::desk_ghost::empty(w, h);
            for (i, q) in desk.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as i32 % w, i as i32 / w);
                let s = ((y + 197) * w + x) as usize * 4;
                q[..3].copy_from_slice(&all.bgra[s..s + 3]);
                q[3] = 255;
            }
            let mut ghost = crate::desk_ghost::empty(w, h);
            pieces.iter().for_each(|p| crate::desk_ghost::lay(&mut ghost, &p.picture, at.x + p.at.0, at.y + p.at.1 - 197));
            ghost.bgra.iter_mut().for_each(|c| *c = (*c as u32 * crate::desk_ghost::OPACITY as u32 / 255) as u8);
            crate::image::save_png(&out.join(format!("{name}-desk.png")), &desk).unwrap();
            crate::image::save_png(&out.join(format!("{name}-dragged.png")), &ghost).unwrap();
            let places: Vec<_> = now.places.iter().map(|p| format!("{},{}", p.0, p.1 - 197)).collect();
            fs::write(out.join(format!("{name}.txt")), format!("{} {} {} {}", now.onto, now.size.0, now.size.1, places.join(" "))).unwrap();
            let _ = (DeleteDC(dc), DeleteObject(bitmap.into()), ReleaseDC(Some(list.list), screen));
            list.lifted(false);
            door.DragLeave().unwrap();
            crate::desk_drop::dragged();
        }
    });
}

/// Says what one movement costs the desktop.
#[test]
#[ignore = "a measurement, for a release build"]
fn time_of_a_movement() {
    with("time_of_a_movement --ignored", 200, |icons, list, _| unsafe {
        let door = door(icons);
        for (name, rows) in [("one", 1..2), ("fifty", 1..51)] {
            select(list, &rows.collect::<Vec<_>>());
            let data = icons.data().unwrap();
            hold(list, LVN_BEGINDRAG, 1, POINT { x: 20, y: 220 });
            let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
            door.DragEnter(&data, MK_LBUTTON, POINTL { x: 1000, y: 1000 }, &mut e).unwrap();
            // Wall time includes time for which this thread could not run. Count its own cycles alongside it.
            unsafe extern "system" {
                fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> BOOL;
            }
            let cycles = || {
                let mut n = 0;
                assert!(QueryThreadCycleTime(GetCurrentThread(), &mut n).as_bool());
                n
            };
            for run in 1..=5 {
                let mut took: Vec<_> = (0..2000)
                    .map(|n| {
                        let at = POINTL { x: 1400 + n % 900, y: 900 + n % 400 };
                        let mut e = DROPEFFECT_COPY | DROPEFFECT_MOVE;
                        let before = cycles();
                        let t = Instant::now();
                        door.DragOver(MK_LBUTTON, at, &mut e).unwrap();
                        let us = t.elapsed().as_secs_f64() * 1e6;
                        (us, cycles() - before)
                    })
                    .collect();
                took.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (worst, spent) = took[1999];
                let slow = took.iter().filter(|s| s.0 > 27_000.0).count();
                let (median, tail) = (took[1000].0, took[1980].0);
                took.sort_unstable_by_key(|s| s.1);
                println!("QA {name} {run}: median {median:.1} us, p99 {tail:.1} us, worst {worst:.1} us ({spent} cycles), median {} cycles, >27ms {slow}", took[1000].1);
            }
            door.DragLeave().unwrap();
            crate::desk_drop::dragged();
        }
        // The pictures, with a pointer that is somewhere else for every one on the screen.
        let busy = || {
            let mut t = [FILETIME::default(); 4];
            let [a, b, kernel, user] = &mut t;
            GetProcessTimes(GetCurrentProcess(), a, b, kernel, user).unwrap();
            t[2..].iter().map(|t| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e4).sum::<f64>()
        };
        select(list, &(1..13).collect::<Vec<_>>());
        let (pieces, seen) = (list.pieces(1, POINT { x: 20, y: 220 }), Arc::new(std::sync::atomic::AtomicI32::new(0)));
        assert_eq!(pieces.len(), 12);
        for moving in [0, 1] {
            let count = seen.clone();
            let ghost = crate::desk_ghost::Ghost::new(pieces.clone(), move || {
                let n = count.fetch_add(1, Ordering::SeqCst) * moving;
                Some(POINT { x: 500 + n % 900, y: 500 + n % 400 })
            });
            until(|| windows_of_ghost().len() == 12);
            let (from, t, before) = (seen.load(Ordering::SeqCst), Instant::now(), busy());
            std::thread::sleep(Duration::from_secs(5));
            let (frames, took, cpu) = (seen.load(Ordering::SeqCst) - from, t.elapsed().as_secs_f64(), busy() - before);
            println!("QA 12 pictures, moving {moving}: {:.0} looks at the pointer per second, {cpu:.0} ms of processor in {took:.1} s", frames as f64 / took);
            drop(ghost);
        }
    });
}
