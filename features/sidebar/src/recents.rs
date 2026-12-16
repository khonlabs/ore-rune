//! Recents: the conversations the person read last, to go back to without finding them again.
//! Each shows by its sender's face and its subject, with how much of it is unread once more comes,
//! and goes from the list by the button that takes that count's place under the pointer.
//!
//! The arrows go through the mailboxes and show each as they come to it. Coming to a conversation
//! would open it and mark it read, so Recents is a stop of its own: Tab goes to it, the arrows move
//! within it, Return or Space opens the one they are on, and Delete takes it out.

use ore_core::{MailStore, Message, MessageId};
use ore_ui::face::Face;
use ore_ui::{Scheme, space};
use rune::{El, Key, KeyEvent, Mods, Tx};
use rune_kit::shell::{RowStatus, SidebarRow, SidebarSection};

use crate::SidebarHost;
use crate::spaces::Space;

/// The section of the conversations read last in `space`; none while there are none.
pub(crate) fn section<H: SidebarHost>(host: &H, space: Space, scheme: &Scheme) -> Option<El> {
    let rows: Vec<El> = shown(host, space).map(|message| recent(host, message, scheme)).collect();
    if rows.is_empty() {
        return None;
    }
    Some(SidebarSection::new("Recents").key("recents").rows(rows).build(&scheme.kit).focus_group())
}

/// The conversations read last in `space`, the latest come to first, by a message of each.
fn shown<H: SidebarHost>(host: &H, space: Space) -> impl Iterator<Item = &Message> {
    let store = host.store();
    let within = move |message: &&Message| match space {
        Space::All => true,
        Space::Account(id) => message.account == id,
    };
    host.recents().iter().filter_map(|&id| store.message(id)).filter(within)
}

/// The addresses of the senders whose faces Recents shows, for the host to have their logos ready
/// ([`SidebarHost::logo`]).
pub fn faces<H: SidebarHost>(host: &H) -> Vec<&str> {
    let space = host.arrangement().space().within(host.store());
    shown(host, space).map(|message| message.from.email.as_str()).collect()
}

/// Builds the key `message`'s row in Recents takes.
pub fn recent_key(message: MessageId) -> String {
    format!("recent-{}", message.0)
}

fn recent<H: SidebarHost>(host: &H, message: &Message, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let id = message.id;
    let from = &message.from;
    let face = Face::new(&from.initials())
        .tint(scheme.tint_of(&from.email))
        .logo(host.logo(&from.email))
        .size(space::MD)
        .build(scheme);
    // With a list beside it, the list's row is the one marked: the open message is marked in that.
    let alone = host.selected_scope().is_none() && !host.shows_calendar();
    let mut row = SidebarRow::new(message.display_subject())
        .avatar(face)
        .selected(alone && host.is_reading(id))
        .on_select(move |host: &mut H, _: &mut Tx| host.open_recent(id))
        .on_close(move |host: &mut H, _: &mut Tx| host.forget_recent(id));
    let unread = unread_in(host.store(), id);
    if unread > 0 {
        // At the end of the button's place, in line with the mailboxes' counts.
        let count = rune::row().w_full().justify_end().child(crate::count(unread, k));
        row = row.status(RowStatus::Other(count));
    }
    let row = crate::compact(row, k).key(recent_key(id)).on_key(move |host: &mut H, key: &KeyEvent, _: &mut Tx| {
        match key.key {
            _ if key.mods != Mods::default() => return false,
            Key::Enter => host.open_recent(id),
            // The window's own key for these throws away the mail that is open.
            Key::Backspace | Key::Delete => host.forget_recent(id),
            _ => return false,
        }
        true
    });
    // A screen reader reads every row's button alike; this is said of the row.
    let row = row.a11y_action("forget", "Remove from Recents", move |host: &mut H, _| host.forget_recent(id));
    if unread > 0 { row.description(format!("{unread} unread")) } else { row }
}

/// How many messages of `message`'s conversation are unread.
fn unread_in(store: &MailStore, message: MessageId) -> usize {
    let conversation = store.conversation(message);
    conversation.iter().filter(|&&id| store.message(id).is_some_and(|message| !message.is_read())).count()
}

#[cfg(test)]
mod tests;
