//! The messages Ore sends and files: RFC 5322 with MIME, CRLF line breaks, and every header line
//! inside 998 octets, whatever received mail put in the names, ids and file names copied into it.

use std::borrow::Cow;
use std::collections::HashSet;

use icu_normalizer::ComposingNormalizerBorrowed;
use ore_core::{Address, Envelope, InlineImage, OutgoingAttachment, OutgoingMessage, Stamp, addr_spec, single_line};

use crate::address;
use crate::content_id;
use crate::date;
use crate::enclosing;
use crate::encoded_word;
use crate::formatted;
use crate::headers::{Headers, Params};
use crate::message::HeaderSummary;
use crate::part::{self, Part, Role};
use crate::safety;
use crate::transfer;

/// What the bytes are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The copy filed in Drafts. It names the Bcc recipients, as another client that finishes the
    /// draft has no envelope, and carries `X-Ore-Draft-ID`, by which sync finds a local draft's
    /// server copy.
    Draft,
    /// Mail that leaves the account, and the Sent copy filed from the same bytes. The envelope
    /// carries Bcc (and [`adding_bcc`] writes it into the sender's copy), so neither header is here.
    Transmission,
}

/// A message built to send or to file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    pub bytes: Vec<u8>,
    /// Its Message-ID, without angle brackets.
    pub message_id: String,
    pub envelope: Envelope,
}

/// A message [`build`] wrote, its files ([`detach_files`]) or its pictures ([`detach_pictures`])
/// taken out, for a server whose requests carry only a few megabytes (Outlook): it takes the
/// message, then each of them on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detached<T> {
    /// The message without them: the same header fields, Bcc and Message-ID included, and the same
    /// text, as [`build`] writes it for a message with none.
    pub bytes: Vec<u8>,
    /// What was taken out, in the order the message carried them.
    pub parts: Vec<T>,
}

/// Longest file name written as a plain quoted parameter; a longer or non-ASCII one is written in
/// RFC 2231 sections of at most this many octets each.
const MAX_PARAMETER_LEN: usize = 60;

/// Longest line a 7bit body may hold (RFC 5322 §2.1.1).
const MAX_LINE_LEN: usize = 998;

/// `message` as RFC 5322 bytes for `purpose`. One `stamp` always builds the same bytes: the builder
/// reads no clock and draws no random number.
pub fn build(message: &OutgoingMessage, purpose: Purpose, stamp: Stamp) -> Built {
    let from = address::mailbox(&message.from.email);
    let message_id = message_id(message, stamp);
    let is_draft = purpose == Purpose::Draft;

    let mut head = Vec::new();
    let mut field = |name: &str, value: &str| head.push(format!("{name}: {value}"));
    field("Date", &date::format(stamp.date));
    field("From", &address::format(&message.from));
    let lists = [("To", &message.to), ("Cc", &message.cc), ("Bcc", &message.bcc), ("Reply-To", &message.reply_to)];
    for (name, list) in lists {
        if !list.is_empty() && (name != "Bcc" || is_draft) {
            field(name, &format_list(list));
        }
    }
    field("Subject", &encoded_word::encode_if_needed(&single_line(&message.subject)));
    field("Message-ID", &format!("<{message_id}>"));
    if let Some(id) = message.in_reply_to.as_deref().and_then(safety::message_id) {
        field("In-Reply-To", &format!("<{id}>"));
    }
    let references: Vec<String> =
        message.references.iter().filter_map(|id| safety::message_id(id)).map(|id| format!("<{id}>")).collect();
    if !references.is_empty() {
        field("References", &references.join("\r\n "));
    }
    if is_draft && let Some(id) = message.draft.as_ref().and_then(|draft| safety::message_id(draft.as_str())) {
        field("X-Ore-Draft-ID", &id);
    }
    field("MIME-Version", "1.0");
    field("X-Mailer", "Ore");

    let body = body_entity(message, &mut Boundaries { unique: stamp.unique, made: 0 });
    head.extend(body.headers);
    let mut pieces = vec![head.join("\r\n") + "\r\n\r\n"];
    pieces.extend(body.content);
    if !pieces.iter().rev().find(|piece| !piece.is_empty()).is_some_and(|piece| piece.ends_with("\r\n")) {
        pieces.push("\r\n".to_owned());
    }
    // Each piece is copied into the message once: no part is copied into ever larger strings.
    let mut bytes = Vec::with_capacity(pieces.iter().map(String::len).sum());
    pieces.iter().for_each(|piece| bytes.extend_from_slice(piece.as_bytes()));

    let mut seen = HashSet::new();
    let recipients = message
        .recipients()
        .map(|recipient| address::mailbox(&recipient.email))
        .filter(|recipient| !recipient.is_empty() && seen.insert(recipient.to_lowercase()))
        .collect();
    Built { bytes, message_id, envelope: Envelope { from, recipients } }
}

