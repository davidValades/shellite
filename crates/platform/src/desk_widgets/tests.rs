use super::*;
use std::{
    fs,
    time::{Duration, Instant},
};
use windows::Win32::System::{ProcessStatus::*, StationsAndDesktops::*, Threading::*};

fn temporary() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("shellite-widget-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn interrupted_writes_leave_the_previous_layout_and_malformed_files_are_untouched() {
    let dir = temporary();
    let path = dir.join("layout.json");
    let mut before = sample();
    before.cells.entry("A".into()).or_default().insert(4, (55, 80));
    store::save(&path, &before).unwrap();
    let partial = dir.join("layout.tmp");
    fs::write(&partial, b"{").unwrap();
    assert_eq!(settings(&path, false), Some(before));
    assert!(settings(&partial, false).is_none());
    assert_eq!(fs::read(&partial).unwrap(), b"{");
    fs::remove_file(path).unwrap();
    fs::remove_file(partial).unwrap();
    fs::remove_dir(dir).unwrap();
}

fn pump(ms: u64) {
    unsafe {
        let end = Instant::now() + Duration::from_millis(ms);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            MsgWaitForMultipleObjectsEx(None, left.as_millis() as u32 + 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
fn metrics() -> (u64, usize, u64, u64) {
    unsafe {
        let h = GetCurrentProcess();
        let mut io = IO_COUNTERS::default();
        GetProcessIoCounters(h, &mut io).unwrap();
        let mut mem = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as _, ..Default::default() };
        GetProcessMemoryInfo(h, (&raw mut mem).cast(), mem.cb).unwrap();
        let mut k = FILETIME::default();
        let mut u = FILETIME::default();
        GetProcessTimes(h, &mut FILETIME::default(), &mut FILETIME::default(), &mut k, &mut u).unwrap();
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) + t.dwLowDateTime as u64;
        (ticks(k) + ticks(u), mem.PrivateUsage, io.ReadOperationCount, io.WriteOperationCount)
    }
}
fn idle(label: &str) {
    pump(800);
    let mut samples = vec![];
    for _ in 0..3 {
        let a = metrics();
        pump(3000);
        let b = metrics();
        samples.push((b.0 - a.0, b.1, b.2 - a.2, b.3 - a.3));
    }
    println!("{label} 3s (cpu_100ns, private_bytes, process_reads, process_writes) {samples:?}");
}

#[test]
fn a_rectangle_does_not_outlive_its_button_or_the_widgets() {
    let _turn = desk_select::TURN.lock().unwrap_or_else(|e| e.into_inner());
    std::thread::spawn(|| unsafe {
        let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteMarquee{}", std::process::id())), None, None, Default::default(), 0x1ff, None).unwrap();
        SetThreadDesktop(desk).unwrap();
        desk_select::on_change(Arc::new(|()| {}));
        let root = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP | WS_VISIBLE, 0, 0, 800, 600, None, None, None, None).unwrap();
        let drag = || {
            let mut app = App::new(HWND::default(), None, false);
            app.root = root;
            app.contrast = false;
            assert!(SetWindowSubclass(root, Some(input::host), SUB, 0).as_bool());
            APP.set(Some(app));
            with(|a| a.start(0, (20, 20)));
            SendMessageW(root, WM_MOUSEMOVE, Some(WPARAM(1)), Some(LPARAM(200 | 200 << 16)));
            assert!(desk_select::now().is_some());
        };
        drag();
        SendMessageW(root, WM_MOUSEMOVE, Some(WPARAM(0)), Some(LPARAM(300 | 300 << 16)));
        assert!(desk_select::now().is_none() && with(|a| a.gesture.is_none()).unwrap());
        drag();
        end(root);
        assert!(desk_select::now().is_none() && GetCapture() != root);
        // The desktop goes with this process: what animations of Windows leave behind can hold it a little longer.
        DestroyWindow(root).unwrap();
    })
    .join()
    .unwrap();
}

