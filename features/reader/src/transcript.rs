//! Copy as Markdown: the open conversation as a transcript on the clipboard, oldest first, each
//! message under who sent it and when, saying what it says itself (no history, no signature). And
//! Print All: the open conversation on paper, as the app sets it out ([`ReaderHost::print`]).
//!
//! Either needs every message's body, and the reader has only those it shows: asked for one, it
//! shows the whole conversation's bodies to the app ([`gathering`]) until every one has come, or
//! is not to be had, then copies or prints. The app looks each time it polls ([`poll`]). A body
//! not to be had stands in by its preview.

use ore_core::chat::transcript;
use ore_core::document::{fresh, markdown};
use ore_core::{Message, MessageId};
use ore_ui::format;
use rune::Tx;

use crate::{ReaderHost, Reading, conversation};

/// Where copying or printing the open conversation stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Transcript {
    /// Nothing asked.
    #[default]
    Idle,
    /// Asked for on the conversation of `open`, the message open: its bodies are on their way.
    Gathering { open: MessageId, wanted: Wanted },
}

impl Transcript {
    /// Calls the message it was asked for on as `now` calls it.
    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        if let Self::Gathering { open, .. } = self {
            *open = now(*open);
        }
    }
}

/// What the person asked of the whole conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// Copy as Markdown.
    Copy,
    /// Print All.
    Print,
}

/// What happens to a transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The person asked for the conversation of `open`, as `Wanted`.
    Asked(MessageId, Wanted),
    /// A look at how the bodies stand: the message open now, and whether its conversation's
    /// bodies have all come or are not to be had.
    Looked { open: Option<MessageId>, settled: bool },
}

/// What the caller does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Copy the conversation of this message, the one open.
    Copy(MessageId),
    /// Print the conversation of this message, the one open.
    Print(MessageId),
}

pub(crate) fn step(state: &mut Transcript, event: Event) -> Effect {
    match (*state, event) {
        (_, Event::Asked(open, wanted)) => {
            *state = Transcript::Gathering { open, wanted };
            Effect::None
        }
        (Transcript::Gathering { open: asked, wanted }, Event::Looked { open, settled }) => {
            if open != Some(asked) {
                // Another message opened, or none: what was asked for is no longer wanted.
                *state = Transcript::Idle;
                Effect::None
            } else if settled {
                *state = Transcript::Idle;
                match wanted {
                    Wanted::Copy => Effect::Copy(asked),
                    Wanted::Print => Effect::Print(asked),
                }
            } else {
                Effect::None
            }
        }
        (Transcript::Idle, Event::Looked { .. }) => Effect::None,
    }
}

/// Copies the open conversation as Markdown, at once when every body is here, else once they
/// have come ([`poll`]). False when no message is open.
pub fn copy_as_markdown<H: ReaderHost>(host: &mut H, tx: &mut Tx) -> bool {
    ask(host, Wanted::Copy, tx)
}

/// Prints the open conversation, as Gmail's Print All does: at once when every body is here,
/// else once they have come ([`poll`]). False when no message is open.
pub fn print_all<H: ReaderHost>(host: &mut H, tx: &mut Tx) -> bool {
    ask(host, Wanted::Print, tx)
}

/// Asks for the open conversation whole, as `wanted`. False when no message is open.
fn ask<H: ReaderHost>(host: &mut H, wanted: Wanted, tx: &mut Tx) -> bool {
    let Some(open) = host.selection().open() else { return false };
    if host.store().message(open).is_none() {
        return false;
    }
    step(&mut host.reader_mut().transcript, Event::Asked(open, wanted));
    poll(host, tx);
    true
}

/// Copies or prints what was asked for once its bodies have all come; drops it when another
/// message opened. The app calls it each time it polls. True when what the reader shows changed:
/// the button no longer waits.
pub fn poll<H: ReaderHost>(host: &mut H, tx: &mut Tx) -> bool {
    let Transcript::Gathering { open: asked, .. } = host.reader().transcript else { return false };
    let open = host.selection().open();
    let settled =
        conversation::messages(host, asked).into_iter().all(|id| !matches!(host.reading(id), Reading::Pending));
    match step(&mut host.reader_mut().transcript, Event::Looked { open, settled }) {
        Effect::None => host.reader().transcript == Transcript::Idle,
        Effect::Copy(open) => {
            tx.copy(written(host, open));
            true
        }
        Effect::Print(open) => {
            host.print(conversation::messages(host, open), tx);
            true
        }
    }
}

/// Whether the reader shows the conversation of `open` whole, for a copy or a printout: the
/// toolbar's More shows a loader while it does.
pub(crate) fn gathering<H: ReaderHost>(host: &H, open: MessageId) -> bool {
    matches!(host.reader().transcript, Transcript::Gathering { open: asked, .. } if asked == open)
}

/// The transcript of the conversation of `open`, as it stands.
pub(crate) fn written<H: ReaderHost>(host: &H, open: MessageId) -> String {
    written_of(host, &conversation::messages(host, open))
}

/// The transcript of `messages` alone, as they stand.
pub(crate) fn written_of<H: ReaderHost>(host: &H, messages: &[MessageId]) -> String {
    transcript(host.store(), messages, format::long_date, |message| said(host, message))
}

/// What `message` says itself, as Markdown: its preview while its body can't be had.
fn said<H: ReaderHost>(host: &H, message: &Message) -> String {
    match host.reading(message.id).document() {
        Some(document) => markdown(fresh(document).blocks()),
        None => message.preview.clone(),
    }
}

#[cfg(test)]
mod tests;
