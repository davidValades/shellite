//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/shellite.ico")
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
