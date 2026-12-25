//! A whole message on its way to Gmail, to send or to keep as a draft, by an upload that may break off
//! and go on. Gmail opens a place for it, makes one message of what comes there however often it is
//! asked, and says there how much of it it has, or what became of it. So where an answer never comes,
//! or says that Gmail failed, the place is asked again: the message goes on from where it broke off,
//! or turns out to have gone. Only one Gmail had whole, and then never told of, may have gone
//! ([`SendError::Uncertain`]). What Gmail is asked, and what each answer comes to, is [`step`]'s to say.
//!
//! <https://developers.google.com/workspace/gmail/api/guides/uploads#resumable>

use std::time::Duration;

use ore_core::ServerError;
use ore_mime::builder::Built;
use ore_net::Progress;
use serde_json::Value;

use super::api::{Api, NOWHERE};
use crate::SendError;
use crate::quota::Units;

/// How long each wait is before Gmail is asked how far the message has come, while no more of it gets
/// there: past the last, it is given up.
const WAITS: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(16),
];

/// How far a message has come. `from` never goes back, and `tries` only while it goes on, so an upload
/// comes to an end whatever Gmail answers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    /// Gmail has it up to byte `from`, and the rest is on its way, `tries` having failed since the
    /// last that got more of it there.
    Putting { from: usize, tries: usize },
    /// What became of it, from byte `from` on, isn't known, for `failed`: Gmail is asked.
    Asking { from: usize, tries: usize, failed: SendError },
}

/// What is done next.
#[derive(Debug, PartialEq, Eq)]
enum Effect {
    /// Gmail is handed the message from this byte on.
    Put(usize),
    /// Once this long has passed, Gmail is asked how far it has come.
    Ask(Duration),
    /// It is done, and this is what Gmail said, or it isn't, or may be, for this reason.
    Finish(Result<Vec<u8>, SendError>),
}

/// What Gmail answered, handed some of the message or asked how far it has come.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Answer {
    /// It did what it was to do with the message, and said this.
    Done(Vec<u8>),
    /// It has the message up to this byte, and has done nothing yet.
    UpTo(usize),
    /// It has nothing there.
    Gone,
    /// It turned down what was asked.
    TurnedDown(ServerError),
    /// It failed, or no answer came: what became of what was asked is as this says.
    Failed(SendError),
}

/// Hands `message` to Gmail at `path`, by a method costing `units`, with `metadata`, what Gmail is to do
/// with it: what Gmail said, having done it.
pub(super) fn upload(
    api: &Api,
    path: &str,
    metadata: &Value,
    message: &Built,
    units: Units,
) -> Result<Vec<u8>, SendError> {
    let size = message.size();
    let place = api.open_upload(path, metadata, size, units).map_err(SendError::TurnedBack)?;
    let mut state = State::Putting { from: 0, tries: 0 };
    let mut effect = Effect::Put(0);
    loop {
        let answer = match effect {
            Effect::Put(from) => api.put(&place, message, from),
            Effect::Ask(wait) => {
                api.wait(wait);
                api.how_far(&place, size)
            }
            Effect::Finish(finished) => return finished,
        };
        effect = step(&mut state, Answer::of(api, answer), size);
    }
}

impl Answer {
    fn of(api: &Api, answer: Result<Progress, SendError>) -> Self {
        let Progress { response, taken, .. } = match answer {
            Ok(answer) => answer,
            Err(SendError::TurnedBack(why)) => return Self::turned_down(why),
            Err(uncertain) => return Self::Failed(uncertain),
        };
        match response.status {
            200..=299 => Self::Done(response.body),
            308 => Self::UpTo(taken.map_or(0, |taken| usize::try_from(taken).unwrap_or(usize::MAX))),
            404 | 410 => Self::Gone,
            // It may have failed after it did it.
            status @ 500.. => Self::Failed(SendError::Uncertain(format!("Gmail failed taking it in ({status})."))),
            _ => Self::turned_down(api.refusal(&response)),
        }
    }

    /// Nothing done, for `why`: for good, or only for now.
    fn turned_down(why: ServerError) -> Self {
        match why {
            ServerError::Unavailable(_) => Self::Failed(SendError::TurnedBack(why)),
            why => Self::TurnedDown(why),
        }
    }
}

/// What `answer`, Gmail's to what was last asked of a message of `size` bytes, comes to.
fn step(state: &mut State, answer: Answer, size: usize) -> Effect {
    let unavailable = |why: &str| SendError::TurnedBack(ServerError::Unavailable(why.to_owned()));
    match (state.clone(), answer) {
        (_, Answer::Done(said)) => Effect::Finish(Ok(said)),
        (State::Putting { from, tries } | State::Asking { from, tries, .. }, Answer::UpTo(next)) if next == size => {
            ask(state, from, tries, SendError::Uncertain("Gmail has it, and never said what became of it.".to_owned()))
        }
        (State::Putting { from, .. } | State::Asking { from, .. }, Answer::UpTo(next))
            if next < from || next > size =>
        {
            Effect::Finish(Err(unavailable("Gmail lost its place in the message.")))
        }
        (State::Putting { from, tries }, Answer::UpTo(next)) if next == from => {
            ask(state, from, tries, unavailable("Gmail takes no more of the message."))
        }
        (State::Asking { from, tries, .. }, Answer::UpTo(next)) if next == from => go_on(state, from, tries),
        (_, Answer::UpTo(next)) => go_on(state, next, 0),
        (State::Putting { from, tries }, Answer::Failed(why)) => ask(state, from, tries, why),
        // What its metadata names is gone.
        (State::Putting { from: 0, tries: 0 }, Answer::Gone) => {
            Effect::Finish(Err(SendError::TurnedBack(ServerError::Refused(NOWHERE.to_owned()))))
        }
        (State::Putting { .. }, Answer::Gone) => {
            Effect::Finish(Err(unavailable("Gmail let go of the message on its way.")))
        }
        (State::Putting { .. }, Answer::TurnedDown(why)) => Effect::Finish(Err(SendError::TurnedBack(why))),
        (State::Asking { from, tries, failed }, Answer::Failed(_)) => ask(state, from, tries, failed),
        // It says nothing of the message.
        (State::Asking { failed, .. }, Answer::Gone | Answer::TurnedDown(_)) => Effect::Finish(Err(failed)),
    }
}

/// Hands over the message from byte `from` on next.
fn go_on(state: &mut State, from: usize, tries: usize) -> Effect {
    *state = State::Putting { from, tries };
    Effect::Put(from)
}

/// Asks how far the message has come, what was asked having `failed`, unless it has too often.
fn ask(state: &mut State, from: usize, tries: usize, failed: SendError) -> Effect {
    let Some(&wait) = WAITS.get(tries) else { return Effect::Finish(Err(failed)) };
    *state = State::Asking { from, tries: tries + 1, failed };
    Effect::Ask(wait)
}

#[cfg(test)]
mod tests;
