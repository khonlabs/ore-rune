//! (Tests only.) A message sent through a transport as the outbox has it sent.

use ore_core::{Left, Receipt, RemoteRef, Timestamp};
use ore_mime::builder::Built;

use super::{Prepared, ReadyMessage, SendError, Sought, Transport, Unfinished};

/// `message` made ready by a server that names it first, nothing of it being there yet: its name.
pub(crate) fn prepared(transport: &mut dyn Transport, message: &Built) -> Result<RemoteRef, Unfinished> {
    let (message_id, since) = (message.message_id.clone(), Timestamp::UNIX_EPOCH);
    let sought = Sought { message_id, since, sent: None, goes_in_doubt: false };
    match transport.prepare(message, &Left::Nothing, &sought)? {
        Prepared::Ready(name) => Ok(name),
        other => panic!("nothing was there before: {other:?}"),
    }
}

/// `message`, which its server has ready by `name`, sent, as a try that may not be the first.
pub(crate) fn send_ready(
    transport: &mut dyn Transport,
    name: &RemoteRef,
    message: &Built,
) -> Result<Receipt, Unfinished> {
    let (message_id, build) = (&message.message_id, &|| message.clone());
    transport.send_ready(&ReadyMessage { name, message_id, asked_before: true, build })
}

/// `message` made ready and sent.
pub(crate) fn send_in_steps(transport: &mut dyn Transport, message: &Built) -> Result<Receipt, SendError> {
    let name = prepared(transport, message).map_err(|unfinished| unfinished.why)?;
    send_ready(transport, &name, message).map_err(|unfinished| unfinished.why)
}
