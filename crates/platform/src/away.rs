//! Runs a test again in a process on a desktop of its own that nobody sees, for what opens or moves windows.
use std::os::windows::io::AsRawHandle;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;

const AWAY: &str = "SHELLITE_TEST_AWAY";

/// True in that process, which has to do the test. Otherwise it has been done.
pub fn away(test: &str) -> bool {
    if std::env::var_os(AWAY).is_some() {
        return true;
    }
    unsafe {
        let mut name: Vec<u16> = format!("Shellite-{}-{test}\0", std::process::id()).encode_utf16().collect();
        let desk = CreateDesktopW(PCWSTR(name.as_ptr()), None, None, Default::default(), GENERIC_ALL.0, None).unwrap();
        let exe = std::env::current_exe().unwrap();
        let mut line: Vec<u16> = format!("\"{}\" {test} --nocapture\0", exe.display()).encode_utf16().collect();
        let mut env: Vec<u16> = std::env::vars().chain([(AWAY.into(), "1".into())]).flat_map(|(k, v)| format!("{k}={v}\0").encode_utf16().collect::<Vec<_>>()).collect();
        env.push(0);
        let said = std::env::temp_dir().join(format!("shellite-{}-{test}.txt", std::process::id()));
        let file = std::fs::File::create(&said).unwrap();
        let out = HANDLE(file.as_raw_handle());
        SetHandleInformation(out, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
        let s = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_mut_ptr()), dwFlags: STARTF_USESTDHANDLES, hStdOutput: out, hStdError: out, ..Default::default() };
        let mut p = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, true, CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT, Some(env.as_ptr() as _), None, &s, &mut p).unwrap();
        let (process, _thread) = (Owned::new(p.hProcess), Owned::new(p.hThread));
        if WaitForSingleObject(*process, 60_000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(*process, 1);
        }
        let mut code = 1;
        GetExitCodeProcess(*process, &mut code).unwrap();
        CloseDesktop(desk).unwrap();
        drop(file);
        let text = std::fs::read_to_string(&said).unwrap_or_default();
        let _ = std::fs::remove_file(said);
        assert_eq!(code, 0, "{test} failed on its own desktop:\n{text}");
        print!("{text}");
    }
    false
}

/// Shellite asks for the controls of today in its manifest. A test has none, and would get the old ones. For this thread.
pub(crate) fn newer_controls() {
    #[repr(C)]
    struct Context(u32, u32, PCWSTR, u16, u16, [usize; 4]);
    windows::core::link!("kernel32.dll" "system" fn CreateActCtxW(c: *const Context) -> isize);
    windows::core::link!("kernel32.dll" "system" fn ActivateActCtx(c: isize, cookie: *mut usize) -> BOOL);
    let manifest = HSTRING::from(concat!(env!("CARGO_MANIFEST_DIR"), "\\..\\shell\\res\\smooth.manifest"));
    unsafe {
        let c = CreateActCtxW(&Context(size_of::<Context>() as u32, 0, PCWSTR(manifest.as_ptr()), 0, 0, [0; 4]));
        assert_ne!(c, -1, "{:?}", Error::from_thread());
        ActivateActCtx(c, &mut 0).unwrap();
    }
}
