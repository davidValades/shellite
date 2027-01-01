//! Hands the answer to a notification to the program that sent it.
//!
//! Windows does this with a documented interface, `INotificationActivationCallback`, of a class each program declares
//! for the purpose. Any program of the same user may ask for that class, so nothing here pretends to be Windows.
use crate::util::{reg_text, take};
use smooth_core::toast::activator;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_ToastActivatorCLSID};
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows::Win32::System::Com::{CoAllowSetForegroundWindow, CoCreateInstance, CLSCTX_LOCAL_SERVER};
use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use windows::Win32::UI::Notifications::{INotificationActivationCallback, NOTIFICATION_USER_INPUT_DATA};
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};

/// The class that takes answers for this sender. Reads the disk, so remember the result.
pub fn find(aumid: &str) -> Option<u128> {
    if aumid.is_empty() {
        return None;
    }
    let key = format!(r"Software\Classes\AppUserModelId\{aumid}");
    let class = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| parse(&reg_text(root, &key, "CustomActivator")?))
        .or_else(|| packaged(aumid))
        .or_else(|| menus().iter().find_map(|m| shortcut(m, aumid, 4)))?;
    apart(class).then_some(class)
}
/// `{628ACE20-B77A-456F-A88D-547DB6CEEDD5}`, with or without the brackets.
fn parse(s: &str) -> Option<u128> {
    let s = s.trim().trim_start_matches('{').trim_end_matches('}');
    let shape = s.len() == 36 && s.bytes().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == b'-' } else { c.is_ascii_hexdigit() });
    shape.then(|| u128::from_str_radix(&s.replace('-', ""), 16).ok())?
}
/// Whether the class is a program of its own. Nothing is ever loaded into this process.
fn apart(class: u128) -> bool {
    let class = format!("{{{:?}}}", GUID::from_u128(class));
    [format!(r"CLSID\{class}\LocalServer32"), format!(r"PackagedCom\ClassIndex\{class}")].iter().any(|k| unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_CLASSES_ROOT, &HSTRING::from(k), None, KEY_READ, &mut key).is_ok() && RegCloseKey(key).is_ok()
    })
}

fn packaged(aumid: &str) -> Option<u128> {
    let (family, app) = aumid.split_once('!')?;
    let manifest = std::fs::read(place(family)?.join("AppxManifest.xml")).ok()?;
    parse(activator(&String::from_utf8_lossy(&manifest), app)?)
}
/// The folder of a package.
fn place(family: &str) -> Option<PathBuf> {
    let family = HSTRING::from(family);
    unsafe {
        let (mut count, mut n) = (0, 0);
        if GetPackagesByPackageFamily(&family, &mut count, None, &mut n, None) != ERROR_INSUFFICIENT_BUFFER || count == 0 {
            return None;
        }
        let (mut names, mut text) = (vec![PWSTR::null(); count as usize], vec![0u16; n as usize]);
        if GetPackagesByPackageFamily(&family, &mut count, Some(names.as_mut_ptr()), &mut n, Some(PWSTR(text.as_mut_ptr()))) != ERROR_SUCCESS || count == 0 {
            return None;
        }
        let mut path = vec![0u16; 1024];
        let mut n = path.len() as u32;
        (GetPackagePathByFullName(names[0], &mut n, Some(PWSTR(path.as_mut_ptr()))) == ERROR_SUCCESS).then(|| crate::util::text(&path).into())
    }
}

fn menus() -> Vec<PathBuf> {
    ["APPDATA", "ProgramData"].iter().filter_map(|v| Some(PathBuf::from(std::env::var_os(v)?).join(r"Microsoft\Windows\Start Menu\Programs"))).collect()
}
/// Programs without a package declare it on their shortcut in the Start menu.
fn shortcut(dir: &Path, aumid: &str, deep: u32) -> Option<u128> {
    let name: Vec<u8> = aumid.encode_utf16().flat_map(u16::to_le_bytes).collect();
    std::fs::read_dir(dir).ok()?.flatten().find_map(|f| {
        let path = f.path();
        if f.file_type().ok()?.is_dir() {
            return if deep > 0 { shortcut(&path, aumid, deep - 1) } else { None };
        }
        // Most of them belong to somebody else, which shows without asking the shell. None is anywhere near this large.
        if !path.extension()?.eq_ignore_ascii_case("lnk") || f.metadata().ok()?.len() > 1 << 20 || !std::fs::read(&path).ok()?.windows(name.len()).any(|w| w == name) {
            return None;
        }
        unsafe {
            let i: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
            let same = i.GetString(&PKEY_AppUserModel_ID).map(take).is_ok_and(|a| a == aumid);
            same.then(|| i.GetCLSID(&PKEY_AppUserModel_ToastActivatorCLSID).ok())?.map(|g| g.to_u128())
        }
    })
}

/// How long a program may take for an answer, its start included, before it counts as not taken.
const PATIENCE: Duration = Duration::from_secs(30);

