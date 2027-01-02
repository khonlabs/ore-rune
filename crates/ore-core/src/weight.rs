//! How much one message carries: what it comes to as it is sent, which is more than its files are
//! on disk, and the most an account's service takes. A file goes in letters (base64), four for
//! every three of its bytes and a line break every 76, so 25 MB of files are a message of 34 MB;
//! services speak of the first number to people and hold the second against a message.
//!
//! It is the one place this is worked out: the composer says it as files are attached and asks
//! before a message past the limit goes ([`Doubt::TooLarge`](crate::Doubt::TooLarge)), and a draft
//! past it isn't uploaded over and over ([`Upload`](crate::Upload)).

use crate::formatting::{Formatting, Mark};
use crate::{Account, Directory, Draft, Enclosure, InlineImage, OutgoingAttachment, OutgoingMessage, Provider};

/// The most an account's service takes in one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageLimit {
    /// In bytes of files, as the service says it to people.
    pub files: u64,
    /// In bytes of the message as it is sent ([`OutgoingMessage::sent_size`]), which its servers
    /// measure.
    pub sent: u64,
    pub set_by: LimitSetBy,
}

/// Who set a [`MessageLimit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitSetBy {
    /// The service, for every account.
    Service,
    /// The service, where the administrator of a work or school's accounts hasn't set another. What
    /// they set isn't Ore's to see: only the server's answer tells.
    Administrator,
}

/// 1 MB as mail servers count it.
const MEBIBYTE: u64 = 1 << 20;
/// How many letters a line of an encoded file holds (RFC 2045 §6.8).
const LINE: u64 = 76;
/// About what a message's own headers and those of its parts come to.
const HEADERS: u64 = 2_000;

/// What `bytes` bytes of a file come to in a message: in base64, each line ended by CRLF.
const fn encoded(bytes: u64) -> u64 {
    let letters = bytes.div_ceil(3) * 4;
    letters + letters.div_ceil(LINE) * 2
}

/// What `text` comes to in a message: in quoted-printable, three letters for each byte beyond
/// ASCII.
fn quoted(text: &str) -> u64 {
    let beyond = text.bytes().filter(|byte| !byte.is_ascii()).count();
    (text.len() + 2 * beyond) as u64
}

/// The most [`quoted`] says of `text`, told by its length alone.
fn quoted_at_most(text: &str) -> u64 {
    3 * text.len() as u64
}

fn len(data: &[u8]) -> u64 {
    data.len() as u64
}

impl Provider {
    /// The most the account's service takes in one message, by its own documents; `None` for a
    /// server whose limit is its own to say, as it is sent the message (SMTP's `SIZE`).
    ///
    /// Gmail takes 25 MB of files (<https://support.google.com/mail/answer/6584>): 36,700,160 bytes
    /// of message through its API (`maxSize` in the API's discovery document), 35,882,577 through its
    /// SMTP server, by its greeting. iCloud takes 20 MB (<https://support.apple.com/102198>), 28,319,744
    /// bytes by its SMTP server's greeting. Outlook.com takes 25 MB of files
    /// (<https://support.microsoft.com/en-us/outlook/sending-limits-in-outlook-com>). Microsoft 365
    /// takes a message of 35 MB unless its administrator set another limit, 26 MB of files once
    /// encoded, up to 150 MB (Exchange Online limits, learn.microsoft.com).
    pub fn message_limit(&self) -> Option<MessageLimit> {
        let by_service = |files, sent| Some(MessageLimit { files, sent, set_by: LimitSetBy::Service });
        match self {
            Self::Gmail => by_service(25_000_000, 35 * MEBIBYTE),
            Self::GmailImap(_) => by_service(25_000_000, 35_882_577),
            Self::Icloud(_) => by_service(20_000_000, 28_319_744),
            Self::Microsoft(Directory::Personal) => by_service(25_000_000, encoded(25 * MEBIBYTE)),
            Self::Microsoft(Directory::Organization) => {
                Some(MessageLimit { files: 26_000_000, sent: 35 * MEBIBYTE, set_by: LimitSetBy::Administrator })
            }
            Self::Demo | Self::Imap(_) => None,
        }
    }
}

impl OutgoingAttachment {
    /// What it comes to in a message as it is sent: an attached message goes as it stands, any
    /// other file encoded.
    fn sent_size(&self) -> u64 {
        if self.mime_type.eq_ignore_ascii_case("message/rfc822") { len(&self.data) } else { encoded(len(&self.data)) }
    }
}

