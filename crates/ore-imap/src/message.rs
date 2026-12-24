//! The messages of the chosen mailbox, named by UID: finding them, reading them, flagging, moving
//! and deleting them. A set of UIDs too long for a line a server reads goes in as many commands as
//! it takes ([`UidSet::per_command`]).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io::{Read, Write};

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

    /// `items` (`(UID FLAGS)`, `(UID BODY.PEEK[])`) of each message `uids` names, those changed
    /// since `changed_since` only when given (CONDSTORE). Each message comes once, in the order
    /// the server first spoke of it; what the server said of other messages on the way is
    /// passed over. One [cut short](Fetch::is_cut_short) before its UID comes too: whose it is
    /// can't be told, only that a message asked about went unread.
    pub fn uid_fetch(&mut self, uids: &UidSet, items: &str, changed_since: Option<u64>) -> Result<Vec<Fetch>, Error> {
        let mut fetched: Vec<Fetch> = Vec::new();
        let mut places: HashMap<u32, usize> = HashMap::new();
        for set in uids.per_command() {
            let mut command = Command::new("UID FETCH").arg(&set.to_string()).arg(items);
            if let Some(modseq) = changed_since {
                command = command.arg(&format!("(CHANGEDSINCE {modseq})"));
            }
            for item in self.run(&command)?.data {
                let Data::Fetch(fetch) = item else { continue };
                match fetch.uid() {
                    None if fetch.is_cut_short() => fetched.push(fetch),
                    Some(uid) if set.contains(uid) => match places.entry(uid) {
                        // A server may say what it has of one message in more than one response.
                        Entry::Occupied(place) => fetched[*place.get()].items.extend(fetch.items),
                        Entry::Vacant(place) => {
                            place.insert(fetched.len());
                            fetched.push(fetch);
                        }
                    },
                    _ => {}
                }
            }
        }
        Ok(fetched)
    }

    /// Adds `flags` (`\Seen`, `$Junk`) to each message `uids` names, or takes them away.
    pub fn uid_store(&mut self, uids: &UidSet, store: Store, flags: &[&str]) -> Result<(), Error> {
        if flags.is_empty() {
            return Ok(());
        }
        let change = match store {
            Store::Add => "+FLAGS.SILENT",
            Store::Remove => "-FLAGS.SILENT",
        };
        let flags = format!("({})", flags.join(" "));
        self.run_on(uids, |set| Command::new("UID STORE").arg(set).arg(change).arg(&flags))
    }

    /// Adds Gmail's `labels` to each message `uids` names, or takes them away (X-GM-EXT-1): its
    /// own (`\\Inbox`, `\\Important`) as Gmail writes them, the person's as their mailboxes are
    /// named on the wire.
    pub fn uid_store_labels(&mut self, uids: &UidSet, store: Store, labels: &[&[u8]]) -> Result<(), Error> {
        if labels.is_empty() {
            return Ok(());
        }
        let change = match store {
            Store::Add => "+X-GM-LABELS.SILENT",
            Store::Remove => "-X-GM-LABELS.SILENT",
        };
        self.run_on(uids, |set| Command::new("UID STORE").arg(set).arg(change).labels(labels))
    }

    /// Moves each message `uids` names to `mailbox`, named as the server lists it: in one step
    /// where the server moves (MOVE), else by copying, then deleting. Each time the server says
    /// where some of them went, in order: none when it doesn't say.
    pub fn uid_move(&mut self, uids: &UidSet, mailbox: &[u8]) -> Result<Vec<Moved>, Error> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        self.capabilities()?;
        let moves = self.offers("MOVE");
        let verb = if moves { "UID MOVE" } else { "UID COPY" };
        let mut went = Vec::new();
        for set in uids.per_command() {
            let answer = self.run(&Command::new(verb).arg(&set.to_string()).string(mailbox))?;
            if !moves {
                self.uid_expunge(&set)?;
            }
            went.extend(answer.codes().filter_map(moved));
        }
        Ok(went)
    }

    /// Deletes each message `uids` names for good, and no other.
    pub fn uid_expunge(&mut self, uids: &UidSet) -> Result<(), Error> {
        if uids.is_empty() {
            return Ok(());
        }
        self.capabilities()?;
        if !self.offers("UIDPLUS") {
            return self.expunge_only(uids);
        }
        self.uid_store(uids, Store::Add, &["\\Deleted"])?;
        self.run_on(uids, |set| Command::new("UID EXPUNGE").arg(set))
    }

    /// [`uid_expunge`](Self::uid_expunge) on a server that expunges only a mailbox whole: what
    /// others marked deleted, and may still take back, is unmarked meanwhile (RFC 4549 §4.2.4).
    fn expunge_only(&mut self, uids: &UidSet) -> Result<(), Error> {
        let marked = self.uid_search("DELETED")?.uids;
        let others = UidSet::of(marked.into_iter().filter(|&uid| !uids.contains(uid)));
        self.uid_store(&others, Store::Remove, &["\\Deleted"])?;
        self.uid_store(uids, Store::Add, &["\\Deleted"])?;
        let expunged = self.run(&Command::new("EXPUNGE"));
        self.uid_store(&others, Store::Add, &["\\Deleted"])?;
        expunged.map(drop)
    }

    /// Runs what `command` writes for each part of `uids` one command names, in turn.
    fn run_on(&mut self, uids: &UidSet, command: impl Fn(&str) -> Command<'static>) -> Result<(), Error> {
        uids.per_command().try_for_each(|set| self.run(&command(&set.to_string())).map(drop))
    }
}

/// What COPYUID says of a move.
fn moved(code: &Code) -> Option<Moved> {
    let Code::CopyUid { validity, from, to } = code else { return None };
    Some(Moved { validity: *validity, uids: from.uids().zip(to.uids()).collect() })
}

#[cfg(test)]
mod tests;
