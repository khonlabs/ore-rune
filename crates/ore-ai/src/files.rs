//! The files the assistant reads: ones that came with the person's mail, which they add to a
//! chat one by one ([`Source::File`]).
//!
//! A model is given a file as text, written out after the mail, or whole beside the words, a PDF
//! or a picture ([`Kind`]); a file of any other kind it knows by its name alone, as the mail
//! lists it. What a file is is told from its name and the type its sender gave it when it is
//! offered ([`GivenFile`]), and from its bytes once they are read ([`ReadFile`]): a file that
//! isn't what it was sent as is not given at all.
//!
//! A question takes the chat's files along while they fit in what every provider takes in one
//! request ([`MOST_FILE_BYTES`]): by the sizes the mail gives when they are offered, and by the
//! bytes themselves once they are read ([`FilesRead`]).

use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use ore_core::{Attachment, MailStore, MessageId};

use crate::Source;
use crate::prompt::{fenced, fit, single_line};

/// The most bytes of files a model is given for one question, all of them together: with the
/// third more that writing them out for a provider adds, within what each takes in one request.
pub const MOST_FILE_BYTES: u64 = 12 * 1024 * 1024;

/// The most characters of one file given as text: a long report's worth. A longer one keeps its
/// start and its end.
const MOST_OF_A_FILE: usize = 48_000;

/// How much of a file given as text is looked at to tell that it is text.
const LOOKED_AT: usize = 8 * 1024;

/// The types of file written out as text that aren't `text/…`.
const TEXT_TYPES: [&str; 8] = [
    "application/json",
    "application/x-ndjson",
    "application/xml",
    "application/csv",
    "application/yaml",
    "application/x-yaml",
    "application/toml",
    "application/ics",
];

/// How the names of files written out as text end.
const TEXT_ENDINGS: [&str; 17] = [
    "txt", "text", "md", "markdown", "csv", "tsv", "json", "xml", "yaml", "yml", "toml", "ini", "log", "ics", "vcf",
    "html", "htm",
];

/// How a model is given a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// As text, written out after the mail.
    Text,
    /// As it is, beside the words.
    Whole(Format),
}

/// What a file given whole is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Pdf,
    Png,
    Jpeg,
    Gif,
    Webp,
}

/// A file's bytes. Shown by how many there are, never by what they are.
#[derive(Clone, PartialEq, Eq)]
pub struct Bytes(Arc<[u8]>);

/// A file a model can be given, as the mail lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GivenFile {
    pub message: MessageId,
    /// The part of its message the file is.
    pub part: String,
    /// Its name; "Untitled" for a file sent without one.
    pub name: String,
    /// Its size in bytes, as the mail says it.
    pub size: u64,
    pub kind: Kind,
}

/// A file read for a model: its name, and what it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadFile {
    pub name: String,
    pub kind: Kind,
    pub data: Bytes,
}

/// What a question's files came to once their bytes were had.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilesRead {
    /// Those a model is given.
    pub read: Vec<ReadFile>,
    /// The names of those it isn't, for the person to be told.
    pub left_out: Vec<String>,
}

/// A file a turn brings whole, beside its words: a PDF or a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enclosure {
    pub name: String,
    pub format: Format,
    pub data: Bytes,
}

impl Kind {
    /// How a model is given a file named `name` that its sender typed `mime_type`: none for a
    /// file no model is given. The name's ending says more than the type, which mailers give
    /// loosely: a spreadsheet's for a `.csv`, none worth the name for a PDF.
    pub fn of(mime_type: &str, name: &str) -> Option<Self> {
        let ending = name.rsplit_once('.').map(|(_, ending)| ending.trim().to_ascii_lowercase()).unwrap_or_default();
        let by_name = match ending.as_str() {
            "pdf" => Some(Self::Whole(Format::Pdf)),
            "png" => Some(Self::Whole(Format::Png)),
            "jpg" | "jpeg" => Some(Self::Whole(Format::Jpeg)),
            "gif" => Some(Self::Whole(Format::Gif)),
            "webp" => Some(Self::Whole(Format::Webp)),
            ending if TEXT_ENDINGS.contains(&ending) => Some(Self::Text),
            _ => None,
        };
        let mime = mime_type.trim().to_ascii_lowercase();
        by_name.or(match mime.as_str() {
            "application/pdf" => Some(Self::Whole(Format::Pdf)),
            "image/png" => Some(Self::Whole(Format::Png)),
            "image/jpeg" | "image/jpg" => Some(Self::Whole(Format::Jpeg)),
            "image/gif" => Some(Self::Whole(Format::Gif)),
            "image/webp" => Some(Self::Whole(Format::Webp)),
            // Rich text is markup a reader makes nothing of.
            "text/rtf" => None,
            mime if mime.starts_with("text/") || TEXT_TYPES.contains(&mime) => Some(Self::Text),
            _ => None,
        })
    }

    /// What it is, in a word, where the file is offered.
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Whole(Format::Pdf) => "PDF",
            Self::Whole(Format::Png | Format::Jpeg | Format::Gif | Format::Webp) => "Picture",
        }
    }
}

impl Format {
    /// What `data` is, by how it begins: none for bytes that are neither a PDF nor a picture a
    /// model reads.
    pub fn of(data: &[u8]) -> Option<Self> {
        match data {
            [b'%', b'P', b'D', b'F', b'-', ..] => Some(Self::Pdf),
            [0x89, b'P', b'N', b'G', ..] => Some(Self::Png),
            [0xFF, 0xD8, 0xFF, ..] => Some(Self::Jpeg),
            [b'G', b'I', b'F', b'8', ..] => Some(Self::Gif),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(Self::Webp),
            _ => None,
        }
    }

