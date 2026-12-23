//! Summarize: the open conversation summed up by the assistant, in a card above it, or one
//! message of it, in a card above what that message says ([`Summed`]). One summary at a time:
//! asking for another takes its place.
//!
//! A summary reads its mail whole, as a transcript does: asked for one, the reader shows the
//! bodies it reads to the app until each has come, or is not to be had ([`poll`]), then hands the
//! mail, written out, to the host to ask the model ([`ReaderHost::summarize`]). The answer comes
//! back by the request it went as ([`summarized`]); one to a conversation the person has since
//! left, or a summary they put away, is let go. Leaving the conversation forgets its summary.
//!
//! A summary is where questions start: Ask a Follow-Up takes it to the assistant's chat beside
//! the mail, as the first thing said there ([`ReaderHost::follow_up`]), and the card goes.

use ore_ai::{AskId, Failure, Offer, Text};
use ore_core::MessageId;
use ore_ui::{Scheme, icons, space};
use rune::{El, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader, MenuItem};

use crate::{ReaderHost, Reading, conversation, transcript, words};

/// What a summary sums up, of the conversation open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Summed {
    /// All of it.
    Conversation,
    /// This message of it alone.
    Message(MessageId),
}

/// Where the summary of the open conversation, or of a message of it, stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Summary {
    /// None asked.
    #[default]
    Idle,
    /// Asked for while message `open` was the one open: the bodies it reads are on their way.
    Gathering { open: MessageId, of: Summed },
    /// The mail went to the model as request `ask`.
    Asking { ask: AskId, of: Summed },
    /// What the model made of it.
    Shown { of: Summed, text: Text },
    /// Why there is none.
    Failed { of: Summed, why: Failure },
}

impl Summary {
    /// What it sums up; nothing while none is asked.
    pub(crate) fn of(&self) -> Option<Summed> {
        match self {
            Self::Idle => None,
            Self::Gathering { of, .. } | Self::Asking { of, .. } | Self::Shown { of, .. } | Self::Failed { of, .. } => {
                Some(*of)
            }
        }
    }

    /// Calls each message as `now` calls it.
    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        if let Self::Gathering { open, .. } = self {
            *open = now(*open);
        }
        match self {
            Self::Gathering { of: Summed::Message(message), .. }
            | Self::Asking { of: Summed::Message(message), .. }
            | Self::Shown { of: Summed::Message(message), .. }
            | Self::Failed { of: Summed::Message(message), .. } => *message = now(*message),
            _ => {}
        }
    }

    fn is_coming(&self) -> bool {
        matches!(self, Self::Gathering { .. } | Self::Asking { .. })
    }
}

/// What happens to a summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The person asked for one `of` the conversation of message `open`, the one open.
    Asked { open: MessageId, of: Summed },
    /// A look at how the bodies stand: the message open now, and whether the bodies the summary
    /// reads have all come or are not to be had.
    Looked { open: Option<MessageId>, settled: bool },
    /// The mail went to the model as this request.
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
    /// Ask the model to sum up `of` the conversation of message `open`, the one open.
    Ask {
        open: MessageId,
        of: Summed,
    },
}

