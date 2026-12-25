//! What the Outbox shows, as one state machine: closed to its button, its list open, or a
//! question over the list before a message is sent again or something is thrown away. [`step`]
//! moves it on and returns what the host is to do.

use ore_core::{MessageId, OutboxId};

/// Something the Outbox lists, by what it is known by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    /// A message whose tries failed.
    Message(OutboxId),
    /// A draft its server refused to keep, by the message it is filed as.
    Draft(MessageId),
}

/// Where the Outbox stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outbox {
    /// Only its button shows, while anything waits.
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
    /// Whether to throw a message or a draft away.
    Discard(Listed),
}

impl Question {
    /// What it is about.
    pub fn about(self) -> Listed {
        match self {
            Self::SendAgain(id) => Listed::Message(id),
            Self::Discard(listed) => listed,
        }
    }
}

/// What happens to the Outbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<'a> {
    /// Its button was pressed.
    Toggle,
    /// The person is brought to it from elsewhere.
    Show,
    /// Escape, or a press outside the list.
    Dismiss,
    /// A row's button that asks first.
    Ask(Question),
    /// The question was answered yes.
    Confirm,
    /// The question was turned down: Cancel, Escape.
    Cancel,
    /// A row's button that takes the person elsewhere: Edit, Open, Show Sent.
    Leave,
    /// The outbox or the drafts changed: whether anything waits now, and what of it the person can
    /// act on, as a message is on its way again once its next try comes.
    Waiting { any: bool, open_to_change: &'a [Listed] },
}

/// What a step asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing more.
    None,
    /// Send message `id` again now.
    SendAgain(OutboxId),
    /// Throw away what is listed.
    Discard(Listed),
}

/// Moves the Outbox on by `event`.
pub fn step(outbox: &mut Outbox, event: Event<'_>) -> Effect {
    let (next, effect) = match (*outbox, event) {
        (_, Event::Waiting { any: false, .. }) => (Outbox::Closed, Effect::None),
        (Outbox::Asking(question), Event::Waiting { open_to_change, .. })
            if !open_to_change.contains(&question.about()) =>
        {
            (Outbox::Open, Effect::None)
        }
        (Outbox::Closed, Event::Toggle | Event::Show) => (Outbox::Open, Effect::None),
        (Outbox::Open, Event::Toggle | Event::Dismiss | Event::Leave) => (Outbox::Closed, Effect::None),
        (Outbox::Open, Event::Ask(question)) => (Outbox::Asking(question), Effect::None),
        (Outbox::Asking(question), Event::Confirm) => (
            Outbox::Open,
            match question {
                Question::SendAgain(id) => Effect::SendAgain(id),
                Question::Discard(listed) => Effect::Discard(listed),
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
