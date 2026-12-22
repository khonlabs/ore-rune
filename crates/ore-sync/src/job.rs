//! The work an account's worker does for its syncing: one [`Job`] at a time through the account's
//! session ([`run`]), what came of it handed back as [`Done`] for the store.

use std::mem;

use ore_core::{
    Call, ChangeSet, DraftSave, RemoteMailbox, RemoteRef, SenderAlias, ServerError, SyncScope, SyncState, Work,
};
use ore_mime::builder::{Purpose, build};

use crate::Session;

/// How many tries that end in an answer Ore can't read it takes for one to stand for a refusal: about
/// half an hour of them, each later than the last, by when whatever stood between Ore and the server
/// would have passed.
const TRIES_UNREAD: u32 = 8;

/// How many parts a call the server refused for several messages is asked again in: each message on
/// its own, for as many as most changes name.
const PARTS: usize = 16;

/// One job for an account's worker, with what it needs from the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// List the mailboxes, the scopes the server is read by, and the addresses it lets the account
    /// send from.
    List,
    /// Hand these calls over, then upload these drafts, as the store claimed them.
    Perform { calls: Vec<Call>, saves: Vec<DraftSave> },
    /// Read these messages in doubt again, as the store claimed them.
    Reread(Vec<RemoteRef>),
    /// Read what changed in `scope` since `state`.
    Sync { scope: SyncScope, state: SyncState },
    /// Read a batch of the mail in `scope` older than `state` was read back to.
    Older { scope: SyncScope, state: SyncState },
}

/// What came of a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Listed(Result<Listing, ServerError>),
    Performed(Performed),
    Reread(Reread),
    /// A scope read on, or back for older mail.
    Synced(Result<ChangeSet, ServerError>),
}

/// The account's mailboxes as the server lists them, the scopes it is read by, and the addresses
/// besides its own it lets the account send from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub mailboxes: Vec<RemoteMailbox>,
    pub scopes: Vec<SyncScope>,
    /// None when the server doesn't say, or wouldn't this time: the account's stay as they are.
    pub senders: Option<Vec<SenderAlias>>,
}

/// How the server answered the calls and the drafts handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Performed {
    /// Every call, answered, in the order they were handed over: one refused for some of its messages
    /// as the calls it was asked again in ([`apart`]).
    pub answers: Vec<Answer>,
    /// Every draft, answered, in the order they were handed over.
    pub saves: Vec<SaveAnswer>,
    /// What stopped the job short, or the last thing it asked: any calls and drafts after it weren't
    /// tried, and wait for a later try.
    pub failure: Option<ServerError>,
}

/// How the server answered being asked for messages in doubt again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reread {
    /// Every message, answered: together, or each apart.
    pub answers: Vec<DoubtAnswer>,
    /// What stopped the job short: the messages after it weren't asked for, and wait for a later
    /// try.
    pub failure: Option<ServerError>,
}

/// One call, and how the server answered it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub call: Call,
    pub reply: Reply,
}

/// How the server answered a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Done, renaming these messages doing so: each name the call gave, with the new one.
    Done(Vec<(RemoteRef, RemoteRef)>),
    /// Not done, for a reason that passes, or not known to be: asked again later.
    Later,
    /// Refused for good, for this reason, or never answered so that Ore could read it. Messages it
    /// wouldn't delete are read back, so they show here again.
    Refused { why: ServerError, read_back: Option<ReadBack> },
}

/// One draft, and how the server answered its upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAnswer {
    pub save: DraftSave,
    pub reply: SaveReply,
}

/// How the server answered a draft's upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveReply {
    /// Kept under this name, in place of the copy it replaced.
    Saved(RemoteRef),
    /// Not kept, for a reason that passes, or not known to be: uploaded again later.
    Later,
    /// Refused for good, for this reason, or never answered so that Ore could read it: the draft
    /// stays here as it is.
    Refused(ServerError),
}

/// Messages asked for again, and how the server answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoubtAnswer {
    pub references: Vec<RemoteRef>,
    pub reply: DoubtReply,
}

/// How the server answered being asked for messages again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DoubtReply {
    Read(ReadBack),
    /// Not read, for a reason that passes: asked again later.
    Later,
    /// It won't say, ever: they stay as they are here.
    Refused,
}

/// Messages read back from the server, with its mailboxes as they are now, so wherever it files
/// them is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadBack {
    pub mailboxes: Vec<RemoteMailbox>,
    pub changes: Vec<ChangeSet>,
}

