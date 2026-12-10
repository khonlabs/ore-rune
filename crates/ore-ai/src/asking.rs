//! Where one thing asked of a provider stands, from the person's asking to its answer.

use crate::Failure;

/// Which request an answer is to. The host gives each request one of its own, so an answer to one
/// the person has since left behind (stopped, or asked again) is told from the one awaited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AskId(pub u64);

/// Where one thing asked stands, its answer a `T`: the text a model wrote, or the models a
/// provider lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Asking<T> {
    /// Nothing asked, or what was asked put aside.
    #[default]
    Idle,
    /// Asked: the answer comes as this request's.
    Waiting(AskId),
    Answered(T),
    Failed(Failure),
}

/// What happens to a thing asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event<T> {
    /// It went out as this request, in place of anything asked before.
    Sent(AskId),
    /// The answer to this request came.
    Came(AskId, Result<T, Failure>),
    /// The person put it aside: stopped waiting, or done with the answer.
    Stop,
}

impl<T> Asking<T> {
    /// Moves on by `event`. True when that changed where it stands: an answer to a request no
    /// longer awaited changes nothing.
    pub fn step(&mut self, event: Event<T>) -> bool {
        match event {
            Event::Sent(ask) => {
                *self = Self::Waiting(ask);
                true
            }
            Event::Came(ask, answer) if self.waits_for(ask) => {
                *self = match answer {
                    Ok(answer) => Self::Answered(answer),
                    Err(why) => Self::Failed(why),
                };
                true
            }
            Event::Came(..) => false,
            Event::Stop => !matches!(std::mem::take(self), Self::Idle),
        }
    }

    /// Whether the answer to `ask` is the one awaited.
    pub fn waits_for(&self, ask: AskId) -> bool {
        matches!(self, Self::Waiting(awaited) if *awaited == ask)
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self, Self::Waiting(_))
    }

    /// The answer, once it came.
    pub fn answer(&self) -> Option<&T> {
        match self {
            Self::Answered(answer) => Some(answer),
            Self::Idle | Self::Waiting(_) | Self::Failed(_) => None,
        }
    }
}

#[cfg(test)]
mod tests;
