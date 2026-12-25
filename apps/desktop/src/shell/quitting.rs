//! What the window says as Ore is to quit ([`Quitting`](crate::app::Quitting)): the messages on their way
//! and the files being saved it waits for, and what quitting now does to them; or the messages that can't
//! go yet, and would wait for Ore to be opened again. Not quitting is the default of both: Return and
//! Escape lose nothing.

use ore_ui::widgets::{self, Answer, Confirm};
use ore_ui::{Scheme, format, space};
use rune::{El, Tx, col, row, text};
use rune_kit::{ButtonVariant, Loader};

use crate::App;
use crate::app::{Quitting, Unfinished};

pub(super) fn dialog(s: &App, scheme: &Scheme, layer: &mut Vec<El>) {
    match s.quitting {
        Quitting::Saying => waits(&s.unfinished(), scheme, layer),
        Quitting::Asking => asks(&s.unfinished(), scheme, layer),
        Quitting::No | Quitting::Waiting { .. } | Quitting::Failed | Quitting::Now => {}
    }
}

/// What Ore waits for.
fn waits(unfinished: &Unfinished, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    let names: Vec<String> = unfinished.sending.iter().chain(&unfinished.saving).cloned().collect();
    let under_way = row()
        .gap(space::SM)
        .center_y()
        .child(Loader::new().size(space::MD).build(k))
        .child(line(format::quoted(&names), scheme).shrink());
    let body = col().gap(space::SM).child(under_way).child(line(lost_by_quitting(unfinished), scheme));
    confirm("quit-waits", title(unfinished), body, "Quit Now", scheme, layer);
}

/// Whether to quit with messages that can't go yet.
fn asks(unfinished: &Unfinished, scheme: &Scheme, layer: &mut Vec<El>) {
    let Asks { title, body } = asked(&unfinished.waiting);
    confirm("quit-asks", title, col().child(line(body, scheme)), "Quit Anyway", scheme, layer);
}

/// The dialog `key` says `body` in, with a way to quit all the same, which `goes` names, and one not to.
fn confirm(key: &'static str, title: String, body: El, goes: &'static str, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    Confirm {
        key,
        title,
        body: Some(widgets::dialog_body(k, body)),
        go: Answer { says: goes, key: "quit-now", variant: ButtonVariant::Danger },
        stay: Answer { says: "Don’t Quit", key: "quit-stay", variant: ButtonVariant::Submit },
        stay_first: false,
    }
    .build(k, |s: &mut App, tx: &mut Tx| s.quit_now(tx), |s: &mut App, tx: &mut Tx| s.stay(tx), layer);
}

fn line(said: String, scheme: &Scheme) -> El {
    text(said).font(scheme.kit.ty.ui).color(scheme.kit.c.text_base).wrap()
}

/// A question, and what the answer rests on.
#[derive(Debug, PartialEq, Eq)]
struct Asks {
    title: String,
    body: String,
}

/// What is asked about the messages by the subjects `waiting`, which can't go yet, or may not have gone.
fn asked(waiting: &[String]) -> Asks {
    let names = format::quoted(waiting);
    match waiting.len() {
        1 => Asks {
            title: "Quit before your message is sent?".to_owned(),
            body: format!("{names} waits in the Outbox, and Ore can’t send it until you open Ore again."),
        },
        count => Asks {
            title: format!("Quit before {count} messages are sent?"),
            body: format!("{names} wait in the Outbox, and Ore can’t send them until you open Ore again."),
        },
    }
}

/// What Ore does before it quits.
fn title(Unfinished { sending, saving, .. }: &Unfinished) -> String {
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
fn lost_by_quitting(Unfinished { sending, saving, .. }: &Unfinished) -> String {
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
