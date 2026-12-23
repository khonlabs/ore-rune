//! What messages on their way out ask of their accounts' servers, between the outbox
//! ([`ore_core::outbox`]), as the store keeps it, and each account's [`Transport`]: what a message's
//! phase has its server asked for ([`Errand::of`]), the asking, on the account's worker
//! ([`Errand::run`]), and what came of it ([`Report`]), which the store keeps, saying what is left to do
//! ([`Report::keep`]).

use ore_core::outbox::Look;
use ore_core::{
    AccountId, Left, MailStore, MailboxRole, OutboxId, OutgoingMessage, Phase, Queued, Receipt, RemoteMailboxId,
    RemoteRef, SentCopy, ServerError, Stamp, StoreError, Timestamp, display_subject,
};
use ore_mime::builder::{self, Built, Purpose};

use crate::{Prepared, SendError, Settled, Transport, Unfinished};

/// What the server of `account` is asked for message `id`, in the outbox or gone from it.
#[derive(Clone, Debug)]
pub struct Errand {
    pub id: OutboxId,
    pub account: AccountId,
    ask: Ask,
}

#[derive(Clone, Debug)]
enum Ask {
    /// To have it ready as a draft, once what an earlier try left of it is taken away.
    Prepare { written: Written, left: Left },
    /// To take it, whole, and deliver it.
    Send(Written),
    /// To send the draft it is there.
    SendDraft { draft: RemoteRef, message_id: String },
    /// What became of the draft it was asked to send.
    Settle { draft: RemoteRef, message_id: String },
    /// To keep the copy of it, which went, in this mailbox, the account's Sent.
    File { written: Written, sent: RemoteMailboxId },
    /// To let go of what it left there.
    Clear { left: Left, message_id: String },
}

/// A message as the person wrote it, and what it goes with: built from them, it is the same bytes
/// each time, so the copy filed is the message that went.
#[derive(Clone, Debug)]
struct Written {
    message: Box<OutgoingMessage>,
    stamp: Stamp,
}

impl Written {
    fn new(message: OutgoingMessage, stamp: Stamp) -> Self {
        Self { message: Box::new(message), stamp }
    }

    fn built(&self) -> Built {
        builder::build(&self.message, Purpose::Transmission, self.stamp)
    }
}

/// What came of an errand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub id: OutboxId,
    pub account: AccountId,
    came: Came,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Came {
    /// The server has it ready, as the draft by this name.
    Ready(RemoteRef),
    /// It went.
    Went(Receipt),
    /// It didn't go, or may not have, in this try.
    Failed(Unfinished),
    /// The server was asked what became of it, and doesn't say it went; or why it couldn't be.
    Sought(Result<Look, ServerError>),
    /// Its copy is in Sent on the server, or why it isn't.
    Filed(Result<(), ServerError>),
    /// The server has nothing left of it, or why it may.
    Cleared(Result<(), ServerError>),
}

/// What is left to do once the store has kept a [`Report`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Upshot {
    /// Nothing.
    Settled,
    /// The message is to go now: its server is asked to send it as soon as the disk has it so.
    Goes,
    /// The message hasn't gone, or isn't known to have: its phase says what is next, or that it waits
    /// for the person.
    Waits,
    /// The message by this subject went, and no copy of it was kept: its account has no Sent.
    Uncopied(String),
    /// The copy of the message by this subject, which went, is given up: its server won't keep it, for
    /// this reason.
    Unfiled(String, ServerError),
}

impl Errand {
    /// What message `id`'s server is to be asked, by where it stands in `store`: none when that is
    /// nothing. When it can't be asked, as the message can't go as it now reads, what comes of that.
    pub fn of(store: &MailStore, id: OutboxId) -> Option<Result<Self, Report>> {
        if let Some(queued) = store.queued(id) {
            return Self::of_queued(store, queued);
        }
        if let Some(copy) = store.sent_copy(id) {
            return Self::of_copy(store, copy);
        }
        let leftover = store.leftover(id)?;
        let ask = Ask::Clear { left: leftover.left.clone(), message_id: leftover.message_id.clone() };
        Some(Ok(Self { id, account: leftover.account, ask }))
    }