/// What became of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Taken,
    /// The program does not want it, or is not there.
    Refused,
    /// The program has not said anything for `PATIENCE`. Should it take the answer later after all, `Taken` follows.
    Silent,
}
/// What is handed over, and to whom.
pub struct Reply {
    /// Where the sender took answers when it was last looked up.
    pub class: u128,
    pub aumid: String,
    pub arguments: String,
    pub inputs: Vec<(String, String)>,
}
/// Give the program the answer, starting it if need be, and say what became of it. An update can move a program to another
/// class. When nobody is there under the known one, `moved` is told and the sender is looked up again.
pub fn press(r: Reply, moved: impl FnOnce() + Send + 'static, done: impl FnMut(Heard) + Send + 'static) {
    press_within(PATIENCE, r, find, moved, done);
}
fn press_within(limit: Duration, r: Reply, find: fn(&str) -> Option<u128>, moved: impl FnOnce() + Send + 'static, mut done: impl FnMut(Heard) + Send + 'static) {
    let (tx, rx) = channel();
    crate::util::thread("notification answer", move || {
        let program = reach(r.class).or_else(|e| {
            moved();
            // Nobody has heard anything yet, so this cannot answer twice.
            find(&r.aumid).filter(|c| *c != r.class).map_or(Err(e), reach)
        });
        let sent = program.and_then(|p| tell(&p, &r));
        if let Err(e) = &sent {
            eprintln!("a notification was not answered: {e}");
        }
        let _ = tx.send(if sent.is_ok() { Heard::Taken } else { Heard::Refused });
    });
    crate::util::thread("notification wait", move || match rx.recv_timeout(limit) {
        Err(RecvTimeoutError::Timeout) => {
            eprintln!("a notification was not answered in time");
            done(Heard::Silent);
            if rx.recv() == Ok(Heard::Taken) {
                done(Heard::Taken);
            }
        }
        heard => done(heard.unwrap_or(Heard::Refused)),
    });
}
fn reach(class: u128) -> Result<INotificationActivationCallback> {
    unsafe { CoCreateInstance(&GUID::from_u128(class), None, CLSCTX_LOCAL_SERVER) }
}
fn tell(program: &INotificationActivationCallback, r: &Reply) -> Result<()> {
    let text: Vec<_> = r.inputs.iter().map(|(k, v)| (HSTRING::from(k), HSTRING::from(v))).collect();
    let data: Vec<_> = text.iter().map(|(k, v)| NOTIFICATION_USER_INPUT_DATA { Key: PCWSTR(k.as_ptr()), Value: PCWSTR(v.as_ptr()) }).collect();
    unsafe {
        // Its window may come to the front, as after a click on the notification of Windows.
        let _ = CoAllowSetForegroundWindow(program, None);
        program.Activate(&HSTRING::from(&r.aumid), &HSTRING::from(&r.arguments), &data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::sync::Mutex;
    use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_FAIL};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Notifications::INotificationActivationCallback_Impl;

    #[implement(IClassFactory)]
    struct Factory;
    impl IClassFactory_Impl for Factory_Impl {
        fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut core::ffi::c_void) -> Result<()> {
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            unsafe { IUnknown::from(Program).query(iid, out).ok() }
        }
        fn LockServer(&self, _: BOOL) -> Result<()> {
            Ok(())
        }
    }
    #[implement(INotificationActivationCallback)]
    struct Program;
    impl INotificationActivationCallback_Impl for Program_Impl {
        fn Activate(&self, aumid: &PCWSTR, arguments: &PCWSTR, data: *const NOTIFICATION_USER_INPUT_DATA, count: u32) -> Result<()> {
            unsafe {
                let mut said = format!("{}|{}", aumid.to_string().unwrap(), arguments.to_string().unwrap());
                for i in 0..count as usize {
                    let d = &*data.add(i);
                    said += &format!("|{}={}", d.Key.to_string().unwrap(), d.Value.to_string().unwrap());
                }
                println!("heard {said}");
                if said.contains("refuse") {
                    return Err(E_FAIL.into());
                }
                if said.contains("hang") {
                    std::thread::sleep(Duration::from_secs(3));
                }
            }
            Ok(())
        }
    }

    /// A program of its own, known to nobody but this test, takes the answer.
    #[test]
    fn an_answer_reaches_another_program() {
        const CLASS: &str = "SHELLITE_TEST_ACTIVATOR";
        if let Ok(class) = std::env::var(CLASS) {
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
                let factory: IClassFactory = Factory.into();
                CoRegisterClassObject(&GUID::from_u128(class.parse().unwrap()), &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE).unwrap();
            }
            println!("ready");
            // The other side ends it, or is gone.
            let _ = std::io::stdin().read_line(&mut String::new());
            std::process::exit(0);
        }
        let class = GUID::new().unwrap().to_u128();
        assert!(!apart(class));
        let ask = |arguments: &str| {
            let (tx, rx) = channel();
            let r = Reply { class, aumid: "Test.App".into(), arguments: arguments.into(), inputs: vec![("reply".into(), "Zażółć\n\"1\" & <2>".into()), ("".into(), "".into())] };
            press(r, || (), move |heard| tx.send(heard).unwrap());
            rx.recv_timeout(Duration::from_secs(30)).unwrap()
        };
        assert_eq!(ask("nobody is there"), Heard::Refused);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "activator::tests::an_answer_reaches_another_program", "--nocapture"])
            .env(CLASS, class.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map_while(std::result::Result::ok);
        assert!(lines.any(|l| l.ends_with("ready")));
        assert_eq!(ask("a=1&b"), Heard::Taken);
        assert_eq!(lines.next().unwrap(), "heard Test.App|a=1&b|reply=Zażółć");
        assert_eq!(lines.next().unwrap(), "\"1\" & <2>|=");
        assert_eq!(ask("refuse"), Heard::Refused);
        // One that hangs gives the notification free in time, and says so if it has taken the answer in the end.
        let (tx, rx) = channel();
        let since = std::time::Instant::now();
        let hang = Reply { class, aumid: "Test.App".into(), arguments: "hang".into(), inputs: vec![] };
        press_within(Duration::from_millis(300), hang, |_| None, || (), move |heard| tx.send(heard).unwrap());
        assert_eq!(rx.recv_timeout(Duration::from_secs(30)), Ok(Heard::Silent));
        assert!(since.elapsed() < Duration::from_secs(3), "{:?}", since.elapsed());
        assert_eq!(rx.recv_timeout(Duration::from_secs(30)), Ok(Heard::Taken));
        assert!(rx.recv_timeout(Duration::from_secs(30)).is_err(), "nothing more to say");
        assert!(lines.next().unwrap().starts_with("heard Test.App|refuse"));
        lines.next();
        assert_eq!(lines.next().unwrap(), "heard Test.App|hang");
        // An update has moved the program: it is found again, and hears the answer once.
        static NOW: Mutex<u128> = Mutex::new(0);
        *NOW.lock().unwrap() = class;
        type Find = fn(&str) -> Option<u128>;
        let cases: [(&str, u128, Find, Heard, usize); 4] = [
            ("moved", 1, |_| Some(*NOW.lock().unwrap()), Heard::Taken, 1),
            ("gone", 1, |_| None, Heard::Refused, 1),
            ("the same", 1, |_| Some(1), Heard::Refused, 1),
            ("refuse again", class, |_| panic!("it is there"), Heard::Refused, 0),
        ];
        for (arguments, class, find, heard, told) in cases {
            let ((tx, rx), (say, said)) = (channel(), channel());
            let r = Reply { class, aumid: "Test.App".into(), arguments: arguments.into(), inputs: vec![] };
            press_within(PATIENCE, r, find, move || say.send(()).unwrap(), move |heard| tx.send(heard).unwrap());
            assert_eq!(rx.recv_timeout(Duration::from_secs(30)), Ok(heard), "{arguments}");
            assert_eq!(said.iter().count(), told, "{arguments}");
        }
        assert_eq!(lines.next().unwrap(), "heard Test.App|moved");
        assert_eq!(lines.next().unwrap(), "heard Test.App|refuse again");
        drop(child.stdin.take());
        child.wait().unwrap();
    }

    #[test]
    fn finds_the_class_on_a_shortcut() {
        use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
        use windows::Win32::UI::Shell::{IShellLinkW, PropertiesSystem::IPropertyStore, ShellLink};
        let dir = std::env::temp_dir().join(format!("shellite-activator-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Deeper")).unwrap();
        let class = GUID::from_u128(0x1234);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            for (file, id) in [("a.lnk", "Test.Other"), ("Deeper/b.lnk", "Test.App")] {
                let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                l.SetPath(w!(r"C:\Windows\System32\notepad.exe")).unwrap();
                let s: IPropertyStore = l.cast().unwrap();
                s.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(id)).unwrap();
                if id == "Test.App" {
                    let v = windows::Win32::System::Com::StructuredStorage::InitPropVariantFromCLSID(&class).unwrap();
                    s.SetValue(&PKEY_AppUserModel_ToastActivatorCLSID, &v).unwrap();
                }
                s.Commit().unwrap();
                l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(dir.join(file).as_os_str()), true).unwrap();
            }
        }
        let found = ["Test.App", "Test.Other", "Test"].map(|a| shortcut(&dir, a, 4));
        let shallow = shortcut(&dir, "Test.App", 0);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((found, shallow), ([Some(0x1234), None, None], None));
    }

    #[test]
    fn reads_names_of_classes() {
        for s in ["{00000000-0000-0000-0000-0000000000Ff}", " 00000000-0000-0000-0000-0000000000ff"] {
            assert_eq!(parse(s), Some(255));
        }
        for s in ["", "{}", "00000000000000000000000000000000000f", "00000000-0000-0000-0000-00000000000g", "+0000000-0000-0000-0000-000000000000"] {
            assert_eq!(parse(s), None, "{s}");
        }
        assert_eq!((find(""), find("Shellite.Test.Nobody"), find("Nobody_x!App")), (None, None, None));
    }
}
