//! The message list: what the open scope shows, newest first, as virtualised rows (only the rows
//! on screen are built, however long the list). Choosing a row, by pointer or with [`step`], goes
//! through [`MessageListHost::select_message`].

#![forbid(unsafe_code)]

mod row;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::rc::Rc;

use ore_core::{MailStore, MailboxRole, MessageId, Scope};
use ore_ui::{Scheme, format, space, widgets};
use rune::{Derived, El, GrowthSpec, ScrollSpec, Tx, col};

/// A row's height: three lines of text and their padding, on the 8 pt grid.
pub const ROW_HEIGHT: f32 = 9.0 * space::GRID;

/// What the list needs from the app that embeds it.
pub trait MessageListHost: 'static {
    fn store(&self) -> &MailStore;
    fn scope(&self) -> Scope;
    fn selected_message(&self) -> Option<MessageId>;
    fn select_message(&mut self, message: MessageId, tx: &mut Tx);
    fn message_list(&self) -> &MessageList;
}

/// The list's own state: the open scope's rows, kept until the store or the scope changes.
#[derive(Default)]
pub struct MessageList {
    rows: Derived<Vec<MessageId>>,
}

/// The open scope's messages, newest first. Put together once per change to the store, however
/// many rows and handlers ask for them.
pub fn rows<H: MessageListHost>(host: &H) -> Rc<Vec<MessageId>> {
    let (store, scope) = (host.store(), host.scope());
    host.message_list().rows.get_or_compute((scope, store.revision()), || store.messages_in(scope).into_owned())
}

pub fn view<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let store = host.store();
    let scope = host.scope();
    let ids = rows(host);
    if ids.is_empty() {
        return widgets::empty_state(k, &format!("{} is empty", store.title(scope)), empty_detail(store, scope));
    }

    let selected = host.selected_message().filter(|id| ids.contains(id)).map(row::key);
    let scheme = scheme.clone();
    let now = format::now();
    let list = col()
        .key("message-rows")
        .w_full()
        .role("listbox")
        .label(store.title(scope).to_owned())
        .growth(GrowthSpec::default())
        .virtual_rows(
            ids.len(),
            ROW_HEIGHT,
            |host: &H, i| match rows(host).get(i) {
                Some(id) => Cow::Owned(row::key(*id)),
                None => Cow::Borrowed(""),
            },
            move |host: &H, i| row::build(host, i, &scheme, now),
        )
        .reveal_selected(true)
        .virtual_selected_row(selected.as_deref());

    col().key("message-list").w_full().h_full().min_h(0.0).px(space::SM).scroll(ScrollSpec::default()).child(list)
}

/// Moves the selection `by` rows (negative is up), stopping at the first and last message. With
/// nothing selected, a step down selects the first message and a step up the last. Returns
/// whether the selection changed.
pub fn step<H: MessageListHost>(host: &mut H, by: isize, tx: &mut Tx) -> bool {
    let ids = rows(host);
    let Some(last) = ids.len().checked_sub(1) else { return false };
    let current = host.selected_message().and_then(|id| ids.iter().position(|m| *m == id));
    let target = match current {
        Some(i) => i.saturating_add_signed(by).min(last),
        None if by < 0 => last,
        None => 0,
    };
    if current == Some(target) {
        return false;
    }
    host.select_message(ids[target], tx);
    true
}

/// The row a list falls back on when `message` leaves it: the one below, or above when it was
/// the last. `None` when it isn't listed or was the only one.
pub fn neighbour<H: MessageListHost>(host: &H, message: MessageId) -> Option<MessageId> {
    let ids = rows(host);
    let i = ids.iter().position(|m| *m == message)?;
    ids.get(i + 1).or_else(|| ids.get(i.checked_sub(1)?)).copied()
}

/// What an empty list says comes here.
fn empty_detail(store: &MailStore, scope: Scope) -> &'static str {
    let role = match scope {
        Scope::Flagged => return "Flag a message to keep it here.",
        Scope::AllInboxes => MailboxRole::Inbox,
        Scope::AllSent => MailboxRole::Sent,
        Scope::AllMail => MailboxRole::AllMail,
        Scope::Mailbox(id) => store.mailbox(id).map_or(MailboxRole::Custom, |m| m.role),
    };
    match role {
        MailboxRole::Inbox => "New mail arrives here.",
        MailboxRole::Flagged => "Flag a message to keep it here.",
        MailboxRole::Drafts => "Messages you save to finish later appear here.",
        MailboxRole::Sent => "Mail you send appears here.",
        MailboxRole::Archive => "Mail you archive appears here.",
        MailboxRole::AllMail => "Every message you keep appears here.",
        MailboxRole::Junk => "Mail that looks like junk lands here.",
        MailboxRole::Trash => "Mail you move to Trash appears here.",
        MailboxRole::Important | MailboxRole::Custom => "Messages filed here appear in this list.",
    }
}
