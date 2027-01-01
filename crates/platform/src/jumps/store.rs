//! Tasks of apps from the Store. Their shortcuts lead nowhere: what counts is the id of the app and what it is to be told.
use crate::util::text;
use windows::core::*;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::Packaging::Appx::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

/// The full name of the package an app is in, with the version that is installed now.
fn package(app: &str) -> Option<String> {
    let family = HSTRING::from(app.split_once('!')?.0);
    unsafe {
        let (mut count, mut len) = (0, 0);
        let _ = GetPackagesByPackageFamily(&family, &mut count, None, &mut len, None);
        let (mut names, mut b) = (vec![PWSTR::null(); count as usize], vec![0u16; len as usize]);
        if count == 0 || GetPackagesByPackageFamily(&family, &mut count, Some(names.as_mut_ptr()), &mut len, Some(PWSTR(b.as_mut_ptr()))) != ERROR_SUCCESS {
            return None;
        }
        Some(text(&b))
    }
}
/// Text or the path of a picture from the resources of the app, in the language and size that fit.
fn resource(app: &str, uri: &str) -> Option<String> {
    let mut b = [0u16; 1024];
    let from = format!("@{{{}?{uri}}}", package(app)?);
    unsafe { SHLoadIndirectString(&HSTRING::from(from), &mut b, None) }.ok()?;
    Some(text(&b)).filter(|t| !t.is_empty())
}
/// A title as the app gave it. Windows stores it with the version of the app, and that one may be gone.
pub fn title(app: &str, given: &str) -> String {
    if given.starts_with("ms-resource:") {
        return resource(app, given).unwrap_or_default();
    }
    given.into()
}

/// The file behind the address of a picture, if it is one that only means something to the app.
pub fn picture(app: &str, uri: &str) -> Option<String> {
    if let Some(at) = uri.strip_prefix("ms-appx:///") {
        let full = package(app)?;
        // There is one for each size and colour, and none may have the plain name.
        return resource(app, &format!("ms-resource://{}/Files/{at}", full.split('_').next()?));
    }
    let (place, at) = uri.strip_prefix("ms-appdata:///")?.split_once('/')?;
    let place = match place {
        "local" => "LocalState",
        "roaming" => "RoamingState",
        "temp" => "TempState",
        _ => return None,
    };
    // It is a name in there, and no way out.
    let family = app.split_once('!')?.0;
    (!at.contains("..")).then(|| format!(r"{}\Packages\{family}\{place}\{}", std::env::var("LOCALAPPDATA").unwrap_or_default(), at.replace('/', "\\")))
}

/// What Windows does when such a task is chosen.
pub fn activate(app: &str, args: &str) -> Result<()> {
    unsafe {
        let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
        // Without the right to come to the front it would only blink in the bar.
        let _ = CoAllowSetForegroundWindow(&m, None);
        m.ActivateApplication(&HSTRING::from(app), &HSTRING::from(args), AO_NONE).map(|_| ())
    }
}
