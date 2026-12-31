//! Grid, order, sizes, names and screens of the native view, with files of its own on a private desktop.
use super::*;
use smooth_core::icons::{Size, Way};
use windows::Win32::System::Com::*;

fn name(key: &str) -> String {
    Path::new(key).file_name().unwrap().to_string_lossy().into_owned()
}
/// In the order in which they stand.
fn row(list: &List) -> Vec<String> {
    let mut all = list.places();
    all.sort_by_key(|(_, (x, y))| (*x, *y));
    all.iter().map(|(k, _)| name(k)).collect()
}
fn at(list: &List, file: &str) -> (i32, i32) {
    list.places().iter().find(|(k, _)| name(k) == file).unwrap_or_else(|| panic!("{file} is missing")).1
}
fn n(list: &List, file: &str) -> i32 {
    list.entries.borrow().iter().position(|(k, _)| name(k) == file).unwrap() as i32
}
/// Everything in the grid, and no two of them in one place.
#[track_caller]
fn in_line(list: &List) {
    let mut all = list.points();
    let grid = list.grid.borrow().clone();
    assert!(all.iter().all(|p| grid.nearest(*p) == *p), "off the grid: {all:?}");
    let many = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), many, "two in one place");
}
fn picture_size(list: &List) -> i32 {
    let (mut w, mut h) = (0, 0);
    let images = HIMAGELIST(list.send(LVM_GETIMAGELIST, LVSIL_NORMAL as _, 0));
    unsafe { ImageList_GetIconSize(images, Some(&mut w), Some(&mut h)) }.unwrap();
    assert_eq!(w, h);
    w
}
fn shortcut(to: &Path, link: &Path) {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        l.SetPath(&HSTRING::from(to)).unwrap();
        l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(link), true).unwrap();
    }
}
fn picture_of(list: &List, output: &Path) {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let src = GetDC(Some(list.list));
        let dc = CreateCompatibleDC(Some(src));
        let bitmap = CreateCompatibleBitmap(src, 700, 700);
        let old = SelectObject(dc, bitmap.into());
        let brush = CreateSolidBrush(COLORREF(0xfaf8f5));
        FillRect(dc, &RECT { left: 0, top: 0, right: 700, bottom: 700 }, brush);
        SendMessageW(list.list, WM_PRINTCLIENT, Some(WPARAM(dc.0 as _)), Some(LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as _)));
        SelectObject(dc, old);
        let mut image = crate::image::from_hbitmap(bitmap).unwrap();
        image.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        crate::image::save_png(output, &image).unwrap();
        let _ = DeleteObject(brush.into());
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(Some(list.list), src);
    }
}
fn menu_lines(m: HMENU) -> Vec<(String, u32, HMENU)> {
    unsafe {
        (0..GetMenuItemCount(Some(m)))
            .map(|i| {
                let mut text = [0u16; 200];
                GetMenuStringW(m, i as u32, Some(&mut text), MF_BYPOSITION);
                (util::text(&text), GetMenuState(m, i as u32, MF_BYPOSITION), GetSubMenu(m, i))
            })
            .collect()
    }
}

