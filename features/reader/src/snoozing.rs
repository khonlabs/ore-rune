//! Snooze, as Gmail has it: the chosen messages out of the inbox until a time the menu offers
//! (later today, tomorrow, this weekend, next week), each saying when that is, then back in it
//! unread. Picking one is an [`Action::Snooze`], which ⌘Z takes back. Mail thrown away has none:
//! Trash and Junk are not set aside for later. The toolbar opens the menu, as `b` does; a row's
//! own button opens it under the button ([`open_at`]); and the context menu has it as a submenu.
//! However it is opened, how far into the conversation it goes is settled as a time is picked
//! ([`Extent`]).

use ore_core::later::Snooze;
use ore_core::{Action, MailIntent, MailStore, Message, MessageId};
use ore_ui::{Scheme, format, icons};
use rune::{El, PointerPress, Tx, el};
use rune_kit::{IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::triage::{self, Command, Extent};
use crate::{Asking, ReaderHost, newest_first};

/// Whether the `chosen` messages can be snoozed: mail thrown away can't.
pub(crate) fn is_offered(store: &MailStore, chosen: &[&Message]) -> bool {
    !chosen.is_empty() && triage::discarded(store, chosen).is_none()
}

/// Snooze: a button that opens the times the chosen messages can be snoozed until, where they can
/// be.
pub(crate) fn menu<H: ReaderHost>(host: &H, chosen: &[&Message], k: &Kit) -> Option<Menu> {
    if !is_offered(host.store(), chosen) {
        return None;
    }
    let ids: Vec<MessageId> = chosen.iter().map(|m| m.id).collect();
    let open = matches!(host.reader().asking, Some(Asking::Snooze));
    let mut trigger = IconButton::new(&icons::CLOCK)
        .variant(IconButtonVariant::GhostMuted)
        .label("Snooze…")
        .help("Snooze…")
        .on_press(|host: &mut H| host.reader_mut().asking = Some(Asking::Snooze));
    if let Some(hint) = triage::keys(Command::Snooze).hint(host.single_keys()) {
        trigger = trigger.shortcut(hint);
    }
    let menu = Menu::new("reader-snooze")
        .label("Snooze until")
        .group_label("Snooze until")
        .trigger(trigger.build(k).key("reader-snooze"))
        .open(open)
        .on_close(triage::dismiss::<H>);
    Some(items::<H>(&ids, Extent::Rows, "snooze").into_iter().fold(menu, Menu::item))
}

/// Opens the times `row`'s messages, what it stands for, can be snoozed until, in a menu at `at`:
/// under the row's own Snooze button.
pub fn open_at<H: ReaderHost>(host: &mut H, row: MessageId, at: PointerPress) {
    let messages = crate::stood_for(host, vec![row]);
    host.reader_mut().asking = Some(Asking::SnoozeAt(messages, at));
}

/// The menu a row's button opened, over the window; nothing once its messages are gone.
pub(crate) fn overlay<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(Asking::SnoozeAt(messages, at)) = &host.reader().asking else { return };
    let ids: Vec<MessageId> = newest_first(host.store(), messages.iter().copied()).iter().map(|m| m.id).collect();
    if ids.is_empty() {
        return;
    }
    let menu = rune_kit::context_menu("reader-snooze-at", el(), Some(*at))
        .label("Snooze until")
        .group_label("Snooze until")
        .on_close(triage::dismiss::<H>);
    let k = &scheme.kit;
    items::<H>(&ids, Extent::Rows, "snooze-at").into_iter().fold(menu, Menu::item).build_overlay(k, layer);
}

/// An item for each time `messages` can be snoozed until, from now, keyed `reader-{prefix}-{time}`
/// and saying when it is: picking one snoozes them until then, as far into their conversations as
/// `extent` says.
pub(crate) fn items<H: ReaderHost>(messages: &[MessageId], extent: Extent, prefix: &str) -> Vec<MenuItem> {
    let now = format::now();
    Snooze::offered(now, &format::zone())
        .into_iter()
        .map(|(snooze, until)| {
            let intent = MailIntent::new(Action::Snooze { until }, messages.iter().copied());
            MenuItem::new(snooze.title())
                .key(format!("reader-{prefix}-{}", key(snooze)))
                .description(format::coming(until, now))
                .on_select_tx(move |host: &mut H, tx: &mut Tx| {
                    triage::dismiss(host);
                    extent.apply(host, intent.clone(), tx);
                })
        })
        .collect()
}

/// What a key names `snooze` by.
fn key(snooze: Snooze) -> &'static str {
    match snooze {
        Snooze::LaterToday => "later-today",
        Snooze::Tomorrow => "tomorrow",
        Snooze::ThisWeekend => "this-weekend",
        Snooze::NextWeek => "next-week",
    }
}

#[cfg(test)]
mod tests;
