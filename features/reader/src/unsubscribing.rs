//! Unsubscribe, as Gmail offers it: a quiet button beside a list's sender, once the message's body
//! has come and its header names a way to leave the list ([`ReaderHost::unsubscribe`]). It asks
//! first, naming the sender and what will happen, and Cancel is the default; Unsubscribe hands the
//! message to the host ([`ReaderHost::unsubscribe_from`]), which leaves the list the way it names.

use ore_core::{Message, MessageId, Unsubscribe};
use ore_ui::{Scheme, space, widgets};
use rune::{El, Tx, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit};

use crate::{Asking, ReaderHost};

/// The Unsubscribe button beside `message`'s sender, while it has a list to leave.
pub(crate) fn button<H: ReaderHost>(host: &H, message: MessageId, k: &Kit) -> Option<El> {
    host.unsubscribe(message)?;
    let button = Button::new("Unsubscribe")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| host.reader_mut().asking = Some(Asking::Unsubscribe(message)))
        .build(k)
        .key(format!("reader-message-{}-unsubscribe", message.0));
    Some(button)
}

/// The question whether to unsubscribe, while it is asked.
pub(crate) fn dialog<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(Asking::Unsubscribe(id)) = host.reader().asking else { return };
    let (Some(message), Some(way)) = (host.store().message(id), host.unsubscribe(id)) else { return };
    let k = &scheme.kit;
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Submit)
                .on_press(dismiss::<H>)
                .build(k)
                .key("reader-unsubscribe-cancel")
                .default_button()
                .autofocus(),
        )
        .child(
            Button::new("Unsubscribe")
                .on_press(move |host: &mut H, tx: &mut Tx| {
                    dismiss(host);
                    host.unsubscribe_from(id, tx);
                })
                .build(k)
                .key("reader-unsubscribe-confirm"),
        );
    let detail = text(what_happens(message, way)).font(k.ty.ui).color(k.c.text_base).wrap();
    Dialog::new("reader-unsubscribe", format!("Unsubscribe from {}?", message.from.display_name()))
        .child(widgets::dialog_body(k, el().w_full().child(detail)))
        .footer(footer)
        .fit()
        .open(true)
        .on_close(dismiss::<H>)
        .build(k, layer);
}

/// What unsubscribing from `message`'s list `way` does, as the question says it.
pub(crate) fn what_happens(message: &Message, way: &Unsubscribe) -> String {
    let sender = message.from.display_name();
    match way {
        Unsubscribe::OneClick(_) => format!("Ore will ask {sender} to stop sending you messages."),
        Unsubscribe::Mail(_) => format!("Ore will send {sender} a message asking to stop sending you messages."),
        Unsubscribe::Page(link) => {
            format!("Ore will open {sender}’s page to finish unsubscribing: {}.", host_of(link))
        }
    }
}

/// The site `link` is on, as the question names it.
fn host_of(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

fn dismiss<H: ReaderHost>(host: &mut H) {
    host.reader_mut().asking = None;
}

#[cfg(test)]
mod tests;
