//! A session's connection to its IMAP server: made when first needed, made again when the server
//! dropped it, and the mailbox chosen on it remembered, so one chosen already isn't chosen again
//! for what doesn't need it read afresh. What the server answers is put in the store's terms
//! ([`ServerError`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ore_core::{RemoteMailbox, RemoteMailboxId, ServerError};
use ore_imap::{Client, Code, Error, Private, Selected};

use super::folders::{self, Naming};

/// How a session reaches its server: what makes a connection, private and signed in.
pub trait Dial: Send {
    type Connection: Private + Send;

    /// A connection to the server, private and signed in.
    fn dial(&mut self) -> Result<Client<Self::Connection>, ServerError>;

    /// The way its connections go, which may close and open again under them.
    fn way(&self) -> &Way;
}

/// The way to the mail servers from this computer, shared by all that reach them. It closes and
/// opens again as the computer sleeps and wakes, or its network changes. A connection made before
/// that may be dead with nothing to say so, and whatever is asked on it waits in vain until its
/// time is up: so one kept from before isn't used again.
#[derive(Clone, Debug, Default)]
pub struct Way(Arc<AtomicU64>);

impl Way {
    /// The way may have closed and opened again: connections kept from before now are let go
    /// before they are next used. Those in use go on.
    pub fn reopened(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    /// How many times it has opened.
    fn opening(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Whether a mailbox is chosen afresh, for what it holds now (SELECT tells), or kept chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choose {
    Afresh,
    AsItWas,
}

/// A connection, when there is one, and the mailbox chosen on it.
pub(super) struct Link<D: Dial> {
    dial: D,
    client: Option<Client<D::Connection>>,
    selected: Option<(RemoteMailboxId, Selected)>,
    /// The opening of the way the connection was made in.
    opening: u64,
}

impl<D: Dial> Link<D> {
    pub fn new(dial: D) -> Self {
        Self { dial, client: None, selected: None, opening: 0 }
    }

    /// Does `call` on the connection, a new one where the way has opened again since the one kept
    /// was made. A server drops a connection that sits idle: when the one kept from before broke,
    /// the call is made again, once, on a new one, told so (`again`). What a call does is the same
    /// done twice, or checked when it is done again.
    pub fn call<T>(
        &mut self,
        mut call: impl FnMut(&mut Self, bool) -> Result<T, ServerError>,
    ) -> Result<T, ServerError> {
        if self.opening != self.dial.way().opening() {
            self.let_go();
        }
        let kept = self.client.is_some();
        match call(self, false) {
            Err(ServerError::Unavailable(_)) if kept && self.client.is_none() => call(self, true),
            done => done,
        }
    }

    /// Does `command` on the connection, made first if there is none.
    pub fn run<T>(
        &mut self,
        command: impl FnOnce(&mut Client<D::Connection>) -> Result<T, Error>,
    ) -> Result<T, ServerError> {
        let client = match &mut self.client {
            Some(client) => client,
            None => {
                self.opening = self.dial.way().opening();
                self.client.insert(self.dial.dial()?)
            }
        };
        command(client).map_err(|error| self.failed(error))
    }

    /// Chooses `mailbox` for the commands that follow, with what choosing it told.
    pub fn select(&mut self, mailbox: &RemoteMailboxId, choose: Choose) -> Result<Selected, ServerError> {
        if choose == Choose::AsItWas
            && let Some((chosen, selected)) = &self.selected
            && chosen == mailbox
        {
            return Ok(selected.clone());
        }
        // A mailbox that can't be chosen leaves none chosen.
        self.selected = None;
        let selected = self.run(|client| client.select(mailbox.as_str().as_bytes()))?;
        self.selected = Some((mailbox.clone(), selected.clone()));
        Ok(selected)
    }

    /// Chooses `mailbox`, which messages are named in, as [`select`](Self::select) does: none when
    /// it is gone, so that it holds none of them. A server may refuse a mailbox it still has, busy
    /// or broken for a while: only one it no longer lists is gone. The rest stay refused, since
    /// what they hold can't be told.
    pub fn open(&mut self, mailbox: &RemoteMailboxId, choose: Choose) -> Result<Option<Selected>, ServerError> {
        match self.select(mailbox, choose) {
            Err(ServerError::Refused(why)) => {
                let has_it = self.mailboxes()?.iter().any(|listed| listed.id == *mailbox);
                if has_it { Err(ServerError::Refused(why)) } else { Ok(None) }
            }
            selected => selected.map(Some),
        }
    }

    /// The account's mailboxes, as the server lists them now.
    pub fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        let (listed, naming) = self.run(|client| Ok((client.list()?, Naming::of(client))))?;
        folders::mailboxes(listed, naming)
    }

    /// Those an account is to have beside `listed`, its mailboxes on the server, that are yet to be
    /// made there ([`filing_in`](Self::filing_in)).
    pub fn missing(&mut self, listed: &[RemoteMailbox]) -> Result<Vec<RemoteMailbox>, ServerError> {
        let (prefix, naming) = self.run(|client| Ok((client.prefix()?, Naming::of(client))))?;
        Ok(folders::missing(listed, naming, &String::from_utf8_lossy(&prefix)))
    }

    /// Does `file`, which puts mail in `mailbox`. Refused by a server that has yet to have that
    /// mailbox, it is done again once the mailbox is made: one the account is
    /// [`missing`](Self::missing), not one of the person's own, which someone deleted.
    pub fn filing_in<T>(
        &mut self,
        mailbox: &RemoteMailboxId,
        mut file: impl FnMut(&mut Self) -> Result<T, ServerError>,
    ) -> Result<T, ServerError> {
        let refusal = match file(self) {
            Err(ServerError::Refused(why)) => ServerError::Refused(why),
            done => return done,
        };
        let listed = self.mailboxes()?;
        if !self.missing(&listed)?.iter().any(|missing| missing.id == *mailbox) {
            return Err(refusal);
        }
        self.run(|client| client.create(mailbox.as_str().as_bytes()))?;
        file(self)
    }

    /// Whether the server offers `capability`.
    pub fn offers(&mut self, capability: &str) -> Result<bool, ServerError> {
        self.run(|client| {
            client.capabilities()?;
            Ok(client.offers(capability))
        })
    }

    /// What `error` comes to. A connection that broke, or that said what Ore can't follow, is
    /// let go: where its next answer starts can't be told.
    fn failed(&mut self, error: Error) -> ServerError {
        if matches!(error, Error::Closed(_) | Error::Garbled(_) | Error::TooLarge) {
            self.let_go();
        }
        failure(error)
    }

    /// Lets the connection go, without a word to the server.
    fn let_go(&mut self) {
        self.client = None;
        self.selected = None;
    }
}

/// What an IMAP command's failure comes to in the store's terms.
pub(super) fn failure(error: Error) -> ServerError {
    let said = error.to_string();
    match error {
        Error::Closed(_) => ServerError::Unavailable(said),
        Error::Refused(state) | Error::Rejected(state) => match state.code {
            Some(Code::SignInRefused) => ServerError::SignInRefused(said),
            Some(Code::Unavailable) => ServerError::Unavailable(said),
            Some(Code::Limit) => ServerError::RateLimited(said),
            _ => ServerError::Refused(said),
        },
        Error::Unsupported(_) => ServerError::Refused(said),
        Error::Garbled(_) | Error::TooLarge => ServerError::Garbled(said),
    }
}

#[cfg(test)]
mod tests;
