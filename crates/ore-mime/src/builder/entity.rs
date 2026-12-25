//! The parts of a message being built: what each is, said by its header fields, and what it
//! carries, lent as it is and encoded only as it is written, straight into the message.

use std::iter;

use ore_core::{InlineImage, OutgoingAttachment, file_risk};

use super::names;
use crate::safety;
use crate::transfer;

/// Longest line text may go in as it is (RFC 5322 §2.1.1), without the CRLF that ends it.
const MAX_LINE: usize = 998;

/// Longest line a field is written in where it can be folded (RFC 2047 §2).
const FOLDED_LINE: usize = 76;

/// A file of no kind its reader needs to know: opened, not shown.
const OPAQUE: &str = "application/octet-stream";

/// What opens a multipart, for a reader that knows none.
const PREAMBLE: &str = "This is a multi-part message in MIME format.\r\n";

/// A MIME entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entity {
    /// Its header fields, each without the line break that ends it, but for how its content is
    /// encoded, which its content says.
    fields: Vec<String>,
    content: Content,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Content {
    /// Words, already quoted-printable.
    Text(String),
    /// A picture the HTML beside it shows, going as base64.
    Picture(InlineImage),
    /// A file the person attached, named and typed as its fields say.
    File(OutgoingAttachment, Carried),
    /// Never empty.
    Multipart { boundary: String, parts: Vec<Entity> },
}

/// How a file's bytes go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Carried {
    /// Encoded, to arrive byte for byte: every file but a message.
    Base64,
    /// An attached message as it is, but for line breaks made CRLF: nothing may encode it (RFC 2046
    /// §5.2.1), and apps that find it encoded show an empty message, or none.
    AsText { eight_bit: bool },
}

impl Entity {
    /// `text` as a part of type `text/<subtype>`.
    pub fn text(subtype: &str, text: &str) -> Self {
        Self {
            fields: vec![format!("Content-Type: text/{subtype}; charset=utf-8")],
            content: Content::Text(transfer::encode_quoted_printable(text)),
        }
    }

    /// `image` as a part the HTML beside it shows, by its Content-ID, named `name`, or for what it is: an
    /// app that lists it among the files calls one without a name “noname” or “ATT00001”.
    pub fn picture(image: &InlineImage, name: Option<&str>) -> Self {
        let image = InlineImage { mime_type: safety::mime_type(&image.mime_type), ..image.clone() };
        let name = name.filter(|name| !name.trim().is_empty()).unwrap_or("image");
        let name = names::cleaned(&file_risk::with_extension(name, &image.mime_type));
        Self {
            fields: vec![
                field(format!("Content-Type: {}", image.mime_type), [names::name(&name)]),
                field("Content-Disposition: inline".to_owned(), [names::filename(&name)]),
                format!("Content-ID: <{}>", image.content_id),
            ],
            content: Content::Picture(image),
        }
    }

    /// `file` as an attachment. One said to be a message that can't go as one goes as a file of no
    /// kind, byte for byte, under the same name.
    pub fn file(file: &OutgoingAttachment) -> Self {
        let mime_type = safety::mime_type(&file.mime_type);
        match carried(&mime_type, &file.data) {
            Some(carried) => Self::file_as(mime_type, file, carried),
            None => Self::file_as(OPAQUE.to_owned(), file, Carried::Base64),
        }
    }

    fn file_as(mime_type: String, file: &OutgoingAttachment, carried: Carried) -> Self {
        let file = OutgoingAttachment { name: names::cleaned(&file.name), mime_type, data: file.data.clone() };
        let charset = in_utf8(&file).then(|| "charset=utf-8".to_owned());
        let kind = charset.into_iter().chain([names::name(&file.name)]);
        Self {
            fields: vec![
                field(format!("Content-Type: {}", file.mime_type), kind),
                field("Content-Disposition: attachment".to_owned(), [names::filename(&file.name)]),
            ],
            content: Content::File(file, carried),
        }
    }

    /// `parts` as one part of type `multipart/<subtype>`, `boundary` between them.
    pub fn multipart(subtype: &str, parts: Vec<Self>, boundary: String) -> Self {
        Self::multipart_of(format!("Content-Type: multipart/{subtype}"), parts, boundary)
    }

