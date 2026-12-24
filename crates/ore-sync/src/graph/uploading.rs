//! A file on its way to Outlook through an upload session, a piece at a time, in order. A piece that
//! breaks off costs no more than itself: Outlook keeps those before it, and is asked where to go on
//! from (`nextExpectedRanges`), after a wait, as Microsoft asks of a session that fails. What it is
//! asked, and what each answer comes to, is [`step`]'s to say. How long Outlook wants to be left alone
//! once it was handed too much, 150 MB in five minutes, is the account's gate's
//! (<https://learn.microsoft.com/en-us/graph/throttling-limits#outlook-service-limits>).
//!
//! <https://learn.microsoft.com/graph/outlook-large-attachments>, and, for how a session that broke
//! goes on, which that page leaves out and Microsoft's own SDKs do of Outlook's sessions too:
//! <https://learn.microsoft.com/graph/api/driveitem-createuploadsession>.

use std::ops::Range;
use std::time::Duration;

use ore_core::ServerError;

use super::api::{Api, Taken};

/// How much of a file each request carries: a multiple of 320 KiB, as Outlook asks, inside its 4 MiB
/// a request.
pub(super) const PIECE: usize = 12 * 320 * 1024;

/// How long each wait is before Outlook is asked where to go on from, while nothing more of the file
/// gets there: past the last, the file is given up.
const WAITS: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(4), Duration::from_secs(16)];

/// How far a file has come. `from` never goes back, and `tries` only while it goes on, so an upload
/// comes to an end whatever Outlook answers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    /// Outlook has it up to byte `from`, and the piece from there is on its way, `tries` having
    /// failed since the last that got there.
    Putting { from: usize, tries: usize },
    /// Whether the piece from byte `from` got there isn't known, for `failed`: Outlook is asked.
    Asking { from: usize, tries: usize, failed: ServerError },
}

/// What is done next.
#[derive(Debug, PartialEq, Eq)]
enum Effect {
    /// Outlook is handed these bytes of the file.
    Put(Range<usize>),
    /// Once this long has passed, Outlook is asked how far the file has come.
    Ask(Duration),
    /// The file is added to its message, or isn't, for this reason.
    Finish(Result<(), ServerError>),
}

/// Sends `file` to the upload session Outlook opened at `link`.
pub(super) fn upload(api: &Api, link: &str, file: &[u8]) -> Result<(), ServerError> {
    let mut state = State::Putting { from: 0, tries: 0 };
    let mut effect = Effect::Put(piece(0, file.len()));
    loop {
        let taken = match effect {
            Effect::Put(piece) => api.put(link, file, piece),
            Effect::Ask(wait) => {
                api.wait(wait);
                api.how_far(link)
            }
            Effect::Finish(finished) => return finished,
        };
        effect = step(&mut state, taken, file.len());
    }
}

/// The piece of a file of `size` bytes that starts at byte `from`.
fn piece(from: usize, size: usize) -> Range<usize> {
    from..size.min(from + PIECE)
}

/// What `taken`, Outlook's answer to what was last asked for a file of `size` bytes, comes to.
fn step(state: &mut State, taken: Taken, size: usize) -> Effect {
    match state.clone() {
        State::Putting { from, tries } => {
            let end = piece(from, size).end;
            let failed = match taken {
                Taken::Whole | Taken::UpTo(None) if end == size => return Effect::Finish(Ok(())),
                Taken::UpTo(Some(next)) if next == size && end == size => return Effect::Finish(Ok(())),
                Taken::Whole | Taken::UpTo(None) => return go_on(state, end, 0, size),
                Taken::UpTo(Some(next)) if from < next && next <= end => return go_on(state, next, 0, size),
                Taken::UpTo(Some(_)) | Taken::Elsewhere => {
                    ServerError::Unavailable("Outlook lost its place in the file.".to_owned())
                }
                Taken::Failed(why) => why,
                Taken::Refused(why) => return Effect::Finish(Err(why)),
            };
            ask(state, from, tries, failed)
        }
        State::Asking { from, tries, failed } => match taken {
            Taken::UpTo(Some(next)) if (from..=piece(from, size).end).contains(&next) && next < size => {
                go_on(state, next, if next > from { 0 } else { tries }, size)
            }
            Taken::Failed(why) => ask(state, from, tries, why),
            // It is over, went back, or won't say. The file may be there whole, where the last piece broke off;
            // but a message must never go without it, so it is made again from the start, later.
            Taken::UpTo(_) | Taken::Whole | Taken::Elsewhere | Taken::Refused(_) => Effect::Finish(Err(failed)),
        },
    }
}

/// Hands over the piece from byte `from` next.
fn go_on(state: &mut State, from: usize, tries: usize, size: usize) -> Effect {
    *state = State::Putting { from, tries };
    Effect::Put(piece(from, size))
}

/// Asks where to go on from, what was asked having `failed`, unless it has too often.
fn ask(state: &mut State, from: usize, tries: usize, failed: ServerError) -> Effect {
    let Some(&wait) = WAITS.get(tries) else { return Effect::Finish(Err(failed)) };
    *state = State::Asking { from, tries: tries + 1, failed };
    Effect::Ask(wait)
}

#[cfg(test)]
mod tests;
