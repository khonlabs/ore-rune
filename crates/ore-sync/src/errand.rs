//! What messages on their way out ask of their accounts' servers, between the outbox
//! ([`ore_core::outbox`]), as the store keeps it, and each account's [`Transport`]: what a message's
//! phase has its server asked for ([`Errand::of`]), the asking, on the account's worker
//! ([`Errand::run`]), and what came of it ([`Report`]), which the store keeps, saying what is left to do
//! ([`Report::keep`]).

use ore_core::outbox::{Failure, Look, Unclear};
use ore_core::{
    AccountId, Earlier, Left, Leftover, MailStore, MailboxRole, OutboxId, OutgoingMessage, Phase, Queued, Receipt,
    RemoteMailboxId, RemoteRef, SentCopy, ServerError, Stage, Stamp, StoreError, Timestamp, display_subject,
};
use ore_mime::builder::{self, Built, Purpose};

use crate::{Prepared, ReadyMessage, SendError, Settled, Sought, Transport, Unfinished};

/// What the server of `account` is asked for message `id`, in the outbox or gone from it.
#[derive(Clone, Debug)]
pub struct Errand {
    pub id: OutboxId,
    pub account: AccountId,
    ask: Ask,
}

#[derive(Clone, Debug)]
enum Ask {
    /// To have it ready to be sent by a name, once what an earlier try left of it is dealt with: unless it
    /// went then.
    Prepare { written: Written, left: Left, sought: Sought },
    /// To send what it has ready by this name, which it may have been `asked_before`.
    SendReady { name: RemoteRef, message_id: String, asked_before: bool, written: Written },
    /// To take it, whole, and deliver it: unless it is in Sent already, looked for there as `before` says
    /// where an earlier try may have gone.
    Send { written: Written, before: Option<Sought> },
    /// What became of it, which it was asked to send by this name.
    Settle { name: RemoteRef, sought: Sought },
    /// Whether it is in Sent, which it was handed to be sent.
    Find(Sought),
    /// To keep the copy of it, which went, in this mailbox, the account's Sent.
    File { written: Written, sent: RemoteMailboxId },
    /// To let go of what it left there.
    Clear { left: Left, message_id: String },
}

/// A message as the person wrote it, from the name and with the Reply-To its address has in Settings now,
/// and what it goes with. Built from them, it is the same bytes each time, until the person changes one of
/// those: it is the same message then all the same, by its Message-ID, and a server that has some of what
/// it was is handed all of what it is ([`ReadyMessage::build`]).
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
    /// The server has it ready to be sent, by this name.
    Ready(RemoteRef),
    /// It went.
    Went(Receipt),
    /// It didn't go, or may not have, in this try.
    Failed(Unfinished),
    /// It didn't go in this try, as its server can't say whether it did in an earlier one, for this reason.
    Untold(String),
    /// The server was asked what became of it, and doesn't say it went; or why it couldn't be.
    Sought(Result<Look, ServerError>),
    /// Its copy is in Sent on the server, or why it isn't.
    Filed(Result<(), ServerError>),
    /// The server has nothing left of it, or why it may.
    Cleared(Result<(), ServerError>),
    /// There was nothing to ask by the time the server was to be.
    Unasked,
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
    /// The message hasn't gone, or isn't known to have, as its account's server didn't let Ore in: it goes,
    /// or what became of it is found out, once the person signs in again.
    Barred,
    /// The message by this subject went, and no copy of it was kept: its account has no Sent, and its server
    /// keeps none of what it sends.
    Uncopied(String),
    /// The copy of the message by this subject, which went, is given up: its server won't keep it, for
    /// this reason.
    Unfiled(String, ServerError),
}

impl Errand {
    /// What message `id`'s server is to be asked, by where it stands in `store`, whose answer that awaits:
    /// none when it awaits none. When it can't be asked, as the message can't go as it now reads, or was
    /// found to have gone since, what comes of that.
    pub fn of(store: &MailStore, id: OutboxId) -> Option<Result<Self, Report>> {
        let account = store.awaited_from(id)?;
        let errand = if let Some(queued) = store.queued(id) {
            Self::of_queued(store, queued)
        } else if let Some(copy) = store.sent_copy(id) {
            Self::of_copy(store, copy)
        } else {
            store.leftover(id).and_then(Self::of_leftover).map(Ok)
        };
        Some(errand.unwrap_or(Err(Report { id, account, came: Came::Unasked })))
    }

