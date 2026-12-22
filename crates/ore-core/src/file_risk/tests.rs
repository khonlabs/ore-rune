use super::kinds::{ALIASES, KINDS};
use super::{FileRisk, assess, extension, kind, mime_type, with_extension};
use crate::Platform;

const ALL: [Platform; 3] = [Platform::Mac, Platform::Windows, Platform::Linux];

#[test]
fn documents_that_are_what_they_say_open_without_a_word() {
    for platform in ALL {
        assert_eq!(assess("invoice.pdf", "application/pdf", platform), None);
        assert_eq!(assess("photo.JPG", "image/jpeg; name=photo.JPG", platform), None);
        assert_eq!(assess("notes.txt", "text/plain", platform), None);
        assert_eq!(assess("README", "application/octet-stream", platform), None, "no extension, never run");
    }
}

#[test]
fn what_runs_code_is_told_on_the_system_that_runs_it() {
    for platform in ALL {
        assert_eq!(assess("setup.sh", "text/plain", platform), Some(FileRisk::RunsCode));
        assert_eq!(assess("Tool.JAR", "application/java-archive", platform), Some(FileRisk::RunsCode));
    }
    assert_eq!(assess("Invoice.command", "application/pdf", Platform::Mac), Some(FileRisk::RunsCode));
    assert_eq!(assess("Installer.dmg", "application/octet-stream", Platform::Mac), Some(FileRisk::RunsCode));
    assert_eq!(assess("setup.exe", "application/octet-stream", Platform::Windows), Some(FileRisk::RunsCode));
    assert_eq!(assess("Invoice.lnk", "application/pdf", Platform::Windows), Some(FileRisk::RunsCode));
    assert_eq!(assess("start.desktop", "text/plain", Platform::Linux), Some(FileRisk::RunsCode));
    // A script Windows runs is text to a Mac, and an app bundle a folder to Windows.
    assert_eq!(assess("invoice.vbs", "text/plain", Platform::Mac), None);
    assert_eq!(assess("Photos.app", "application/octet-stream", Platform::Windows), None);
}

#[test]
fn a_file_whose_extension_says_otherwise_than_its_sender_is_mislabeled() {
    let page_as_pdf = assess("invoice.html", "application/pdf", Platform::Mac);
    assert_eq!(page_as_pdf, Some(FileRisk::Mislabeled { sent_as: "a PDF document", opens_as: "a web page" }));
    let pdf_as_picture = assess("scan.pdf", "image/jpg", Platform::Linux);
    assert_eq!(pdf_as_picture, Some(FileRisk::Mislabeled { sent_as: "a JPEG image", opens_as: "a PDF document" }));
}

#[test]
fn near_misses_and_types_nobody_knows_pass() {
    for platform in ALL {
        assert_eq!(assess("photo.png", "image/jpeg", platform), None, "one medium");
        assert_eq!(assess("table.csv", "application/vnd.ms-excel", platform), None, "plain text");
        assert_eq!(assess("invite.ics", "application/x-ical", platform), None, "a type Ore doesn't know");
        assert_eq!(assess("invite.ics", "application/ics", platform), None, "another name for its own");
        assert_eq!(assess("report.docx", "application/octet-stream", platform), None, "a type that says nothing");
    }
}

#[test]
fn web_pages_open_in_the_browser_from_this_computer() {
    for platform in ALL {
        assert_eq!(assess("statement.html", "text/html", platform), Some(FileRisk::OpensInBrowser));
        assert_eq!(assess("logo.svg", "image/png", platform), Some(FileRisk::OpensInBrowser));
        assert_eq!(assess("page.mhtml", "message/rfc822", platform), Some(FileRisk::OpensInBrowser));
    }
}

#[test]
fn the_extension_is_after_the_last_dot_of_a_name_and_only_a_name() {
    assert_eq!(extension("archive.tar.GZ").as_deref(), Some("gz"));
    assert_eq!(extension(".bashrc"), None);
    assert_eq!(extension("trailing."), None);
    assert_eq!(extension("no extension"), None);
    assert_eq!(kind("Plan.PDF"), Some("a PDF document"));
    assert_eq!(kind("unknown.xyz"), None);
}

#[test]
fn a_file_goes_out_as_its_kind_or_as_bytes_of_none() {
    assert_eq!(mime_type("Plan.PDF"), "application/pdf");
    assert_eq!(mime_type("photo.jpeg"), "image/jpeg");
    assert_eq!(mime_type("notes.md"), "text/markdown");
    assert_eq!(mime_type("setup.exe"), "application/octet-stream", "a program has no type of its own");
    assert_eq!(mime_type("unknown.xyz"), "application/octet-stream");
    assert_eq!(mime_type("README"), "application/octet-stream");
}