impl Job {
    /// What came of this job when no worker could do it, for `error`: all it hands over is tried
    /// again later.
    pub fn failed(self, error: ServerError) -> Done {
        match self {
            Self::List => Done::Listed(Err(error)),
            Self::Perform { calls, saves } => Done::Performed(Performed {
                answers: calls.into_iter().map(|call| Answer { call, reply: Reply::Later }).collect(),
                saves: saves.into_iter().map(|save| SaveAnswer { save, reply: SaveReply::Later }).collect(),
                failure: Some(error),
            }),
            Self::Reread(references) => Done::Reread(Reread {
                answers: vec![DoubtAnswer { references, reply: DoubtReply::Later }],
                failure: Some(error),
            }),
            Self::Sync { .. } | Self::Older { .. } => Done::Synced(Err(error)),
        }
    }
}

/// Does `job` through `session`.
pub fn run(session: &mut dyn Session, job: Job) -> Done {
    match job {
        Job::List => Done::Listed(list(session)),
        Job::Perform { calls, saves } => Done::Performed(perform(session, calls, saves)),
        Job::Reread(references) => Done::Reread(reread(session, references)),
        Job::Sync { scope, state } => Done::Synced(session.sync(&scope, &state)),
        Job::Older { scope, state } => Done::Synced(session.older(&scope, &state)),
    }
}

/// The account's mailboxes, scopes and senders. A server that won't list the senders, but goes on
/// serving, leaves the account's as they are rather than failing the listing.
fn list(session: &mut dyn Session) -> Result<Listing, ServerError> {
    let mailboxes = session.mailboxes()?;
    let senders = match session.senders() {
        Ok(senders) => senders,
        Err(error) if error.stops_all() => return Err(error),
        Err(_) => None,
    };
    Ok(Listing { scopes: session.scopes(&mailboxes), mailboxes, senders })
}

/// `answers` with each call the server refused for several messages asked again apart, for one message
/// it won't change not to undo what the person did to the rest: in [`PARTS`] parts, and those refused
/// among them in parts of their own, down to the messages it won't change. A change it refuses in
/// every part is refused whatever it names, and isn't asked of each of a thousand messages.
fn apart(session: &mut dyn Session, answers: Vec<(Call, Reply)>, reach: &mut Reach) -> Vec<(Call, Reply)> {
    let is_refused = |reply: &Reply| matches!(reply, Reply::Refused { .. });
    let mut settled = Vec::new();
    for (call, answer) in answers {
        if !is_refused(&answer) || call.references.len() == 1 {
            settled.push((call, answer));
            continue;
        }
        let size = call.references.len().div_ceil(PARTS);
        let parts = call.references.chunks(size).map(|part| Call { references: part.to_vec(), ..call.clone() });
        let parts = in_turn(
            parts.collect(),
            reach,
            || Reply::Later,
            // The server may have done part of it before it refused.
            |part| reply(session, &Call { tries: part.tries + 1, ..part.clone() }),
        );
        if parts.iter().all(|(_, answer)| is_refused(answer)) {
            settled.push((call, answer));
        } else {
            settled.extend(apart(session, parts, reach));
        }
    }
    settled
}

/// Hands `calls` over in turn, then uploads `saves`, for as long as the server is there to take them
/// ([`Reach`]).
fn perform(session: &mut dyn Session, calls: Vec<Call>, saves: Vec<DraftSave>) -> Performed {
    let mut reach = Reach::Held;
    let answers = in_turn(calls, &mut reach, || Reply::Later, |call| reply(session, call));
    let answers = apart(session, answers, &mut reach);
    let saves = in_turn(saves, &mut reach, || SaveReply::Later, |save| save_reply(session, save));
    Performed {
        answers: answers.into_iter().map(|(call, reply)| Answer { call, reply }).collect(),
        saves: saves.into_iter().map(|(save, reply)| SaveAnswer { save, reply }).collect(),
        failure: reach.failure(),
    }
}

/// Reads the messages the server calls by `references` again: all together, and each apart when it
/// won't say of them so, for one it can't say of not to stand in the way of the rest.
fn reread(session: &mut dyn Session, references: Vec<RemoteRef>) -> Reread {
    let mut reach = Reach::Held;
    let mut ask = |asked: Vec<Vec<RemoteRef>>| {
        in_turn(asked, &mut reach, || DoubtReply::Later, |references| doubt_reply(session, references))
    };
    let mut answers = ask(vec![references]);
    if let [(references, DoubtReply::Refused)] = answers.as_slice()
        && references.len() > 1
    {
        answers = ask(references.iter().map(|reference| vec![reference.clone()]).collect());
    }
    Reread {
        answers: answers.into_iter().map(|(references, reply)| DoubtAnswer { references, reply }).collect(),
        failure: reach.failure(),
    }
}