    fn of_queued(store: &MailStore, queued: &Queued) -> Option<Result<Self, Report>> {
        // Never missing: an account removed takes its outbox with it.
        let account = store.account(queued.account())?;
        let message_id = queued.message_id(account);
        // The store took it only as it can go: a Settings change since could still leave it short.
        let written = || {
            let written = queued.draft.outgoing(account).map(|message| Written::new(message, queued.stamp));
            written.map_err(|err| format!("It can’t go as it is: {}.", StoreError::Unsendable(err)))
        };
        let ask = match &queued.phase {
            // What an earlier try may have come to is looked for before another is made, whatever that try was
            // said to come to: a look more keeps the message from going twice.
            Phase::Preparing { tries, left, .. } => {
                let left = if *tries > 1 { left.clone().unheard() } else { left.clone() };
                written().map(|written| Ask::Prepare { written, left })
            }
            Phase::Sending { draft: None, .. } => written().map(Ask::Send),
            Phase::Sending { draft: Some(draft), .. } => Ok(Ask::SendDraft { draft: draft.clone(), message_id }),
            Phase::Settling { draft, .. } => Ok(Ask::Settle { draft: draft.clone(), message_id }),
            Phase::Held { .. } | Phase::Scheduled { .. } | Phase::Retrying { .. } | Phase::Unsent { .. } => {
                return None;
            }
        };
        let (id, account) = (queued.id, account.id);
        Some(ask.map(|ask| Self { id, account, ask }).map_err(|why| {
            let came = Came::Failed(SendError::TurnedBack(ServerError::Refused(why)).into());
            Report { id, account, came }
        }))
    }

    fn of_copy(store: &MailStore, copy: &SentCopy) -> Option<Result<Self, Report>> {
        // Never missing: an account removed takes its copies with it.
        let account = store.account(copy.account())?;
        let sent = store.mailbox_with_role(account.id, MailboxRole::Sent).and_then(|sent| sent.remote.clone());
        // It went: whatever changed in Settings since, this is the message that did.
        let written = Written::new(copy.draft.filed(account), copy.stamp);
        let (id, account) = (copy.id, account.id);
        Some(match sent {
            Some(sent) => Ok(Self { id, account, ask: Ask::File { written, sent } }),
            None => {
                let why = ServerError::Refused("The server no longer lists a Sent mailbox.".to_owned());
                Err(Report { id, account, came: Came::Filed(Err(why)) })
            }
        })
    }

    /// Asks the server through `transport`, its account's.
    pub fn run(&self, transport: &mut dyn Transport) -> Report {
        self.report(match &self.ask {
            Ask::Prepare { written, left } => match transport.prepare(&written.built(), left) {
                Ok(Prepared::Draft(draft)) => Came::Ready(draft),
                Ok(Prepared::Went(receipt)) => Came::Went(receipt),
                Err(unfinished) => Came::Failed(unfinished),
            },
            Ask::Send(written) => {
                let built = written.built();
                match transport.send(&built) {
                    Ok(kept_as) => Came::Went(Receipt { message_id: built.message_id, kept_as }),
                    Err(error) => Came::Failed(error.into()),
                }
            }
            Ask::SendDraft { draft, message_id } => match transport.send_draft(draft) {
                Ok(()) => Came::Went(Receipt { message_id: message_id.clone(), kept_as: Some(draft.clone()) }),
                Err(unfinished) => Came::Failed(unfinished),
            },
            Ask::Settle { draft, message_id } => match transport.settle(draft, message_id) {
                Ok(Settled::Went(receipt)) => Came::Went(receipt),
                Ok(Settled::Draft) => Came::Sought(Ok(Look::Draft)),
                Ok(Settled::Going) => Came::Sought(Ok(Look::Going)),
                Ok(Settled::Nothing) => Came::Sought(Ok(Look::Nothing)),
                Err(error) => Came::Sought(Err(error)),
            },
            Ask::File { written, sent } => Came::Filed(transport.file_sent(&written.built(), sent)),
            Ask::Clear { left, message_id } => Came::Cleared(transport.clear(left, message_id)),
        })
    }

