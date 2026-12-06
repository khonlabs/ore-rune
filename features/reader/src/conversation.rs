//! The open message's conversation, oldest first: its subject, then each message in full or as
//! a line to open it up by. The open message always shows in full, the others while unread; the
//! person opens up or closes one by its header, or all of them at once: Expand All and Collapse
//! All, or `;` and `:`.
//!
//! Each message opens at the top of its conversation, wherever the last one was scrolled to: the
//! page is keyed by the open message, so another is a page of its own.

use ore_core::{Message, MessageId};
use ore_ui::keys::{Keys, Shortcut};
use ore_ui::{Scheme, icons, space};
use rune::{El, ScrollSpec, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::{Fold, ReaderHost, card};

/// The single keys that open up every message of the conversation, and close them: Gmail's.
pub(crate) const EXPAND_ALL: Keys = Keys::single(';');
pub(crate) const COLLAPSE_ALL: Keys = Keys::single(':');

/// Opening up and closing the conversation, and their keys, as Settings lists them.
pub(crate) fn shortcuts() -> Vec<Shortcut> {
    vec![Shortcut { does: "Expand All", keys: EXPAND_ALL }, Shortcut { does: "Collapse All", keys: COLLAPSE_ALL }]
}

/// The conversation of `open`, the message open in the reader.
pub(crate) fn view<H: ReaderHost>(host: &H, open: &Message, scheme: &Scheme) -> El {
    let store = host.store();
    let messages: Vec<(&Message, Fold)> = store
        .conversation(open.id)
        .iter()
        .filter_map(|&id| store.message(id))
        .map(|message| (message, host.reader().fold(message, open.id)))
        .collect();

    let mut list = col().key("reader-conversation").w_full();
    for (i, &(message, fold)) in messages.iter().enumerate() {
        if i > 0 {
            list = list.child(el().h(1.0).mx(space::SM).fill(scheme.kit.c.border_muted));
        }
        list = list.child(card::view(host, message, fold, scheme));
    }
    // The page's edge is the list's (`space::SM`) and what is on it is set in as far again, so
    // the fill of a header the pointer is over reaches past its words, as a list row's does.
    col().key(page_key(open.id)).w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(
        col()
            .w_full()
            .px(space::MD)
            .py(space::LG)
            .gap(space::SM)
            .child(header::<H>(open, &messages, host.single_keys(), scheme))
            .child(list),
    )
}

/// The key of the page showing the conversation of `open`.
fn page_key(open: MessageId) -> String {
    format!("reader-{}", open.0)
}

/// The conversation's subject, flagged when the open message is, and, when there is more than
/// one message, how many there are and the button that opens up or closes them all.
fn header<H: ReaderHost>(open: &Message, messages: &[(&Message, Fold)], single_keys: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut subject = row().w_full().gap(space::SM).child(
        text(open.display_subject().to_owned())
            .key("reader-subject")
            .font(k.ty.body_medium)
            .color(k.c.text_base)
            .wrap()
            .selectable(true)
            .grow(1.0)
            .min_w(0.0),
    );
    if open.is_flagged() {
        subject =
            subject.child(icon(&icons::FLAG_FILLED, 16.0).key("reader-flagged").color(scheme.signal).label("Flagged"));
    }
    let mut header = col().key("reader-header").w_full().px(space::SM).gap(space::XS).child(subject);
    if messages.len() > 1 {
        let any_closed = messages.iter().any(|&(_, fold)| fold == Fold::Closed);
        header = header.child(
            row()
                .w_full()
                .gap(space::SM)
                .center_y()
                .child(
                    text(format!("{} messages", messages.len()))
                        .key("reader-count")
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .grow(1.0),
                )
                .child(fold_all_button::<H>(any_closed, single_keys, k)),
        );
    }
    header
}

/// Expand All while a message is closed, Collapse All once none is.
fn fold_all_button<H: ReaderHost>(any_closed: bool, single_keys: bool, k: &Kit) -> El {
    let (label, keys, help, opened) = if any_closed {
        ("Expand All", EXPAND_ALL, "Show every message in full", true)
    } else {
        ("Collapse All", COLLAPSE_ALL, "Show every message but this one as a line", false)
    };
    let mut button =
        Button::new(label).variant(ButtonVariant::GhostMuted).control_size(ControlSize::Small).help(help).on_press(
            move |host: &mut H| {
                expand_all(host, opened);
            },
        );
    if let Some(hint) = keys.hint(single_keys) {
        button = button.shortcut(hint);
    }
    button.build(k).key(if opened { "reader-expand-all" } else { "reader-collapse-all" })
}

/// Opens up every message of the open conversation (`opened`), or closes every one but the
/// open message, which always shows in full. False when that changes nothing.
pub fn expand_all<H: ReaderHost>(host: &mut H, opened: bool) -> bool {
    let Some(open) = host.selection().open() else { return false };
    let store = host.store();
    let turning: Vec<MessageId> = store
        .conversation(open)
        .into_iter()
        .filter(|&id| {
            store.message(id).is_some_and(|message| match host.reader().fold(message, open) {
                Fold::Open => false,
                Fold::OpenedUp => !opened,
                Fold::Closed => opened,
            })
        })
        .collect();
    for &message in &turning {
        host.reader_mut().set_opened(message, opened);
    }
    !turning.is_empty()
}

/// Opens up `message` when it is closed, and closes it when it is opened up: its header.
pub(crate) fn turn<H: ReaderHost>(host: &mut H, message: MessageId) {
    let Some(open) = host.selection().open() else { return };
    let Some(fold) = host.store().message(message).map(|m| host.reader().fold(m, open)) else { return };
    match fold {
        Fold::Open => {}
        Fold::OpenedUp => host.reader_mut().set_opened(message, false),
        Fold::Closed => host.reader_mut().set_opened(message, true),
    }
}

#[cfg(test)]
mod tests;
