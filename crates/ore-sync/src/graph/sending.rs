//! Sending mail through Outlook, in the steps of [`Transport`](crate::Transport). Outlook sends the
//! drafts it keeps: a message is put together as one ([`prepare`]), whatever its size, and then sent
//! by the name Outlook gave it ([`send`]), which its copy in Sent goes on under. That name is what
//! tells what became of a message when the answer to its sending never came ([`settle`]); its
//! Message-ID is looked for only where the name leads nowhere, as Outlook may send mail under one of
//! its own.
//!
//! Asked to send, Outlook answers that it took the message on, and sends it in its own time: for a
//! while it may be a draft yet, or be found nowhere.
//!
//! <https://learn.microsoft.com/graph/api/message-send>,
//! <https://learn.microsoft.com/graph/outlook-immutable-id>.

use ore_core::{Left, Receipt, RemoteMailboxId, RemoteRef, ServerError};
use ore_mime::builder::Built;

use super::api::{Api, segment};
use super::making::{self, Kept};
use crate::{Prepared, SendError, Settled, Unfinished};

/// The folders a message is looked for in, by the names Graph has for them.
const DRAFTS: &str = "drafts";
const SENT: &str = "sentitems";

/// Puts `message` together as a draft, naming its Bcc recipients, once what an earlier try left of it
/// is taken away.
pub(super) fn prepare(api: &Api, message: &Built, left: &Left) -> Result<Prepared, Unfinished> {
    let fitted = making::fit(message.senders_copy()).map_err(SendError::TurnedBack)?;
    if *left != Left::Nothing
        && let Some(receipt) = gone_since(api, left, &message.message_id).map_err(for_now)?
    {
        return Ok(Prepared::Went(receipt));
    }
    making::make(api, &RemoteMailboxId::new(DRAFTS), &fitted).map(Prepared::Ready)
}

/// Has Outlook send `draft` to the recipients it names, which it may have been `asked_before`.
/// Refused, it is deleted: it would linger among the person's drafts.
pub(super) fn send(api: &Api, draft: &RemoteRef, asked_before: bool) -> Result<(), Unfinished> {
    const DELETED: &str = "Its draft was deleted from Outlook before it was sent.";
    let error = match api.entrust(&format!("/me/messages/{}/send", segment(draft.as_str()))) {
        Ok(true) => return Ok(()),
        // Nothing asked for it to go: it was deleted from another device.
        Ok(false) if !asked_before => return Err(Unfinished::spoiled(DELETED, draft.clone())),
        Ok(false) => ServerError::Unavailable("Outlook has no draft of it to send.".to_owned()),
        Err(SendError::TurnedBack(error)) if !error.stops_all() => error,
        Err(error) => return Err(error.into()),
    };
    // It may be refused for having been sent already, by a try whose answer was lost.
    match making::look(api, draft) {
        Ok(Kept::Mail { .. }) => Ok(()),
        Ok(Kept::Draft) => {
            let left = Some(making::discard(api, draft.clone()));
            Err(Unfinished { why: SendError::TurnedBack(error), left })
        }
        Ok(Kept::Going | Kept::Nothing) | Err(_) => Err(SendError::Uncertain(error.to_string()).into()),
    }
}

/// What became of `draft`, the message with Message-ID `message_id`, since Outlook was asked to send
/// it.
pub(super) fn settle(api: &Api, draft: &RemoteRef, message_id: &str) -> Result<Settled, ServerError> {
    Ok(match making::look(api, draft)? {
        Kept::Mail { message_id: its } => Settled::Went(receipt(draft, its, message_id)),
        Kept::Draft => Settled::Draft,
        Kept::Going => Settled::Going,
        Kept::Nothing => found_in_sent(api, message_id)?.map_or(Settled::Nothing, Settled::Went),
    })
}

/// Takes away what `left` says there is of the message with Message-ID `message_id` among the drafts,
/// known by its name or not: what it went as, where it turns out to have been sent.
pub(super) fn clear(api: &Api, left: &Left, message_id: &str) -> Result<Option<Receipt>, ServerError> {
    let mut drafts: Vec<RemoteRef> = left.name().cloned().into_iter().collect();
    // One whose answer never came goes by its Message-ID alone, and may be beside one with a name.
    drafts.extend(making::identified(api, DRAFTS, message_id)?.into_iter().filter(|found| left.name() != Some(found)));
    let mut went = None;
    for draft in drafts {
        match making::delete(api, &draft)? {
            Kept::Mail { message_id: its } => went = Some(receipt(&draft, its, message_id)),
            Kept::Going => return Err(ServerError::Refused("Outlook is still sending it.".to_owned())),
            Kept::Draft | Kept::Nothing => {}
        }
    }
    Ok(went)
}

/// Takes away what `left` says there is of the message with Message-ID `message_id`, for another to
/// be made: what it went as, where it did after all.
fn gone_since(api: &Api, left: &Left, message_id: &str) -> Result<Option<Receipt>, ServerError> {
    Ok(match clear(api, left, message_id)? {
        Some(went) => Some(went),
        None => found_in_sent(api, message_id)?,
    })
}

/// The copy in Sent of the message with Message-ID `message_id`, for one its name doesn't lead to.
pub(super) fn found_in_sent(api: &Api, message_id: &str) -> Result<Option<Receipt>, ServerError> {
    let found = making::identified(api, SENT, message_id)?.into_iter().next();
    Ok(found.map(|copy| Receipt { message_id: message_id.to_owned(), kept_as: Some(copy) }))
}

/// What the message that was `draft` went as: under `its` Message-ID, where Outlook gave it one of its
/// own, or else `ours`.
fn receipt(draft: &RemoteRef, its: Option<String>, ours: &str) -> Receipt {
    Receipt { message_id: its.unwrap_or_else(|| ours.to_owned()), kept_as: Some(draft.clone()) }
}

/// Why a message isn't put together yet, `error` having kept what was left of it from being taken away.
/// That says nothing of the message: it is tried again.
fn for_now(error: ServerError) -> SendError {
    SendError::TurnedBack(if error.stops_all() { error } else { ServerError::Unavailable(error.to_string()) })
}

#[cfg(test)]
mod tests;
