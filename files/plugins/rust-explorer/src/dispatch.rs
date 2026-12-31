//! Interactive file-manager commands. Unknown verbs stay with their original handlers.
use shellite_ahead::{Open, route::{self, Route}};

pub fn open(route: Route) -> bool {
    open_with(route, crate::ahead::open)
}

fn open_with(route: Route, launch: impl FnOnce(&std::path::Path, Open) -> std::io::Result<()>) -> bool {
    let (path, how) = match route {
        Route::Folder(p) => (p, Open::Folder),
        Route::Select(p) => (p, Open::Select),
    };
    launch(std::path::Path::new(&path), how).is_ok()
}

pub fn address_command(raw: &str) -> Option<Route> {
    let raw = raw.trim();
    let (program, args) = if let Some(quoted) = raw.strip_prefix('"') {
        quoted.split_once('"')?
    } else {
        raw.split_once(char::is_whitespace).unwrap_or((raw, ""))
    };
    route::command(program, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_only_dispatches_to_files_even_if_the_launch_fails() {
        for success in [true, false] {
            let route = address_command(r#"explorer /e,/select,"C:\one,two\a b""#).unwrap();
            let mut effects = vec![];
            let handled = open_with(route, |path, how| {
                effects.push((path.to_owned(), how == Open::Select));
                if success { Ok(()) } else { Err(std::io::Error::other("no Files")) }
            });
            assert_eq!(handled, success);
            assert_eq!(effects, [(std::path::PathBuf::from(r"C:\one,two\a b"), true)]);
        }
    }

    #[test]
    fn address_commands_are_distinct_from_file_and_application_verbs() {
        assert_eq!(address_command("control"), Some(Route::Folder("shell:ControlPanelFolder".into())));
        assert_eq!(address_command(r#"explorer /e,/select,"C:\one,two\a b""#),Some(Route::Select(r"C:\one,two\a b".into())));
        assert_eq!(address_command(r#""%windir%\explorer.exe" shell:AppsFolder"#), Some(Route::Folder("shell:AppsFolder".into())));
        for raw in ["cmd /k", "control mmsys.cpl", "explorer /factory,{abc}", "explorer shell:AppsFolder\\App!Id"] {
            assert_eq!(address_command(raw), None);
        }
    }
}
