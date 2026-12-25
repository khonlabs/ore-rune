//! A whole message on its way to Gmail, to send or to keep as a draft, by an upload that may break off
//! and go on. Gmail opens a place for it, makes one message of what comes there however often it is
//! asked, and says there how much of it it has, or what became of it ([`standing`]). So where an answer
//! never comes, or says that Gmail failed, the place is asked again: the message goes on from where it
//! broke off, or turns out to have gone. Only one Gmail had whole, and then never told of, may have gone
//! ([`SendError::Uncertain`]). What Gmail is asked, and what each answer comes to, is [`step`]'s to say.
//!
//! A draft is handed over at once, to a place no one keeps ([`upload`]); a message to send to one the
//! outbox knows, so that it goes on there however long after ([`go_on`]).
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
    Asking { from: usize, tries: usize, failed: Stopped },
}

/// Why Gmail didn't do what it was to with a message, or may not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Stopped {
    /// It did nothing with it, and takes no more of it at that place, for this reason: another is needed.
    Lost(String),
    /// It turned it down at that place, which says so from then on.
    TurnedDown(ServerError),
    /// As this says. The place may take the message yet.
    Failed(SendError),
}

impl From<Stopped> for SendError {
    fn from(stopped: Stopped) -> Self {
        match stopped {
            Stopped::Lost(why) => Self::TurnedBack(ServerError::Unavailable(why)),
            Stopped::TurnedDown(why) => Self::TurnedBack(why),
            Stopped::Failed(why) => why,
        }
    }
}

/// What a place Gmail opened for a message has of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// It has done what it was to with the message, and said this.
    Done(Vec<u8>),
    /// It has the message up to this byte, and hasn't said that it did anything.
    UpTo(usize),
    /// There is no such place any more: it says nothing of the message.
    Gone,
}

/// What is done next.
#[derive(Debug, PartialEq, Eq)]
enum Effect {
    /// Gmail is handed the message from this byte on.
    Put(usize),
    /// Once this long has passed, Gmail is asked how far it has come.
    Ask(Duration),
    /// It is done, and this is what Gmail said, or it isn't, or may be, for this reason.
    Finish(Result<Vec<u8>, Stopped>),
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
    let place = api.open_upload(path, metadata, message.size(), units).map_err(SendError::TurnedBack)?;
    Ok(hand_over(api, &place, message, 0)?)
}

/// What `place`, opened for a message of `size` bytes, has of it. Asking does nothing with the message.
pub(super) fn standing(api: &Api, place: &str, size: usize) -> Result<Standing, ServerError> {
    match Answer::of(api, api.how_far(place, size)) {
        Answer::Done(said) => Ok(Standing::Done(said)),
        Answer::UpTo(taken) => Ok(Standing::UpTo(taken)),
        Answer::TurnedDown(why) if why.stops_all() => Err(why),
        Answer::Gone | Answer::TurnedDown(_) => Ok(Standing::Gone),
        Answer::Failed(SendError::TurnedBack(why)) => Err(why),
        Answer::Failed(SendError::Uncertain(why)) => Err(ServerError::Unavailable(why)),
    }
}

/// Hands Gmail what `place`, opened for `message`, is yet to have of it: what Gmail said, having done
/// what it was to, now or before.
pub(super) fn go_on(api: &Api, place: &str, message: &Built) -> Result<Vec<u8>, Stopped> {
    match standing(api, place, message.size()) {
        Ok(Standing::Done(said)) => Ok(said),
        Ok(Standing::UpTo(taken)) => hand_over(api, place, message, taken),
        Ok(Standing::Gone) => Err(Stopped::Lost("Gmail let go of the place it had for the message.".to_owned())),
        Err(why) => Err(Stopped::Failed(SendError::TurnedBack(why))),
    }
}

/// Hands `message` to Gmail at `place`, which has it up to byte `taken`.
fn hand_over(api: &Api, place: &str, message: &Built, taken: usize) -> Result<Vec<u8>, Stopped> {
    let size = message.size();
    let mut state = State::Putting { from: 0, tries: 0 };
    let mut effect = if taken == 0 { Effect::Put(0) } else { step(&mut state, Answer::UpTo(taken), size) };
    loop {
        let answer = match effect {
            Effect::Put(from) => api.put(place, message, from),
            Effect::Ask(wait) => {
                api.wait(wait);
                api.how_far(place, size)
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
            200..=299 if names_what_it_made(&response.body) => Self::Done(response.body),
            200..=299 => Self::Failed(SendError::Uncertain("Gmail’s answer can’t be read.".to_owned())),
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

/// Whether `said` is what Gmail says once it has done what it was to: the message or draft it made, by its
/// id. Anything else says nothing of the message, and may be of something on the way there.
fn names_what_it_made(said: &[u8]) -> bool {
    serde_json::from_slice(said).is_ok_and(|said: Value| said["id"].is_string())
}

/// What `answer`, Gmail's to what was last asked of a message of `size` bytes, comes to.
fn step(state: &mut State, answer: Answer, size: usize) -> Effect {
    let lost = |why: &str| Stopped::Lost(why.to_owned());
    match (state.clone(), answer) {
        (_, Answer::Done(said)) => Effect::Finish(Ok(said)),
        (State::Putting { from, tries } | State::Asking { from, tries, .. }, Answer::UpTo(next)) if next == size => {
            let untold = SendError::Uncertain("Gmail has it, and never said what became of it.".to_owned());
            ask(state, from, tries, Stopped::Failed(untold))
        }
        (State::Putting { from, .. } | State::Asking { from, .. }, Answer::UpTo(next))
            if next < from || next > size =>
        {
            Effect::Finish(Err(lost("Gmail lost its place in the message.")))
        }
        (State::Putting { from, tries }, Answer::UpTo(next)) if next == from => {
            ask(state, from, tries, lost("Gmail takes no more of the message."))
        }
        (State::Asking { from, tries, .. }, Answer::UpTo(next)) if next == from => put(state, from, tries),
        (_, Answer::UpTo(next)) => put(state, next, 0),
        (State::Putting { from, tries }, Answer::Failed(why)) => ask(state, from, tries, Stopped::Failed(why)),
        // What its metadata names is gone.
        (State::Putting { from: 0, tries: 0 }, Answer::Gone) => {
            Effect::Finish(Err(Stopped::TurnedDown(ServerError::Refused(NOWHERE.to_owned()))))
        }
        (State::Putting { .. }, Answer::Gone) => Effect::Finish(Err(lost("Gmail let go of the message on its way."))),
        (State::Putting { .. }, Answer::TurnedDown(why)) => Effect::Finish(Err(Stopped::TurnedDown(why))),
        (State::Asking { from, tries, failed }, Answer::Failed(_)) => ask(state, from, tries, failed),
        // It says nothing of the message.
        (State::Asking { failed, .. }, Answer::Gone | Answer::TurnedDown(_)) => Effect::Finish(Err(failed)),
    }
}

/// Hands over the message from byte `from` on next.
fn put(state: &mut State, from: usize, tries: usize) -> Effect {
    *state = State::Putting { from, tries };
    Effect::Put(from)
}

/// Asks how far the message has come, what was asked having `failed`, unless it has too often.
fn ask(state: &mut State, from: usize, tries: usize, failed: Stopped) -> Effect {
    let Some(&wait) = WAITS.get(tries) else { return Effect::Finish(Err(failed)) };
    *state = State::Asking { from, tries: tries + 1, failed };
    Effect::Ask(wait)
}

#[cfg(test)]
mod tests;
