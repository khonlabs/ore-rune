//! Mail written here: what the composer starts with, the message it hands to the outbox, and the
//! envelope that carries it.

use std::sync::Arc;

use jiff::Timestamp;

use crate::filename::on_disk;
use crate::picture::{picture_type, shows_in_mail};
use crate::{AccountId, Address, Formatting, InlineImage, MessageId, Platform, addr_spec, ascii_domain, file_risk};

/// What a composer opens with: what a `mailto:` link asks for, or a reply's or a forward's
/// recipients, subject and quote ([`compose`](crate::compose)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prefill {
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    /// What the person's own text starts as: a `mailto:` link's body.
    pub body: String,
    /// The account to send from; `None`, or an account since removed, leaves the composer's choice.
    pub account: Option<AccountId>,
    /// The address to send from, when it matters: a reply goes from the address it came to.
    pub from: Option<String>,
    /// The message it answers, without angle brackets.
    pub in_reply_to: Option<String>,
    /// The conversation it continues, oldest first, without angle brackets.
    pub references: Vec<String>,
    /// The message whose files go along with it: a forward's.
    pub forwards: Option<MessageId>,
    /// The message it answers as it was written: a reply's quote, or the message a forward
    /// carries. `None` for a new message.
    pub enclosure: Option<Enclosure>,
}

/// The message an answer encloses as it was written, below the person's text and apart from it,
/// as Gmail sets it: the one a forward carries, or the one a reply quotes. It goes as plain text
/// under what introduces it ([`Enclosure::text`]), and as the original's own HTML, with the
/// pictures it shows, in the HTML the answer goes with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enclosure {
    pub kind: Enclosed,
    /// What introduces it, a line apiece: a forward's block naming whom it was from and to, or a
    /// reply's attribution.
    pub head: String,
    /// What the original says as plain text, its own quotes marked, lines broken by LF.
    pub said: String,
    /// The original's HTML as it goes inside another message: its body, with its styles and
    /// without its scripts. `None` for an original of plain text alone.
    pub html: Option<String>,
    /// The pictures `html` shows from the message itself (`cid:`).
    pub images: Vec<InlineImage>,
}

impl Enclosure {
    /// It as plain text: a forward's block, a blank line, then the original; or a reply's
    /// attribution over the original, each line of it quoted behind "> ".
    pub fn text(&self) -> String {
        match self.kind {
            Enclosed::Forward => match self.said.trim_end() {
                "" => self.head.clone(),
                said => format!("{}\n\n{said}", self.head),
            },
            Enclosed::Quote => crate::compose::quote(&self.said, &self.head),
        }
    }
}

/// How a message is enclosed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enclosed {
    /// Forwarded whole, under its forwarded block.
    Forward,
    /// Quoted in a reply, under its attribution.
    Quote,
}

/// A draft's identity across its saves, its devices and its server copies. Written into the copy
/// filed in Drafts (`X-Ore-Draft-ID`), by which sync finds a local draft's server copy; so unlike
/// the store's own ids it must be unique everywhere, not just on this machine.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DraftId(String);

