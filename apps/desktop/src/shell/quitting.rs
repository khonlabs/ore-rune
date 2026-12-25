//! What the window says as Ore is to quit ([`Quitting`](crate::app::Quitting)): the messages on their way,
//! the copies going to Sent and the files being saved it waits for, and what quitting now does to them; or
//! the messages that can't go yet, and what each waits for, or that nothing can be saved. Not quitting is the
//! default of both: Return and Escape lose nothing.

use ore_ui::widgets::{self, Answer, Confirm};
use ore_ui::{Scheme, format, space};
use rune::{El, Tx, col, row, text};
use rune_kit::{ButtonVariant, Loader};

use crate::App;
use crate::app::{Quitting, Unfinished, Until};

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
    let Unfinished { sending, filing, saving, .. } = unfinished;
    let names: Vec<&str> = [sending, filing, saving].into_iter().flatten().map(String::as_str).collect();
    let under_way = row()
        .gap(space::SM)
        .center_y()
        .child(Loader::new().size(space::MD).build(k))
        .child(line(format::quoted(&names), scheme).shrink());
    let body = col().gap(space::SM).child(under_way).child(line(cut_short(unfinished), scheme));
    confirm("quit-waits", title(unfinished), body, "Quit Now", scheme, layer);
}

/// Whether to quit all the same.
fn asks(unfinished: &Unfinished, scheme: &Scheme, layer: &mut Vec<El>) {
    let Asks { title, body } = asked(unfinished);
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

/// What is asked before quitting leaves messages behind, or loses what can't be saved.
fn asked(unfinished: &Unfinished) -> Asks {
    let Unfinished { sending, waiting, is_unsaved, .. } = unfinished;
    if *is_unsaved {
        return unsaved(unfinished);
    }
    let that_are = |until: Until| -> Vec<&str> {
        waiting.iter().filter(|left| left.until == until).map(|left| left.subject.as_str()).collect()
    };
    let title = match sending.len() + waiting.len() {
        1 => "Quit with a message in the Outbox?".to_owned(),
        count => format!("Quit with {count} messages in the Outbox?"),
    };
    // One that waited is tried again meanwhile, as its time comes.
    let sending: Vec<&str> = sending.iter().map(String::as_str).collect();
    let body = [
        said(
            &sending,
            "is on its way now, and may not go if you quit",
            "are on their way now, and may not go if you quit",
        ),
        said(
            &that_are(Until::Tried),
            "hasn’t been sent, and Ore can’t send it until you open Ore again",
            "haven’t been sent, and Ore can’t send them until you open Ore again",
        ),
        said(
            &that_are(Until::SignedIn),
            "hasn’t been sent, and waits for you to reconnect its account",
            "haven’t been sent, and wait for you to reconnect their account",
        ),
        said(
            &that_are(Until::FoundOut),
            "may not have been sent, and Ore can’t find out until you open Ore again",
            "may not have been sent, and Ore can’t find out until you open Ore again",
        ),
    ];
    Asks { title, body: body.into_iter().flatten().collect::<Vec<_>>().join(" ") }
}

/// “Contract” `one`, or “Contract” and “Lunch” `more`, as a sentence; none of no message.
fn said(subjects: &[&str], one: &str, more: &str) -> Option<String> {
    let says = if subjects.len() == 1 { one } else { more };
    (!subjects.is_empty()).then(|| format!("{} {says}.", format::quoted(subjects)))
}

/// What is asked while the disk can't be written to.
fn unsaved(Unfinished { sending, waiting, .. }: &Unfinished) -> Asks {
    let unsent: Vec<&str> =
        sending.iter().map(String::as_str).chain(waiting.iter().map(|left| left.subject.as_str())).collect();
    let lost = said(
        &unsent,
        "isn’t sent if you quit, and may be lost, with what you changed last",
        "aren’t sent if you quit, and may be lost, with what you changed last",
    );
    let lost = lost.unwrap_or_else(|| "What you changed last is lost if you quit.".to_owned());
    Asks {
        title: "Quit without saving?".to_owned(),
        body: format!("Ore can’t save anything on this computer right now. {lost}"),
    }
}

/// What Ore does before it quits.
fn title(Unfinished { sending, filing, saving, .. }: &Unfinished) -> String {
    let doing = match (sending.len(), filing.len(), saving.len()) {
        (1, 0, 0) => "Sending your message".to_owned(),
        (messages, 0, 0) => format!("Sending {messages} messages"),
        (0, 1, 0) => "Copying your message to Sent".to_owned(),
        (0, messages, 0) => format!("Copying {messages} messages to Sent"),
        (0, 0, 1) => "Saving your file".to_owned(),
        (0, 0, files) => format!("Saving {files} files"),
        _ => "Finishing up".to_owned(),
    };
    format!("{doing} before quitting…")
}

/// What becomes of them when Ore quits at once.
fn cut_short(Unfinished { sending, filing, saving, .. }: &Unfinished) -> String {
    let said = |names: &[String], one: &'static str, more: &'static str| match names.len() {
        0 => None,
        1 => Some(one),
        _ => Some(more),
    };
    let sent = said(
        sending,
        "your message may not be sent, and waits in the Outbox",
        "your messages may not be sent, and wait in the Outbox",
    );
    let copied = said(
        filing,
        "the message you sent is copied to Sent when you open Ore again",
        "the messages you sent are copied to Sent when you open Ore again",
    );
    let saved = said(saving, "your file isn’t saved", "your files aren’t saved");
    let becomes: Vec<&str> = [sent, copied, saved].into_iter().flatten().collect();
    format!("If you quit now, {}.", becomes.join(", and "))
}

#[cfg(test)]
mod tests;
