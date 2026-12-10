//! Summarize: the open conversation summed up by the assistant, in a card above it.
//!
//! A summary reads the whole conversation, as a transcript does: asked for one, the reader shows
//! every body to the app until each has come, or is not to be had ([`poll`]), then hands the
//! conversation, written out, to the host to ask the model ([`ReaderHost::summarize`]). The answer
//! comes back by the request it went as ([`summarized`]); one to a conversation the person has
//! since left, or a summary they put away, is let go. Leaving the conversation forgets its summary.
//!
//! A summary is where questions start: Ask a Follow-Up takes it to the assistant's chat beside
//! the mail, as the first thing said there ([`ReaderHost::follow_up`]), and the card goes.

use ore_ai::{AskId, Block, Failure, Offer, Text};
use ore_core::MessageId;
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::transcript::written;
use crate::{ReaderHost, Reading};

/// Where the summary of the open conversation stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Summary {
    /// None asked.
    #[default]
    Idle,
    /// Asked for on the conversation of this message, the one open: its bodies are on their way.
    Gathering(MessageId),
    /// The conversation went to the model as this request.
    Asking(AskId),
    /// What the model made of it.
    Shown(Text),
    /// Why there is none.
    Failed(Failure),
}

/// What happens to a summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The person asked for the conversation of this message, the one open.
    Asked(MessageId),
    /// A look at how the bodies stand: the message open now, and whether its conversation's bodies
    /// have all come or are not to be had.
    Looked { open: Option<MessageId>, settled: bool },
    /// The conversation went to the model as this request.
    Sent(AskId),
    /// The model's answer to this request came.
    Came(AskId, Result<String, Failure>),
    /// The person put the summary away, or stopped waiting for it.
    Closed,
}

/// What the caller does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Ask the model to sum up the conversation of this message, the one open.
    Ask(MessageId),
}

/// Moves `state` on by `event`: the effect for the caller, and whether what shows changed.
pub(crate) fn step(state: &mut Summary, event: Event) -> (Effect, bool) {
    match (&*state, event) {
        (_, Event::Asked(open)) => {
            *state = Summary::Gathering(open);
            (Effect::None, true)
        }
        (Summary::Gathering(asked), Event::Looked { open, settled }) => {
            let asked = *asked;
            if open != Some(asked) {
                // Another message opened, or none: the summary asked for is no longer wanted.
                *state = Summary::Idle;
                (Effect::None, true)
            } else if settled {
                (Effect::Ask(asked), false)
            } else {
                (Effect::None, false)
            }
        }
        (Summary::Gathering(_), Event::Sent(ask)) => {
            *state = Summary::Asking(ask);
            (Effect::None, true)
        }
        (Summary::Asking(awaited), Event::Came(ask, answer)) if *awaited == ask => {
            *state = match answer {
                Ok(answer) => match Text::parse(&answer) {
                    text if text.is_empty() => Summary::Failed(Failure::Empty),
                    text => Summary::Shown(text),
                },
                Err(why) => Summary::Failed(why),
            };
            (Effect::None, true)
        }
        (Summary::Idle, Event::Closed) => (Effect::None, false),
        (_, Event::Closed) => {
            *state = Summary::Idle;
            (Effect::None, true)
        }
        (_, Event::Looked { .. } | Event::Sent(_) | Event::Came(..)) => (Effect::None, false),
    }
}

/// Asks for the open conversation's summary: at once when every body is here, else once they
/// have come ([`poll`]). False when no message is open, or the assistant isn't ready.
pub fn summarize<H: ReaderHost>(host: &mut H) -> bool {
    let Some(open) = host.selection().open() else { return false };
    if host.store().message(open).is_none() || host.assistant().offer() != Offer::Ready {
        return false;
    }
    step(&mut host.reader_mut().summary, Event::Asked(open));
    poll(host);
    true
}

/// Sums up the open conversation, or, while the assistant isn't set up, sends the person to finish
/// setting it up. False when it does nothing: no message open, or no provider chosen.
pub(crate) fn ask_or_set_up<H: ReaderHost>(host: &mut H) -> bool {
    match host.assistant().offer() {
        Offer::Off => false,
        Offer::Unready => {
            host.set_up_assistant();
            true
        }
        Offer::Ready => summarize(host),
    }
}

/// Whether Summarize is offered: a message is open, and the person chose a provider.
pub(crate) fn offered<H: ReaderHost>(host: &H) -> bool {
    host.assistant().offer() != Offer::Off && host.selection().open().is_some()
}

/// Asks the model once the bodies the summary needs have all come; drops it when another message
/// opened. The app calls it each time it polls. True when what the reader shows changed.
pub fn poll<H: ReaderHost>(host: &mut H) -> bool {
    let Summary::Gathering(asked) = host.reader().summary else { return false };
    let open = host.selection().open();
    let settled = host.store().conversation(asked).into_iter().all(|id| !matches!(host.reading(id), Reading::Pending));
    match step(&mut host.reader_mut().summary, Event::Looked { open, settled }) {
        (Effect::None, changed) => changed,
        (Effect::Ask(open), _) => {
            let ask = host.summarize(written(host, open));
            step(&mut host.reader_mut().summary, Event::Sent(ask)).1
        }
    }
}

/// The model's answer to `ask`, a summary asked for. True when what the reader shows changed: an
/// answer to a summary no longer awaited changes nothing.
pub fn summarized<H: ReaderHost>(host: &mut H, ask: AskId, answer: Result<String, Failure>) -> bool {
    step(&mut host.reader_mut().summary, Event::Came(ask, answer)).1
}

