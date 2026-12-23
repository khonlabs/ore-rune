//! The messages Ore sends and files: RFC 5322 with MIME, CRLF line breaks, and every header line
//! inside 998 octets, whatever received mail put in the names, ids and file names copied into it.
//!
//! A message is built as the parts it has ([`entity`]), its files lent rather than copied, and
//! written out as bytes only when a server is handed it: one that is given its files on their own
//! (Outlook) never has them encoded first. How files are named is [`names`]'s.

mod entity;
mod names;

use std::collections::HashSet;

use ore_core::{Address, Envelope, InlineImage, OutgoingAttachment, OutgoingMessage, Stamp, single_line};

use crate::address;
use crate::content_id;
use crate::date;
use crate::enclosing;
use crate::encoded_word;
use crate::formatted;
use crate::safety;
use entity::Entity;

/// What the message is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The copy filed in Drafts. It names the Bcc recipients, as another client that finishes the
    /// draft has no envelope, and carries `X-Ore-Draft-ID`, by which sync finds a local draft's
    /// server copy.
    Draft,
    /// Mail that leaves the account. The envelope carries Bcc (and [`Built::senders_copy`] names
    /// it in the sender's own), so neither header is here.
    Transmission,
}

/// A message built to send or to file. One [`Stamp`] always builds the same message: the builder
/// reads no clock and draws no random number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Built {
    /// Its Message-ID, without angle brackets.
    pub message_id: String,
    pub envelope: Envelope,
    /// Its header fields, but for those of its body, each without the line break that ends it.
    fields: Vec<String>,
    /// The field its sender's copy has and it doesn't, where it goes to anyone unseen; none in a
    /// draft, which names them itself.
    bcc: Option<String>,
    body: Entity,
    /// A boundary nothing in it holds.
    boundary: String,
}

/// `message` as it goes out for `purpose`, dated and named by `stamp`.
pub fn build(message: &OutgoingMessage, purpose: Purpose, stamp: Stamp) -> Built {
    let from = address::mailbox(&message.from.email);
    let message_id = format!("{:032x}@{}", stamp.unique, id_domain(&from));
    let is_draft = purpose == Purpose::Draft;

    let mut fields = Vec::new();
    let mut field = |name: &str, value: &str| fields.push(format!("{name}: {value}"));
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

    let mut seen = HashSet::new();
    let recipients = message
        .recipients()
        .map(|recipient| address::mailbox(&recipient.email))
        .filter(|recipient| !recipient.is_empty() && seen.insert(recipient.to_lowercase()))
        .collect();

    let mut boundaries = Boundaries { unique: stamp.unique, made: 0 };
    let mut body = body(message, &mut boundaries);
    body.end_line();
    let boundary = boundaries.next();
    let bcc = if is_draft { None } else { bcc_field(message) };
    Built { message_id, envelope: Envelope { from, recipients }, fields, bcc, body, boundary }
}

