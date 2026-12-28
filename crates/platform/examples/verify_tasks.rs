//! Exercise only the standalone monitor on a private Win32 desktop, never switch desktops.
//! cargo run --locked -p smooth-platform --example verify_tasks -- <shellite.exe>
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
    let name = format!("ShelliteTasksTest-{}", std::process::id());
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
        press("Procesos");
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
