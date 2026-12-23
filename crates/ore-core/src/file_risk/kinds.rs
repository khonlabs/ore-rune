//! The kinds of file Ore knows: what each is called, by its extension and by its MIME type.

/// A kind of file: the type it is sent as, when it has one, and what it is in words.
pub(super) struct Kind {
    pub extension: &'static str,
    pub mime_type: Option<&'static str>,
    pub words: &'static str,
}

impl Kind {
    /// The kind of a file with `extension`, in lowercase.
    pub fn of_extension(extension: &str) -> Option<&'static Self> {
        KINDS.iter().find(|kind| kind.extension == extension)
    }

    /// The kind of a file sent as `declared`, a MIME type, parameters and all.
    pub fn of_type(declared: &str) -> Option<&'static Self> {
        let declared = declared.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        let declared = ALIASES.iter().find(|(alias, _)| *alias == declared).map_or(declared.as_str(), |(_, name)| name);
        KINDS.iter().find(|kind| kind.mime_type == Some(declared))
    }
}

const fn known(extension: &'static str, mime_type: &'static str, words: &'static str) -> Kind {
    Kind { extension, mime_type: Some(mime_type), words }
}

/// A kind no type names on the way, only its extension: programs, installers, scripts.
const fn program(extension: &'static str, words: &'static str) -> Kind {
    Kind { extension, mime_type: None, words }
}