    /// The type a provider is told the file has.
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }

    /// Whether it is a picture, rather than a document.
    pub fn is_picture(self) -> bool {
        !matches!(self, Self::Pdf)
    }
}

impl GivenFile {
    /// `attachment` of `message`, when a model can be given it: a file of a kind it reads, listed
    /// to save rather than shown in the body.
    pub fn of(message: MessageId, attachment: &Attachment) -> Option<Self> {
        let kind = Kind::of(&attachment.mime_type, &attachment.name).filter(|_| !attachment.inline)?;
        let name = match single_line(&attachment.name) {
            name if name.is_empty() => "Untitled".to_owned(),
            name => name,
        };
        Some(Self { message, part: attachment.part.clone(), name, size: attachment.size, kind })
    }

    /// The source that has a chat read it.
    pub fn source(&self) -> Source {
        Source::File { message: self.message, part: self.part.clone() }
    }
}

impl ReadFile {
    /// `given` with the bytes read for it, `data`: none when they aren't what it was sent as, a
    /// PDF or a picture that begins as neither, or text that isn't text.
    pub fn read(given: &GivenFile, data: Arc<[u8]>) -> Option<Self> {
        let kind = match given.kind {
            Kind::Whole(_) => Kind::Whole(Format::of(&data)?),
            Kind::Text if is_text(&data) => Kind::Text,
            Kind::Text => return None,
        };
        Some(Self { name: given.name.clone(), kind, data: Bytes(data) })
    }

    /// The file as a turn brings it whole; none for one given as text.
    pub(crate) fn enclosure(&self) -> Option<Enclosure> {
        match self.kind {
            Kind::Whole(format) => Some(Enclosure { name: self.name.clone(), format, data: self.data.clone() }),
            Kind::Text => None,
        }
    }

    /// The file written out for a model, under its name; none for one given whole.
    pub(crate) fn written(&self) -> Option<String> {
        (self.kind == Kind::Text).then(|| {
            let written = fenced("file", &fit(&decoded(&self.data), MOST_OF_A_FILE));
            // The name goes into the tag that opens it, without what would close the tag early.
            let name: String = self.name.chars().filter(|c| !matches!(c, '"' | '<' | '>')).collect();
            written.replacen("<file>", &format!("<file name=\"{}\">", single_line(&name)), 1)
        })
    }
}

impl FilesRead {
    /// `given` read, each from the bytes had for it, which `data` gives in the same order. A file
    /// is left out when none were had, when they aren't what it was sent as, and when they are
    /// more than its mail said: so many that, with those before it, they pass
    /// [`MOST_FILE_BYTES`].
    pub fn of(given: &[GivenFile], data: impl IntoIterator<Item = Option<Arc<[u8]>>>) -> Self {
        let (mut all, mut room) = (Self::default(), MOST_FILE_BYTES);
        let mut data = data.into_iter();
        for given in given {
            let fits = |data: &Arc<[u8]>| u64::try_from(data.len()).is_ok_and(|size| size <= room);
            match data.next().flatten().filter(fits).and_then(|data| ReadFile::read(given, data)) {
                Some(file) => {
                    room -= file.data.len() as u64;
                    all.read.push(file);
                }
                None => all.left_out.push(given.name.clone()),
            }
        }
        all
    }
}

impl Bytes {
    /// The bytes in base64, as providers take them.
    pub(crate) fn base64(&self) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(&*self.0)
    }
}

impl Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl From<Arc<[u8]>> for Bytes {
    fn from(data: Arc<[u8]>) -> Self {
        Self(data)
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(data: Vec<u8>) -> Self {
        Self(data.into())
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

/// The files of `messages` a model can be given, as `store` lists them, in the messages' order
/// and each message's own. A message not read yet lists none.
pub fn offered(store: &MailStore, messages: impl IntoIterator<Item = MessageId>) -> Vec<GivenFile> {
    let messages = messages.into_iter().filter_map(|id| store.message(id));
    messages.flat_map(|message| message.files().filter_map(|file| GivenFile::of(message.id, file))).collect()
}

/// The files `sources` have a model read, in their order: each file that `store` still lists,
/// once, while they fit in [`MOST_FILE_BYTES`] together. One that doesn't fit is passed over, and
/// a smaller one after it may still go.
pub(crate) fn given(store: &MailStore, sources: &[Source]) -> Vec<GivenFile> {
    let mut room = MOST_FILE_BYTES;
    let mut given: Vec<GivenFile> = Vec::new();
    for source in sources {
        let Some(file) = source.file(store) else { continue };
        if file.size <= room && !given.iter().any(|read| read.message == file.message && read.part == file.part) {
            room -= file.size;
            given.push(file);
        }
    }
    given
}

/// Whether `data` reads as text: UTF-16 by its mark, or bytes with no NUL among the first of
/// them.
fn is_text(data: &[u8]) -> bool {
    matches!(data, [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..]) || !data.iter().take(LOOKED_AT).any(|&byte| byte == 0)
}

/// The text `data` is: UTF-16 where its mark says so, else UTF-8, what isn't either shown as
/// unreadable.
fn decoded(data: &[u8]) -> String {
    let utf16 = |data: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|&pair| unit(pair)).collect();
        String::from_utf16_lossy(&units)
    };
    match data {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        data => String::from_utf8_lossy(data).into_owned(),
    }
}

#[cfg(test)]
mod tests;