/// Moves `state` on by `event`: the effect for the caller, and whether what shows changed.
pub(crate) fn step(state: &mut Summary, event: Event) -> (Effect, bool) {
    match (&*state, event) {
        (_, Event::Asked { open, of }) => {
            *state = Summary::Gathering { open, of };
            (Effect::None, true)
        }
        (&Summary::Gathering { open: asked, of }, Event::Looked { open, settled }) => {
            if open != Some(asked) {
                // Another message opened, or none: the summary asked for is no longer wanted.
                *state = Summary::Idle;
                (Effect::None, true)
            } else if settled {
                (Effect::Ask { open: asked, of }, false)
            } else {
                (Effect::None, false)
            }
        }
        (&Summary::Gathering { of, .. }, Event::Sent(ask)) => {
            *state = Summary::Asking { ask, of };
            (Effect::None, true)
        }
        (&Summary::Asking { ask: awaited, of }, Event::Came(ask, answer)) if awaited == ask => {
            *state = match answer {
                Ok(answer) => match Text::parse(&answer) {
                    text if text.is_empty() => Summary::Failed { of, why: Failure::Empty },
                    text => Summary::Shown { of, text },
                },
                Err(why) => Summary::Failed { of, why },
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
    ask(host, Summed::Conversation)
}

/// Asks for a summary of `message` alone, one of the open conversation's: in a card above what it
/// says. False as [`summarize`] is.
pub fn summarize_message<H: ReaderHost>(host: &mut H, message: MessageId) -> bool {
    ask(host, Summed::Message(message))
}

/// Asks for a summary `of` the open conversation: at once when the bodies it reads are here, else
/// once they have come ([`poll`]). False when no message is open, the one to sum up isn't of its
/// conversation, or the assistant isn't ready.
fn ask<H: ReaderHost>(host: &mut H, of: Summed) -> bool {
    let Some(open) = host.selection().open() else { return false };
    let known = match of {
        Summed::Conversation => host.store().message(open).is_some(),
        Summed::Message(message) => conversation::messages(host, open).contains(&message),
    };
    if !known || host.assistant().offer() != Offer::Ready {
        return false;
    }
    step(&mut host.reader_mut().summary, Event::Asked { open, of });
    poll(host);
    true
}

/// Sums up `of` the open conversation, or, while the assistant isn't set up, sends the person to
/// finish setting it up. False when it does nothing: no message open, or no provider chosen.
fn ask_or_set_up_for<H: ReaderHost>(host: &mut H, of: Summed) -> bool {
    match host.assistant().offer() {
        Offer::Off => false,
        Offer::Unready => {
            host.set_up_assistant();
            true
        }
        Offer::Ready => ask(host, of),
    }
}

/// Sums up the open conversation, or sends the person to finish setting the assistant up.
pub(crate) fn ask_or_set_up<H: ReaderHost>(host: &mut H) -> bool {
    ask_or_set_up_for(host, Summed::Conversation)
}

/// Sums up `message` alone, or puts its summary away, or stops waiting for it, when it is the
/// one asked for: what its button and its menu's item do.
fn press<H: ReaderHost>(host: &mut H, message: MessageId) {
    if host.reader().summary.of() == Some(Summed::Message(message)) {
        step(&mut host.reader_mut().summary, Event::Closed);
    } else {
        ask_or_set_up_for(host, Summed::Message(message));
    }
}

/// Whether Summarize is offered: a message is open, and the person chose a provider.
pub(crate) fn offered<H: ReaderHost>(host: &H) -> bool {
    host.assistant().offer() != Offer::Off && host.selection().open().is_some()
}

/// Asks the model once the bodies the summary needs have all come; drops it when another message
/// opened. The app calls it each time it polls. True when what the reader shows changed.
pub fn poll<H: ReaderHost>(host: &mut H) -> bool {
    let Summary::Gathering { open: asked, of } = host.reader().summary else { return false };
    let open = host.selection().open();
    let settled = read(host, asked, of).into_iter().all(|id| !matches!(host.reading(id), Reading::Pending));
    match step(&mut host.reader_mut().summary, Event::Looked { open, settled }) {
        (Effect::None, changed) => changed,
        (Effect::Ask { open, of }, _) => {
            let mail = match of {
                Summed::Conversation => transcript::written(host, open),
                Summed::Message(message) => transcript::written_of(host, &[message]),
            };
            let ask = host.summarize(mail);
            step(&mut host.reader_mut().summary, Event::Sent(ask)).1
        }
    }
}

/// The messages a summary `of` the conversation of `open` reads.
fn read<H: ReaderHost>(host: &H, open: MessageId, of: Summed) -> Vec<MessageId> {
    match of {
        Summed::Conversation => conversation::messages(host, open),
        Summed::Message(message) => vec![message],
    }
}

/// The model's answer to `ask`, a summary asked for. True when what the reader shows changed: an
/// answer to a summary no longer awaited changes nothing.
pub fn summarized<H: ReaderHost>(host: &mut H, ask: AskId, answer: Result<String, Failure>) -> bool {
    step(&mut host.reader_mut().summary, Event::Came(ask, answer)).1
}

/// The messages the reader shows in full for a summary asked for on `open`, whose bodies are on
/// their way: none while no summary waits for any.
pub(crate) fn gathering<H: ReaderHost>(host: &H, open: MessageId) -> Vec<MessageId> {
    match host.reader().summary {
        Summary::Gathering { open: asked, of } if asked == open => read(host, open, of),
        _ => Vec::new(),
    }
}

/// The toolbar's button that sums the conversation up, or that finishes setting the assistant up;
/// none while the person chose no provider.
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
        .label("Summarize")
        .help(help)
        .on_press(|host: &mut H| {
            ask_or_set_up(host);
        })
        .build(k)
        .key("reader-summarize");
    Some(button)
}

/// Whether `message` is offered a summary of its own: the person chose a provider, and its
/// conversation holds more, the toolbar's button summing up a message that is all of one.
fn offered_on<H: ReaderHost>(host: &H, message: MessageId) -> bool {
    host.assistant().offer() != Offer::Off && conversation::messages(host, message).len() > 1
}

/// What pressing `message`'s button, or its menu's item, does as its summary stands.
fn does<H: ReaderHost>(host: &H, message: MessageId) -> &'static str {
    let summary = &host.reader().summary;
    match summary.of() == Some(Summed::Message(message)) {
        true if summary.is_coming() => "Stop Summarizing",
        true => "Close Summary",
        false => "Summarize Message",
    }
}

/// The button of a chat's bubble that sums `message` up alone, puts its summary away, or stops
/// waiting for it; none where it is offered none. `from` names its sender to assistive technology.
pub(crate) fn message_button<H: ReaderHost>(host: &H, message: MessageId, from: &str, k: &Kit) -> Option<El> {
    if !offered_on(host, message) {
        return None;
    }
    let summary = &host.reader().summary;
    let own = summary.of() == Some(Summed::Message(message));
    let does = does(host, message);
    let glyph = if own && summary.is_coming() {
        IconButton::from_el(Loader::new().size(space::MD).color(k.c.icon_muted).build(k))
    } else {
        IconButton::new(&icons::SPARKLES)
    };
    let button = glyph
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .pressed(own && matches!(summary, Summary::Shown { .. }))
        .label(format!("{does}, message from {from}"))
        .help(does)
        .on_press(move |host: &mut H| press(host, message))
        .build(k)
        .key(format!("reader-message-{}-summarize", message.0));
    Some(button)
}

/// The item of a bubble's menu that does the same; `dismiss` closes the menu first.
pub(crate) fn menu_item<H: ReaderHost>(host: &H, message: MessageId, dismiss: fn(&mut H)) -> Option<MenuItem> {
    if !offered_on(host, message) {
        return None;
    }
    let item = MenuItem::new(does(host, message)).key("reader-menu-summarize").icon(&icons::SPARKLES).on_select(
        move |host: &mut H| {
            dismiss(host);
            press(host, message);
        },
    );
    Some(item)
}

/// The conversation's summary, above it: on its way, what the model made of it, or why there is
/// none; nothing while none is asked of the whole.
pub(crate) fn card<H: ReaderHost>(host: &H, scheme: &Scheme) -> Option<El> {
    card_of(host, Summed::Conversation, &scheme.kit)
}

/// `message`'s own summary, above what it says; nothing while none is asked of it.
pub(crate) fn of_message<H: ReaderHost>(host: &H, message: MessageId, k: &Kit) -> Option<El> {
    card_of(host, Summed::Message(message), k)
}

/// The summary's card, while the one asked for is `of` this.
fn card_of<H: ReaderHost>(host: &H, of: Summed, k: &Kit) -> Option<El> {
    let summary = &host.reader().summary;
    if summary.of() != Some(of) {
        return None;
    }
    let name = match of {
        Summed::Conversation => "Summary",
        Summed::Message(_) => "Summary of This Message",
    };
    let (body, copy) = match summary {
        Summary::Idle => return None,
        Summary::Gathering { .. } | Summary::Asking { .. } => (waiting(k), None),
        Summary::Shown { text: summary, .. } => {
            let shown = col().w_full().gap(space::SM).child(blocks(summary, k)).child(follow_up::<H>(k));
            (shown, Some(summary.plain()))
        }
        Summary::Failed { why, .. } => (failed::<H>(why, of, k), None),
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
        .child(text(name).key("reader-summary-title").font(k.ty.small_medium).color(k.c.text_muted));
    let header = row().w_full().gap(space::SM).center_y().child(title).child(tools);
    let card = col()
        .key("reader-summary")
        .w_full()
        .gap(space::SM)
        .padding(space::MD)
        .radius(k.radius.md)
        .continuous_corners()
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_muted)
        .role("region")
        .label(name)
        .child(header)
        .child(body);
    Some(card)
}

/// The button that goes on from the summary in the assistant's chat, where the person asks about
/// the conversation further; the card goes, the summary being there now.
fn follow_up<H: ReaderHost>(k: &Kit) -> El {
    let button = Button::new("Ask a Follow-Up")
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Small)
        .help("Ask the assistant about this conversation")
        .on_press(|host: &mut H| {
            let Summary::Shown { text: summary, .. } = &host.reader().summary else { return };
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
    let shown = words::blocks(summary, k.ty.ui, k.ty.ui_medium, k);
    col().key("reader-summary-text").w_full().gap(space::XS).children(shown)
}

/// Why there is no summary `of` this, and what the person can do: ask again, or set the assistant
/// right.
fn failed<H: ReaderHost>(why: &Failure, of: Summed, k: &Kit) -> El {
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
            .on_press(move |host: &mut H| {
                ask(host, of);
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
