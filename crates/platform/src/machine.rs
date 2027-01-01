//! What this computer is. Only read. Numbers that tell one computer from another, such as the one of the licence, are
//! left out: pictures of this page are shared.
use crate::util::{reg_text, reg_u32, text};
use windows::core::PWSTR;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::SystemInformation::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub name: String,
    /// Who made it and what they call it.
    pub model: String,
    pub processor: String,
    /// In bytes: what is built in, and what Windows can use of it.
    pub memory: (u64, u64),
    /// `64-bit, x64`, in parts.
    pub arm: bool,
    pub windows: String,
    /// `26H2`.
    pub version: String,
    /// `26300.10253`.
    pub build: String,
}
const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

fn clean(s: Option<String>) -> String {
    s.unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ")
}
/// The name in the registry has stayed at 10.
fn edition(name: &str, build: u32) -> String {
    if build >= 22000 {
        name.replacen("Windows 10", "Windows 11", 1)
    } else {
        name.into()
    }
}
/// What those who build a computer themselves leave in place.
fn model(maker: &str, name: &str) -> String {
    let real = |s: &str| !s.is_empty() && !["To Be Filled", "System manufacturer", "System Product Name", "Default string", "O.E.M"].iter().any(|x| s.to_lowercase().contains(&x.to_lowercase()));
    match (real(maker), real(name)) {
        (true, true) if name.to_lowercase().starts_with(&maker.to_lowercase()) => name.into(),
        (true, true) => format!("{maker} {name}"),
        (false, true) => name.into(),
        _ => String::new(),
    }
}
pub fn read() -> Machine {
    let nt = |name| clean(reg_text(HKEY_LOCAL_MACHINE, NT, name));
    let build = nt("CurrentBuildNumber");
    let bios = |name| clean(reg_text(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS", name));
    unsafe {
        let (mut b, mut n) = ([0u16; 256], 256);
        let named = GetComputerNameExW(ComputerNamePhysicalDnsHostname, Some(PWSTR(b.as_mut_ptr())), &mut n).is_ok();
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = GlobalMemoryStatusEx(&mut m);
        let mut kilobytes = 0;
        let built_in = GetPhysicallyInstalledSystemMemory(&mut kilobytes).is_ok();
        let mut s = SYSTEM_INFO::default();
        GetNativeSystemInfo(&mut s);
        Machine {
            name: if named { text(&b) } else { String::new() },
            model: model(&bios("SystemManufacturer"), &bios("SystemProductName")),
            processor: clean(reg_text(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")),
            memory: (if built_in { kilobytes << 10 } else { m.ullTotalPhys }, m.ullTotalPhys),
            arm: s.Anonymous.Anonymous.wProcessorArchitecture == PROCESSOR_ARCHITECTURE_ARM64,
            windows: edition(&nt("ProductName"), build.parse().unwrap_or(0)),
            version: nt("DisplayVersion"),
            build: reg_u32(HKEY_LOCAL_MACHINE, NT, "UBR").map_or(build.clone(), |u| format!("{build}.{u}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_11_is_called_by_its_name() {
        assert_eq!([edition("Windows 10 Pro", 26300), edition("Windows 10 Home", 19045), edition("Windows 11 Pro", 26300)], ["Windows 11 Pro", "Windows 10 Home", "Windows 11 Pro"]);
        assert_eq!(model("Example", "Example Book 5"), "Example Book 5");
        assert_eq!([model("Example Ltd.", "Book 5"), model("System manufacturer", "System Product Name"), model("To Be Filled By O.E.M.", "B650")], ["Example Ltd. Book 5", "", "B650"]);
    }
    #[test]
    fn this_computer_is_described() {
        let m = read();
        assert!(!m.name.is_empty() && !m.processor.is_empty() && m.windows.starts_with("Windows ") && m.build.contains('.'));
        assert!(m.memory.0 >= m.memory.1 && m.memory.1 > 1 << 30);
    }
}
