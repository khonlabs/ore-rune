//! The messages of the chosen mailbox, named by UID: finding them, reading them, flagging, moving
//! and deleting them. A set of UIDs too long for a line a server reads goes in as many commands as
//! it takes ([`UidSet::per_command`]), and what a server leaves that takes only so many messages at
//! a time is asked of it again (MESSAGELIMIT, RFC 9738): it says OK to the part it did, Yahoo's
//! among them, whether or not a client reads how far that went.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io::{Read, Write};

use crate::client::Answer;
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
    /// The UIDs of the messages `criteria` matches: Ore's own words (`UNSEEN UNDELETED`), never a
    /// person's, which go as strings.
    pub fn uid_search(&mut self, criteria: &str) -> Result<Searched, Error> {
        self.uid_search_in(&UidSet::everything(), criteria)
    }

    /// The UIDs of the messages among `uids` that `criteria`, Ore's own words, matches.
    pub fn uid_search_in(&mut self, uids: &UidSet, criteria: &str) -> Result<Searched, Error> {
        self.find(uids, || Command::new("UID SEARCH"), |command| command.arg(criteria))
    }

    /// The UIDs of the messages among `uids` that the keys `written` onto `search` match.
    pub(crate) fn find<'a>(
        &mut self,
        uids: &UidSet,
        search: impl Fn() -> Command<'a>,
        written: impl Fn(Command<'a>) -> Command<'a>,
    ) -> Result<Searched, Error> {
        let mut searched = Searched::default();
        let command = |set: &UidSet| match set == &UidSet::everything() {
            true => written(search()),
            false => written(search().arg("UID").arg(&set.to_string())),
        };
        self.run_on(uids, command, |set, answer| {
            for item in answer.data {
                if let Data::Search { numbers, modseq } = item {
                    searched.uids.extend(numbers.into_iter().filter(|&uid| set.contains(uid)));
                    searched.highest_modseq = searched.highest_modseq.max(modseq);
                }
            }
            Ok(())
        })?;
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
        let command = |set: &UidSet| {
            let command = Command::new("UID FETCH").arg(&set.to_string()).arg(items);
            match changed_since {
                Some(modseq) => command.arg(&format!("(CHANGEDSINCE {modseq})")),
                None => command,
            }
        };
        self.run_on(uids, command, |set, answer| {
            for item in answer.data {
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
            Ok(())
        })?;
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
        let command = |set: &UidSet| Command::new("UID STORE").arg(&set.to_string()).arg(change).arg(&flags);
        self.run_on(uids, command, |_, _| Ok(()))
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
        let command = |set: &UidSet| Command::new("UID STORE").arg(&set.to_string()).arg(change).labels(labels);
        self.run_on(uids, command, |_, _| Ok(()))
    }

    /// Moves each message `uids` names to `mailbox`, named as the server lists it, on a server that
    /// moves (MOVE). Each time the server says where some of them went, in order: none when it doesn't
    /// say.
    pub fn uid_move(&mut self, uids: &UidSet, mailbox: &[u8]) -> Result<Vec<Moved>, Error> {
        let mut went = Vec::new();
        self.file_in("UID MOVE", uids, mailbox, &mut went)?;
        Ok(went)
    }

    /// Copies each message `uids` names to `mailbox`, named as the server lists it. Where the copies are is
    /// put in `copies`, as [`uid_move`](Self::uid_move) says where messages went: those of some of them too,
    /// when the rest is refused.
    pub fn uid_copy(&mut self, uids: &UidSet, mailbox: &[u8], copies: &mut Vec<Moved>) -> Result<(), Error> {
        self.file_in("UID COPY", uids, mailbox, copies)
    }

    fn file_in(
        &mut self,
        verb: &'static str,
        uids: &UidSet,
        mailbox: &[u8],
        went: &mut Vec<Moved>,
    ) -> Result<(), Error> {
        let command = |set: &UidSet| Command::new(verb).arg(&set.to_string()).string(mailbox);
        self.run_on(uids, command, |_, answer| {
            went.extend(answer.codes().filter_map(moved));
            Ok(())
        })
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
        self.run_on(uids, |set| Command::new("UID EXPUNGE").arg(&set.to_string()), |_, _| Ok(()))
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

    /// Runs what `command` writes for each part of `uids` one command names, in turn, and again for
    /// what of it a server left that takes only so many messages at a time: `take` is given each
    /// answer with the UIDs it is of. One that won't say how far it went, or went nowhere, refuses,
    /// and so does one that says on the way that it hit a limit, OK or not: Yahoo answers with part
    /// of what was asked and `* NO [LIMIT] Rate limit hit.`.
    fn run_on<'a>(
        &mut self,
        uids: &UidSet,
        command: impl Fn(&UidSet) -> Command<'a>,
        mut take: impl FnMut(&UidSet, Answer) -> Result<(), Error>,
    ) -> Result<(), Error> {
        for mut left in uids.per_command() {
            while !left.is_empty() {
                let answer = self.run(&command(&left))?;
                if let Some(warned) = answer.warned(&Code::Limit) {
                    return Err(Error::Refused(warned.clone()));
                }
                let limited = answer.codes().find_map(|code| match code {
                    Code::MessageLimit(down_to) => Some(*down_to),
                    _ => None,
                });
                let (rest, done) = match limited {
                    None => (UidSet::default(), left),
                    Some(Some(uid)) => left.split_at(uid),
                    Some(None) => (left, UidSet::default()),
                };
                if done.is_empty() {
                    return Err(Error::Refused(answer.done));
                }
                take(&done, answer)?;
                left = rest;
            }
        }
        Ok(())
    }
}

/// What COPYUID says of a move, or a copy.
fn moved(code: &Code) -> Option<Moved> {
    let Code::CopyUid { validity, from, to } = code else { return None };
    Some(Moved { validity: *validity, uids: from.uids().zip(to.uids()).collect() })
}

#[cfg(test)]
mod tests;
