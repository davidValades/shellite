//! Exercise only the standalone monitor on a private Win32 desktop, never switch desktops.
//! cargo run --locked -p smooth-platform --example verify_tasks -- <shellite.exe> [--measure | --memory]
use std::{
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        System::{Com::*, StationsAndDesktops::*, Threading::*, Variant::VARIANT},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
};

fn wait<T>(label: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(12), "timeout: {label}");
        sleep(Duration::from_millis(40));
    }
}

struct Child(Owned<HANDLE>);
impl Drop for Child {
    fn drop(&mut self) {
        unsafe {
            if WaitForSingleObject(*self.0, 0) == WAIT_TIMEOUT {
                let _ = TerminateProcess(*self.0, 1);
            }
        }
    }
}

fn cpu(process: HANDLE) -> u64 {
    let (mut kernel, mut user) = (FILETIME::default(), FILETIME::default());
    unsafe {
        GetProcessTimes(process, &mut FILETIME::default(), &mut FILETIME::default(), &mut kernel, &mut user).unwrap();
    }
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) + t.dwLowDateTime as u64;
    ticks(kernel) + ticks(user)
}

fn main() {
    let exe = std::env::args().nth(1).expect("path to shellite.exe");
    if exe == "--fixture" {
        sleep(Duration::from_secs(60));
        return;
    }
    // A previous interrupted run can leave a directory behind when Windows reuses its PID.
    let name = format!("ShelliteTasksTest-{:032x}", GUID::new().unwrap().to_u128());
    let home = std::env::temp_dir().join(&name);
    std::fs::create_dir(&home).unwrap();
    std::fs::write(home.join("config.toml"), "[general]\nlanguage = \"es\"\n").unwrap();
    std::env::set_var("SMOOTH_HOME", &home);
    std::thread::spawn(move || unsafe {
        let desktop = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        SetThreadDesktop(desktop).unwrap();
        assert!(GetShellWindow().is_invalid());
        let mut desk: Vec<_> = format!("WinSta0\\{name}\0").encode_utf16().collect();
        let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desk.as_mut_ptr()), ..Default::default() };
        let mut command: Vec<_> = format!("\"{exe}\" --tasks\0").encode_utf16().collect();
        let mut pi = PROCESS_INFORMATION::default();
        let launched = Instant::now();
        CreateProcessW(None, Some(PWSTR(command.as_mut_ptr())), None, None, false, Default::default(), None, None, &startup, &mut pi).unwrap();
        let child = Child(Owned::new(pi.hProcess));
        CloseHandle(pi.hThread).unwrap();
        let h = wait("monitor window", || FindWindowW(w!("ShelliteTaskManager"), None).ok().filter(|h| IsWindowVisible(*h).as_bool()));
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        assert_eq!(pid, pi.dwProcessId);
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
        let root = wait("UI Automation root", || uia.ElementFromHandle(h).ok());
        let find = |s: &str| {
            let condition = uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(s)).unwrap();
            wait(s, || root.FindFirst(TreeScope_Children, &condition).ok())
        };
        let press = |s: &str| {
            let button: IUIAutomationInvokePattern = find(s).GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            button.Invoke().unwrap();
            sleep(Duration::from_millis(160));
        };
        if std::env::args().nth(2).as_deref() == Some("--memory") {
            use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
            let sample = |state: &str| {
                sleep(Duration::from_secs(1));
                let before = cpu(*child.0);
                sleep(Duration::from_secs(3));
                let mut counters = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
                GetProcessMemoryInfo(*child.0, &mut counters as *mut _ as _, counters.cb).unwrap();
                println!("{state} private_bytes={} CPU over 3 s: {:.2} ms", counters.PrivateUsage, (cpu(*child.0) - before) as f64 / 10000.);
            };
            find("Pausar");
            println!("launch to accessible pause button: {} ms", launched.elapsed().as_millis());
            sample("overview");
            press("Procesos");
            find("Búsqueda");
            sample("processes");
            press("Rendimiento");
            sample("performance");
            press("Minimizar");
            wait("minimise", || IsIconic(h).as_bool().then_some(()));
            sample("minimised");
            let restored = Instant::now();
            let _ = ShowWindowAsync(h, SW_RESTORE);
            wait("restore", || (!IsIconic(h).as_bool()).then_some(()));
            let processes: IUIAutomationInvokePattern = find("Procesos").GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            processes.Invoke().unwrap();
            find("Búsqueda");
            println!("restore and switch to searchable processes: {} ms", restored.elapsed().as_millis());
            sample("restored");
            PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
            assert_eq!(WaitForSingleObject(*child.0, 3000), WAIT_OBJECT_0);
            return;
        }
        let measure = std::env::args().nth(2).as_deref() == Some("--measure");
        // Keep Windows' sizing loop open while changing the bounds from this
        // private desktop. No global input or changes to the user's settings.
        let resize = || {
            let mut original = RECT::default();
            GetWindowRect(h, &mut original).unwrap();
            let thread = GetWindowThreadProcessId(h, None);
            let sizing = || {
                let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
                GetGUIThreadInfo(thread, &mut g).unwrap();
                g.flags.contains(GUI_INMOVESIZE)
            };
            let close = find("Cerrar");
            let pause = find("Pausar");
            let old = close.CurrentBoundingRectangle().unwrap();
            let width = original.right - original.left;
            let height = original.bottom - original.top;
            let margin = original.right - old.right;
            PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM((SC_SIZE | WMSZ_BOTTOMRIGHT) as usize), LPARAM(0)).unwrap();
            wait("enter sizing loop", || sizing().then_some(()));
            if !measure {
                // A translation must move the same provider before a resize or repaint.
                for dx in [24, 0] {
                    SetWindowPos(h, None, original.left + dx, original.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
                    wait("move accessibility bounds", || {
                        let moved = close.CurrentBoundingRectangle().ok()?;
                        (moved.left == old.left + dx && moved.top == old.top).then_some(())
                    });
                    assert!(sizing());
                }
            }
            let mut updated = 0;
            let begin = cpu(*child.0);
            let mut sizing_time = Duration::ZERO;
            for (w, b) in [(470, 450), (785, 560), (540, 420), (width, height)] {
                let start = Instant::now();
                SetWindowPos(h, None, 0, 0, w, b, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
                sizing_time += start.elapsed();
                let mut now = RECT::default();
                GetWindowRect(h, &mut now).unwrap();
                if measure {
                    sleep(Duration::from_millis(100).saturating_sub(start.elapsed()));
                }
                loop {
                    let button = close.CurrentBoundingRectangle().unwrap();
                    let footer = pause.CurrentBoundingRectangle().unwrap();
                    // The padding changes from 20 to 14 logical pixels in the compact layout.
                    let gap = now.bottom - footer.bottom;
                    if button.right <= now.right && (button.right - (now.right - margin)).abs() <= (old.right - old.left) / 3 && (0..=footer.bottom - footer.top).contains(&gap) {
                        updated += 1;
                        break;
                    }
                    if measure {
                        break;
                    }
                    assert!(start.elapsed() < Duration::from_secs(2), "stale close button during resize: {button:?}, window {now:?}");
                    sleep(Duration::from_millis(12));
                }
                assert!(sizing());
            }
            PostMessageW(Some(h), WM_LBUTTONUP, WPARAM(0), LPARAM(0)).unwrap();
            wait("end sizing loop", || (!sizing()).then_some(()));
            println!("{updated}/4 layouts matched during sizing, CPU {:.2} ms, SetWindowPos {:.2} ms", (cpu(*child.0) - begin) as f64 / 10000., sizing_time.as_secs_f64() * 1000.);
        };
        if measure {
            sleep(Duration::from_secs(2));
            for _ in 0..3 {
                resize();
            }
            press("Pausar");
            find("Reanudar");
            sleep(Duration::from_secs(1));
            let before = cpu(*child.0);
            sleep(Duration::from_secs(5));
            println!("paused CPU over 5 s: {:.2} ms", (cpu(*child.0) - before) as f64 / 10000.);
            PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
            assert_eq!(WaitForSingleObject(*child.0, 3000), WAIT_OBJECT_0);
            return;
        }
        resize();
        let icon = smooth_platform::wins::icon(smooth_platform::util::id(h)).expect("native task manager icon");
        // Sample inside each of the three bars, independent of the system icon size.
        let bar = |x: u32| {
            let i = ((icon.h * 40 / 64) * icon.w + icon.w * x / 64) as usize * 4;
            &icon.bgra[i..i + 3]
        };
        assert!(bar(17)[2] > bar(17)[1] && bar(32)[0] > bar(32)[2] && bar(47)[1] > bar(47)[2], "expected plum, indigo and aqua bars");
        println!("native Task Manager icon OK");
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).unwrap();
        let xs = [r.left + 2, (r.left + r.right) / 2, r.right - 2];
        let ys = [r.top + 2, (r.top + r.bottom) / 2, r.bottom - 2];
        let hits = [[HTTOPLEFT, HTTOP, HTTOPRIGHT], [HTLEFT, HTCLIENT, HTRIGHT], [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT]];
        for (y, line) in ys.into_iter().zip(hits) {
            for (x, expected) in xs.into_iter().zip(line) {
                let point = LPARAM(((y as u16 as isize) << 16) | x as u16 as isize);
                assert_eq!(SendMessageW(h, WM_NCHITTEST, None, Some(point)).0, expected as isize);
            }
        }
        let _ = ShowWindowAsync(h, SW_MAXIMIZE);
        wait("maximise", || IsZoomed(h).as_bool().then_some(()));
        let _ = ShowWindowAsync(h, SW_RESTORE);
        wait("restore normal bounds", || {
            let mut restored = RECT::default();
            GetWindowRect(h, &mut restored).ok()?;
            (!IsZoomed(h).as_bool() && restored == r).then_some(())
        });
        println!("edges, corners, maximise and restore OK");
        press("Procesos");
        resize();
        let search: IUIAutomationValuePattern = find("Búsqueda").GetCurrentPatternAs(UIA_ValuePatternId).unwrap();
        search.SetValue(&BSTR::from(pid.to_string())).unwrap();
        wait("search by PID", || (search.CurrentValue().ok()? == pid.to_string()).then_some(()));
        press("Memoria");
        // Only this disposable child may be selected. Keep its process handle
        // open and require the exact executable and PID before invoking the row.
        let fixture = std::env::current_exe().unwrap();
        let mut args: Vec<_> = format!("\"{}\" --fixture\0", fixture.display()).encode_utf16().collect();
        let mut proc = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(args.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &startup, &mut proc).unwrap();
        let disposable = Child(Owned::new(proc.hProcess));
        let elevated = smooth_platform::wins::elevated(proc.dwProcessId);
        CloseHandle(proc.hThread).unwrap();
        let prefix = format!("{}, PID {},", fixture.file_name().unwrap().to_string_lossy(), proc.dwProcessId);
        search.SetValue(&BSTR::from(proc.dwProcessId.to_string())).unwrap();
        let select = || {
            let row = wait("fixture PID", || {
                let all = root.FindAll(TreeScope_Children, &uia.CreateTrueCondition().ok()?).ok()?;
                (0..all.Length().ok()?).find_map(|i| {
                    let item = all.GetElement(i).ok()?;
                    item.CurrentName().ok()?.to_string().starts_with(&prefix).then_some(item)
                })
            });
            let button: IUIAutomationInvokePattern = row.GetCurrentPatternAs(UIA_InvokePatternId).unwrap();
            button.Invoke().unwrap();
            find("Atrás");
            press("Finalizar tarea");
            find("Cancelar");
        };
        select();
        press("Cancelar");
        assert_eq!(WaitForSingleObject(*disposable.0, 0), WAIT_TIMEOUT);
        select();
        press("Finalizar tarea");
        if elevated {
            assert_eq!(WaitForSingleObject(*disposable.0, 0), WAIT_TIMEOUT);
            find("Atrás");
            press("Atrás");
            println!("Elevated test process protected");
        } else {
            assert_eq!(WaitForSingleObject(*disposable.0, 2500), WAIT_OBJECT_0);
            println!("Cancel and confirmed end of disposable process OK");
        }
        press("Rendimiento");
        resize();
        press("Resumen");
        press("Pausar");
        find("Reanudar");
        press("Reanudar");
        sleep(Duration::from_secs(3));
        press("Minimizar");
        wait("minimise", || IsIconic(h).as_bool().then_some(()));
        sleep(Duration::from_secs(1));
        let before = cpu(*child.0);
        sleep(Duration::from_secs(5));
        println!("minimised CPU over 5 s: {:.2} ms", (cpu(*child.0) - before) as f64 / 10000.);
        let _ = ShowWindowAsync(h, SW_RESTORE);
        wait("restore", || (!IsIconic(h).as_bool()).then_some(()));
        press("Procesos");
        PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        assert_eq!(WaitForSingleObject(*child.0, 3000), WAIT_OBJECT_0);
        let mut exit = 0;
        GetExitCodeProcess(*child.0, &mut exit).unwrap();
        assert_eq!(exit, 0);
        println!("UI Automation, search, views, pause, minimise, restore and exit OK");
    })
    .join()
    .unwrap();
    std::fs::remove_file(home.join("config.toml")).unwrap();
    let _ = std::fs::remove_dir(home);
}
