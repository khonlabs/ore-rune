//! Whether a server, or a calendar service, is there for the rest of what a job hands over
//! ([`Reach`]): one change it keeps failing at mustn't hold back those after it, nor one that is gone
//! have each of them tried in vain.

use std::mem;

use ore_core::ServerError;

/// Whether the server is there for the rest of what a job hands over.
pub(crate) enum Reach {
    /// It answered the last thing asked of it, or was asked nothing yet.
    Held,
    /// The last thing asked of it found it unavailable, for this reason: it may be gone, or fail on
    /// that alone. What comes next tells.
    InDoubt(ServerError),
    /// It is gone, or takes nothing more for now, for this reason: the rest isn't tried.
    Lost(ServerError),
}

impl Reach {
    /// Notes that the server answered one thing asked of it, or how that failed: a failure that
    /// doesn't stop everything is an answer.
    pub fn heard(&mut self, failure: Option<&ServerError>) {
        *self = match (mem::replace(self, Self::Held), failure.filter(|why| why.stops_all())) {
            (Self::Lost(why), _) => Self::Lost(why),
            (_, None) => Self::Held,
            (Self::Held, Some(why @ ServerError::Unavailable(_))) => Self::InDoubt(why.clone()),
            (Self::Held | Self::InDoubt(_), Some(why)) => Self::Lost(why.clone()),
        }
    }

    /// What stopped the job short, or may have.
    pub fn failure(self) -> Option<ServerError> {
        match self {
            Self::Held => None,
            Self::InDoubt(why) | Self::Lost(why) => Some(why),
        }
    }
}

/// Each of `items` with how `answer` went for it, tried in turn while the server is in `reach`:
/// each that found it failing in a way that stops everything is answered `later`, and so is each
/// left untried once it is lost.
pub(crate) fn in_turn<T, R>(
    items: Vec<T>,
    reach: &mut Reach,
    later: impl Fn() -> R,
    mut answer: impl FnMut(&T) -> Result<R, ServerError>,
) -> Vec<(T, R)> {
    let answered = items.into_iter().map(|item| {
        if let Reach::Lost(_) = reach {
            return (item, later());
        }
        let answered = answer(&item);
        reach.heard(answered.as_ref().err());
        (item, answered.unwrap_or_else(|_| later()))
    });
    answered.collect()
}
