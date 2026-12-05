//! The message list: the open mailbox's messages, newest first, as virtualised rows (only the
//! rows on screen are built, however long the mailbox). Choosing a row, by pointer or with
//! [`step`], goes through [`MessageListHost::select_message`].

#![forbid(unsafe_code)]

mod row;

use std::borrow::Cow;

use ore_core::{MailStore, MailboxId, MessageId};
use ore_ui::{Scheme, format, space, widgets};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col};

/// A row's height: three lines of text and their padding, on the 8 pt grid.
pub const ROW_HEIGHT: f32 = 9.0 * space::GRID;

/// What the list needs from the app that embeds it.
pub trait MessageListHost: 'static {
    fn store(&self) -> &MailStore;
    fn selected_mailbox(&self) -> Option<MailboxId>;
    fn selected_message(&self) -> Option<MessageId>;
    fn select_message(&mut self, message: MessageId, tx: &mut Tx);
}

pub fn view<H: MessageListHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let store = host.store();
    let Some(mailbox) = host.selected_mailbox().and_then(|id| store.mailbox(id)) else {
        return widgets::empty_state(k, "No mailbox", "Choose a mailbox in the sidebar.");
    };
    let ids = store.messages_in(mailbox.id);
    if ids.is_empty() {
        return widgets::empty_state(
            k,
            &format!("{} is empty", mailbox.name),
            "Messages you move here appear in this list.",
        );
    }

    let mailbox_id = mailbox.id;
    let selected = host.selected_message().filter(|id| ids.contains(id)).map(row::key);
    let scheme = scheme.clone();
    let now = format::now();
    let rows = col()
        .key("message-rows")
        .w_full()
        .role("listbox")
        .label(mailbox.name.clone())
        .growth(GrowthSpec::default())
        .virtual_rows(
            ids.len(),
            ROW_HEIGHT,
            move |host: &H, i| match host.store().messages_in(mailbox_id).get(i) {
                Some(id) => Cow::Owned(row::key(*id)),
                None => Cow::Borrowed(""),
            },
            move |host: &H, i| row::build(host, mailbox_id, i, &scheme, now),
        )
        .reveal_selected(true)
        .virtual_selected_row(selected.as_deref());

    col().key("message-list").w_full().h_full().min_h(0.0).px(space::SM).scroll(ScrollSpec::default()).child(rows)
}

/// Moves the selection `by` rows (negative is up), stopping at the first and last message. With
/// nothing selected, a step down selects the first message and a step up the last. Returns
/// whether the selection changed.
pub fn step<H: MessageListHost>(host: &mut H, by: isize, tx: &mut Tx) -> bool {
    let Some(mailbox) = host.selected_mailbox() else { return false };
    let ids = host.store().messages_in(mailbox);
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
    let id = ids[target];
    host.select_message(id, tx);
    true
}
