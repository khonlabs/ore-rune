use ore_core::search::word_ranges;
use ore_core::{Message, MessageId, Timestamp};
use ore_ui::{Scheme, format, icons, space, widgets};
use rune::{El, Tx, col, el, icon, row, text};

use crate::search::Marks;
use crate::{MessageListHost, ROW_HEIGHT, rows};

/// The row's key in the virtual list: stable for the message wherever it sits.
pub(crate) fn key(id: MessageId) -> String {
    format!("message-{}", id.0)
}

/// What a search result marks: the words of each part in bold, and the excerpt of the body
/// where it has them, once cut, in place of the preview.
struct Found<'a> {
    marks: &'a Marks,
    excerpt: Option<&'a str>,
}

/// Row `i`. A virtual row is built lazily, so it looks its message up again rather than trusting
/// what the list saw when it was laid out.
pub(crate) fn build<H: MessageListHost>(host: &H, i: usize, scheme: &Scheme, now: Timestamp) -> El {
    let store = host.store();
    let Some(message) = rows(host).get(i).and_then(|id| store.message(*id)) else {
        return el().h(ROW_HEIGHT);
    };
    let list = host.message_list();
    let found = list
        .search
        .shown()
        .map(|found| Found { marks: &found.marks, excerpt: list.excerpts.get(&found.marks.body, message.id) });
    let selected = host.selected_message() == Some(message.id);
    content::<H>(message, found, selected, scheme, now)
}

fn content<H: MessageListHost>(
    m: &Message,
    found: Option<Found>,
    selected: bool,
    scheme: &Scheme,
    now: Timestamp,
) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let sender = m.from.display_name();
    let subject = m.display_subject();
    let body = found.as_ref().and_then(|found| found.excerpt).unwrap_or(&m.preview);
    let marked = |words: fn(&Marks) -> &[String], line: &str| {
        let marks = found.as_ref().map(|found| word_ranges(words(found.marks), line)).unwrap_or_default();
        widgets::marked_text(line.to_owned(), &marks)
    };

    let mut top = row().w_full().gap(space::XS).center_y().child(
        marked(|marks| &marks.sender, sender)
            .font(if m.is_read() { k.ty.ui } else { k.ty.ui_medium })
            .color(c.text_base)
            .truncate()
            .grow(1.0),
    );
    if m.has_files() {
        top = top.child(icon(&icons::PAPERCLIP, 12.0).color(c.text_muted).label("Has attachments"));
    }
    if m.is_flagged() {
        top = top.child(icon(&icons::FLAG_FILLED, 12.0).color(scheme.signal).label("Flagged"));
    }
    top = top.child(text(format::short_date(m.received, now)).font(k.ty.small).color(c.text_muted));

    let lines = col()
        .grow(1.0)
        .shrink()
        .child(top)
        .child(marked(|marks| &marks.subject, subject).font(k.ty.ui).color(c.text_base).truncate())
        .child(marked(|marks| &marks.body, body).font(k.ty.small).color(c.text_muted).truncate());

    let marker = if m.is_read() { widgets::dot_space() } else { widgets::unread_dot(scheme.signal).label("Unread") };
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