/// What this needs lives as long as the process does, like in `transfers`.
#[test]
fn arranging_on_private_desktop() {
    let id = format!("ShelliteArrange-{}", std::process::id());
    let base = crate::util::long_temp().join(&id);
    fs::create_dir(&base).unwrap();
    let path = base.clone();
    let result = std::thread::spawn(move || unsafe {
        let desk = CreateDesktopW(&HSTRING::from(id), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        SetThreadDesktop(desk).unwrap();
        OleInitialize(None).unwrap();
        arranging(&path);
        OleUninitialize();
        desk.0 as usize
    })
    .join();
    let _ = fs::remove_dir_all(base);
    // Animations of Windows can hold it a little longer. It goes with this process.
    let _ = unsafe { CloseDesktop(HDESK(result.unwrap() as _)) };
}

unsafe fn arranging(base: &Path) {
    unsafe {
        let dir = base.join("desk");
        fs::create_dir(&dir).unwrap();
        for (file, size, day) in [("a10.txt", 30, 1), ("a9.txt", 20, 3), ("b.log", 10, 2)] {
            fs::write(dir.join(file), vec![b'x'; size]).unwrap();
            let when = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + day * 86400);
            fs::File::options().write(true).open(dir.join(file)).unwrap().set_modified(when).unwrap();
        }
        fs::create_dir(dir.join("zoo")).unwrap();
        let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 1100, 800, None, None, None, None).unwrap();
        let icons = create(root, Some(&dir)).unwrap();
        desk_menu::begin(&icons);
        let list = icons.native().unwrap();
        list.dpi.set(96);
        list.measure();
        until(|| list.places().len() == 4);
        in_line(list);
        let kept = || list.work.layouts.lock().unwrap().get("").cloned().unwrap_or_default();

        // Order, and once more for the other way round.
        let sorted = |by, want: [&str; 4]| {
            list.sort(by);
            let end = Instant::now() + Duration::from_secs(3);
            until(|| row(list) == want || Instant::now() > end);
            assert_eq!(row(list), want, "{by:?} {:?}", list.places());
            in_line(list);
        };
        sorted(By::Name, ["zoo", "a9.txt", "a10.txt", "b.log"]);
        sorted(By::Name, ["zoo", "b.log", "a10.txt", "a9.txt"]);
        sorted(By::Size, ["zoo", "a10.txt", "a9.txt", "b.log"]);
        sorted(By::Date, ["zoo", "a9.txt", "b.log", "a10.txt"]);
        // What the kinds are called is up to the language of Windows. Within one it goes by name.
        list.sort(By::Kind);
        until(|| [["zoo", "b.log", "a9.txt", "a10.txt"], ["zoo", "a9.txt", "a10.txt", "b.log"]].iter().any(|want| row(list) == *want));
        in_line(list);
        sorted(By::Name, ["zoo", "a9.txt", "a10.txt", "b.log"]);
        sorted(By::Name, ["zoo", "b.log", "a10.txt", "a9.txt"]);
        assert_eq!(kept().len(), 4, "an order is written down");

        // One step with the keyboard. Whoever stands there changes places.
        let _ = SetFocus(Some(list.list));
        let key = |message, key: VIRTUAL_KEY| icons.takes(&MSG { hwnd: list.list, message, wParam: WPARAM(key.0 as _), ..Default::default() });
        let (first, second) = (at(list, "zoo"), at(list, "b.log"));
        icons.choose(n(list, "zoo")).unwrap();
        assert!(key(WM_SYSKEYDOWN, VK_DOWN));
        assert_eq!((at(list, "zoo"), at(list, "b.log")), (second, first));
        assert!(key(WM_SYSKEYDOWN, VK_RIGHT));
        assert_eq!(at(list, "zoo"), (second.0 + list.cell.get().0, second.1));
        assert_eq!(kept()[&dir.join("zoo").to_string_lossy().into_owned()], at(list, "zoo"));
        let before = list.places();
        assert!(key(WM_SYSKEYDOWN, VK_UP) && key(WM_SYSKEYDOWN, VK_UP));
        assert_eq!(at(list, "zoo").1, first.1, "no further than the edge");
        assert!(!key(WM_SYSKEYDOWN, VK_F4), "Alt+F4 is not ours");
        assert_eq!(before.len(), list.places().len());
        assert_eq!(list.chosen(), 1);

        // A drop on somebody else's place takes the next one.
        let p = list.position(n(list, "zoo") as _).unwrap();
        let to = at(list, "b.log");
        list.move_selected(p, POINT { x: to.0 + 3, y: to.1 + 3 }).unwrap();
        in_line(list);
        assert_eq!(at(list, "b.log"), to);

        // Without gaps, whatever comes and goes.
        list.move_selected(POINT::default(), POINT { x: 500, y: 300 }).unwrap();
        assert!(at(list, "zoo").0 > 400);
        let look = list.look.get();
        list.set_look(Look { auto: true, ..look });
        assert_eq!(list.grid.borrow().row(4).len(), 4);
        let tight = |many: usize| {
            let mut all = list.points();
            all.sort();
            all == list.grid.borrow().row(many)
        };
        assert!(tight(4));
        assert_eq!(row(list)[3], "zoo");
        list.move_selected(POINT::default(), POINT { x: first.0 + 24, y: first.1 + 24 }).unwrap();
        assert_eq!(row(list)[0], "zoo", "dropped in between");
        assert!(tight(4));
        fs::write(dir.join("new.txt"), b"").unwrap();
        until(|| list.places().len() == 5);
        assert!(tight(5) && row(list)[4] == "new.txt");
        fs::remove_file(dir.join(&row(list)[1])).unwrap();
        until(|| list.places().len() == 4);
        assert!(tight(4));
        list.set_look(look);

        // Another name in the same place. Selected only if it was given here.
        let gone = row(list)[1].clone();
        icons.choose(n(list, &gone)).unwrap();
        let place = at(list, &gone);
        fs::rename(dir.join(&gone), dir.join("other.txt")).unwrap();
        until(|| row(list).contains(&"other.txt".to_string()));
        assert_eq!((at(list, "other.txt"), list.chosen()), (place, 0));
        icons.choose(n(list, "other.txt")).unwrap();
        assert!(key(WM_KEYDOWN, VK_F2));
        let edit = HWND(list.send(LVM_GETEDITCONTROL, 0, 0) as _);
        let ends = || {
            let r = SendMessageW(edit, EM_GETSEL, None, None).0;
            (r & 0xffff, r >> 16)
        };
        let shown = list.entries.borrow()[n(list, "other.txt") as usize].1.label.clone();
        until(|| ends() == (0, 5));
        assert!(shown.starts_with("other"));
        SetWindowTextW(edit, &HSTRING::from(shown.replace("other", "mine"))).unwrap();
        assert!(icons.takes(&MSG { hwnd: edit, message: WM_KEYDOWN, wParam: WPARAM(VK_RETURN.0 as _), ..Default::default() }));
        until(|| row(list).contains(&"mine.txt".to_string()));
        assert_eq!((at(list, "mine.txt"), list.chosen()), (place, 1));
        assert!(kept().contains_key(&*dir.join("mine.txt").to_string_lossy()));

        // The arrow of a shortcut, and a name for what was just made.
        shortcut(&dir.join("mine.txt"), &dir.join("link.lnk"));
        until(|| list.places().len() == 5);
        let sign = |file| list.entries.borrow()[n(list, file) as usize].1.sign;
        assert!(sign("link.lnk") > 0 && sign("mine.txt") == 0);
        assert_eq!(list.send(LVM_GETITEMSTATE, n(list, "link.lnk") as _, LVIS_OVERLAYMASK.0 as _) >> 8, sign("link.lnk") as isize);
        list.name_next();
        fs::write(dir.join("made.txt"), b"").unwrap();
        until(|| list.send(LVM_GETEDITCONTROL, 0, 0) != 0);
        assert!(icons.takes(&MSG { hwnd: HWND(list.send(LVM_GETEDITCONTROL, 0, 0) as _), message: WM_KEYDOWN, wParam: WPARAM(VK_ESCAPE.0 as _), ..Default::default() }));

        // Sizes with and without a list of Windows, also at another scale.
        let windows = |px| art::of_windows(px).is_some();
        let cell = list.cell.get();
        for (size, dpi, px) in [(Size::Large, 96, 96), (Size::Small, 96, 32), (Size::Medium, 144, 72), (Size::Large, 192, 192), (Size::Medium, 96, 48)] {
            list.dpi.set(dpi);
            list.look.set(Look { size, ..look });
            list.measure();
            until(|| picture_size(list) == px);
            assert_eq!(list.own.borrow().is_some(), !windows(px), "{px}");
            list.line_up();
            in_line(list);
            if let (Some(out), 96) = (std::env::var_os("SHELLITE_NATIVE_PREVIEW"), px) {
                picture_of(list, &Path::new(&out).with_extension("large.png"));
            }
        }
        assert_eq!(list.cell.get(), cell);
        let wheel = |by: i16| icons.takes(&MSG { hwnd: list.list, message: WM_MOUSEWHEEL, wParam: WPARAM((by as u16 as usize) << 16 | 8), ..Default::default() });
        assert!(wheel(120) && list.look.get().size == Size::Large);
        until(|| picture_size(list) == 96);
        fs::write(dir.join("late.txt"), b"").unwrap();
        until(|| list.places().len() == 7);
        in_line(list);
        assert!(wheel(-120) && picture_size(list) == 48);
        list.line_up();

        // The menu has the lines that only a view has.
        let m = CreatePopupMenu().unwrap();
        let shell: IContextMenu = icons.folder().unwrap().CreateViewObject(root).unwrap();
        shell.QueryContextMenu(m, 0, 1, 0x7fff, CMF_NODEFAULT).ok().unwrap();
        println!("the shell's own lines: {:?}", menu_lines(m).iter().map(|l| l.0.clone()).collect::<Vec<_>>());
        list.extend(m, true, &mut vec![]);
        let lines = menu_lines(m);
        let (view, sort) = (menu_lines(lines[0].2), menu_lines(lines[1].2));
        assert_eq!((view.len(), sort.len()), (6, 4));
        let on = |l: &(String, u32, HMENU)| l.1 & MF_CHECKED.0 != 0;
        assert_eq!(view.iter().map(on).collect::<Vec<_>>(), [false, true, false, false, false, true]);
        assert!(list.command(&icons, GetMenuItemID(lines[0].2, 5) as u32) && !list.look.get().grid);
        assert!(list.command(&icons, GetMenuItemID(lines[0].2, 2) as u32) && list.look.get().size == Size::Small);
        assert!(!list.command(&icons, 1));
        DestroyMenu(m).unwrap();
        // Off the grid a step is a small one.
        icons.choose(0).unwrap();
        let p = list.position(0).unwrap();
        assert!(key(WM_SYSKEYDOWN, VK_RIGHT));
        assert_eq!(list.position(0).unwrap(), POINT { x: p.x + list.cell.get().0 / 4, y: p.y });
        list.set_look(look);
        in_line(list);

        // The second screen goes away and comes back.
        let (left, right) = (RECT { left: 0, top: 0, right: 500, bottom: 740 }, RECT { left: 560, top: 100, right: 1100, bottom: 700 });
        list.place(&[left, right], "both".into());
        list.sort(By::Name);
        until(|| kept_in(list, "both") == 7);
        for file in ["zoo", "mine.txt"] {
            icons.choose(n(list, file)).unwrap();
            let p = list.position(n(list, file) as _).unwrap();
            list.move_selected(p, POINT { x: 900, y: 400 }).unwrap();
        }
        in_line(list);
        let both = list.places();
        assert!(at(list, "zoo").0 >= 560 && at(list, "mine.txt").0 >= 560);
        list.place(&[left], "one".into());
        in_line(list);
        assert!(list.points().iter().all(|p| p.0 < 500));
        list.place(&[left, right], "both".into());
        assert_eq!(list.places(), both);
        // With the keyboard from one screen to the other.
        while at(list, "zoo").0 >= 560 {
            icons.choose(n(list, "zoo")).unwrap();
            let before = at(list, "zoo");
            list.step(Way::Left);
            assert_ne!(at(list, "zoo"), before);
        }
        in_line(list);

        // While the kept places cannot be read, only what is moved is written down. The rest goes back once they can.
        let queue = list.work.flushing.lock().unwrap(); // the worker of a test folder throws away what is queued
        let kept: Places = list.places().into_iter().collect();
        list.work.layouts.lock().unwrap().clear();
        list.work.save.lock().unwrap().clear();
        list.work.unread.store(true, Ordering::Release);
        let all = list.points();
        list.put(n(list, "mine.txt") as _, 300, 300);
        list.step(Way::Down);
        let moved = at(list, "zoo");
        assert!(!all.contains(&moved), "to a free place");
        assert_eq!(list.work.save.lock().unwrap()["both"].len(), 1);
        assert!(list.work.know(util::id(icons.window), || Ok([("both".into(), kept.clone())].into())));
        until(|| list.places().iter().all(|(k, p)| *p == if name(k) == "zoo" { moved } else { kept[k] }));
        in_line(list);
        drop(queue);

        let work = Arc::downgrade(&list.work);
        DestroyWindow(root).unwrap();
        drop(icons);
        until(|| work.upgrade().is_none());
    }
}
fn kept_in(list: &List, layout: &str) -> usize {
    list.work.layouts.lock().unwrap().get(layout).map_or(0, |l| l.len())
}
