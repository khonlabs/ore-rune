//! A message its server keeps to send later, as the person scheduled it there
//! ([`MailStore::scheduled_for`]): it says when it goes where another says when it came, and,
//! opened up, that it hasn't been sent and where to change that. Ore can't: Gmail gives apps no way
//! to.
//!
//! [`MailStore::scheduled_for`]: ore_core::MailStore::scheduled_for

use ore_core::{Message, Timestamp};
use ore_ui::{Scheme, format, icons, space};
use rune::{El, icon, row, text};
use rune_kit::{Callout, Kit};

use crate::ReaderHost;

/// When `message` goes, while its server keeps it to send later.
pub(crate) fn time<H: ReaderHost>(host: &H, message: &Message) -> Option<Timestamp> {
    host.store().scheduled_for(message, format::now())
}

/// `said`, when a message goes, after a clock, in the quiet ink a message's date has.
pub(crate) fn mark(said: String, k: &Kit) -> El {
    row()
        .shrink()
        .gap(space::XS)
        .center_y()
        .child(icon(&icons::CLOCK, 14.0).color(k.c.icon_muted))
        .child(text(said).font(k.ty.small).color(k.c.text_muted))
}

/// Over `message`, while it waits: that it hasn't been sent, and where to change or cancel it.
pub(crate) fn banner<H: ReaderHost>(host: &H, message: &Message, scheme: &Scheme) -> Option<El> {
    time(host, message)?;
    let service = host.store().account(message.account)?.provider.name();
    let said = format!("This message hasn’t been sent yet. To change or cancel it, open it in {service}.");
    let banner = Callout::neutral().icon(&icons::CLOCK).description(said).build(&scheme.kit);
    Some(banner.key(format!("reader-scheduled-{}", message.id.0)))
}

#[cfg(test)]
mod tests;
