//! A session's connection to its IMAP server: made when first needed, made again when the server
//! dropped it, and the mailbox chosen on it remembered, so one chosen already isn't chosen again
//! for what doesn't need it read afresh. What the server answers is put in the store's terms
//! ([`ServerError`]).

use ore_core::{RemoteMailboxId, ServerError};
use ore_imap::{Client, Code, Error, Private, Selected, Wait};

use super::folders;

/// How a session reaches its server: what makes a connection, private and signed in.
pub trait Dial: Send {
    type Connection: Private + Wait + Send;

    /// A connection to the server, private and signed in.
    fn dial(&mut self) -> Result<Client<Self::Connection>, ServerError>;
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
}

impl<D: Dial> Link<D> {
    pub fn new(dial: D) -> Self {
        Self { dial, client: None, selected: None }
    }

    /// Does `call` on the connection. A server drops a connection that sits idle: when the one
    /// kept from before broke, the call is made again, once, on a new one, told so (`again`).
    /// What a call does is the same done twice, or checked when it is done again.
    pub fn call<T>(
        &mut self,
        mut call: impl FnMut(&mut Self, bool) -> Result<T, ServerError>,
    ) -> Result<T, ServerError> {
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
            None => self.client.insert(self.dial.dial()?),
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
                let listed = folders::mailboxes(self.run(|client| client.list())?)?;
                let has_it = listed.iter().any(|listed| listed.id == *mailbox);
                if has_it { Err(ServerError::Refused(why)) } else { Ok(None) }
            }
            selected => selected.map(Some),
        }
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
            self.client = None;
            self.selected = None;
        }
        failure(error)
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
            _ => ServerError::Refused(said),
        },
        Error::Unsupported(_) | Error::TooLarge | Error::MessageTooLarge { .. } => ServerError::Refused(said),
        Error::Garbled(_) => ServerError::Garbled(said),
    }
}

#[cfg(test)]
mod tests;
