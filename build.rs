// Embeds Editify's icon and version info in editify.exe on Windows.
//
// Windows takes an exe's icon only from the icon resource inside the file:
// Explorer, the taskbar and the shortcuts the installer creates (they point at
// editify.exe with no separate icon) all read it from there. Without this the
// desktop shortcut showed the generic program icon. The window icon set with
// `ViewportBuilder::with_icon` in main.rs is separate and only covers the
// running window.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/icons/editify.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("packaging/icons/editify.ico")
        .set("ProductName", "Editify")
        .set("FileDescription", "Editify")
        .set("OriginalFilename", "editify.exe");
    if let Err(e) = res.compile() {
        panic!("embedding the Windows icon failed: {e}");
    }
}