/// `message` with a `Bcc:` header naming the envelope recipients its To and Cc don't, for the
/// sender's own copy (Sent, or Gmail's send, which delivers to Bcc and strips it); `message` as it
/// is when there are none.
pub fn adding_bcc<'m>(message: &'m [u8], envelope: &Envelope) -> Cow<'m, [u8]> {
    // The header block is all that's needed: parsing the whole message would decode every file.
    let summary = HeaderSummary::of_message(message);
    let mut seen: HashSet<String> = summary.to.iter().chain(&summary.cc).map(|a| a.email.to_lowercase()).collect();
    let bcc: Vec<String> = envelope
        .recipients
        .iter()
        .map(|recipient| addr_spec(recipient))
        .filter(|recipient| !recipient.is_empty() && seen.insert(recipient.to_lowercase()))
        .collect();
    if bcc.is_empty() {
        return Cow::Borrowed(message);
    }
    // Folded like To and Cc, so no line of a long list passes 998 octets.
    let mut copy = format!("Bcc: {}\r\n", bcc.join(",\r\n ")).into_bytes();
    copy.extend_from_slice(message);
    Cow::Owned(copy)
}

/// `message`, as [`build`] (and [`adding_bcc`]) wrote it, without the files the person attached;
/// `None` when it carries none.
pub fn detach_files(message: &[u8]) -> Option<Detached<OutgoingAttachment>> {
    detach(message, "multipart/mixed", &|part| {
        (!part.is_multipart() && part.role() == Role::Attachment).then(|| OutgoingAttachment {
            name: part.sent_filename().unwrap_or("attachment").to_owned(),
            mime_type: part.mime_type().to_owned(),
            data: part.decoded().into(),
        })
    })
}

/// `message`, as [`build`] (and [`adding_bcc`]) wrote it, without the pictures its HTML shows,
/// which still names each by its Content-ID; `None` when it carries none.
pub fn detach_pictures(message: &[u8]) -> Option<Detached<InlineImage>> {
    detach(message, "multipart/related", &|part| {
        part.content_id().map(|id| InlineImage {
            content_id: id.to_owned(),
            mime_type: part.mime_type().to_owned(),
            data: part.decoded().into(),
        })
    })
}

/// `message` without the parts of its `container` that `take` makes something of; `None` when it
/// makes nothing of any.
fn detach<T>(message: &[u8], container: &str, take: &impl Fn(&Part) -> Option<T>) -> Option<Detached<T>> {
    let mut parts = Vec::new();
    let mut bytes = without(message, container, take, &mut parts).into_owned();
    if parts.is_empty() {
        return None;
    }
    if !bytes.ends_with(b"\r\n") {
        bytes.extend_from_slice(b"\r\n");
    }
    Some(Detached { bytes, parts })
}

