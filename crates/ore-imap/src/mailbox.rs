//! The account's mailboxes: listing them, and choosing the one the message commands act in.

use std::io::{Read, Write};

use crate::command::Command;
use crate::response::{Code, Data, ListItem};
use crate::{Client, Error};

/// What choosing a mailbox told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    /// How many messages it holds.
    pub exists: u32,
    /// The number its UIDs are good for: when it changes, every UID Ore holds of it is void.
    pub uid_validity: u32,
    /// The UID its next message will be given, at least; none when the server didn't say.
    pub uid_next: Option<u32>,
    /// The mod-sequence of its latest change (CONDSTORE): none on a server or a mailbox that
    /// doesn't keep them.
    pub highest_modseq: Option<u64>,
    /// Whether it can't be changed through this connection.
    pub read_only: bool,
}

impl<S: Read + Write> Client<S> {
    /// Every mailbox of the account, with the special uses it has (`\Sent`, `\Trash`) where the
    /// server says.
    pub fn list(&mut self) -> Result<Vec<ListItem>, Error> {
        self.list_matching(b"*")
    }

    /// The mailboxes whose names `pattern` matches, as LIST matches them (`*` any part of a name,
    /// `%` any part of one level), with the special uses they have: `INBOX` alone names the Inbox,
    /// as the server spells it.
    pub fn list_matching(&mut self, pattern: &[u8]) -> Result<Vec<ListItem>, Error> {
        self.capabilities()?;
        let mut command = Command::new("LIST").string(b"").string(pattern);
        if self.offers("LIST-EXTENDED") && self.offers("SPECIAL-USE") {
            command = command.arg("RETURN (SPECIAL-USE)");
        }
        let answer = self.run(&command)?;
        Ok(answer
            .data
            .into_iter()
            .filter_map(|item| match item {
                Data::List(mailbox) => Some(mailbox),
                _ => None,
            })
            .collect())
    }

    /// Chooses `mailbox`, named as the server lists it, for the message commands that follow,
    /// asking for its mod-sequences where the server keeps them. A mailbox that can't be chosen
    /// leaves none chosen.
    pub fn select(&mut self, mailbox: &[u8]) -> Result<Selected, Error> {
        self.choose("SELECT", mailbox)
    }

    /// Chooses `mailbox` as [`select`](Self::select) does, to look at alone (EXAMINE): nothing
    /// done through this connection changes it, nor marks its mail seen.
    pub fn examine(&mut self, mailbox: &[u8]) -> Result<Selected, Error> {
        self.choose("EXAMINE", mailbox)
    }

    /// Chooses `mailbox` with `verb`, SELECT or EXAMINE.
    fn choose(&mut self, verb: &str, mailbox: &[u8]) -> Result<Selected, Error> {
        self.capabilities()?;
        let condstore = self.offers("CONDSTORE");
        let mut command = Command::new(verb).string(mailbox);
        if condstore {
            command = command.arg("(CONDSTORE)");
        }
        let answer = self.run(&command)?;
        let exists = answer.data.iter().rev().find_map(|item| match item {
            Data::Exists(count) => Some(*count),
            _ => None,
        });
        let codes = answer.data.iter().filter_map(|item| match item {
            Data::State(state) => state.code.as_ref(),
            _ => None,
        });
        let (mut uid_validity, mut uid_next, mut highest_modseq) = (None, None, None);
        for code in codes.chain(answer.done.code.as_ref()) {
            match *code {
                Code::UidValidity(validity) => uid_validity = Some(validity),
                // UIDs start at 1: a UIDNEXT of 0 says nothing.
                Code::UidNext(next) => uid_next = Some(next).filter(|&next| next > 0),
                Code::HighestModSeq(modseq) if condstore => highest_modseq = Some(modseq),
                Code::NoModSeq => highest_modseq = None,
                _ => {}
            }
        }
        let uid_validity = uid_validity
            .ok_or_else(|| Error::Garbled("The server didn’t say what the mailbox’s UIDs are good for.".to_owned()))?;
        let read_only = matches!(answer.done.code, Some(Code::ReadOnly));
        Ok(Selected { exists: exists.unwrap_or(0), uid_validity, uid_next, highest_modseq, read_only })
    }
}

#[cfg(test)]
mod tests;
