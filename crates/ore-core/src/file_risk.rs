//! Whether opening a file from a message deserves a second look before Ore hands it to the
//! system. The system picks the app that opens a file by its extension, never by the type its
//! sender declared, so a file is judged by the name Ore writes it under:
//! [`Attachment::file_name`](crate::Attachment::file_name).

mod kinds;

use kinds::Kind;

use crate::Platform;

/// Extensions whose files, opened on `platform`, run code, install software, mount a disk,
/// change settings, or send the system somewhere else. A `.js` file is a script Windows runs, and
/// a text file to a Mac.
fn runs_code(platform: Platform) -> &'static [&'static str] {
    match platform {
        Platform::Mac => MAC_RUNS_CODE,
        Platform::Windows => WINDOWS_RUNS_CODE,
        Platform::Linux => LINUX_RUNS_CODE,
    }
}

/// Why opening a file deserves a second look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRisk {
    /// Opening it can run code, install software, mount a disk, change settings, or hand a link
    /// to another app.
    RunsCode,
    /// Its extension opens it as one kind of file, and its sender called it another: a page sent
    /// as a PDF. Each kind in words: "a web page", "a PDF document".
    Mislabeled { sent_as: &'static str, opens_as: &'static str },
    /// A web page: the browser opens it from this computer, where it can look like any site, a
    /// sign-in form included.
    OpensInBrowser,
}

/// The risk of opening the file `name` (as written to disk) that its message declared as
/// `declared` (a MIME type, parameters and all), on `platform`; `None` for a file that opens as
/// what it says it is, in an app that only shows it.
pub fn assess(name: &str, declared: &str, platform: Platform) -> Option<FileRisk> {
    // No extension: opened as a document, and written without leave to run, so never run.
    let extension = extension(name)?;
    let extension = extension.as_str();
    if runs_code(platform).contains(&extension) {
        return Some(FileRisk::RunsCode);
    }
    if let Some((sent_as, opens_as)) = mislabeled(extension, declared) {
        return Some(FileRisk::Mislabeled { sent_as, opens_as });
    }
    WEB_PAGES.contains(&extension).then_some(FileRisk::OpensInBrowser)
}

/// The extension of `name` in lowercase, which decides the app that opens it; `None` for a name
/// without one (a leading dot starts a hidden file's name, not an extension).
pub fn extension(name: &str) -> Option<String> {
    let dot = name.rfind('.').filter(|&dot| dot > 0)?;
    let extension = &name[dot + 1..];
    (!extension.is_empty()).then(|| extension.to_lowercase())
}

/// What kind of file `name`'s extension makes it, in words ("a PDF document"), when Ore knows.
pub fn kind(name: &str) -> Option<&'static str> {
    Some(Kind::of_extension(&extension(name)?)?.words)
}

/// The MIME type a file named `name` goes out as: its extension's, when Ore knows the kind, else
/// `application/octet-stream`, bytes of no named kind, which the other end offers to save.
pub fn mime_type(name: &str) -> &'static str {
    extension(name)
        .and_then(|extension| Kind::of_extension(&extension)?.mime_type)
        .unwrap_or("application/octet-stream")
}

/// `name` with the extension that opens a file declared as `declared` (a MIME type) in the right
/// app, when it has none of its own. What follows a name's last dot may be the rest of a number
/// ("Statement 12.2026") or of a sentence ("Invoice No. 12", "บจก.สยาม"): an extension is ASCII
/// without spaces, a letter among it.
pub fn with_extension(name: &str, declared: &str) -> String {
    let is_one = |extension: String| {
        extension.bytes().all(|b| b.is_ascii_graphic()) && extension.bytes().any(|b| b.is_ascii_alphabetic())
    };
    match Kind::of_type(declared) {
        Some(kind) if !extension(name).is_some_and(is_one) => format!("{name}.{}", kind.extension),
        _ => name.to_owned(),
    }
}

/// `declared`'s kind and the extension's, in words, when they differ enough to mislead: only
/// when Ore knows both, since a type it has never heard of says nothing. Different kinds within
/// one medium (a PNG sent as a JPEG), plain text sent as anything (a CSV sent as a spreadsheet)
/// and anything sent as plain text (an XML file) open harmlessly, and pass.
fn mislabeled(extension: &str, declared: &str) -> Option<(&'static str, &'static str)> {
    let opens_as = Kind::of_extension(extension)?;
    let sent_as = Kind::of_type(declared)?;
    let types = [opens_as.mime_type?, sent_as.mime_type?];
    // Plain text is also what mailers call a file they know nothing of (RFC 2045 §5.2's default).
    let says_nothing = types.iter().any(|mime_type| PLAIN_TEXT.contains(mime_type));
    let [opens_in, sent_in] = types.map(medium);
    (!says_nothing && opens_in != sent_in).then_some((sent_as.words, opens_as.words))
}