/// `entity`, a message or a part of one, without the parts of the `container` it is or holds that
/// `take` makes something of, each put in `taken`.
fn without<'e, T>(
    entity: &'e [u8],
    container: &str,
    take: &impl Fn(&Part) -> Option<T>,
    taken: &mut Vec<T>,
) -> Cow<'e, [u8]> {
    let (header_end, body_start) = part::header_boundary(entity);
    let head = &entity[..header_end];
    let content_type = Headers::parse(head).get("Content-Type").map(Params::parse);
    let Some(content_type) = content_type.filter(|content_type| content_type.value.starts_with("multipart/")) else {
        return Cow::Borrowed(entity);
    };
    let Some(boundary) = content_type.get("boundary") else { return Cow::Borrowed(entity) };
    let already = taken.len();
    let mut kept = Vec::new();
    for raw in part::split_multipart(&entity[body_start..], boundary, part::MAX_PARTS) {
        if content_type.value != container {
            kept.push(without(raw, container, take, taken));
        } else if let Some(part) = take(&part::parse(raw)) {
            taken.push(part);
        } else {
            kept.push(Cow::Borrowed(raw));
        }
    }
    if taken.len() == already {
        return Cow::Borrowed(entity);
    }
    let mut bytes =
        Vec::with_capacity(head.len() + kept.iter().map(|part| part.len() + boundary.len() + 8).sum::<usize>());
    match kept.as_slice() {
        // The one part left is the whole body: its own fields stand in for the container's.
        [only] => {
            bytes.extend(fields(head, &["Content-Type", "Content-Transfer-Encoding"]));
            bytes.extend_from_slice(only);
        }
        parts => {
            bytes.extend(fields(head, &[]));
            bytes.extend_from_slice(b"\r\n");
            for part in parts {
                bytes.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
                bytes.extend_from_slice(part);
                bytes.extend_from_slice(b"\r\n");
            }
            bytes.extend_from_slice(format!("--{boundary}--").as_bytes());
        }
    }
    Cow::Owned(bytes)
}

/// The header fields of `head`, each line ending in CRLF, without those named in `dropping`.
fn fields(head: &[u8], dropping: &[&str]) -> Vec<u8> {
    let mut kept = Vec::with_capacity(head.len() + 2);
    let mut keeps = true;
    for line in head.split(|&byte| byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        // A folded line goes with the field it continues.
        if !matches!(line.first(), Some(b' ' | b'\t')) {
            let name = line.split(|&byte| byte == b':').next().unwrap_or_default().trim_ascii();
            keeps = !dropping.iter().any(|dropped| name.eq_ignore_ascii_case(dropped.as_bytes()));
        }
        if keeps {
            kept.extend_from_slice(line);
            kept.extend_from_slice(b"\r\n");
        }
    }
    kept
}

/// The domain of a Message-ID: the sender's, when it is a plain ASCII host name.
/// The Message-ID [`build`] gives `message` stamped `stamp`, without angle brackets.
pub fn message_id(message: &OutgoingMessage, stamp: Stamp) -> String {
    format!("{:032x}@{}", stamp.unique, id_domain(&address::mailbox(&message.from.email)))
}

fn id_domain(from: &str) -> &str {
    from.rsplit_once('@')
        .map(|(_, domain)| domain)
        .filter(|domain| {
            !domain.is_empty() && domain.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        })
        .unwrap_or("localhost")
}

fn format_list(addresses: &[Address]) -> String {
    addresses.iter().map(address::format).collect::<Vec<_>>().join(",\r\n ")
}

/// A MIME entity being built: its header lines, and its encoded content in pieces, so a
/// multi-megabyte part nested in multiparts is never copied into the strings around it.
struct Entity {
    headers: Vec<String>,
    content: Vec<String>,
}

/// Hands out a boundary per multipart: `=_` can't occur in quoted-printable or base64 content.
struct Boundaries {
    unique: u128,
    made: usize,
}

impl Boundaries {
    fn next(&mut self) -> String {
        self.made += 1;
        format!("=_Ore_{:032x}_{}", self.unique, self.made)
    }
}

