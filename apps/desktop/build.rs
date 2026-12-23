//! On Windows, puts Ore's icon (resource 1, which `lib.rs` hands Rune for its windows) and its name,
//! maker and version in Ore's programs, where Explorer, the taskbar and Settings › Apps read them:
//! `ore`, and its installer, which `apps/setup` builds with this same script. Elsewhere it does
//! nothing: a Mac reads them from Ore.app's Info.plist.

#![forbid(unsafe_code)]

/// Ore's icon, from either app's folder.
const ICON: &str = "../desktop/bundle/Ore.ico";

fn main() {
    println!("cargo:rerun-if-changed={ICON}");
    #[cfg(windows)]
    #[expect(clippy::disallowed_methods, reason = "a build script reads Cargo's own variables; Rune isn't there")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows();
    }
}

#[cfg(windows)]
fn windows() {
    let (program, description) = match env!("CARGO_PKG_NAME") {
        "ore-setup" => ("ore-setup", "Ore Setup"),
        _ => ("ore", "Ore"),
    };
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon_with_id(ICON, "1")
        .set("ProductName", "Ore")
        .set("FileDescription", description)
        .set("CompanyName", "Khon Labs")
        .set("LegalCopyright", "© Khon Labs")
        .set("OriginalFilename", &format!("{program}.exe"))
        .set("InternalName", program);
    if let Err(err) = resource.compile_for(program) {
        panic!("couldn’t put Ore’s icon and version in {program}: {err}");
    }
}
