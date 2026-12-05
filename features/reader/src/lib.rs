//! The reader: the selected message's header and body, and the actions on it (archive, read
//! state, flag). Actions are [`MailIntent`]s handed to [`ReaderHost::apply`]; the reader never
//! changes mail itself.

#![forbid(unsafe_code)]

use ore_core::{MailIntent, MailStore, Message, MessageId};
use ore_ui::{Scheme, format, icons, space, widgets};
use rune::{El, Icon, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

/// What the reader needs from the app that embeds it.
pub trait ReaderHost: 'static {
    fn store(&self) -> &MailStore;
    fn selected_message(&self) -> Option<MessageId>;
    fn apply(&mut self, intent: MailIntent, tx: &mut Tx);
}

pub fn view<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Some(m) = selected(host) else {
        return widgets::empty_state(k, "No message selected", "Choose a message from the list to read it here.");
    };
    let c = &k.c;
    let subject = if m.subject.trim().is_empty() { "(No subject)" } else { m.subject.as_str() };
    let sender = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(text(m.from.display_name().to_owned()).font(k.ty.ui_medium).color(c.text_base).truncate().shrink())
        .child(text(format!("<{}>", m.from.email)).font(k.ty.small).color(c.text_muted).truncate().grow(1.0))
        .child(text(format::long_date(m.received)).font(k.ty.small).color(c.text_muted));
    let header = col()
        .key("reader-header")
        .w_full()
        .gap(space::SM)
        .child(text(subject.to_owned()).key("reader-subject").font(k.ty.body_medium).color(c.text_base).wrap())
        .child(sender);
    let body = text(m.body.clone()).key("reader-body").font(k.ty.body).color(c.text_base).wrap().selectable(true);

    col().key("reader").w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(
        col()
            .w_full()
            .padding(space::LG)
            .gap(space::MD)
            .child(header)
            .child(el().w_full().h(1.0).fill(c.border_muted))
            .child(body),
    )
}

/// The toolbar's buttons for the selected message; nothing when no message is selected.
pub fn actions<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Some(m) = selected(host) else { return row() };
    let id = m.id;
    let (read, flagged) = (m.read, m.flagged);
    row()
        .key("reader-actions")
        .gap(space::XS)
        .center_y()
        .child(action::<H>(k, "archive", &icons::ARCHIVE, "Archive", MailIntent::Archive { message: id }))
        .child(action::<H>(
            k,
            "read",
            &icons::UNREAD,
            if read { "Mark as unread" } else { "Mark as read" },
            MailIntent::SetRead { message: id, read: !read },
        ))
        .child(action::<H>(
            k,
            "flag",
            if flagged { &icons::FLAG_FILLED } else { &icons::FLAG },
            if flagged { "Unflag" } else { "Flag" },
            MailIntent::SetFlagged { message: id, flagged: !flagged },
        ))
}

fn action<H: ReaderHost>(k: &Kit, key: &str, glyph: &'static Icon, label: &str, intent: MailIntent) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .label(label)
        .on_press_tx(move |host: &mut H, tx: &mut Tx| host.apply(intent, tx))
        .build(k)
        .key(format!("reader-{key}"))
}

fn selected<H: ReaderHost>(host: &H) -> Option<&Message> {
    host.selected_message().and_then(|id| host.store().message(id))
}