impl Built {
    /// The message as its server is handed it: RFC 5322 bytes ending in a line break.
    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.size());
        self.write(&mut bytes);
        bytes
    }

    /// Writes its [`bytes`](Self::bytes) at the end of `out`, for a request that carries more than
    /// the message.
    pub fn write(&self, out: &mut Vec<u8>) {
        self.write_header(out);
        self.body.write_content(out);
    }

    /// How many [`bytes`](Self::bytes) it is, without writing any.
    pub fn size(&self) -> usize {
        entity::fields_size(&self.fields) + self.body.size()
    }

    /// A boundary nothing in the message holds, for a request that carries the message between
    /// others, as one part of its own body.
    pub fn boundary(&self) -> &str {
        &self.boundary
    }

    /// Its header block alone, as its [`bytes`](Self::bytes) start.
    pub fn header(&self) -> Vec<u8> {
        let mut header = Vec::new();
        self.write_header(&mut header);
        header
    }

    fn write_header(&self, out: &mut Vec<u8>) {
        entity::write_fields(&self.fields, out);
        self.body.write_header(out);
    }

    /// The copy its sender keeps (Sent, or what Gmail and Outlook are handed, which deliver to Bcc
    /// and take it out of what they deliver): with a `Bcc:` naming those it goes to unseen.
    pub fn senders_copy(&self) -> Self {
        let mut copy = self.clone();
        if let Some(bcc) = copy.bcc.take() {
            copy.fields.insert(0, bcc);
        }
        copy
    }

    /// Whether some of it is beyond 7-bit text: a message attached in letters of its own, which is
    /// never encoded (RFC 2046 §5.2.1). A server takes it only where it offers 8BITMIME.
    pub fn is_eight_bit(&self) -> bool {
        self.body.is_eight_bit()
    }

    /// The message for a server that takes 7-bit text alone: each attached message that is more
    /// than that goes as the file it is, to be opened rather than shown.
    pub fn in_seven_bits(&self) -> Self {
        let mut message = self.clone();
        message.body.make_seven_bit();
        message
    }

    /// Takes out the files the person attached, in the order it carries them, for a server that is
    /// handed each on its own (Outlook). What is left is as [`build`] makes it of a message
    /// without them.
    pub fn take_files(&mut self) -> Vec<OutgoingAttachment> {
        let files = self.body.take_files();
        self.body.end_line();
        files
    }

    /// Takes out the pictures its HTML shows, as [`take_files`](Self::take_files) takes files; the
    /// HTML still names each by its Content-ID.
    pub fn take_pictures(&mut self) -> Vec<InlineImage> {
        self.body.take_pictures()
    }
}

/// The domain of a Message-ID: the sender's, when it is a plain ASCII host name.
fn id_domain(from: &str) -> &str {
    from.rsplit_once('@')
        .map(|(_, domain)| domain)
        .filter(|domain| {
            !domain.is_empty() && domain.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        })
        .unwrap_or("localhost")
}

/// The Bcc field of the copy `message`'s sender keeps, naming those it goes to that its To and Cc
/// don't; `None` when there are none.
fn bcc_field(message: &OutgoingMessage) -> Option<String> {
    let key = |address: &Address| address::mailbox(&address.email).to_lowercase();
    let named: HashSet<String> = message.to.iter().chain(&message.cc).map(key).collect();
    let hidden = |address: &&Address| {
        let key = key(address);
        !key.is_empty() && !named.contains(&key)
    };
    let hidden: Vec<&Address> = message.bcc.iter().filter(hidden).collect();
    (!hidden.is_empty()).then(|| format!("Bcc: {}", format_list(hidden)))
}

/// `addresses` folded a line each, so that no line of a long list passes 998 octets.
fn format_list<'a>(addresses: impl IntoIterator<Item = &'a Address>) -> String {
    addresses.into_iter().map(address::format).collect::<Vec<_>>().join(",\r\n ")
}

/// Hands out a boundary per multipart: `=_` can't occur in quoted-printable or base64 content, nor
/// the message's own number in one attached to it as it is.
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

/// What `message` says, shows and carries.
fn body(message: &OutgoingMessage, boundaries: &mut Boundaries) -> Entity {
    let text = Entity::text("plain", &message.plain());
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
            Entity::multipart("alternative", vec![text, html], boundaries.next())
        }
        (Some(html), None) => {
            let html = with_pictures(&html, message.pictures.iter(), boundaries);
            Entity::multipart("alternative", vec![text, html], boundaries.next())
        }
        (None, None) => text,
    };
    if message.attachments.is_empty() {
        return main;
    }
    let mut parts = vec![main];
    parts.extend(message.attachments.iter().map(Entity::file));
    Entity::multipart("mixed", parts, boundaries.next())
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
        .map(Entity::picture)
        .collect();
    let html = Entity::text("html", html);
    if pictures.is_empty() {
        return html;
    }
    let mut parts = vec![html];
    parts.extend(pictures);
    Entity::multipart("related", parts, boundaries.next())
}

#[cfg(test)]
mod tests;