/// Whether the reader shows the whole conversation of `open` for a summary.
pub(crate) fn gathering<H: ReaderHost>(host: &H, open: MessageId) -> bool {
    host.reader().summary == Summary::Gathering(open)
}

/// The button that sums the conversation up, or that finishes setting the assistant up; none while
/// the person chose no provider.
pub(crate) fn button<H: ReaderHost>(host: &H, k: &Kit) -> Option<El> {
    let ready = match host.assistant().offer() {
        Offer::Off => return None,
        Offer::Unready => false,
        Offer::Ready => true,
    };
    let help =
        if ready { "Sum up this conversation" } else { "Finish setting up AI in Settings to sum up conversations" };
    let button = IconButton::new(&icons::SPARKLES)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Summarize")
        .help(help)
        .on_press(|host: &mut H| {
            ask_or_set_up(host);
        })
        .build(k)
        .key("reader-summarize");
    Some(button)
}

/// The summary, above the conversation: on its way, what the model made of it, or why there is
/// none; nothing while none is asked.
pub(crate) fn card<H: ReaderHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let (body, copy) = match &host.reader().summary {
        Summary::Idle => return None,
        Summary::Gathering(_) | Summary::Asking(_) => (waiting(k), None),
        Summary::Shown(summary) => {
            let shown = col().w_full().gap(space::SM).child(blocks(summary, k)).child(follow_up::<H>(k));
            (shown, Some(summary.plain()))
        }
        Summary::Failed(why) => (failed::<H>(why, k), None),
    };
    let mut tools = row().gap(space::XS).center_y();
    if let Some(plain) = copy {
        tools = tools.child(
            IconButton::new(&icons::DUPLICATE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label("Copy Summary")
                .help("Copy the summary")
                .on_press(move |_: &mut H, tx: &mut Tx| tx.copy(plain.clone()))
                .build(k)
                .key("reader-summary-copy"),
        );
    }
    tools = tools.child(
        IconButton::new(&icons::CLOSE)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label("Close Summary")
            .help("Close the summary")
            .on_press(|host: &mut H| {
                step(&mut host.reader_mut().summary, Event::Closed);
            })
            .build(k)
            .key("reader-summary-close"),
    );
    let title = row()
        .gap(space::XS)
        .center_y()
        .grow(1.0)
        .child(icon(&icons::SPARKLES, 16.0).color(k.c.icon_muted))
        .child(text("Summary").font(k.ty.small_medium).color(k.c.text_muted));
    let header = row().w_full().gap(space::SM).center_y().child(title).child(tools);
    let card = col()
        .key("reader-summary")
        .w_full()
        .gap(space::SM)
        .padding(space::MD)
        .radius(k.radius.lg)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_muted)
        .role("region")
        .label("Summary")
        .child(header)
        .child(body);
    Some(col().w_full().px(space::SM).child(card))
}

/// The button that goes on from the summary in the assistant's chat, where the person asks about
/// the conversation further; the card goes, the summary being there now.
fn follow_up<H: ReaderHost>(k: &Kit) -> El {
    let button = Button::new("Ask a Follow-Up")
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .help("Ask the assistant about this conversation")
        .on_press(|host: &mut H| {
            let Summary::Shown(summary) = &host.reader().summary else { return };
            let summary = summary.markdown();
            step(&mut host.reader_mut().summary, Event::Closed);
            host.follow_up(summary);
        })
        .build(k)
        .key("reader-summary-follow-up");
    row().w_full().child(button)
}

fn waiting(k: &Kit) -> El {
    row()
        .key("reader-summary-waiting")
        .gap(space::SM)
        .center_y()
        .child(Loader::new().size(space::MD).color(k.c.icon_faint).build(k))
        .child(text("Summarizing…").font(k.ty.ui).color(k.c.text_muted))
}

/// What the model made of the conversation, block by block.
fn blocks(summary: &Text, k: &Kit) -> El {
    let line = |words: &str| widgets::selectable(k, text(words.to_owned()).font(k.ty.ui).color(k.c.text_base).wrap());
    let shown = summary.blocks().iter().map(|block| match block {
        Block::Paragraph(words) => line(words),
        // Set apart from what comes before it.
        Block::Heading(words) => {
            widgets::selectable(k, text(words.clone()).font(k.ty.ui_medium).color(k.c.text_base).wrap())
                .role("heading")
                .pt(space::XS)
        }
        Block::Item { number, text: words } => {
            let mark = number.map_or_else(|| "•".to_owned(), |number| format!("{number}."));
            row()
                .w_full()
                .gap(space::SM)
                .child(text(mark).font(k.ty.ui).color(k.c.text_muted))
                .child(line(words).grow(1.0).min_w(0.0))
        }
    });
    col().key("reader-summary-text").w_full().gap(space::XS).children(shown)
}

/// Why there is no summary, and what the person can do: ask again, or set the assistant right.
fn failed<H: ReaderHost>(why: &Failure, k: &Kit) -> El {
    let mut actions = row().gap(space::SM);
    if why.needs_setup() {
        actions = actions.child(
            Button::new("Open Settings")
                .control_size(ControlSize::Small)
                .on_press(|host: &mut H| host.set_up_assistant())
                .build(k)
                .key("reader-summary-settings"),
        );
    }
    actions = actions.child(
        Button::new("Try Again")
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .on_press(|host: &mut H| {
                summarize(host);
            })
            .build(k)
            .key("reader-summary-again"),
    );
    col()
        .w_full()
        .gap(space::SM)
        .child(text(why.to_string()).key("reader-summary-failed").font(k.ty.ui).color(k.c.text_muted).wrap())
        .child(actions)
}

#[cfg(test)]
mod tests;