fn body_entity(message: &OutgoingMessage, boundaries: &mut Boundaries) -> Entity {
    let text = text_entity("plain", &message.plain());
    // What the person wrote as HTML: as written, else as they formatted it, else plain alone.
    let formatted = || {
        let formatting = &message.formatting;
        (!formatting.is_plain())
            .then(|| format!("<div dir=\"auto\">{}</div>", formatted::html(&message.text, formatting)))
    };
    let own = message.html.clone().or_else(formatted);
    let main = match (own, &message.enclosure) {
        (own, Some(enclosure)) => {
            let own = own.unwrap_or_else(|| enclosing::lines(&message.text));
            let html = enclosing::html(&own, enclosure);
            let pictures = message.pictures.iter().chain(&enclosure.images);
            let html = with_pictures(&html, pictures, boundaries);
            multipart("alternative", vec![text, html], boundaries)
        }
        (Some(html), None) => {
            let html = with_pictures(&html, message.pictures.iter(), boundaries);
            multipart("alternative", vec![text, html], boundaries)
        }
        (None, None) => text,
    };
    if message.attachments.is_empty() {
        return main;
    }
    let mut parts = vec![main];
    parts.extend(message.attachments.iter().map(attachment_entity));
    multipart("mixed", parts, boundaries)
}

/// `html` with those of `pictures` it shows, the person's own and those of the message it encloses,
/// as one `multipart/related`; `html` alone when it shows none. A picture goes under the
/// Content-ID its `cid:` address names, as [`enclosing::enclosable`] and the composer write those.
fn with_pictures<'a>(
    html: &str,
    pictures: impl Iterator<Item = &'a InlineImage>,
    boundaries: &mut Boundaries,
) -> Entity {
    let shown = content_id::referenced(html);
    let pictures: Vec<Entity> = pictures
        .filter(|image| content_id::is_plain(&image.content_id) && shown.contains(&image.content_id))
        .map(picture_entity)
        .collect();
    let html = text_entity("html", html);
    if pictures.is_empty() {
        return html;
    }
    let mut parts = vec![html];
    parts.extend(pictures);
    multipart("related", parts, boundaries)
}

fn picture_entity(image: &InlineImage) -> Entity {
    Entity {
        headers: vec![
            format!("Content-Type: {}", safety::mime_type(&image.mime_type)),
            "Content-Disposition: inline".to_owned(),
            format!("Content-ID: <{}>", image.content_id),
            "Content-Transfer-Encoding: base64".to_owned(),
        ],
        content: vec![transfer::encode_base64_lines(&image.data)],
    }
}

fn text_entity(subtype: &str, text: &str) -> Entity {
    Entity {
        headers: vec![
            format!("Content-Type: text/{subtype}; charset=utf-8"),
            "Content-Transfer-Encoding: quoted-printable".to_owned(),
        ],
        content: vec![transfer::encode_quoted_printable(text)],
    }
}

fn attachment_entity(attachment: &OutgoingAttachment) -> Entity {
    let mime_type = safety::mime_type(&attachment.mime_type);
    let name = parameter("name", &attachment.name);
    let filename = parameter("filename", &attachment.name);
    // An attached message shouldn't be base64 (RFC 2046 §5.2.1): one of 7-bit text goes as it is.
    // An 8-bit one stays base64, which every client still opens as a message: 8bit would need the
    // server's 8BITMIME, and relabelling it would leave the recipient an opaque file.
    let seven_bit = mime_type.starts_with("message/").then(|| seven_bit_text(&attachment.data)).flatten();
    let (mime_type, encoding, content) = match seven_bit {
        Some(text) => (mime_type, "7bit", text),
        // A multipart body without its boundary can't be read as one: it goes as plain data.
        None if mime_type.starts_with("multipart/") => {
            ("application/octet-stream".to_owned(), "base64", transfer::encode_base64_lines(&attachment.data))
        }
        None => (mime_type, "base64", transfer::encode_base64_lines(&attachment.data)),
    };
    let charset = if in_utf8(&mime_type, &attachment.data) { " charset=utf-8;" } else { "" };
    Entity {
        headers: vec![
            format!("Content-Type: {mime_type};{charset} {name}"),
            format!("Content-Disposition: attachment; {filename}"),
            format!("Content-Transfer-Encoding: {encoding}"),
        ],
        content: vec![content],
    }
}