/// A kind the other end knows is shown or played there, not only offered to save.
#[test]
fn common_files_go_out_as_what_they_are() {
    for (extension, sent_as) in [
        ("avif", "image/avif"),
        ("heif", "image/heif"),
        ("jfif", "image/jpeg"),
        ("psd", "image/vnd.adobe.photoshop"),
        ("dwg", "image/vnd.dwg"),
        ("ai", "application/postscript"),
        ("eps", "application/postscript"),
        ("ogg", "audio/ogg"),
        ("opus", "audio/ogg"),
        ("flac", "audio/flac"),
        ("aac", "audio/aac"),
        ("m4v", "video/x-m4v"),
        ("webm", "video/webm"),
        ("avi", "video/x-msvideo"),
        ("mkv", "video/x-matroska"),
        ("3gp", "video/3gpp"),
        ("epub", "application/epub+zip"),
        ("tar", "application/x-tar"),
        ("tgz", "application/gzip"),
        ("bz2", "application/x-bzip2"),
        ("log", "text/plain"),
        ("docm", "application/vnd.ms-word.document.macroenabled.12"),
        ("xlsm", "application/vnd.ms-excel.sheet.macroenabled.12"),
        ("xlsb", "application/vnd.ms-excel.sheet.binary.macroenabled.12"),
        ("dotx", "application/vnd.openxmlformats-officedocument.wordprocessingml.template"),
        ("ppsx", "application/vnd.openxmlformats-officedocument.presentationml.slideshow"),
        ("msg", "application/vnd.ms-outlook"),
        ("ttf", "font/ttf"),
        ("woff2", "font/woff2"),
        ("sqlite", "application/vnd.sqlite3"),
        ("parquet", "application/vnd.apache.parquet"),
        ("yaml", "application/yaml"),
        ("toml", "application/toml"),
        ("pkpass", "application/vnd.apple.pkpass"),
        ("gpx", "application/gpx+xml"),
        ("kml", "application/vnd.google-earth.kml+xml"),
    ] {
        assert_eq!(mime_type(&format!("a.{extension}")), sent_as);
    }
}

/// Every extension stands for one kind, and every other name for a type one Ore knows.
#[test]
fn the_table_of_kinds_says_each_thing_once() {
    let mut extensions: Vec<&str> = KINDS.iter().map(|kind| kind.extension).collect();
    extensions.sort_unstable();
    assert!(extensions.windows(2).all(|pair| pair[0] != pair[1]), "{extensions:?}");
    let is_a_type = |name: &str| KINDS.iter().any(|kind| kind.mime_type == Some(name));
    for (alias, name) in ALIASES {
        assert!(is_a_type(name) && !is_a_type(alias), "{alias} for {name}");
    }
}

/// The kinds of file attacks come in today, and those Outlook blocks.
#[test]
fn files_that_take_over_a_computer_are_told() {
    let told = [
        (
            Platform::Windows,
            "rdp wsb jnlp sct vsto wll ppkg theme themepack deskthemepack appcontent-ms udl webpnp printerexport adp mda \
             accda mam maf ins isp msh pyc pyzw pssc xnk diagcfg diagpkg osd csh ksh pl",
        ),
        (Platform::Mac, "rdp jnlp"),
        (Platform::Linux, "exe msi bat tcsh jnlp rdp"),
    ];
    for (platform, extensions) in told {
        for extension in extensions.split_ascii_whitespace() {
            let risk = assess(&format!("a.{extension}"), "application/octet-stream", platform);
            assert_eq!(risk, Some(FileRisk::RunsCode), "{extension} on {platform:?}");
        }
    }
}

/// Scripts and servers label whatever they send as text: nothing is amiss with it.
#[test]
fn ordinary_files_labelled_carelessly_pass() {
    for (name, declared) in [
        ("data.json", "text/plain"),
        ("etax-invoice.xml", "text/plain"),
        ("mail.eml", "text/plain"),
        ("letter.rtf", "text/plain"),
        ("memo.m4a", "video/mp4"),
        ("clip.mp4", "audio/mp4"),
        ("report.xls", "text/csv"),
        ("recording.ogg", "application/ogg"),
        ("letter.doc", "text/rtf"),
        ("track.gpx", "text/xml"),
        ("drawing.ai", "application/pdf"),
    ] {
        for platform in ALL {
            assert_eq!(assess(name, declared, platform), None, "{name} as {declared}");
        }
    }
}

/// The system picks the app that opens a file by its extension.
#[test]
fn a_name_without_an_extension_gets_that_of_its_type() {
    for name in ["invoice", "Invoice No. 123", "Statement 12.2026", "ใบเสนอราคา บจก.สยามการค้า"]
    {
        assert_eq!(with_extension(name, "application/pdf"), format!("{name}.pdf"));
    }
    for name in ["plan.pdf", "build.log", "report.v2", "Archive.7z"] {
        assert_eq!(with_extension(name, "application/pdf"), name, "it has one of its own");
    }
    assert_eq!(with_extension("photo", "image/pjpeg; name=photo"), "photo.jpg");
    assert_eq!(with_extension("รายงาน", "text/plain"), "รายงาน.txt", "of the kinds sent as it, the plainest");
    assert_eq!(with_extension("song", "application/ogg"), "song.ogg");
    assert_eq!(with_extension("backup", "application/x-gzip"), "backup.gz");
    assert_eq!(with_extension("delivery-status", "message/delivery-status"), "delivery-status.txt");
    assert_eq!(with_extension("data", "application/octet-stream"), "data", "its type names no kind");
}