impl DraftId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// A new draft's id, made of 16 random bytes and written as a random (version 4) UUID: with
    /// 122 of its bits left to chance, no draft on any device has had it.
    pub fn random(mut bytes: [u8; 16]) -> Self {
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        Self(format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A message to send, or a draft to file, as the person wrote it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutgoingMessage {
    /// The draft it was written as, if any.
    pub draft: Option<DraftId>,
    /// The address it goes out from: the account's own, or one of its aliases.
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    /// Where replies go when that isn't `from`: an alias's Reply-To.
    pub reply_to: Vec<Address>,
    pub subject: String,
    /// The person's own text, their signature in it, lines broken by LF.
    pub text: String,
    /// How the person formatted `text` ([`Formatting`]): with any, it goes as HTML drawn from both.
    pub formatting: Formatting,
    /// The pictures `formatting` sets in `text`, by Content-ID: they go with its HTML.
    pub pictures: Vec<InlineImage>,
    /// `text` as HTML, where it was written as HTML rather than formatted here: it goes so, in
    /// place of what `formatting` would draw.
    pub html: Option<String>,
    /// The message it answers as it was written, below `text`: with it the message goes as HTML
    /// too.
    pub enclosure: Option<Enclosure>,
    /// The message it answers, without angle brackets.
    pub in_reply_to: Option<String>,
    /// The conversation it continues, oldest first, without angle brackets.
    pub references: Vec<String>,
    pub attachments: Vec<OutgoingAttachment>,
}

impl OutgoingMessage {
    /// What it says as plain text: the person's text, its lists and quotes marked as plain text
    /// marks them ([`Formatting::plain`]), then what it encloses a blank line below.
    pub fn plain(&self) -> String {
        let own = self.formatting.plain(&self.text);
        match &self.enclosure {
            Some(enclosure) if own.trim().is_empty() => enclosure.text(),
            Some(enclosure) => format!("{}\n\n{}", own.trim_end(), enclosure.text()),
            None => own,
        }
    }

    /// Everyone it goes to: To, then Cc, then Bcc.
    pub fn recipients(&self) -> impl Iterator<Item = &Address> {
        self.to.iter().chain(&self.cc).chain(&self.bcc)
    }
}

/// A file attached to an outgoing message or a draft. Its bytes are shared, so a draft saved
/// again and again doesn't copy them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingAttachment {
    pub name: String,
    pub mime_type: String,
    pub data: Arc<[u8]>,
}

/// The type of bytes of no kind Ore knows, which the other end offers to save.
const UNKNOWN: &str = "application/octet-stream";

impl OutgoingAttachment {
    /// The file `name` holding `data`, read for the person to send, under the type its name's extension gives it.
    /// A picture goes under the one its bytes are instead, the name being what someone called it: a photograph in
    /// HEIC is often called `.jpg`, which no program of the recipient's could show under that type.
    pub fn read(name: String, data: Arc<[u8]>) -> Self {
        let named = file_risk::mime_type(&name);
        let mime_type = match picture_type(&data) {
            Some(shown) if named.starts_with("image/") || named == UNKNOWN => shown,
            None if shows_in_mail(named) => UNKNOWN,
            _ => named,
        };
        Self { name, mime_type: mime_type.to_owned(), data }
    }

    /// The name Ore writes the file under on `platform`, and judges what opening it does by, as of a
    /// file that came ([`Attachment::file_name`](crate::Attachment::file_name)).
    pub fn file_name(&self, platform: Platform) -> String {
        on_disk(&self.name, platform)
    }
}

/// What makes one build of a message its own, kept with it from the moment it is sent so every try
/// sends the same bytes: when it was sent, which its Date header says, and a random number its
/// Message-ID and MIME boundaries are made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub date: Timestamp,
    pub unique: u128,
}

impl Stamp {
    /// The Message-ID a message stamped so goes with when it goes from `from`, without angle
    /// brackets: at that address's domain.
    pub fn message_id(self, from: &str) -> String {
        format!("{:032x}@{}", self.unique, id_domain(&ascii_domain(&addr_spec(from))))
    }

    /// The stamp of the `tries`th try at uploading the save of a draft stamped so, for the copy each may
    /// leave on the server to have a Message-ID of its own.
    pub(crate) fn of_try(self, tries: u32) -> Self {
        Self { unique: self.unique.wrapping_add(tries.saturating_sub(1).into()), ..self }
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

/// Who a message goes from and to as its transport sees it (SMTP's `MAIL FROM` and `RCPT TO`):
/// Bcc recipients are here, never in the message's headers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Envelope {
    pub from: String,
    pub recipients: Vec<String>,
}

#[cfg(test)]
mod tests;
