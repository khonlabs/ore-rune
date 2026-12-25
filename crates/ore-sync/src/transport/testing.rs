//! (Tests only.) A message sent through a transport as the outbox has it sent.

use ore_core::{Left, Receipt, RemoteRef};
use ore_mime::builder::Built;

use super::{Prepared, ReadyMessage, SendError, Transport, Unfinished};

/// `message` made ready by a server that names it first, nothing of it being there yet: its name.
pub(crate) fn prepared(transport: &mut dyn Transport, message: &Built) -> Result<RemoteRef, Unfinished> {
    match transport.prepare(message, &Left::Nothing)? {
        Prepared::Ready(name) => Ok(name),
        Prepared::Went(receipt) => panic!("it went before it was sent: {receipt:?}"),
    }
}

/// `message`, which its server has ready by `name`, sent.
pub(crate) fn send_ready(
    transport: &mut dyn Transport,
    name: &RemoteRef,
    message: &Built,
) -> Result<Receipt, Unfinished> {
    transport.send_ready(&ReadyMessage { name, message_id: &message.message_id, build: &|| message.clone() })
}

/// `message` made ready and sent.
pub(crate) fn send_in_steps(transport: &mut dyn Transport, message: &Built) -> Result<Receipt, SendError> {
    let name = prepared(transport, message).map_err(|unfinished| unfinished.why)?;
    send_ready(transport, &name, message).map_err(|unfinished| unfinished.why)
}
