//! Sending mail through Gmail, in the steps of [`Transport`](crate::Transport). Gmail opens a place for a
//! message ([`prepare`]), sends the message once it has it whole there, once however often it is handed
//! over or asked ([`send`]), and says there what became of it for a week ([`settle`]). So the place is the name a
//! message goes by: the outbox keeps it before any of the message goes, and with it what tells the
//! message from another, as Gmail joins what came before Ore closed to what comes after ([`Place`]).
//!
//! Gmail files what it sends in Sent itself, Bcc recipients named, under a Message-ID of its own in
//! place of the one the message came with, which it says in a field of its own. Its copy is known by the
//! name its answer gives, or, where that never came and the place is gone, by that field ([`find_sent`]).
//!
//! <https://developers.google.com/workspace/gmail/api/guides/uploads#resumable>

use std::time::Duration;

use ore_core::{Left, Receipt, RemoteRef, ServerError, same_email};
use ore_mime::builder::Built;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::api::{Api, cost, read};
use super::changing::thread_of;
use super::labels::Labels;
use super::messages::{self, Message};
use super::senders;
use super::uploading::{self, Standing, Stopped};
use crate::digest::fnv_1a;
use crate::{Prepared, ReadyMessage, SendError, Settled, Sought, Unfinished};

/// How much earlier than it was sent by this computer's clock a message may have gone by Gmail's: a clock
/// set by hand to another zone's time, or to the day after, is as far ahead.
const APART: Duration = Duration::from_secs(2 * 24 * 60 * 60);

/// How many of the messages in Sent are read at once as one is looked for.
const AT_ONCE: usize = 50;

/// Where Gmail takes a message, and which message: what the outbox knows it by, written as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    url: String,
    /// The bytes the message is to be there, and what stands for them ([`fnv_1a`]).
    size: usize,
    digest: u64,
    /// Whether it is to join the conversation of the message it answers.
    joins: bool,
    /// Whether Gmail turned it down there: it may be for that conversation, gone since it was found, as
    /// Gmail says so as of anything else wrong.
    turned_down: bool,
}

impl Place {
    /// The place the outbox knows as `name`.
    fn of(name: &RemoteRef) -> Option<Self> {
        serde_json::from_str(name.as_str()).ok()
    }

    /// What the outbox knows it by.
    fn name(&self) -> RemoteRef {
        RemoteRef::new(json!(self).to_string())
    }

    /// Whether it was opened for `message`, as it reads now.
    fn is_for(&self, message: &Built) -> bool {
        (self.size, self.digest) == (message.size(), fnv_1a(&message.bytes()))
    }
}

/// Has Gmail open a place for `message`, sent from the account at `address`, which joins the conversation
/// of the message it answers: unless what an earlier try left, `left`, turns out to have gone, looked for as
/// `sought`.
pub(super) fn prepare(
    api: &Api,
    address: &str,
    message: &Built,
    left: &Left,
    sought: &Sought,
) -> Result<Prepared, Unfinished> {
    // Asked before anything goes, so that a failure turns the message back whole.
    let from = &message.envelope.from;
    if !same_email(from, address) {
        senders::confirm(api, from).map_err(SendError::TurnedBack)?;
    }
    if *left != Left::Nothing
        && let Some(receipt) = gone_since(api, left, sought).map_err(for_now)?
    {
        return Ok(Prepared::Went(receipt));
    }
    let was_turned_down = left.name().and_then(Place::of).is_some_and(|place| place.joins && place.turned_down);
    let thread = if was_turned_down { None } else { thread_of(api, message).map_err(SendError::TurnedBack)? };
    let copy = message.senders_copy();
    let open = |thread: Option<&str>| {
        let metadata = thread.map_or_else(|| json!({}), |thread| json!({ "threadId": thread }));
        let url = api.open_upload("/messages/send", &metadata, copy.size(), cost::SEND)?;
        let (size, digest) = (copy.size(), fnv_1a(&copy.bytes()));
        Ok(Place { url, size, digest, joins: thread.is_some(), turned_down: false })
    };
    let place = match open(thread.as_deref()) {
        Err(ServerError::Refused(_)) if thread.is_some() => open(None),
        opened => opened,
    };
    Ok(Prepared::Ready(place.map_err(SendError::TurnedBack)?.name()))
}

