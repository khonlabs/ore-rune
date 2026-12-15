//! Move to Tab, as Gmail has it: the tabs of the Inbox the person keeps ([`ReaderHost::tabs`]),
//! the one every chosen message shows under checked. Picking one sorts them there, and all mail
//! from their senders from then on: one [`Action::Sort`], which ⌘Z takes back. Only mail in an
//! Inbox shows under a tab, so only it is offered one.

use ore_core::{Action, Category, MailIntent, MailboxRole, Message, MessageId};
use ore_ui::icons;
use rune::{Icon, Tx};
use rune_kit::MenuItem;

use crate::ReaderHost;
use crate::triage;

/// An item for each tab the person keeps, keyed `{prefix}-{category}`, for `messages`: none while
/// they keep none, or when any of `messages` isn't in an Inbox.
pub(crate) fn items<H: ReaderHost>(host: &H, messages: &[&Message], prefix: &str) -> Vec<MenuItem> {
    let (store, tabs) = (host.store(), host.tabs());
    if tabs.is_empty() || !messages.iter().all(|message| store.lies_in(message, MailboxRole::Inbox)) {
        return Vec::new();
    }
    let ids: Vec<MessageId> = messages.iter().map(|message| message.id).collect();
    tabs.categories()
        .map(|category| {
            let intent = MailIntent::new(Action::Sort(category), ids.iter().copied());
            MenuItem::new(category.title())
                .key(format!("{prefix}-{}", category.name()))
                .icon(glyph(category))
                .checked(messages.iter().all(|message| store.tab_of(message, tabs) == category))
                .on_select_tx(move |host: &mut H, tx: &mut Tx| {
                    triage::dismiss(host);
                    host.apply(intent.clone(), tx);
                })
        })
        .collect()
}

/// The icon of `category`'s tab, as the list's tabs show it.
fn glyph(category: Category) -> &'static Icon {
    match category {
        Category::Primary => &icons::INBOX,
        Category::Promotions => &icons::PROMOTIONS,
        Category::Social => &icons::SOCIAL,
        Category::Updates => &icons::UPDATES,
        Category::Forums => &icons::FORUMS,
    }
}
