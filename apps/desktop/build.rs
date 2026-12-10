//! On Windows, puts Ore's icon (resource 1, which `lib.rs` hands Rune for its windows) and its
//! name, maker and version in the `ore` program, where Explorer, the taskbar and the installer read
//! them. Elsewhere it does nothing: a Mac reads them from Ore.app's Info.plist.

#![forbid(unsafe_code)]

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=bundle/Ore.ico");
    #[cfg(windows)]
    #[expect(clippy::disallowed_methods, reason = "a build script reads Cargo's own variables; Rune isn't there")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows();
    }
}

#[cfg(windows)]
fn windows() {
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon_with_id("bundle/Ore.ico", "1")
        .set("ProductName", "Ore")
        .set("FileDescription", "Ore")
        .set("CompanyName", "Khon Labs")
        .set("LegalCopyright", "© Khon Labs")
        .set("OriginalFilename", "ore.exe")
        .set("InternalName", "ore");
    if let Err(err) = resource.compile_for("ore") {
        panic!("couldn’t put Ore’s icon and version in its program: {err}");
    }
}