/// Whether `data` is text beyond ASCII, written in UTF-8: a text that doesn't say how it is written
/// is read as ASCII (RFC 2046 §4.1.2), or as whatever its reader guesses.
fn in_utf8(mime_type: &str, data: &[u8]) -> bool {
    mime_type.starts_with("text/") && !data.is_ascii() && std::str::from_utf8(data).is_ok()
}

fn multipart(subtype: &str, parts: Vec<Entity>, boundaries: &mut Boundaries) -> Entity {
    let boundary = boundaries.next();
    let mut content = vec!["This is a multi-part message in MIME format.\r\n".to_owned()];
    for part in parts {
        content.push(format!("\r\n--{boundary}\r\n{}\r\n\r\n", part.headers.join("\r\n")));
        content.extend(part.content);
    }
    content.push(format!("\r\n--{boundary}--\r\n"));
    Entity { headers: vec![format!("Content-Type: multipart/{subtype}; boundary=\"{boundary}\"")], content }
}

/// `data` as text when it can travel as 7bit (RFC 2045 §2.7): ASCII without NUL, no line over 998
/// octets. Every line break comes out CRLF, whether it was CRLF, a bare LF or a bare CR.
pub(crate) fn seven_bit_text(data: &[u8]) -> Option<String> {
    let mut text = String::with_capacity(data.len() + data.len() / 32);
    let mut line = 0;
    let mut after_cr = false;
    for &byte in data {
        match byte {
            0 | 0x80.. => return None,
            // The LF of a CRLF went out with its CR.
            b'\n' if after_cr => {}
            b'\n' | b'\r' => {
                text.push_str("\r\n");
                line = 0;
            }
            _ => {
                line += 1;
                if line > MAX_LINE_LEN {
                    return None;
                }
                text.push(char::from(byte));
            }
        }
        after_cr = byte == b'\r';
    }
    Some(text)
}

/// `key="name"` for a short plain-ASCII file name; otherwise RFC 2231 sections of percent-encoded
/// UTF-8 (`key*0*=UTF-8''…; key*1*=…`), so no header line holds a line break, 8-bit bytes or more
/// than 998 octets. Its letters go composed (NFC): macOS takes them apart, and Windows shows them so.
pub(crate) fn parameter(key: &str, name: &str) -> String {
    let single = single_line(name);
    let cleaned = ComposingNormalizerBorrowed::new_nfc().normalize(&single);
    let name = match cleaned.trim() {
        "" => "attachment",
        trimmed => trimmed,
    };
    let plain = name.len() <= MAX_PARAMETER_LEN
        && name.bytes().all(|b| b.is_ascii() && b != b'"' && b != b'\\')
        && !encoded_word::looks_encoded(name);
    if plain {
        return format!("{key}=\"{name}\"");
    }
    let mut sections: Vec<String> = Vec::new();
    let mut section = String::new();
    for byte in name.bytes() {
        let escaped = if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            char::from(byte).to_string()
        } else {
            format!("%{byte:02X}")
        };
        // A %XX triplet is never split between two sections.
        if section.len() + escaped.len() > MAX_PARAMETER_LEN {
            sections.push(std::mem::take(&mut section));
        }
        section.push_str(&escaped);
    }
    sections.push(section);
    sections
        .iter()
        .enumerate()
        .map(|(index, section)| match index {
            0 => format!("{key}*0*=UTF-8''{section}"),
            _ => format!("{key}*{index}*={section}"),
        })
        .collect::<Vec<_>>()
        .join(";\r\n ")
}

#[cfg(test)]
mod tests;
