//! What the Outbox shows, as one state machine: closed to its button, its list open, or a
//! question over the list before a message is sent again or thrown away. [`step`] moves it on and
//! returns what the host is to do.

use ore_core::OutboxId;

/// Where the Outbox stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outbox {
    /// Only its button shows, while any message waits.
    #[default]
    Closed,
    /// Its list is open beside the button.
    Open,
    /// The list is open, and a question over it asks before something is done.
    Asking(Question),
}

impl Outbox {
    /// Whether its list is open, a question perhaps over it: the window's keys wait for it.
    pub fn is_open(self) -> bool {
        self != Self::Closed
    }
}

/// Something the Outbox asks before doing, as it can't be taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// Whether to send again a message that may already have arrived: it could arrive twice.
    SendAgain(OutboxId),
    /// Whether to throw a message away.
    Discard(OutboxId),
}

impl Question {
    /// The message it is about.
    pub fn message(self) -> OutboxId {
        match self {
            Self::SendAgain(id) | Self::Discard(id) => id,
        }
    }
}

/// What happens to the Outbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// Its button was pressed.
    Toggle,
    /// Escape, or a press outside the list.
    Dismiss,
    /// A row's button that asks first.
    Ask(Question),
    /// The question was answered yes.
    Confirm,
    /// The question was turned down: Cancel, Escape.
    Cancel,
    /// A row's button that takes the person elsewhere: Edit, Show Sent.
    Leave,
    /// The messages waiting now, as the outbox changed.
    Waiting(&'a [OutboxId]),
}

/// What a step asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing more.
    None,
    /// Send message `id` again now.
    SendAgain(OutboxId),
    /// Throw message `id` away.
    Discard(OutboxId),
}

/// Moves the Outbox on by `event`.
pub fn step(outbox: &mut Outbox, event: Event<'_>) -> Effect {
    let (next, effect) = match (*outbox, event) {
        (_, Event::Waiting([])) => (Outbox::Closed, Effect::None),
        (Outbox::Asking(question), Event::Waiting(waiting)) if !waiting.contains(&question.message()) => {
            (Outbox::Open, Effect::None)
        }
        (Outbox::Closed, Event::Toggle) => (Outbox::Open, Effect::None),
        (Outbox::Open, Event::Toggle | Event::Dismiss | Event::Leave) => (Outbox::Closed, Effect::None),
        (Outbox::Open, Event::Ask(question)) => (Outbox::Asking(question), Effect::None),
        (Outbox::Asking(question), Event::Confirm) => (
            Outbox::Open,
            match question {
                Question::SendAgain(id) => Effect::SendAgain(id),
                Question::Discard(id) => Effect::Discard(id),
            },
        ),
        (Outbox::Asking(_), Event::Cancel | Event::Dismiss) => (Outbox::Open, Effect::None),
        (Outbox::Asking(_), Event::Leave) => (Outbox::Closed, Effect::None),
        (state, _) => (state, Effect::None),
    };
    *outbox = next;
    effect
}

#[cfg(test)]
mod tests;