/// Whether the server is there for the rest of what a job hands over.
enum Reach {
    /// It answered the last thing asked of it, or was asked nothing yet.
    Held,
    /// The last thing asked of it found it unavailable, for this reason: it may be gone, or fail on
    /// that alone. What comes next tells.
    InDoubt(ServerError),
    /// It is gone, or takes nothing more for now, for this reason: the rest isn't tried.
    Lost(ServerError),
}

impl Reach {
    /// How it stands after `answered`, what the server came to being asked one thing.
    fn after<R>(self, answered: &Result<R, ServerError>) -> Self {
        match (self, answered) {
            (Self::Lost(why), _) => Self::Lost(why),
            (_, Ok(_)) => Self::Held,
            (Self::Held, Err(why @ ServerError::Unavailable(_))) => Self::InDoubt(why.clone()),
            (Self::Held | Self::InDoubt(_), Err(why)) => Self::Lost(why.clone()),
        }
    }

    /// What stopped the job short, or may have.
    fn failure(self) -> Option<ServerError> {
        match self {
            Self::Held => None,
            Self::InDoubt(why) | Self::Lost(why) => Some(why),
        }
    }
}

/// Each of `items` with how `answer` went for it, tried in turn while the server is in `reach`:
/// each that found it failing in a way that stops everything is answered `later`, and so is each
/// left untried once it is lost.
fn in_turn<T, R>(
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
        *reach = mem::replace(reach, Reach::Held).after(&answered);
        (item, answered.unwrap_or_else(|_| later()))
    });
    answered.collect()
}

/// How the server answers the upload of `save`, built here as its copy; a failure only when it
/// stops everything.
fn save_reply(session: &mut dyn Session, save: &DraftSave) -> Result<SaveReply, ServerError> {
    let source = build(&save.copy, Purpose::Draft, save.stamp).bytes;
    match session.save_draft(save, &source) {
        Ok(reference) => Ok(SaveReply::Saved(reference)),
        Err(error) if error.stops_all() => Err(error),
        Err(error) if may_yet_be_read(&error, save.tries) => Ok(SaveReply::Later),
        Err(why) => Ok(SaveReply::Refused(why)),
    }
}

/// Whether `error`, met at try `tries`, is an answer Ore couldn't read that another try may tell more
/// of. It is no refusal: the server may have done what it was asked, or something on the way may have
/// answered in its place.
fn may_yet_be_read(error: &ServerError, tries: u32) -> bool {
    matches!(error, ServerError::Garbled(_)) && tries < TRIES_UNREAD
}

/// How the server answers `call`; a failure only when it stops everything.
fn reply(session: &mut dyn Session, call: &Call) -> Result<Reply, ServerError> {
    let why = match session.perform(call) {
        Ok(renamed) => return Ok(Reply::Done(renamed)),
        Err(error) if error.stops_all() => return Err(error),
        Err(error) if may_yet_be_read(&error, call.tries) => return Ok(Reply::Later),
        Err(why) => why,
    };
    if call.work != Work::DeleteForever {
        return Ok(Reply::Refused { why, read_back: None });
    }
    // What the server keeps is gone from here until it is read back: until it can be, the
    // deletion is asked again later, and refused again.
    match read_back(session, &call.references) {
        Ok(read_back) => Ok(Reply::Refused { why, read_back: Some(read_back) }),
        Err(error) if error.stops_all() => Err(error),
        Err(_) => Ok(Reply::Later),
    }
}

/// What the server says of the messages it calls by `references`, asked for again; a failure only
/// when it stops everything.
fn doubt_reply(session: &mut dyn Session, references: &[RemoteRef]) -> Result<DoubtReply, ServerError> {
    match read_back(session, references) {
        Ok(read_back) => Ok(DoubtReply::Read(read_back)),
        Err(error) if error.stops_all() => Err(error),
        Err(_) => Ok(DoubtReply::Refused),
    }
}

/// The messages the server calls by `references`, read back with its mailboxes.
fn read_back(session: &mut dyn Session, references: &[RemoteRef]) -> Result<ReadBack, ServerError> {
    let mailboxes = session.mailboxes()?;
    let changes = session.refetch(references)?;
    Ok(ReadBack { mailboxes, changes })
}

#[cfg(test)]
pub(crate) mod tests;