    /// `html` and the `pictures` it shows, as one part that says it is about the HTML (RFC 2387 §3.1).
    pub fn related(html: Self, pictures: Vec<Self>, boundary: String) -> Self {
        let parts = iter::once(html).chain(pictures).collect();
        Self::multipart_of("Content-Type: multipart/related; type=\"text/html\"".to_owned(), parts, boundary)
    }

    fn multipart_of(kind: String, parts: Vec<Self>, boundary: String) -> Self {
        let fields = vec![field(kind, [format!("boundary=\"{boundary}\"")])];
        Self { fields, content: Content::Multipart { boundary, parts } }
    }

    pub fn is_eight_bit(&self) -> bool {
        match &self.content {
            Content::Text(_) | Content::Picture(_) => false,
            Content::File(_, carried) => *carried == Carried::AsText { eight_bit: true },
            Content::Multipart { parts, .. } => parts.iter().any(Self::is_eight_bit),
        }
    }

    /// Makes each attached message that is more than 7-bit text a file of no kind.
    pub fn make_seven_bit(&mut self) {
        match &mut self.content {
            Content::File(file, Carried::AsText { eight_bit: true }) => {
                *self = Self::file_as(OPAQUE.to_owned(), file, Carried::Base64);
            }
            Content::Multipart { parts, .. } => parts.iter_mut().for_each(Self::make_seven_bit),
            Content::Text(_) | Content::Picture(_) | Content::File(..) => {}
        }
    }

    /// Takes out the files among its parts, in their order.
    pub fn take_files(&mut self) -> Vec<OutgoingAttachment> {
        let mut files = Vec::new();
        self.take(&mut |content| match content {
            Content::File(file, _) => {
                files.push(file.clone());
                true
            }
            _ => false,
        });
        files
    }

    /// Takes out the pictures among its parts, in their order.
    pub fn take_pictures(&mut self) -> Vec<InlineImage> {
        let mut pictures = Vec::new();
        self.take(&mut |content| match content {
            Content::Picture(picture) => {
                pictures.push(picture.clone());
                true
            }
            _ => false,
        });
        pictures
    }

    /// Takes out the parts whose content `takes` says it takes. A multipart left with one part
    /// gives way to it.
    fn take(&mut self, takes: &mut impl FnMut(&Content) -> bool) {
        let Content::Multipart { parts, .. } = &mut self.content else { return };
        parts.retain_mut(|part| {
            part.take(takes);
            !takes(&part.content)
        });
        if parts.len() == 1
            && let Some(only) = parts.pop()
        {
            *self = only;
        }
    }

    /// How many bytes its header and content are written in.
    pub fn size(&self) -> usize {
        let encoding = self.encoding().map_or(0, |encoding| encoding.len() + 2);
        fields_size(&self.fields) + encoding + 2 + self.content.size()
    }

    /// Writes its header, and the empty line that ends it.
    pub fn write_header(&self, out: &mut Vec<u8>) {
        write_fields(&self.fields, out);
        if let Some(encoding) = self.encoding() {
            write_line(encoding, out);
        }
        write_line("", out);
    }

    /// How its content is encoded, as its last field says; a multipart says it only where a part of
    /// it is more than 7-bit text (RFC 2045 §6.4).
    fn encoding(&self) -> Option<&'static str> {
        match &self.content {
            Content::Text(_) => Some("Content-Transfer-Encoding: quoted-printable"),
            Content::Picture(_) | Content::File(_, Carried::Base64) => Some("Content-Transfer-Encoding: base64"),
            Content::File(_, Carried::AsText { eight_bit: false }) => Some("Content-Transfer-Encoding: 7bit"),
            Content::File(_, Carried::AsText { eight_bit: true }) => Some("Content-Transfer-Encoding: 8bit"),
            Content::Multipart { .. } => self.is_eight_bit().then_some("Content-Transfer-Encoding: 8bit"),
        }
    }

    pub fn write_content(&self, out: &mut Vec<u8>) {
        self.content.write(out);
    }
}

