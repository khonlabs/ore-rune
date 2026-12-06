//! The messages of the chosen mailbox, named by UID: finding them, reading them, flagging,
//! moving and deleting them, and filing new ones.

use std::io::{Read, Write};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::command::Command;
use crate::response::{Code, Data, Fetch};
use crate::{Client, Error, UidSet};

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Searched {
    pub uids: Vec<u32>,
    /// The highest mod-sequence among them, when the search asked about mod-sequences.
    pub highest_modseq: Option<u64>,
}

/// Whether a store adds flags or takes them away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Add,
    Remove,
}

/// The UIDs a move gave the messages it moved, where the server says (UIDPLUS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    /// The UIDVALIDITY of the mailbox they went to.
    pub validity: u32,
    /// Each UID moved, with the one its message has now.
    pub uids: Vec<(u32, u32)>,
}

/// The UID an append gave the message it filed, where the server says (UIDPLUS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appended {
    /// The UIDVALIDITY of the mailbox it went to.
    pub validity: u32,
    pub uid: u32,
}

impl<S: Read + Write> Client<S> {
    /// The UIDs of the messages `criteria` matches: Ore's own words (`UID 120:4294967295`,
    /// `MODSEQ 7`), never a person's, which go as strings.
    pub fn uid_search(&mut self, criteria: &str) -> Result<Searched, Error> {
        let answer = self.run(&Command::new("UID SEARCH").arg(criteria))?;
        let mut searched = Searched::default();
        for item in answer.data {
            if let Data::Search { numbers, modseq } = item {
                searched.uids.extend(numbers);
                searched.highest_modseq = searched.highest_modseq.max(modseq);
            }
        }
        Ok(searched)
    }

    /// The UIDs of the messages whose header field `field` (`Message-ID`, Ore's own word) holds
    /// `value`, which goes as a string, whatever it holds: it may come from anyone's mail.
    pub fn uid_search_header(&mut self, field: &str, value: &str) -> Result<Searched, Error> {
        let command = Command::new("UID SEARCH HEADER").string(field.as_bytes()).string(value.as_bytes());
        let answer = self.run(&command)?;
        let uids = answer
            .data
            .into_iter()
            .filter_map(|item| match item {
                Data::Search { numbers, .. } => Some(numbers),
                _ => None,
            })
            .flatten()
            .collect();
        Ok(Searched { uids, highest_modseq: None })
    }

    /// `items` (`(UID FLAGS)`, `(UID BODY.PEEK[])`) of each message `uids` names, those changed
    /// since `changed_since` only when given (CONDSTORE). Each message comes once, in the order
    /// the server first spoke of it; what the server said of other messages on the way is
    /// passed over.
    pub fn uid_fetch(&mut self, uids: &UidSet, items: &str, changed_since: Option<u64>) -> Result<Vec<Fetch>, Error> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let mut command = Command::new("UID FETCH").arg(&uids.to_string()).arg(items);
        if let Some(modseq) = changed_since {
            command = command.arg(&format!("(CHANGEDSINCE {modseq})"));
        }
        let answer = self.run(&command)?;
        let mut fetched: Vec<Fetch> = Vec::new();
        for item in answer.data {
            let Data::Fetch(fetch) = item else { continue };
            let Some(uid) = fetch.uid().filter(|&uid| uids.contains(uid)) else { continue };
            // A server may say what it has of one message in more than one response.
            match fetched.iter_mut().find(|earlier| earlier.uid() == Some(uid)) {
                Some(earlier) => earlier.items.extend(fetch.items),
                None => fetched.push(fetch),
            }
        }
        Ok(fetched)
    }

    /// Adds `flags` (`\Seen`, `$Junk`) to each message `uids` names, or takes them away.
    pub fn uid_store(&mut self, uids: &UidSet, store: Store, flags: &[&str]) -> Result<(), Error> {
        if uids.is_empty() || flags.is_empty() {
            return Ok(());
        }
        let change = match store {
            Store::Add => "+FLAGS.SILENT",
            Store::Remove => "-FLAGS.SILENT",
        };
        let command =
            Command::new("UID STORE").arg(&uids.to_string()).arg(change).arg(&format!("({})", flags.join(" ")));
        self.run(&command).map(drop)
    }

    /// Moves each message `uids` names to `mailbox`, named as the server lists it: in one
    /// command where the server moves (MOVE), else by copying, then deleting.
    pub fn uid_move(&mut self, uids: &UidSet, mailbox: &[u8]) -> Result<Option<Moved>, Error> {
        if uids.is_empty() {
            return Ok(None);
        }
        self.capabilities()?;
        let set = uids.to_string();
        if self.offers("MOVE") {
            let answer = self.run(&Command::new("UID MOVE").arg(&set).string(mailbox))?;
            let codes = answer.data.iter().filter_map(|item| match item {
                Data::State(state) => state.code.as_ref(),
                _ => None,
            });
            return Ok(codes.chain(answer.done.code.as_ref()).find_map(moved));
        }
        let answer = self.run(&Command::new("UID COPY").arg(&set).string(mailbox))?;
        self.uid_expunge(uids)?;
        Ok(answer.done.code.as_ref().and_then(moved))
    }

    /// Deletes each message `uids` names for good. Where the server can't expunge by UID
    /// (UIDPLUS), the mailbox is expunged whole, as other clients do, which takes with them
    /// any other messages already marked deleted.
    pub fn uid_expunge(&mut self, uids: &UidSet) -> Result<(), Error> {
        if uids.is_empty() {
            return Ok(());
        }
        self.uid_store(uids, Store::Add, &["\\Deleted"])?;
        self.capabilities()?;
        let command = if self.offers("UIDPLUS") {
            Command::new("UID EXPUNGE").arg(&uids.to_string())
        } else {
            Command::new("EXPUNGE")
        };
        self.run(&command).map(drop)
    }

    /// Files `message`, its RFC 5322 source, in `mailbox` flagged `flags`, dated `date` when
    /// given (when it was received, as the server sorts by).
    pub fn append(
        &mut self,
        mailbox: &[u8],
        flags: &[&str],
        date: Option<Timestamp>,
        message: &[u8],
    ) -> Result<Option<Appended>, Error> {
        let mut command = Command::new("APPEND").string(mailbox);
        if !flags.is_empty() {
            command = command.arg(&format!("({})", flags.join(" ")));
        }
        if let Some(date) = date {
            command = command.arg(&format!("\"{}\"", internal_date(date)));
        }
        let answer = self.run(&command.literal(message))?;
        Ok(match answer.done.code {
            Some(Code::AppendUid { validity, uid }) => Some(Appended { validity, uid }),
            _ => None,
        })
    }
}

/// What COPYUID says of a move.
fn moved(code: &Code) -> Option<Moved> {
    let Code::CopyUid { validity, from, to } = code else { return None };
    Some(Moved { validity: *validity, uids: from.uids().zip(to.uids()).collect() })
}

/// `date` as INTERNALDATE writes it: ` 7-Jul-1996 02:44:25 +0000`.
fn internal_date(date: Timestamp) -> String {
    date.to_zoned(TimeZone::UTC).strftime("%e-%b-%Y %H:%M:%S %z").to_string()
}

#[cfg(test)]
mod tests;
