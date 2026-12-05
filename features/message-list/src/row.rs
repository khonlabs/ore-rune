use ore_core::{MailboxId, Message, MessageId, Timestamp};
use ore_ui::{Scheme, format, icons, space, widgets};
use rune::{El, Tx, col, el, icon, row, text};

use crate::{MessageListHost, ROW_HEIGHT};

/// The row's key in the virtual list: stable for the message wherever it sits.
pub(crate) fn key(id: MessageId) -> String {
    format!("message-{}", id.0)
}

/// Row `i` of `mailbox`. A virtual row is built lazily, so it looks its message up again rather
/// than trusting what the list saw when it was laid out.
pub(crate) fn build<H: MessageListHost>(host: &H, mailbox: MailboxId, i: usize, scheme: &Scheme, now: Timestamp) -> El {
    let store = host.store();
    let Some(message) = store.messages_in(mailbox).get(i).and_then(|id| store.message(*id)) else {
        return el().h(ROW_HEIGHT);
    };
    let selected = host.selected_message() == Some(message.id);
    content::<H>(message, selected, scheme, now)
}

fn content<H: MessageListHost>(m: &Message, selected: bool, scheme: &Scheme, now: Timestamp) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let sender = m.from.display_name();
    let subject = if m.subject.trim().is_empty() { "(No subject)" } else { m.subject.as_str() };

    let mut top = row().w_full().gap(space::XS).center_y().child(
        text(sender.to_owned())
            .font(if m.read { k.ty.ui } else { k.ty.ui_medium })
            .color(c.text_base)
            .truncate()
            .grow(1.0),
    );
    if m.flagged {
        top = top.child(icon(&icons::FLAG_FILLED, 12.0).color(scheme.signal).label("Flagged"));
    }
    top = top.child(text(format::short_date(m.received, now)).font(k.ty.small).color(c.text_muted));

    let lines = col()
        .grow(1.0)
        .shrink()
        .child(top)
        .child(text(subject.to_owned()).font(k.ty.ui).color(c.text_base).truncate())
        .child(text(m.preview.clone()).font(k.ty.small).color(c.text_muted).truncate());

    let marker = if m.read { widgets::dot_space() } else { widgets::unread_dot(scheme.signal).label("Unread") };
    let id = m.id;
    let mut r = row()
        .w_full()
        .h(ROW_HEIGHT)
        .px(space::SM)
        .py(space::SM)
        .gap(space::SM)
        .radius(k.radius.md)
        .role("option")
        .label(format!("{sender}, {subject}"))
        .child(col().h(space::MD).center().child(marker))
        .child(lines)
        .on_press_tx(move |host: &mut H, tx: &mut Tx| host.select_message(id, tx));
    r = k.interactive(r);
    if selected {
        r = r.fill(c.pressed);
    }
    r
}