/// Hands Gmail what the place it opened for `message` is yet to have of it, to send to its envelope's
/// recipients, those its To and Cc don't name as Bcc: what it went as, now or before.
pub(super) fn send(api: &Api, message: &ReadyMessage<'_>) -> Result<Receipt, Unfinished> {
    let spoiled = |why: &str| Unfinished::spoiled(why, message.name.clone());
    let Some(place) = Place::of(message.name) else {
        return Err(spoiled("Ore no longer knows where Gmail takes the message."));
    };
    let copy = (message.build)().senders_copy();
    if !place.is_for(&copy) {
        return Err(spoiled("The message reads otherwise than as Gmail was to take it."));
    }
    match uploading::go_on(api, &place.url, &copy) {
        Ok(said) => Ok(receipt(&said, message.message_id)),
        Err(Stopped::Lost(why)) => Err(spoiled(&why)),
        Err(Stopped::Failed(SendError::TurnedBack(ServerError::Refused(why)))) if place.joins => {
            Err(Unfinished::spoiled(&why, Place { turned_down: true, ..place }.name()))
        }
        Err(Stopped::Failed(why)) => Err(why.into()),
    }
}

/// What became of the message `sought`, which Gmail was handed at the place `name` says.
pub(super) fn settle(api: &Api, name: &RemoteRef, sought: &Sought) -> Result<Settled, ServerError> {
    let at_its_place = match Place::of(name) {
        Some(place) => uploading::standing(api, &place.url, place.size).map(|standing| match standing {
            Standing::Done(said) => Settled::Went(receipt(&said, &sought.message_id)),
            Standing::UpTo(taken) if taken < place.size => Settled::Unsent,
            Standing::UpTo(_) => Settled::Going,
            Standing::Gone => Settled::Nothing,
        }),
        None => Ok(Settled::Nothing),
    };
    if let Ok(Settled::Went(_)) = at_its_place {
        return at_its_place;
    }
    // Whatever the place says short of that it went, or doesn't, a copy in Sent says so.
    find_sent(api, sought)?.map_or(at_its_place, |receipt| Ok(Settled::Went(receipt)))
}

/// What Gmail has in Sent of the message `sought`.
pub(super) fn find_sent(api: &Api, sought: &Sought) -> Result<Option<Receipt>, ServerError> {
    let mut labels = Labels::new(api.clone());
    let sent = messages::sent_since(api, (sought.since - APART).as_second())?;
    // The oldest first: it went soon after it was sent, whenever it is looked for.
    for ids in sent.rchunks(AT_ONCE) {
        let listed = messages::listed(api, &mut labels, ids)?;
        if let Some(copy) = listed.headers.into_iter().find(|header| header.is_called(&sought.message_id)) {
            return Ok(Some(sought.receipt(copy)));
        }
        // It may be one that Gmail couldn't describe.
        if let Some((_, why)) = listed.failed.into_iter().next() {
            return Err(why);
        }
    }
    Ok(None)
}

/// What the message `sought` went as, where an earlier try did that left `left`.
fn gone_since(api: &Api, left: &Left, sought: &Sought) -> Result<Option<Receipt>, ServerError> {
    let Some(name) = left.name() else { return find_sent(api, sought) };
    match settle(api, name, sought)? {
        Settled::Went(receipt) => Ok(Some(receipt)),
        Settled::Going => Err(ServerError::Unavailable("Gmail is still sending it.".to_owned())),
        Settled::Unsent | Settled::Draft | Settled::Nothing => Ok(None),
    }
}

/// Why a message isn't made ready yet, `error` having kept what became of an earlier try from being
/// known. That says nothing of the message: it is tried again.
fn for_now(error: ServerError) -> SendError {
    SendError::TurnedBack(if error.stops_all() { error } else { ServerError::Unavailable(error.to_string()) })
}

/// What Gmail `said` of the message handed over as `message_id`, having sent it.
fn receipt(said: &[u8], message_id: &str) -> Receipt {
    // It went, whatever the answer reads as: one that can't be read only leaves the copy unnamed.
    let kept: Option<Message> = read(said).ok();
    Receipt { message_id: message_id.to_owned(), kept_as: kept.map(|kept| RemoteRef::new(kept.id)) }
}

#[cfg(test)]
mod tests;