    /// What comes of it when `why` kept its server from being asked.
    pub fn failed(&self, why: ServerError) -> Report {
        self.report(match &self.ask {
            Ask::Prepare { .. } | Ask::Send(_) | Ask::SendDraft { .. } => {
                Came::Failed(SendError::TurnedBack(why).into())
            }
            Ask::Settle { .. } => Came::Sought(Err(why)),
            Ask::File { .. } => Came::Filed(Err(why)),
            Ask::Clear { .. } => Came::Cleared(Err(why)),
        })
    }

    /// What comes of it when it stopped partway for a problem of Ore's: a message being sent may have
    /// gone, and one being put together be there.
    pub fn lost(&self) -> Report {
        let why = "Ore ran into a problem on the way.".to_owned();
        match &self.ask {
            Ask::Prepare { left, .. } => {
                let why = SendError::TurnedBack(ServerError::Refused(why));
                self.report(Came::Failed(Unfinished { why, left: Some(left.clone().unheard()) }))
            }
            Ask::Send(_) | Ask::SendDraft { .. } => self.report(Came::Failed(SendError::Uncertain(why).into())),
            Ask::Settle { .. } | Ask::File { .. } | Ask::Clear { .. } => self.failed(ServerError::Refused(why)),
        }
    }

    fn report(&self, came: Came) -> Report {
        Report { id: self.id, account: self.account, came }
    }
}

impl Report {
    /// Whether its account's server is to be asked what changed: it took the message or its copy, or
    /// wants the person to sign in again.
    pub fn is_news(&self) -> bool {
        match &self.came {
            Came::Went(_) | Came::Filed(Ok(())) => true,
            Came::Failed(unfinished) => unfinished.why.wants_sign_in(),
            Came::Sought(Err(error)) | Came::Filed(Err(error)) | Came::Cleared(Err(error)) => error.wants_sign_in(),
            Came::Ready(_) | Came::Sought(Ok(_)) | Came::Cleared(Ok(())) => false,
        }
    }

    /// Keeps it in `store`, as it came at `at`: what is left to do.
    pub fn keep(self, store: &mut MailStore, at: Timestamp) -> Upshot {
        let id = self.id;
        let waits = |changed: bool| if changed { Upshot::Waits } else { Upshot::Settled };
        match self.came {
            Came::Ready(draft) => {
                if store.prepared(id, draft, at) {
                    Upshot::Goes
                } else {
                    Upshot::Settled
                }
            }
            Came::Went(receipt) => {
                let subject = store.queued(id).map(|queued| display_subject(&queued.draft.subject).to_owned());
                let filed = store.delivered(id, &receipt, at);
                subject.filter(|_| filed.is_none()).map_or(Upshot::Settled, Upshot::Uncopied)
            }
            Came::Failed(unfinished) => waits(store.not_delivered(id, unfinished, at)),
            Came::Sought(sought) => {
                let look = sought.unwrap_or_else(|error| {
                    // One that can be asked, and says nothing of this message, leaves it untold.
                    if error.stops_all() { Look::Unanswered } else { Look::Nothing }
                });
                waits(store.not_settled(id, look, at))
            }
            Came::Filed(Ok(())) => {
                store.copy_filed(id);
                Upshot::Settled
            }
            Came::Filed(Err(error)) => match store.copy_not_filed(id, &error, at) {
                Some(copy) => Upshot::Unfiled(display_subject(&copy.draft.subject).to_owned(), error),
                None => Upshot::Settled,
            },
            Came::Cleared(Ok(())) => {
                store.cleared(id);
                Upshot::Settled
            }
            Came::Cleared(Err(error)) => {
                store.not_cleared(id, &error, at);
                Upshot::Settled
            }
        }
    }
}

#[cfg(test)]
mod tests;
