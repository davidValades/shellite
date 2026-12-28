//! The icons, the manifest and what Windows says about the program. It carries the version of Shellite, which it comes with.
use std::{env, fs, path::Path};

fn main() {
    let root = Path::new("../../../Cargo.toml");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../../../crates/shell/res/shellite.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed={}", root.display());
    let text = fs::read_to_string(root).expect("the Cargo.toml of Shellite");
    let version = text.lines().find_map(|l| l.strip_prefix("version = \"")?.strip_suffix('"')).expect("its version");
    let numbers: Vec<u16> = version.split('.').map(|n| n.parse().expect("three numbers")).collect();
    let [a, b, c] = numbers[..] else { panic!("three numbers: {version}") };
    let out = env::var("OUT_DIR").unwrap();
    let info = format!(
        r#"1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "ProductName", "Shellite"
      VALUE "ProductVersion", "{version}"
      VALUE "FileVersion", "{version}"
      VALUE "FileDescription", "Shellite Files"
      VALUE "CompanyName", "Shellite, based on WinRust"
      VALUE "InternalName", "shellite-files"
      VALUE "OriginalFilename", "shellite-files.exe"
      VALUE "LegalCopyright", L"WinRust contributors and David Valad\x00E9s, MIT or Apache-2.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 0x04B0
  END
END
"#
    );
    fs::write(Path::new(&out).join("version.rc"), info).unwrap();
    embed_resource::compile("app.rc", embed_resource::ParamsIncludeDirs([out])).manifest_required().unwrap();
}