impl OutgoingMessage {
    /// The most files a message carries, in bytes: the most any service Ore sends through takes,
    /// Microsoft 365's 150 MB. More could never be sent, so it isn't attached, nor read into memory
    /// to be.
    pub const MOST_FILES: u64 = 150_000_000;

    /// About how many bytes it comes to as it is sent: worked out, with nothing encoded.
    pub fn sent_size(&self) -> u64 {
        let carried = Carried {
            text: &self.text,
            formatting: &self.formatting,
            html: self.html.as_deref(),
            pictures: &self.pictures,
            enclosure: self.enclosure.as_ref(),
            files: &self.attachments,
        };
        carried.sent_size(quoted)
    }
}

impl Draft {
    /// About how many bytes it comes to as it is sent ([`OutgoingMessage::sent_size`]).
    pub fn sent_size(&self) -> u64 {
        self.carried().sent_size(quoted)
    }

    /// How many bytes its files and pictures are, as they are on disk: what the person sees each of
    /// them to be, added up.
    pub fn files_size(&self) -> u64 {
        let carried = self.carried();
        let files = self.files.iter().map(|file| len(&file.data));
        files.chain(carried.shown().map(|picture| len(&picture.data))).sum()
    }

    /// How many pictures set among its words go with it: one taken out again, kept for undoing that,
    /// doesn't.
    pub fn pictures_set(&self) -> usize {
        self.pictures.iter().filter(|picture| self.formatting.sets(picture)).count()
    }

    /// The most `account`'s service takes in one message, when it is more than that; none while it
    /// is within it, and where the server alone can say.
    ///
    /// A composer asks with every letter typed, so what the draft says, and the page it encloses, is read
    /// through only where its length leaves that in doubt.
    pub fn past_limit(&self, account: &Account) -> Option<MessageLimit> {
        let limit = account.provider.message_limit()?;
        let carried = self.carried();
        let is_past = carried.sent_size(quoted_at_most) > limit.sent && carried.sent_size(quoted) > limit.sent;
        is_past.then_some(limit)
    }

    fn carried(&self) -> Carried<'_> {
        Carried {
            text: &self.text,
            formatting: &self.formatting,
            html: None,
            pictures: &self.pictures,
            enclosure: self.enclosure.as_ref(),
            files: &self.files,
        }
    }
}

impl Formatting {
    /// Whether `picture` is set among the words it formats.
    fn sets(&self, picture: &InlineImage) -> bool {
        self.marks.iter().any(|marked| matches!(&marked.mark, Mark::Picture { id, .. } if *id == picture.content_id))
    }
}

/// What a message carries, sent or still a draft.
struct Carried<'a> {
    text: &'a str,
    formatting: &'a Formatting,
    html: Option<&'a str>,
    pictures: &'a [InlineImage],
    enclosure: Option<&'a Enclosure>,
    files: &'a [OutgoingAttachment],
}

impl<'a> Carried<'a> {
    /// What it comes to, each text in it as much as `comes_to` says.
    fn sent_size(&self, comes_to: fn(&str) -> u64) -> u64 {
        let files = self.files.iter().map(OutgoingAttachment::sent_size);
        let pictures = self.shown().map(|picture| encoded(len(&picture.data)));
        HEADERS + self.words(comes_to) + files.chain(pictures).sum::<u64>()
    }

    /// The pictures its HTML shows, its own and those of the message it encloses.
    fn shown(&self) -> impl Iterator<Item = &'a InlineImage> {
        let formatting = self.formatting;
        // Written as HTML, it sets its pictures there, where no mark says which.
        let as_html = self.html.is_some();
        let own = self.pictures.iter().filter(move |picture| as_html || formatting.sets(picture));
        let enclosed = self.enclosure.filter(|enclosure| enclosure.html.is_some());
        own.chain(enclosed.into_iter().flat_map(|enclosure| &enclosure.images))
    }

    /// What it says, as plain text and once more as HTML.
    fn words(&self, comes_to: fn(&str) -> u64) -> u64 {
        let own = comes_to(self.text);
        let enclosed = self.enclosure.map_or(0, |enclosure| comes_to(&enclosure.head) + comes_to(&enclosure.said));
        let html = self.html.map_or(own, comes_to)
            + self.enclosure.map_or(0, |enclosure| enclosure.html.as_deref().map_or(enclosed, comes_to));
        own + enclosed + html
    }
}

#[cfg(test)]
mod tests;