impl Content {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Text(text) => out.extend_from_slice(text.as_bytes()),
            Self::Picture(picture) => transfer::write_base64_lines(&picture.data, out),
            Self::File(file, Carried::Base64) => transfer::write_base64_lines(&file.data, out),
            Self::File(file, Carried::AsText { .. }) => {
                for line in file.data.split_inclusive(|&byte| byte == b'\n') {
                    match bare(line) {
                        Some(line) => {
                            out.extend_from_slice(line);
                            out.extend_from_slice(b"\r\n");
                        }
                        None => out.extend_from_slice(line),
                    }
                }
            }
            Self::Multipart { boundary, parts } => {
                out.extend_from_slice(PREAMBLE.as_bytes());
                for part in parts {
                    for piece in ["\r\n--", boundary, "\r\n"] {
                        out.extend_from_slice(piece.as_bytes());
                    }
                    part.write_header(out);
                    part.write_content(out);
                }
                for piece in ["\r\n--", boundary, "--\r\n"] {
                    out.extend_from_slice(piece.as_bytes());
                }
            }
        }
    }

    fn size(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Picture(picture) => transfer::base64_lines_len(picture.data.len()),
            Self::File(file, Carried::Base64) => transfer::base64_lines_len(file.data.len()),
            Self::File(file, Carried::AsText { .. }) => {
                let bare = file.data.split_inclusive(|&byte| byte == b'\n').filter(|line| bare(line).is_some()).count();
                file.data.len() + bare
            }
            Self::Multipart { boundary, parts } => {
                let around = "\r\n--".len() + boundary.len() + "\r\n".len();
                PREAMBLE.len() + parts.iter().map(|part| around + part.size()).sum::<usize>() + around + "--".len()
            }
        }
    }
}

/// `line` without its line break, when that is an LF alone.
fn bare(line: &[u8]) -> Option<&[u8]> {
    line.strip_suffix(b"\n").filter(|line| !line.ends_with(b"\r"))
}

/// How a file of `mime_type` goes: `None` when it can't go as that type.
fn carried(mime_type: &str, data: &[u8]) -> Option<Carried> {
    match mime_type.split_once('/') {
        // Without its boundary, which a file has no place for, it can't be read as one.
        Some(("multipart", _)) => None,
        Some(("message", kind)) => {
            // Only a message may be more than 7-bit text; its fragments, and a server's reports, never.
            let eight_bit = !data.is_ascii();
            let goes = is_text(data) && (!eight_bit || matches!(kind, "rfc822" | "global"));
            goes.then_some(Carried::AsText { eight_bit })
        }
        _ => Some(Carried::Base64),
    }
}

/// Whether `data` can go as text as it is: no line over 998 octets, no NUL, and no CR but before an
/// LF, which servers refuse or break lines at (RFC 5321 §2.3.8).
fn is_text(data: &[u8]) -> bool {
    data.split_inclusive(|&byte| byte == b'\n').all(|line| {
        let line = line.strip_suffix(b"\n").map_or(line, |line| line.strip_suffix(b"\r").unwrap_or(line));
        line.len() <= MAX_LINE && memchr::memchr2(b'\0', b'\r', line).is_none()
    })
}

/// Whether `file` is text beyond ASCII, written in UTF-8: a text that doesn't say how it is written
/// is read as ASCII (RFC 2046 §4.1.2), or as whatever its reader guesses.
fn in_utf8(file: &OutgoingAttachment) -> bool {
    file.mime_type.starts_with("text/") && !file.data.is_ascii() && std::str::from_utf8(&file.data).is_ok()
}

/// `field` with its `parameters`, each on a line of its own where it would make the line too long.
fn field(mut field: String, parameters: impl IntoIterator<Item = String>) -> String {
    for parameter in parameters {
        let line = field.len() - field.rfind('\n').map_or(0, |at| at + 1);
        let first = parameter.find('\r').unwrap_or(parameter.len());
        field.push_str(if line + "; ".len() + first > FOLDED_LINE { ";\r\n " } else { "; " });
        field.push_str(&parameter);
    }
    field
}

/// How many bytes `fields` are written in.
pub(super) fn fields_size(fields: &[String]) -> usize {
    fields.iter().map(|field| field.len() + 2).sum()
}

pub(super) fn write_fields(fields: &[String], out: &mut Vec<u8>) {
    fields.iter().for_each(|field| write_line(field, out));
}

fn write_line(line: &str, out: &mut Vec<u8>) {
    out.extend_from_slice(line.as_bytes());
    out.extend_from_slice(b"\r\n");
}

#[cfg(test)]
mod tests;
