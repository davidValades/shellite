//! The text input monitor of a private desktop, as every signed-in desktop has one.
//! Without it the first window of a program loads that monitor into its own process, with
//! XAML and Direct3D, and the program seems to need about 2.5 MB and 170 handles more.
use windows::core::*;
use windows::Win32::Foundation::GENERIC_ALL;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::StationsAndDesktops::{OpenDesktopW, SetThreadDesktop};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG};

/// Runs until this program ends, on a thread of its own on the desktop of this name.
pub fn start(desktop: &str) {
    let name = HSTRING::from(desktop);
    let (ready, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let desktop = OpenDesktopW(&name, Default::default(), false, GENERIC_ALL.0).unwrap();
        SetThreadDesktop(desktop).unwrap();
        let library = LoadLibraryW(w!("msctfmonitor.dll")).unwrap();
        // Documented, but not in the import libraries: HRESULT InitLocalMsCtfMonitor(DWORD).
        let init: unsafe extern "system" fn(u32) -> HRESULT = std::mem::transmute(GetProcAddress(library, s!("InitLocalMsCtfMonitor")).unwrap());
        init(0).unwrap();
        ready.send(()).unwrap();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    });
    wait.recv().expect("an input monitor");
    // It creates its windows after the call has returned.
    std::thread::sleep(std::time::Duration::from_millis(800));
}
