//! Searching the chosen mailbox by keys (RFC 3501 §6.4.4) built from what a person typed: their
//! words go as strings, never as Ore's own, and in UTF-8 when they need more than ASCII
//! (`CHARSET UTF-8`), so Thai is searched for as written. A server's keys match substrings, or the
//! words its index knows, and its days are those of a time zone it doesn't say. Gmail's server also
//! searches as Gmail does, by its own query, conversation and message ids (X-GM-EXT-1).

use std::io::{Read, Write};

use jiff::civil::Date;

use crate::command::Command;
use crate::{Client, Error, Searched, UidSet};

/// One search key, or one or two put together. Keys side by side must all match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchKey {
    /// Every message.
    All,
    /// Text in the body, the header aside.
    Body(String),
    From(String),
    /// Text in To.
    To(String),
    Cc(String),
    /// Text in Bcc: kept only on mail sent from the account.
    Bcc(String),
    Subject(String),
    /// Text in the header field named first: a field Ore names itself, never one typed.
    Header(&'static str, String),
    /// Arrived on or after this day.
    Since(Date),
    /// Arrived before this day.
    Before(Date),
    Seen,
    Unseen,
    Flagged,
    Unflagged,
    /// Not marked to be deleted (`\\Deleted`).
    Undeleted,
    /// More bytes than this (RFC822.SIZE).
    Larger(u64),
    /// Fewer bytes than this.
    Smaller(u64),
    Not(Box<SearchKey>),
    Or(Box<SearchKey>, Box<SearchKey>),
    /// What Gmail's own search box finds for this query (X-GM-RAW).
    GmailRaw(String),
    /// The messages of the conversation Gmail gives this id (X-GM-THRID).
    GmailThread(u64),
    /// The message Gmail gives this id (X-GM-MSGID).
    GmailMessage(u64),
    /// The messages Gmail files under this label (X-GM-LABELS): one of its own (`\\Inbox`) as
    /// Gmail writes it, the person's as their mailbox is named on the wire.
    GmailLabel(Vec<u8>),
}

/// The most bytes a server is asked to weigh mail against: no message comes near, and Cyrus closes
/// the connection on a larger number.
const MOST_BYTES: u64 = i32::MAX.unsigned_abs() as u64;

/// The first day a server is asked about: no mail came before, and Cyrus reads no earlier one.
const FIRST_DAY: Date = jiff::civil::date(1900, 1, 1);

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

impl SearchKey {
    /// What any of `keys` finds: ORs between them, two by two, so that they nest no deeper than they have to.
    /// A server may read only so many within one another (Stalwart ten). None of no keys.
    pub fn any(mut keys: Vec<Self>) -> Option<Self> {
        while keys.len() > 1 {
            let mut one_by_one = keys.into_iter();
            keys = Vec::new();
            while let Some(one) = one_by_one.next() {
                keys.push(match one_by_one.next() {
                    Some(other) => Self::Or(Box::new(one), Box::new(other)),
                    None => one,
                });
            }
        }
        keys.pop()
    }

    /// Whether any word it holds needs more than ASCII.
    fn needs_utf8(&self) -> bool {
        match self {
            Self::Body(text)
            | Self::From(text)
            | Self::To(text)
            | Self::Cc(text)
            | Self::Bcc(text)
            | Self::Subject(text)
            | Self::Header(_, text)
            | Self::GmailRaw(text) => !text.is_ascii(),
            Self::Not(key) => key.needs_utf8(),
            Self::Or(one, other) => one.needs_utf8() || other.needs_utf8(),
            Self::All
            | Self::Since(_)
            | Self::Before(_)
            | Self::Seen
            | Self::Unseen
            | Self::Flagged
            | Self::Unflagged
            | Self::Undeleted
            | Self::Larger(_)
            | Self::Smaller(_)
            | Self::GmailThread(_)
            | Self::GmailMessage(_) => false,
            Self::GmailLabel(label) => !label.is_ascii(),
        }
    }

    /// `command` with this key after a space.
    fn write<'a>(&self, command: Command<'a>) -> Command<'a> {
        match self {
            Self::All => command.arg("ALL"),
            Self::Body(text) => command.arg("BODY").string(text.as_bytes()),
            Self::From(text) => command.arg("FROM").string(text.as_bytes()),
            Self::To(text) => command.arg("TO").string(text.as_bytes()),
            Self::Cc(text) => command.arg("CC").string(text.as_bytes()),
            Self::Bcc(text) => command.arg("BCC").string(text.as_bytes()),
            Self::Subject(text) => command.arg("SUBJECT").string(text.as_bytes()),
            Self::Header(field, text) => command.arg("HEADER").arg(field).string(text.as_bytes()),
            Self::Since(day) => command.arg("SINCE").arg(&imap_date(*day)),
            Self::Before(day) => command.arg("BEFORE").arg(&imap_date(*day)),
            Self::Seen => command.arg("SEEN"),
            Self::Unseen => command.arg("UNSEEN"),
            Self::Flagged => command.arg("FLAGGED"),
            Self::Unflagged => command.arg("UNFLAGGED"),
            Self::Undeleted => command.arg("UNDELETED"),
            Self::Larger(size) => command.arg("LARGER").arg(&(*size).min(MOST_BYTES).to_string()),
            Self::Smaller(size) => command.arg("SMALLER").arg(&(*size).min(MOST_BYTES).to_string()),
            Self::Not(key) => key.write(command.arg("NOT")),
            Self::Or(one, other) => other.write(one.write(command.arg("OR"))),
            Self::GmailRaw(query) => command.arg("X-GM-RAW").string(query.as_bytes()),
            Self::GmailThread(thread) => command.arg("X-GM-THRID").arg(&thread.to_string()),
            Self::GmailMessage(message) => command.arg("X-GM-MSGID").arg(&message.to_string()),
            Self::GmailLabel(label) => command.arg("X-GM-LABELS").label(label),
        }
    }
}

/// `1-Feb-2026`: a day as IMAP writes it (`date`), in the Gregorian calendar whatever the person's.
fn imap_date(day: Date) -> String {
    let day = day.max(FIRST_DAY);
    format!("{}-{}-{}", day.day(), MONTHS[usize::from(day.month().unsigned_abs()) - 1], day.year())
}

impl<S: Read + Write> Client<S> {
    /// The UIDs of the messages in the chosen mailbox that match every one of `keys`: all of them
    /// when there are none.
    pub fn uid_search_keys(&mut self, keys: &[SearchKey]) -> Result<Searched, Error> {
        let search = || match keys.iter().any(SearchKey::needs_utf8) {
            true => Command::new("UID SEARCH").arg("CHARSET UTF-8"),
            false => Command::new("UID SEARCH"),
        };
        self.find(&UidSet::everything(), search, |command| match keys {
            [] => command.arg("ALL"),
            keys => keys.iter().fold(command, |command, key| key.write(command)),
        })
    }
}

#[cfg(test)]
mod tests;
