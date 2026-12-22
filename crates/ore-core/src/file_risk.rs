//! Whether opening a file from a message deserves a second look before Ore hands it to the
//! system. The system picks the app that opens a file by its extension, never by the type its
//! sender declared, so a file is judged by the name Ore writes it under:
//! [`Attachment::file_name`](crate::Attachment::file_name).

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
    let extension = extension(name)?;
    KINDS.iter().find(|kind| kind.extension == extension).map(|kind| kind.words)
}

/// The MIME type a file named `name` goes out as: its extension's, when Ore knows the kind, else
/// `application/octet-stream`, bytes of no named kind, which the other end offers to save.
pub fn mime_type(name: &str) -> &'static str {
    extension(name)
        .and_then(|extension| KINDS.iter().find(|kind| kind.extension == extension)?.mime_type)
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
    if extension(name).is_some_and(is_one) {
        return name.to_owned();
    }
    let declared = known_type(declared);
    let extension = match declared.as_str() {
        // Text, as the parts of a bounce are, that no kind of its own names.
        "message/delivery-status" | "message/disposition-notification" | "text/rfc822-headers" => Some("txt"),
        _ => KINDS.iter().find(|kind| kind.mime_type == Some(declared.as_str())).map(|kind| kind.extension),
    };
    extension.map_or_else(|| name.to_owned(), |extension| format!("{name}.{extension}"))
}

/// The kinds of file Ore can tell apart: the MIME type it is sent as, when it has one, and what
/// it is in words.
struct Kind {
    extension: &'static str,
    mime_type: Option<&'static str>,
    words: &'static str,
}

const fn known(extension: &'static str, mime_type: &'static str, words: &'static str) -> Kind {
    Kind { extension, mime_type: Some(mime_type), words }
}

/// A kind no type names on the way, only its extension: programs, installers, scripts.
const fn program(extension: &'static str, words: &'static str) -> Kind {
    Kind { extension, mime_type: None, words }
}

/// `declared`'s kind and the extension's, in words, when they differ enough to mislead: only
/// when Ore knows both, since a type it has never heard of (`application/ics`) says nothing.
/// Different kinds within one medium (a PNG sent as a JPEG), plain text sent as anything (a CSV
/// sent as a spreadsheet) and anything sent as plain text (an XML file) open harmlessly, and pass.
fn mislabeled(extension: &str, declared: &str) -> Option<(&'static str, &'static str)> {
    let actual = KINDS.iter().find(|kind| kind.extension == extension)?;
    let actual_type = actual.mime_type?;
    let declared = known_type(declared);
    let sent_as = KINDS.iter().find(|kind| kind.mime_type == Some(declared.as_str()))?;
    // Plain text is also what mailers call a file they know nothing of (RFC 2045 §5.2's default).
    let says_nothing = PLAIN_TEXT.contains(&actual_type) || PLAIN_TEXT.contains(&declared.as_str());
    if says_nothing || medium(actual_type) == medium(&declared) {
        return None;
    }
    Some((sent_as.words, actual.words))
}

/// `declared` by the name [`KINDS`] knows it by.
fn known_type(declared: &str) -> String {
    let declared = essence(declared);
    ALIASES.iter().find(|(alias, _)| *alias == declared).map_or(declared, |(_, to)| (*to).to_owned())
}

/// A MIME type without its parameters, in lowercase.
fn essence(mime_type: &str) -> String {
    mime_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase()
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

/// Other names senders give the types in [`KINDS`].
const ALIASES: &[(&str, &str)] = &[
    ("image/jpg", "image/jpeg"),
    ("image/pjpeg", "image/jpeg"),
    ("application/x-pdf", "application/pdf"),
    ("text/xml", "application/xml"),
    ("text/x-csv", "text/csv"),
    ("audio/x-wav", "audio/wav"),
    ("application/x-zip-compressed", "application/zip"),
    ("application/x-gzip", "application/gzip"),
];

const KINDS: &[Kind] = &[
    known("pdf", "application/pdf", "a PDF document"),
    known("png", "image/png", "a PNG image"),
    known("jpg", "image/jpeg", "a JPEG image"),
    known("jpeg", "image/jpeg", "a JPEG image"),
    known("gif", "image/gif", "a GIF image"),
    known("webp", "image/webp", "a WebP image"),
    known("heic", "image/heic", "a HEIC image"),
    known("tif", "image/tiff", "a TIFF image"),
    known("tiff", "image/tiff", "a TIFF image"),
    known("bmp", "image/bmp", "a BMP image"),
    known("svg", "image/svg+xml", "an SVG image"),
    known("txt", "text/plain", "a text file"),
    known("csv", "text/csv", "a CSV file"),
    known("tsv", "text/tab-separated-values", "a TSV file"),
    known("md", "text/markdown", "a Markdown file"),
    known("ics", "text/calendar", "a calendar file"),
    known("vcf", "text/vcard", "a contact card"),
    known("html", "text/html", "a web page"),
    known("htm", "text/html", "a web page"),
    known("xml", "application/xml", "an XML file"),
    known("json", "application/json", "a JSON file"),
    known("rtf", "application/rtf", "a rich text document"),
    known("doc", "application/msword", "a Word document"),
    known("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "a Word document"),
    known("xls", "application/vnd.ms-excel", "an Excel spreadsheet"),
    known("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "an Excel spreadsheet"),
    known("ppt", "application/vnd.ms-powerpoint", "a PowerPoint presentation"),
    known(
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "a PowerPoint presentation",
    ),
    known("odt", "application/vnd.oasis.opendocument.text", "an OpenDocument text"),
    known("ods", "application/vnd.oasis.opendocument.spreadsheet", "an OpenDocument spreadsheet"),
    known("odp", "application/vnd.oasis.opendocument.presentation", "an OpenDocument presentation"),
    known("pages", "application/vnd.apple.pages", "a Pages document"),
    known("numbers", "application/vnd.apple.numbers", "a Numbers spreadsheet"),
    known("key", "application/vnd.apple.keynote", "a Keynote presentation"),
    known("zip", "application/zip", "a ZIP archive"),
    known("gz", "application/gzip", "a gzip archive"),
    known("7z", "application/x-7z-compressed", "a 7-Zip archive"),
    known("rar", "application/vnd.rar", "a RAR archive"),
    known("mp3", "audio/mpeg", "an MP3 audio file"),
    known("m4a", "audio/mp4", "an audio file"),
    known("wav", "audio/wav", "a WAV audio file"),
    known("mp4", "video/mp4", "an MP4 video"),
    known("mov", "video/quicktime", "a QuickTime movie"),
    known("eml", "message/rfc822", "an email message"),
    program("app", "an app"),
    program("exe", "a Windows program"),
    program("msi", "a Windows installer"),
    program("bat", "a batch file"),
    program("cmd", "a batch file"),
    program("ps1", "a PowerShell script"),
    program("vbs", "a script"),
    program("js", "a script"),
    program("lnk", "a shortcut"),
    program("url", "an internet shortcut"),
    program("webloc", "an internet shortcut"),
    program("pkg", "an installer package"),
    program("dmg", "a disk image"),
    program("iso", "a disk image"),
    program("img", "a disk image"),
    program("command", "a Terminal command"),
    program("sh", "a shell script"),
    program("py", "a Python script"),
    program("jar", "a Java program"),
    program("desktop", "an app launcher"),
    program("appimage", "an app"),
    program("deb", "an installer package"),
    program("rpm", "an installer package"),
    program("mobileconfig", "a configuration profile"),
];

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
