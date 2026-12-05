//! One message of a conversation: in full, or as one line to open it up by.

use ore_core::{Address, Attachment, Body, Message};
use ore_ui::{Scheme, format, icons, space};
use rune::{El, Tx, col, icon, row, text};

use crate::ReaderHost;

/// `message` in full: who sent it to whom and when, what it says, and its files. `collapsible`
/// makes the header close it again.
pub(crate) fn full<H: ReaderHost>(message: &Message, body: Option<&Body>, collapsible: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let id = message.id;
    let mut sender = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(text(message.from.display_name().to_owned()).font(k.ty.ui_medium).color(c.text_base).truncate().shrink())
        .child(text(format!("<{}>", message.from.email)).font(k.ty.small).color(c.text_muted).truncate().grow(1.0))
        .child(text(format::long_date(message.received)).font(k.ty.small).color(c.text_muted));
    if collapsible {
        sender = k.interactive(sender.on_press_tx(move |host: &mut H, _: &mut Tx| host.reader_mut().toggle(id)));
    }
    let mut header = col().w_full().gap(space::XS).child(sender);
    if let Some(recipients) = recipients(message) {
        header = header.child(text(recipients).font(k.ty.small).color(c.text_muted).wrap());
    }

    // Until the body is fetched, its first lines stand in for it.
    let content = body.map_or(message.preview.as_str(), |b| b.plain.as_str());
    let mut card =
        col().key(format!("reader-message-{}", id.0)).w_full().py(space::MD).gap(space::MD).child(header).child(
            text(content.to_owned())
                .key(format!("reader-body-{}", id.0))
                .font(k.ty.body)
                .color(c.text_base)
                .wrap()
                .selectable(true),
        );
    let files: Vec<&Attachment> = message.files().collect();
    if !files.is_empty() {
        card = card.child(attachments(&files, scheme));
    }
    card
}

/// `message` as one line: sender, the start of what it says, and when. Pressing it opens it up.
pub(crate) fn summary<H: ReaderHost>(message: &Message, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let id = message.id;
    let line = row()
        .key(format!("reader-message-{}", id.0))
        .w_full()
        .py(space::MD)
        .gap(space::SM)
        .center_y()
        .role("button")
        .label(format!("Show message from {}", message.from.display_name()))
        .child(text(message.from.display_name().to_owned()).font(k.ty.ui_medium).color(c.text_base).truncate().shrink())
        .child(text(message.preview.clone()).font(k.ty.small).color(c.text_muted).truncate().grow(1.0))
        .child(text(format::long_date(message.received)).font(k.ty.small).color(c.text_muted))
        .on_press_tx(move |host: &mut H, _: &mut Tx| host.reader_mut().toggle(id));
    k.interactive(line)
}

/// "To: Ploy, Mika · Cc: Anan", or `None` when it went to no one listed.
fn recipients(message: &Message) -> Option<String> {
    let names = |list: &[Address]| list.iter().map(Address::display_name).collect::<Vec<_>>().join(", ");
    let parts: Vec<String> = [("To", &message.to), ("Cc", &message.cc)]
        .into_iter()
        .filter(|(_, list)| !list.is_empty())
        .map(|(label, list)| format!("{label}: {}", names(list)))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn attachments(files: &[&Attachment], scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let c = &k.c;
    let chips = files.iter().map(|file| {
        row()
            .gap(space::XS)
            .center_y()
            .px(space::SM)
            .py(space::XS)
            .radius(k.radius.md)
            .border(1.0, c.border_muted)
            .label(format!("{}, {}", file.name, format::file_size(file.size)))
            .child(icon(&icons::PAPERCLIP, 12.0).color(c.text_muted))
            .child(text(file.name.clone()).font(k.ty.small).color(c.text_base).truncate().shrink())
            .child(text(format::file_size(file.size)).font(k.ty.small).color(c.text_muted))
    });
    row().w_full().gap(space::SM).flex_wrap().children(chips)
}
