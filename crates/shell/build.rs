//! Gives the program its icon, its manifest and what Explorer says about it.
#[path = "../shapes/src/deflate.rs"]
mod deflate;
#[path = "../shapes/src/pack.rs"]
mod pack;

fn store(name: &str, data: &[u8]) {
    let dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let bytes = deflate::deflate(data);
    assert_eq!(pack::inflate(&bytes).as_deref(), Some(data));
    std::fs::write(dir.join(name), bytes).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=../shapes/src/deflate.rs");
    println!("cargo:rerun-if-changed=../shapes/src/pack.rs");
    store("mark.z", include_bytes!("res/mark.bgra"));
    println!("cargo:rerun-if-env-changed=SHELLITE_TEMPERATURE_EXE");
    println!("cargo:rustc-check-cfg=cfg(temperature_package)");
    if let Some(path) = std::env::var_os("SHELLITE_TEMPERATURE_EXE") {
        let path = std::fs::canonicalize(path).expect("build shellite-temperature first");
        println!("cargo:rerun-if-changed={}", path.display());
        store("reader.z", &std::fs::read(path).unwrap());
        println!("cargo:rustc-cfg=temperature_package");
    }
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/shellite.ico")
        .set_icon_with_id("res/tasks.ico", "2")
        .set_manifest_file("res/smooth.manifest")
        .set("ProductName", "Shellite")
        .set("FileDescription", "Shellite")
        .set("CompanyName", "Shellite, based on Smooth")
        .set("OriginalFilename", "shellite.exe")
        .set("InternalName", "shellite")
        .set("LegalCopyright", "Smooth contributors and David Valadés, GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
