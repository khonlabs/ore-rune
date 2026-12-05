//! The reader: the selected message's conversation, oldest first, and the actions on the
//! selected message (archive or trash, read state, flag). Actions are [`MailIntent`]s handed to
//! [`ReaderHost::apply`]; the reader never changes mail itself.

#![forbid(unsafe_code)]

mod card;

use std::collections::HashSet;

use ore_core::{Action, MailIntent, MailStore, Message, MessageId};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, Icon, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

/// What the reader needs from the app that embeds it.
pub trait ReaderHost: 'static {
    fn store(&self) -> &MailStore;
    fn selected_message(&self) -> Option<MessageId>;
    fn apply(&mut self, intent: MailIntent, tx: &mut Tx);
    fn reader(&self) -> &Reader;
    fn reader_mut(&mut self) -> &mut Reader;
}

/// The reader's own state: the messages of a conversation the person opened up or closed.
#[derive(Clone, Debug, Default)]
pub struct Reader {
    toggled: HashSet<MessageId>,
}

impl Reader {
    /// Whether `message` shows in full. The selected message always does; others open when unread
    /// and closed when read, until the person turns them the other way.
    fn shows_in_full(&self, message: &Message, selected: MessageId) -> bool {
        message.id == selected || (!message.is_read() != self.toggled.contains(&message.id))
    }

    fn toggle(&mut self, message: MessageId) {
        if !self.toggled.remove(&message) {
            self.toggled.insert(message);
        }
    }
}

pub fn view<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Some(selected) = selected(host) else {
        return widgets::empty_state(k, "No message selected", "Choose a message from the list to read it here.");
    };
    let store = host.store();
    let conversation = store.conversation(selected.id);
    let c = &k.c;

    let mut header = col().key("reader-header").w_full().gap(space::XS).child(
        text(selected.display_subject().to_owned())
            .key("reader-subject")
            .font(k.ty.body_medium)
            .color(c.text_base)
            .wrap(),
    );
    if conversation.len() > 1 {
        header = header.child(
            text(format!("{} messages", conversation.len())).key("reader-count").font(k.ty.small).color(c.text_muted),
        );
    }

    let mut messages = col().key("reader-conversation").w_full();
    for (i, message) in conversation.iter().filter_map(|id| store.message(*id)).enumerate() {
        if i > 0 {
            messages = messages.child(el().w_full().h(1.0).fill(c.border_muted));
        }
        let card = if host.reader().shows_in_full(message, selected.id) {
            card::full::<H>(message, store.body(message.id), message.id != selected.id, scheme)
        } else {
            card::summary::<H>(message, scheme)
        };
        messages = messages.child(card);
    }

    col()
        .key("reader")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(col().w_full().padding(space::LG).gap(space::MD).child(header).child(messages))
}

/// The toolbar's buttons for the selected message; nothing when no message is selected. Mail
/// thrown away offers to come back instead of being archived or thrown away again.
pub fn actions<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Some(m) = selected(host) else { return row() };
    let id = m.id;
    let mut actions = row().key("reader-actions").gap(space::XS).center_y();
    if host.store().is_discarded(m) {
        actions = actions.child(action::<H>(k, "inbox", &icons::INBOX, "Move to Inbox", Action::MoveToInbox, id));
    } else {
        actions = actions
            .child(action::<H>(k, "archive", &icons::ARCHIVE, "Archive", Action::Archive, id))
            .child(action::<H>(k, "trash", &icons::TRASH, "Move to Trash", Action::Trash, id));
    }
    let (read, flagged) = (m.is_read(), m.is_flagged());
    actions
        .child(action::<H>(
            k,
            "read",
            &icons::UNREAD,
            if read { "Mark as unread" } else { "Mark as read" },
            Action::MarkRead(!read),
            id,
        ))
        .child(action::<H>(
            k,
            "flag",
            if flagged { &icons::FLAG_FILLED } else { &icons::FLAG },
            if flagged { "Unflag" } else { "Flag" },
            Action::Flag(!flagged),
            id,
        ))
}

fn action<H: ReaderHost>(k: &Kit, key: &str, glyph: &'static Icon, label: &str, action: Action, id: MessageId) -> El {
    let intent = MailIntent::one(action, id);
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .label(label)
        .on_press_tx(move |host: &mut H, tx: &mut Tx| host.apply(intent.clone(), tx))
        .build(k)
        .key(format!("reader-{key}"))
}

fn selected<H: ReaderHost>(host: &H) -> Option<&Message> {
    host.selected_message().and_then(|id| host.store().message(id))
}
