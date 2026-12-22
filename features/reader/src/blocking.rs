//! Blocking a message's sender, and starting a filter for mail like it, as Gmail's message menu
//! does: Block sends what comes from them to the account to Junk as it comes; a message from
//! someone its account blocks says so over what it says, with the way to unblock them and to move
//! its conversation to Junk.

use ore_core::{Action, MailIntent, MailboxRole, Message, MessageId};
use ore_ui::{Scheme, icons, space};
use rune::{El, Tx, row};
use rune_kit::{Button, Callout, ControlSize, MenuItem};

use crate::{ReaderHost, triage};

/// Filter Messages Like This, and Block or Unblock its sender, for `message`: none for mail the
/// person sent themself.
pub(crate) fn menu_items<H: ReaderHost>(host: &H, message: &Message) -> Vec<MenuItem> {
    let Some(account) = host.store().account(message.account) else { return Vec::new() };
    let email = message.from.email.trim();
    if email.is_empty() || account.owns(email) {
        return Vec::new();
    }
    let id = message.id;
    let filter = MenuItem::new("Filter Messages Like This").key("reader-menu-filter").icon(&icons::FILTER).on_select(
        move |host: &mut H| {
            triage::dismiss(host);
            host.filter_like(id);
        },
    );
    let blocked = account.blocks(email);
    let name = who(message);
    let label = if blocked { format!("Unblock “{name}”") } else { format!("Block “{name}”") };
    let block = MenuItem::new(label).key("reader-menu-block").icon(&icons::BLOCK).on_select(move |host: &mut H| {
        triage::dismiss(host);
        block(host, id, !blocked);
    });
    vec![filter, block]
}

/// Over `message`, while its account blocks its sender: that they are blocked, and the buttons that
/// unblock them and, while it is out of Junk, move it there.
pub(crate) fn banner<H: ReaderHost>(host: &H, message: &Message, scheme: &Scheme) -> Option<El> {
    let store = host.store();
    let account = store.account(message.account)?;
    if !account.blocks(&message.from.email) {
        return None;
    }
    let k = &scheme.kit;
    let id = message.id;
    let unblock = Button::new("Unblock")
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| block(host, id, false))
        .build(k)
        .key(format!("reader-unblock-{}", id.0));
    let mut buttons = row().gap(space::XS).child(unblock);
    if !store.lies_in(message, MailboxRole::Junk) {
        let junk = Button::new("Move to Junk")
            .control_size(ControlSize::Small)
            .on_press(move |host: &mut H, tx: &mut Tx| host.apply_to_rows(MailIntent::one(Action::MarkJunk, id), tx))
            .build(k)
            .key(format!("reader-blocked-junk-{}", id.0));
        buttons = buttons.child(junk);
    }
    let said = format!("You blocked {}. New mail from them goes to Junk.", message.from.email.trim());
    Some(
        Callout::warning()
            .icon(&icons::BLOCK)
            .description(said)
            .trailing(buttons)
            .build(k)
            .key(format!("reader-blocked-{}", id.0)),
    )
}

/// Blocks the sender of `message` for its account, or unblocks them.
fn block<H: ReaderHost>(host: &mut H, message: MessageId, blocked: bool) {
    let Some(message) = host.store().message(message) else { return };
    let (account, email) = (message.account, message.from.email.trim().to_owned());
    host.block_sender(account, &email, blocked);
}

/// The sender as the menu names them: their name, else their address.
fn who(message: &Message) -> String {
    let name = message.from.name.trim();
    if name.is_empty() { message.from.email.trim().to_owned() } else { name.to_owned() }
}

#[cfg(test)]
mod tests;