/// Every kind. Of those sent as one type, the first gives a name without an extension its own.
pub(super) const KINDS: &[Kind] = &[
    known("pdf", "application/pdf", "a PDF document"),
    // Pictures.
    known("png", "image/png", "a PNG image"),
    known("jpg", "image/jpeg", "a JPEG image"),
    known("jpeg", "image/jpeg", "a JPEG image"),
    known("jfif", "image/jpeg", "a JPEG image"),
    known("gif", "image/gif", "a GIF image"),
    known("webp", "image/webp", "a WebP image"),
    known("heic", "image/heic", "a HEIC image"),
    known("heif", "image/heif", "a HEIF image"),
    known("avif", "image/avif", "an AVIF image"),
    known("tif", "image/tiff", "a TIFF image"),
    known("tiff", "image/tiff", "a TIFF image"),
    known("bmp", "image/bmp", "a BMP image"),
    known("ico", "image/vnd.microsoft.icon", "an icon"),
    known("svg", "image/svg+xml", "an SVG image"),
    known("psd", "image/vnd.adobe.photoshop", "a Photoshop image"),
    known("dwg", "image/vnd.dwg", "an AutoCAD drawing"),
    known("ps", "application/postscript", "a PostScript document"),
    known("eps", "application/postscript", "an EPS image"),
    known("ai", "application/postscript", "an Illustrator drawing"),
    // Text and data.
    known("txt", "text/plain", "a text file"),
    known("log", "text/plain", "a log file"),
    known("csv", "text/csv", "a CSV file"),
    known("tsv", "text/tab-separated-values", "a TSV file"),
    known("md", "text/markdown", "a Markdown file"),
    known("ics", "text/calendar", "a calendar file"),
    known("vcf", "text/vcard", "a contact card"),
    known("html", "text/html", "a web page"),
    known("htm", "text/html", "a web page"),
    known("xml", "application/xml", "an XML file"),
    known("json", "application/json", "a JSON file"),
    known("yaml", "application/yaml", "a YAML file"),
    known("yml", "application/yaml", "a YAML file"),
    known("toml", "application/toml", "a TOML file"),
    known("sqlite", "application/vnd.sqlite3", "a SQLite database"),
    known("parquet", "application/vnd.apache.parquet", "a Parquet file"),
    known("gpx", "application/gpx+xml", "a GPS track"),
    known("kml", "application/vnd.google-earth.kml+xml", "a map file"),
    known("kmz", "application/vnd.google-earth.kmz", "a map file"),
    // Documents.
    known("rtf", "application/rtf", "a rich text document"),
    known("doc", "application/msword", "a Word document"),
    known("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "a Word document"),
    known("docm", "application/vnd.ms-word.document.macroenabled.12", "a Word document with macros"),
    known("dotx", "application/vnd.openxmlformats-officedocument.wordprocessingml.template", "a Word template"),
    known("xls", "application/vnd.ms-excel", "an Excel spreadsheet"),
    known("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "an Excel spreadsheet"),
    known("xlsm", "application/vnd.ms-excel.sheet.macroenabled.12", "an Excel spreadsheet with macros"),
    known("xlsb", "application/vnd.ms-excel.sheet.binary.macroenabled.12", "an Excel spreadsheet"),
    known("xltx", "application/vnd.openxmlformats-officedocument.spreadsheetml.template", "an Excel template"),
    known("ppt", "application/vnd.ms-powerpoint", "a PowerPoint presentation"),
    known(
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "a PowerPoint presentation",
    ),
    known(
        "pptm",
        "application/vnd.ms-powerpoint.presentation.macroenabled.12",
        "a PowerPoint presentation with macros",
    ),
    known("ppsx", "application/vnd.openxmlformats-officedocument.presentationml.slideshow", "a PowerPoint slide show"),
    known("potx", "application/vnd.openxmlformats-officedocument.presentationml.template", "a PowerPoint template"),
    known("odt", "application/vnd.oasis.opendocument.text", "an OpenDocument text"),
    known("ods", "application/vnd.oasis.opendocument.spreadsheet", "an OpenDocument spreadsheet"),
    known("odp", "application/vnd.oasis.opendocument.presentation", "an OpenDocument presentation"),
    known("pages", "application/vnd.apple.pages", "a Pages document"),
    known("numbers", "application/vnd.apple.numbers", "a Numbers spreadsheet"),
    known("key", "application/vnd.apple.keynote", "a Keynote presentation"),
    known("epub", "application/epub+zip", "an EPUB book"),
    known("pkpass", "application/vnd.apple.pkpass", "a Wallet pass"),
    // Archives.
    known("zip", "application/zip", "a ZIP archive"),
    known("gz", "application/gzip", "a gzip archive"),
    known("tgz", "application/gzip", "a gzip archive"),
    known("bz2", "application/x-bzip2", "a bzip2 archive"),
    known("tar", "application/x-tar", "a TAR archive"),
    known("7z", "application/x-7z-compressed", "a 7-Zip archive"),
    known("rar", "application/vnd.rar", "a RAR archive"),
    // Sound and film.
    known("mp3", "audio/mpeg", "an MP3 audio file"),
    known("m4a", "audio/mp4", "an audio file"),
    known("aac", "audio/aac", "an audio file"),
    known("wav", "audio/wav", "a WAV audio file"),
    known("flac", "audio/flac", "a FLAC audio file"),
    known("ogg", "audio/ogg", "an Ogg audio file"),
    known("opus", "audio/ogg", "an Ogg audio file"),
    known("amr", "audio/amr", "a voice recording"),
    known("mp4", "video/mp4", "an MP4 video"),
    known("m4v", "video/x-m4v", "a video"),
    known("mov", "video/quicktime", "a QuickTime movie"),
    known("webm", "video/webm", "a WebM video"),
    known("mkv", "video/x-matroska", "a Matroska video"),
    known("avi", "video/x-msvideo", "an AVI video"),
    known("mpg", "video/mpeg", "an MPEG video"),
    known("mpeg", "video/mpeg", "an MPEG video"),
    known("wmv", "video/x-ms-wmv", "a Windows Media video"),
    known("3gp", "video/3gpp", "a video"),
    // Mail.
    known("eml", "message/rfc822", "an email message"),
    known("msg", "application/vnd.ms-outlook", "an Outlook message"),
    // Fonts.
    known("ttf", "font/ttf", "a font"),
    known("otf", "font/otf", "a font"),
    known("woff", "font/woff", "a web font"),
    known("woff2", "font/woff2", "a web font"),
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
    program("rdp", "a remote desktop connection"),
    program("theme", "a Windows theme"),
    program("jnlp", "a Java program"),
    program("wsb", "a Windows Sandbox"),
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

/// Other names senders give the types in [`KINDS`]. The parts of a bounce have types of their own,
/// and are text.
pub(super) const ALIASES: &[(&str, &str)] = &[
    ("image/jpg", "image/jpeg"),
    ("image/pjpeg", "image/jpeg"),
    ("image/x-png", "image/png"),
    ("image/heic-sequence", "image/heic"),
    ("image/heif-sequence", "image/heif"),
    ("image/x-ms-bmp", "image/bmp"),
    ("image/x-icon", "image/vnd.microsoft.icon"),
    ("image/x-photoshop", "image/vnd.adobe.photoshop"),
    ("application/x-photoshop", "image/vnd.adobe.photoshop"),
    ("application/acad", "image/vnd.dwg"),
    ("application/eps", "application/postscript"),
    ("application/illustrator", "application/postscript"),
    ("application/x-pdf", "application/pdf"),
    ("message/delivery-status", "text/plain"),
    ("message/disposition-notification", "text/plain"),
    ("text/rfc822-headers", "text/plain"),
    ("application/csv", "text/csv"),
    ("text/x-csv", "text/csv"),
    ("text/comma-separated-values", "text/csv"),
    ("text/x-markdown", "text/markdown"),
    ("application/ics", "text/calendar"),
    ("text/x-vcard", "text/vcard"),
    ("text/directory", "text/vcard"),
    ("text/xml", "application/xml"),
    ("text/json", "application/json"),
    ("text/yaml", "application/yaml"),
    ("text/x-yaml", "application/yaml"),
    ("application/x-yaml", "application/yaml"),
    ("application/x-sqlite3", "application/vnd.sqlite3"),
    ("text/rtf", "application/rtf"),
    ("application/x-iwork-pages-sffpages", "application/vnd.apple.pages"),
    ("application/x-iwork-numbers-sffnumbers", "application/vnd.apple.numbers"),
    ("application/x-iwork-keynote-sffkey", "application/vnd.apple.keynote"),
    ("application/x-zip-compressed", "application/zip"),
    ("application/x-zip", "application/zip"),
    ("application/x-gzip", "application/gzip"),
    ("application/x-rar-compressed", "application/vnd.rar"),
    ("application/x-rar", "application/vnd.rar"),
    ("audio/mp3", "audio/mpeg"),
    ("audio/x-m4a", "audio/mp4"),
    ("audio/x-aac", "audio/aac"),
    ("audio/x-wav", "audio/wav"),
    ("audio/wave", "audio/wav"),
    ("audio/x-flac", "audio/flac"),
    ("audio/opus", "audio/ogg"),
    ("application/ogg", "audio/ogg"),
    ("video/m4v", "video/x-m4v"),
    ("video/matroska", "video/x-matroska"),
    ("video/avi", "video/x-msvideo"),
    ("video/msvideo", "video/x-msvideo"),
    ("application/x-font-ttf", "font/ttf"),
    ("application/x-font-otf", "font/otf"),
    ("application/font-woff", "font/woff"),
];
