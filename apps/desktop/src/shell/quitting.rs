//! What the window says while Ore waits to quit ([`Quitting`](crate::app::Quitting)): the messages
//! on their way and the files being saved, what quitting now does to them, and the two ways out of
//! the wait. Not quitting is the emphasised one: Return and Escape lose nothing.

use ore_ui::{Scheme, format, space, widgets};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Loader};

use crate::App;
use crate::app::Unfinished;

pub(super) fn dialog(s: &App, scheme: &Scheme, layer: &mut Vec<El>) {
    if !s.quitting.is_saying() {
        return;
    }
    let k = &scheme.kit;
    let unfinished = s.unfinished();
    let names: Vec<String> = unfinished.sending.iter().chain(&unfinished.saving).cloned().collect();
    let said = |line: String| text(line).font(k.ty.ui).color(k.c.text_base).wrap();
    let under_way = row()
        .gap(space::SM)
        .center_y()
        .child(Loader::new().size(space::MD).build(k))
        .child(said(format::quoted(&names)).shrink());
    let body = col().gap(space::SM).child(under_way).child(said(lost_by_quitting(&unfinished)));
    let footer = row()
        .gap(space::SM)
        .child(
            Button::new("Quit Now")
                .variant(ButtonVariant::Danger)
                .on_press(|s: &mut App, tx: &mut Tx| s.quit_now(tx))
                .build(k)
                .key("quit-now"),
        )
        .child(
            Button::new("Don’t Quit")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut App, tx: &mut Tx| s.stay(tx))
                .build(k)
                .key("quit-stay")
                .default_button()
                .autofocus(),
        );
    Dialog::new("quit-waits", title(&unfinished))
        .child(widgets::dialog_body(k, body))
        .footer(footer)
        .fit()
        .open(true)
        .on_close_tx(|s: &mut App, tx: &mut Tx| s.stay(tx))
        .build(k, layer);
}

/// What Ore does before it quits.
fn title(Unfinished { sending, saving }: &Unfinished) -> String {
    let doing = match (sending.len(), saving.len()) {
        (1, 0) => "Sending your message".to_owned(),
        (messages, 0) => format!("Sending {messages} messages"),
        (0, 1) => "Saving your file".to_owned(),
        (0, files) => format!("Saving {files} files"),
        _ => "Finishing up".to_owned(),
    };
    format!("{doing} before quitting…")
}

/// What becomes of them when Ore quits at once.
fn lost_by_quitting(Unfinished { sending, saving }: &Unfinished) -> String {
    let sent = match sending.len() {
        0 => None,
        1 => Some("your message may not be sent, and waits in the Outbox"),
        _ => Some("your messages may not be sent, and wait in the Outbox"),
    };
    let saved = match saving.len() {
        0 => None,
        1 => Some("your file isn’t saved"),
        _ => Some("your files aren’t saved"),
    };
    let lost: Vec<&str> = sent.into_iter().chain(saved).collect();
    format!("If you quit now, {}.", lost.join(", and "))
}

#[cfg(test)]
mod tests;