    fn of_queued(store: &MailStore, queued: &Queued) -> Option<Result<Self, Report>> {
        // Never missing: an account removed takes its outbox with it.
        let account = store.account(queued.account())?;
        let sought = || {
            let sent = store.mailbox_with_role(account.id, MailboxRole::Sent).and_then(|sent| sent.remote.clone());
            Sought { message_id: queued.message_id(account), since: queued.given, sent, goes_in_doubt: false }
        };
        // The store took it only as it can go: a Settings change since could still leave it short.
        let written = || {
            let written = queued.draft.outgoing(account).map(|message| Written::new(message, queued.stamp));
            written.map_err(|err| format!("It can’t go as it is: {}.", StoreError::Unsendable(err)))
        };
        // What an earlier try may have come to is looked for before another is made, whatever that try was
        // said to come to, and whatever is kept of it: a look more keeps the message from going twice.
        let is_first_try = |tries: u32| tries == 1 && !store.is_reopened(queued.id);
        let ask = match &queued.phase {
            Phase::Preparing { tries, earlier, left } => {
                let left = if is_first_try(*tries) { left.clone() } else { left.clone().unheard() };
                let sought = Sought { goes_in_doubt: *earlier == Earlier::Risked, ..sought() };
                written().map(|written| Ask::Prepare { written, left, sought })
            }
            Phase::Sending { name: Some(name), tries, .. } => {
                let (name, message_id) = (name.clone(), queued.message_id(account));
                // The first try got the name just now, and was yet to ask by it.
                let asked_before = *tries > 1;
                written().map(|written| Ask::SendReady { name, message_id, asked_before, written })
            }
            Phase::Sending { name: None, maybe_sent, .. } => {
                // One that was in the outbox as Ore opened may have gone since the disk last had it.
                let before = (*maybe_sent || store.is_reopened(queued.id))
                    .then(|| Sought { goes_in_doubt: *maybe_sent, ..sought() });
                written().map(|written| Ask::Send { written, before })
            }
            Phase::Settling { name: Some(name), .. } => Ok(Ask::Settle { name: name.clone(), sought: sought() }),
            Phase::Settling { name: None, .. } => Ok(Ask::Find(sought())),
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
        // It went: its copy is filed though Settings would no longer let it go.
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

    fn of_leftover(leftover: &Leftover) -> Option<Self> {
        let Leftover { id, account, message_id, left, stage } = leftover.clone();
        // One to be asked for next, the message having left the outbox as its server was asked of that.
        matches!(stage, Stage::Asked { .. }).then_some(Self { id, account, ask: Ask::Clear { left, message_id } })
    }

    /// Asks the server through `transport`, its account's.
    pub fn run(&self, transport: &mut dyn Transport) -> Report {
        self.report(match &self.ask {
            Ask::Prepare { written, left, sought } => match transport.prepare(&written.built(), left, sought) {
                Ok(Prepared::Ready(name)) => Came::Ready(name),
                Ok(Prepared::Went(receipt)) => Came::Went(receipt),
                Ok(Prepared::Untold(why)) => Came::Untold(why),
                Err(unfinished) => Came::Failed(unfinished),
            },
            Ask::SendReady { name, message_id, asked_before, written } => {
                let (asked_before, build) = (*asked_before, &|| written.built());
                match transport.send_ready(&ReadyMessage { name, message_id, asked_before, build }) {
                    Ok(receipt) => Came::Went(receipt),
                    Err(unfinished) => Came::Failed(unfinished),
                }
            }
            Ask::Send { written, before } => match hand_over(transport, written, before.as_ref()) {
                Ok(receipt) => Came::Went(receipt),
                Err(error) => Came::Failed(error.into()),
            },
            Ask::Settle { name, sought } => match transport.settle(name, sought) {
                Ok(Settled::Went(receipt)) => Came::Went(receipt),
                Ok(Settled::Unsent) => Came::Sought(Ok(Look::Unsent)),
                Ok(Settled::Draft) => Came::Sought(Ok(Look::Unclear(Unclear::Draft))),
                Ok(Settled::Going) => Came::Sought(Ok(Look::Unclear(Unclear::Going))),
                Ok(Settled::Nothing) => Came::Sought(Ok(Look::Unclear(Unclear::Nothing))),
                Err(error) => Came::Sought(Err(error)),
            },
            Ask::Find(sought) => match transport.find_sent(sought) {
                Ok(Some(receipt)) => Came::Went(receipt),
                Ok(None) => Came::Sought(Ok(Look::Unclear(Unclear::Nothing))),
                Err(error) => Came::Sought(Err(error)),
            },
            Ask::File { written, sent } => Came::Filed(transport.file_sent(&written.built(), sent)),
            Ask::Clear { left, message_id } => Came::Cleared(transport.clear(left, message_id)),
        })
    }

    /// What comes of it when `why` kept its server from being asked.
    pub fn failed(&self, why: ServerError) -> Report {
        self.report(match &self.ask {
            Ask::Prepare { .. } | Ask::SendReady { .. } | Ask::Send { .. } => {
                Came::Failed(SendError::TurnedBack(why).into())
            }
            Ask::Settle { .. } | Ask::Find(_) => Came::Sought(Err(why)),
            Ask::File { .. } => Came::Filed(Err(why)),
            Ask::Clear { .. } => Came::Cleared(Err(why)),
        })
    }

    /// What comes of it when it stopped partway for a problem of Ore's: a message being sent may have
    /// gone, and one being made ready be there.
    pub fn lost(&self) -> Report {
        let why = "Ore ran into a problem on the way.".to_owned();
        match &self.ask {
            Ask::Prepare { left, .. } => {
                let why = SendError::TurnedBack(ServerError::Refused(why));
                self.report(Came::Failed(Unfinished { why, left: Some(left.clone().unheard()) }))
            }
            Ask::SendReady { .. } | Ask::Send { .. } => self.report(Came::Failed(SendError::Uncertain(why).into())),
            Ask::Settle { .. } | Ask::Find(_) | Ask::File { .. } | Ask::Clear { .. } => {
                self.failed(ServerError::Refused(why))
            }
        }
    }

    fn report(&self, came: Came) -> Report {
        Report { id: self.id, account: self.account, came }
    }
}

/// Has the server take the message `written` whole, unless its Sent has it from a try `before`: what it
/// went as. It isn't handed over while Sent can't be looked in, as it may be there, unless it goes in doubt.
fn hand_over(transport: &mut dyn Transport, written: &Written, before: Option<&Sought>) -> Result<Receipt, SendError> {
    if let Some(sought) = before {
        match transport.find_sent(sought) {
            Ok(Some(receipt)) => return Ok(receipt),
            Ok(None) => {}
            // One that won't have Sent looked in never tells, and the person asked for the message to go.
            Err(why) if sought.goes_in_doubt || why.is_an_answer() => {}
            Err(why) => return Err(SendError::TurnedBack(why)),
        }
    }
    let built = written.built();
    let kept_as = transport.send(&built)?;
    Ok(Receipt { message_id: built.message_id, kept_as })
}

/// What a look for a message comes to that couldn't be made, for `error`.
fn unmade(error: ServerError) -> Look {
    match error {
        error if error.wants_sign_in() => Look::Barred,
        // It can be asked, and doesn't tell.
        error if error.is_an_answer() => Look::Unclear(Unclear::Nothing),
        _ => Look::Unanswered,
    }
}

impl Report {
    /// Whether its account's server is to be asked what changed: it took the message or its copy, or
    /// wants the person to sign in again.
    pub fn is_news(&self) -> bool {
        matches!(self.came, Came::Went(_) | Came::Filed(Ok(()))) || self.wants_sign_in()
    }

    /// Whether its account's server didn't let Ore in.
    fn wants_sign_in(&self) -> bool {
        match &self.came {
            Came::Failed(unfinished) => unfinished.why.wants_sign_in(),
            Came::Sought(Err(error)) | Came::Filed(Err(error)) | Came::Cleared(Err(error)) => error.wants_sign_in(),
            Came::Ready(_) | Came::Went(_) | Came::Untold(_) | Came::Sought(Ok(_)) => false,
            Came::Filed(Ok(())) | Came::Cleared(Ok(())) | Came::Unasked => false,
        }
    }

    /// Keeps it in `store`, as it came at `at`: what is left to do.
    pub fn keep(self, store: &mut MailStore, at: Timestamp) -> Upshot {
        let id = self.id;
        let still_waits = if self.wants_sign_in() { Upshot::Barred } else { Upshot::Waits };
        let waits = |changed: bool| if changed { still_waits } else { Upshot::Settled };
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
                // Its server may keep one Ore isn't shown, as Gmail's does with its Sent hidden from IMAP.
                let keeps_its_own = store.account(self.account).is_none_or(|account| account.provider.keeps_sent());
                let is_kept = filed.is_some() || keeps_its_own;
                subject.filter(|_| !is_kept).map_or(Upshot::Settled, Upshot::Uncopied)
            }
            Came::Failed(unfinished) => waits(store.not_delivered(id, unfinished, at)),
            Came::Untold(why) => waits(store.not_delivered(id, Failure::Untold(why), at)),
            Came::Sought(sought) => waits(store.not_settled(id, sought.unwrap_or_else(unmade), at)),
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
            Came::Unasked => {
                store.answered(id);
                Upshot::Settled
            }
        }
    }
}

#[cfg(test)]
mod tests;
