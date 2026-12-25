//! The account's mailboxes: listing them, choosing the one the message commands act in, and asking
//! how the others stand.

use std::io::{Read, Write};

use crate::command::Command;
use crate::response::{Code, Data, ListItem, Status};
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
    /// The flags it keeps for good (PERMANENTFLAGS): none when the server didn't say, which
    /// leaves it to keep any.
    pub kept_flags: Option<Vec<String>>,
}

impl Selected {
    /// Whether the mailbox keeps `flag` on a message for good. A system flag (`\Seen`) it names, or
    /// it doesn't; one that takes new keywords (`\*`) keeps any keyword. One that names `\*` alone
    /// speaks of keywords, and leaves the system flags unsaid.
    pub fn keeps(&self, flag: &str) -> bool {
        let Some(kept) = &self.kept_flags else { return true };
        let takes_any = kept.iter().any(|kept| kept == "\\*");
        let is_named = kept.iter().any(|kept| kept.eq_ignore_ascii_case(flag));
        is_named || takes_any && (!flag.starts_with('\\') || kept.len() == 1)
    }
}

impl<S: Read + Write> Client<S> {
    /// Every mailbox of the account, with the special uses it has (`\Sent`, `\Trash`) where the
    /// server says.
    pub fn list(&mut self) -> Result<Vec<ListItem>, Error> {
        self.capabilities()?;
        let mut command = Command::new("LIST").string(b"").string(b"*");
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

    /// What the names of the account's own mailboxes start with: `INBOX.` on a server that keeps
    /// them all under the Inbox, nothing on most, and on one that doesn't say (NAMESPACE, RFC 2342).
    pub fn prefix(&mut self) -> Result<Vec<u8>, Error> {
        self.capabilities()?;
        if !self.offers("NAMESPACE") {
            return Ok(Vec::new());
        }
        let answer = match self.run(&Command::new("NAMESPACE")) {
            Err(Error::Refused(_) | Error::Rejected(_)) => return Ok(Vec::new()),
            answer => answer?,
        };
        let personal = answer.data.into_iter().find_map(|item| match item {
            Data::Namespace(prefix) => prefix,
            _ => None,
        });
        Ok(personal.unwrap_or_default())
    }

    /// Makes `mailbox`, named as the server is to list it, and has the account's other mail programs
    /// show it (SUBSCRIBE), where the server will.
    pub fn create(&mut self, mailbox: &[u8]) -> Result<(), Error> {
        self.run(&Command::new("CREATE").string(mailbox))?;
        match self.run(&Command::new("SUBSCRIBE").string(mailbox)) {
            Ok(_) | Err(Error::Refused(_) | Error::Rejected(_)) => Ok(()),
            Err(error) => Err(error),
        }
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
        let (mut uid_validity, mut uid_next, mut highest_modseq, mut kept_flags) = (None, None, None, None);
        for code in answer.codes() {
            match code {
                Code::UidValidity(validity) => uid_validity = Some(*validity),
                // UIDs start at 1: a UIDNEXT of 0 says nothing.
                Code::UidNext(next) => uid_next = Some(*next).filter(|&next| next > 0),
                Code::HighestModSeq(modseq) if condstore => highest_modseq = Some(*modseq).filter(|&modseq| modseq > 0),
                Code::NoModSeq => highest_modseq = None,
                Code::PermanentFlags(kept) => kept_flags = Some(kept.clone()),
                _ => {}
            }
        }
        let uid_validity = uid_validity
            .ok_or_else(|| Error::Garbled("The server didn’t say what the mailbox’s UIDs are good for.".to_owned()))?;
        Ok(Selected { exists: exists.unwrap_or(0), uid_validity, uid_next, highest_modseq, kept_flags })
    }

    /// How `mailbox`, named as the server lists it, stands, without choosing it. Not for the mailbox
    /// chosen, whose own news a server needn't say here.
    pub fn status(&mut self, mailbox: &[u8]) -> Result<Status, Error> {
        self.capabilities()?;
        let answer = self.run(&Command::new("STATUS").string(mailbox).arg(self.standing()))?;
        let said = Statuses::of(answer.data).of.pop();
        said.ok_or_else(|| Error::Garbled("The server didn’t say how the mailbox stands.".to_owned()))
    }

    /// How each of `mailboxes`, named as the server lists them, stands: asked in one command, of
    /// every mailbox there is, where the server answers so (LIST-STATUS, RFC 5819), else of each in
    /// turn. One the server won't say of is left out.
    pub fn statuses(&mut self, mailboxes: &[&[u8]]) -> Result<Statuses, Error> {
        self.capabilities()?;
        let items = self.standing();
        if self.offers("LIST-STATUS") {
            let list = Command::new("LIST").string(b"").string(b"*").arg(&format!("RETURN (STATUS {items})"));
            match self.run(&list) {
                Ok(answer) => return Ok(Statuses::of(answer.data)),
                Err(Error::Refused(_) | Error::Rejected(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let mut statuses = Statuses::default();
        for mailbox in mailboxes {
            let said = match self.run(&Command::new("STATUS").string(mailbox).arg(items)) {
                Ok(answer) => Statuses::of(answer.data),
                Err(Error::Refused(_) | Error::Rejected(_)) => continue,
                Err(error) => return Err(error),
            };
            // By the name it was asked by: a server may answer in a spelling of its own, as `INBOX`
            // for the `Inbox` it lists.
            let stands = said.of.into_iter().last().map(|status| Status { name: mailbox.to_vec(), ..status });
            statuses.of.extend(stands);
            statuses.meanwhile.extend(said.meanwhile);
        }
        Ok(statuses)
    }

    /// What a mailbox is asked of how it stands: with its latest change where the server keeps
    /// mod-sequences.
    fn standing(&self) -> &'static str {
        if self.offers("CONDSTORE") {
            "(MESSAGES UNSEEN UIDNEXT UIDVALIDITY HIGHESTMODSEQ)"
        } else {
            "(MESSAGES UNSEEN UIDNEXT UIDVALIDITY)"
        }
    }
}

/// How mailboxes stand, as the server was asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statuses {
    pub of: Vec<Status>,
    /// What the server said meanwhile of the mailbox chosen, which it says once.
    pub meanwhile: Vec<Data>,
}

impl Statuses {
    fn of(data: Vec<Data>) -> Self {
        let mut statuses = Self::default();
        for item in data {
            match item {
                Data::Status(status) => statuses.of.push(status),
                item => statuses.meanwhile.push(item),
            }
        }
        statuses
    }
}

#[cfg(test)]
mod tests;