#[test]
#[ignore = "Win32 private desktop, run on its own for process counters"]
fn private_desktop() {
    let dir = temporary();
    let file = dir.join("untouched.txt");
    fs::write(&file, b"fixture").unwrap();
    let child = dir.clone();
    std::thread::spawn(move || unsafe {
        let desk = CreateDesktopW(&HSTRING::from(format!("ShelliteWidgets{}", std::process::id())), None, None, Default::default(), 0x1ff, None).unwrap();
        SetThreadDesktop(desk).unwrap();
        OleInitialize(None).unwrap();
        let name = w!("ShelliteWidgetTest");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(demo_proc), style: CS_DBLCLKS, lpszClassName: name, ..Default::default() });
        let root = CreateWindowExW(Default::default(), name, name, WS_POPUP | WS_CLIPCHILDREN, 0, 0, 1120, 830, None, None, None, None).unwrap();
        let _ = ShowWindow(root, SW_SHOWNOACTIVATE);
        let icons = Icons::of(root, Some(&child)).expect("fixture shell view");
        desk_menu::begin(&icons);
        pump(600);
        assert_eq!(icons.places().len(), 1);
        idle("shell view");
        // Inject an offline model. Do not start provider or layout workers, read the real profile or send physical input.
        let mut app = App::new(HWND::default(), None, false);
        app.root = root;
        app.list = desk_menu::list(icons.window).unwrap();
        app.icons = Some(icons.clone());
        app.data = sample();
        app.loaded = true;
        assert!(SetWindowSubclass(app.list, Some(input::list), SUB, 0).as_bool());
        assert!(SetWindowSubclass(root, Some(input::host), SUB, 0).as_bool());
        APP.set(Some(app));
        with(|a| a.sync(false)).unwrap();
        pump(300);
        let tile = |id| with(|a| a.controls.iter().find(|c| matches!(c.part,Part::Tile(i) if i==id)).unwrap().h).unwrap();
        let enter = |h| SendMessageW(h, WM_KEYDOWN, Some(WPARAM(VK_RETURN.0 as _)), None);
        enter(tile(4));
        pump(50);
        let read = with(|a| a.controls.iter().find(|c| matches!(&c.part,Part::Button(b) if b.action==Action::Read(0))).unwrap().h).unwrap();
        enter(read);
        assert!(with(|a| a.detail().is_some()).unwrap());
        SendMessageW(root, WM_WTSSESSION_CHANGE, Some(WPARAM(WTS_SESSION_LOCK as _)), None);
        assert_eq!(with(|a| a.panel.id), Some(0));
        with(|a| {
            let orig = a.cells[&4];
            let to = a.cells[&5].center();
            a.start(4, orig.center());
            a.drag(to);
            a.finish(None);
            assert_eq!(a.cells[&4], orig);
            a.start(4, orig.center());
            a.drag(to);
            a.finish(Some(to));
            assert_eq!(a.cells[&5], orig);
            a.toggle();
            assert!(!IsWindowVisible(icons.window).as_bool());
            a.toggle();
            assert!(IsWindowVisible(icons.window).as_bool());
            a.remove(4);
            assert!(a.data.accounts[&4].linked);
            a.command(EXISTING);
            a.close();
        })
        .unwrap();
        idle("shell view with widgets");
        with(|a| {
            a.close();
            a.clear_controls(true);
        })
        .unwrap();
        APP.set(None);
        assert!(IsWindowVisible(icons.window).as_bool());
        assert_eq!(icons.places().len(), 1);
        icons.view().unwrap().DestroyViewWindow().unwrap();
        DestroyWindow(root).unwrap();
        desk.0 as usize
    })
    .join()
    .map(|handle| unsafe { CloseDesktop(HDESK(handle as _)) }.ok())
    .unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"fixture");
    fs::remove_file(file).unwrap();
    fs::remove_dir(dir).unwrap();
}