/// What kind of thing a type is: its top level, `image` of `image/png`. Sound and film share their
/// files (`.mp4`, `.m4a`), and are one.
fn medium(mime_type: &str) -> &str {
    match mime_type.split('/').next().unwrap_or_default() {
        "audio" => "video",
        medium => medium,
    }
}

/// Text any app shows as text, whatever it was sent as.
const PLAIN_TEXT: &[&str] = &["text/plain", "text/csv", "text/tab-separated-values", "text/markdown"];

/// Pages a browser opens: HTML, SVG and web archives.
const WEB_PAGES: &[&str] = &["html", "htm", "shtml", "xhtml", "xht", "svg", "svgz", "webarchive", "mht", "mhtml"];

/// What a Mac runs, installs, mounts or follows elsewhere: apps and their bundles, installers,
/// disk images, Terminal and automation files, scripts, configuration profiles, system
/// extensions, and location files that hand a link to another app.
const MAC_RUNS_CODE: &[&str] = &[
    "app",
    "command",
    "tool",
    "terminal",
    "term",
    "pkg",
    "mpkg",
    "dmg",
    "jar",
    "workflow",
    "action",
    "definition",
    "scpt",
    "scptd",
    "applescript",
    "osax",
    "shortcut",
    "mobileconfig",
    "configprofile",
    "prefpane",
    "saver",
    "plugin",
    "bundle",
    "kext",
    "appex",
    "xpc",
    "qlgenerator",
    "mdimporter",
    "rdp",
    "jnlp",
    "service",
    "wdgt",
    "widget",
    "webloc",
    "inetloc",
    "fileloc",
    "ftploc",
    "afploc",
    "mailloc",
    "newsloc",
    "vncloc",
    "atloc",
    "url",
    "sh",
    "bash",
    "zsh",
    "csh",
    "ksh",
    "tcsh",
    "fish",
    "py",
    "pyw",
    "pl",
    "rb",
    "php",
    "js",
    "iso",
    "img",
    "sparseimage",
    "sparsebundle",
    "cdr",
    "toast",
];

/// What Windows runs, installs, mounts or follows elsewhere: programs and installers, scripts
/// its hosts run (and shell scripts, which Git for Windows runs), shortcuts, registry and setup
/// files, help files that run script, Office add-ins and disk images.
const WINDOWS_RUNS_CODE: &[&str] = &[
    "exe",
    "com",
    "scr",
    "pif",
    "bat",
    "cmd",
    "msi",
    "msp",
    "mst",
    "msu",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "application",
    "appref-ms",
    "gadget",
    "hta",
    "cpl",
    "msc",
    "jar",
    "js",
    "jse",
    "vb",
    "vbs",
    "vbe",
    "wsf",
    "wsh",
    "wsc",
    "ws",
    "ps1",
    "ps1xml",
    "ps2",
    "ps2xml",
    "psc1",
    "psc2",
    "psm1",
    "psd1",
    "reg",
    "inf",
    "lnk",
    "url",
    "website",
    "scf",
    "shb",
    "shs",
    "chm",
    "hlp",
    "mde",
    "ade",
    "accde",
    "xll",
    "xbap",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "settingcontent-ms",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "diagcab",
    "diagcfg",
    "diagpkg",
    "rdp",
    "wsb",
    "jnlp",
    "sct",
    "vsto",
    "wll",
    "ppkg",
    "theme",
    "themepack",
    "deskthemepack",
    "appcontent-ms",
    "udl",
    "webpnp",
    "printerexport",
    "adp",
    "mda",
    "accda",
    "mam",
    "maf",
    "ins",
    "isp",
    "msh",
    "pyc",
    "pyzw",
    "pssc",
    "xnk",
    "osd",
    "csh",
    "ksh",
    "pl",
    "py",
    "pyw",
    "pyz",
    "sh",
    "bash",
];

/// What a Linux desktop runs or installs: launchers, scripts, programs and packages, and disk
/// images it mounts.
const LINUX_RUNS_CODE: &[&str] = &[
    "desktop",
    "exe",
    "msi",
    "bat",
    "tcsh",
    "jnlp",
    "rdp",
    "sh",
    "bash",
    "zsh",
    "csh",
    "ksh",
    "fish",
    "run",
    "bin",
    "appimage",
    "deb",
    "rpm",
    "snap",
    "flatpak",
    "flatpakref",
    "flatpakrepo",
    "jar",
    "py",
    "pyw",
    "pl",
    "rb",
    "php",
    "iso",
    "img",
];

#[cfg(test)]
mod tests;
