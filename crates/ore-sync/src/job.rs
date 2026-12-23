//! The work an account's worker does for its syncing: one [`Job`] at a time through the account's
//! session ([`run`]), what came of it handed back as [`Done`] for the store.

use std::collections::HashSet;
use std::mem;

use ore_core::{
    Call, ChangeSet, DraftSave, RemoteMailbox, RemoteRef, SavedCopy, SenderAlias, ServerError, SyncScope, SyncState,
};
use ore_mime::builder::{Purpose, build};

use crate::{Answered, Fate, Session};

/// How many tries that end in an answer Ore can't read, or in the server failing at that alone, it takes
/// for one to stand for a refusal: hours of them, by when whatever stood between Ore and the server, or
/// ailed the server, would have passed. Giving up undoes what the person did, and trying costs little.
const TRIES_UNREAD: u32 = 100;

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
    /// Every call, answered, in the order they were handed over: one that came out differently for
    /// some of its messages as a call for each way it came out, of the messages it did.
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

/// One call, or a part of one, and how the server answered it for every message it names.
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
    /// The server has the messages no more.
    Gone,
    /// Not done, for a reason that passes, or not known to be: asked again later.
    Later,
    /// Not done, the messages having been changed elsewhere since Ore last heard of them: they are read
    /// back, for what was done with them there to show here and stand against this, or not.
    Elsewhere { read_back: Option<ReadBack> },
    /// Refused for good, for this reason, or never answered so that Ore could read it. Messages it
    /// wouldn't delete are read back, so they show here again, and so are those it refused one by
    /// one, of which it may have done a part.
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
    /// Kept, as this copy.
    Saved(SavedCopy),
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

/// Hands `calls` over in turn, then uploads `saves`, for as long as the server is there to take them
/// ([`Reach`]).
fn perform(session: &mut dyn Session, calls: Vec<Call>, saves: Vec<DraftSave>) -> Performed {
    let mut reach = Reach::Held;
    let answers = calls.into_iter().flat_map(|call| hand_over(session, call, &mut reach)).collect();
    let saves = in_turn(saves, &mut reach, || SaveReply::Later, |save| save_reply(session, save));
    Performed {
        answers,
        saves: saves.into_iter().map(|(save, reply)| SaveAnswer { save, reply }).collect(),
        failure: reach.failure(),
    }
}

/// Hands `call` over: each way its messages came out, with those that did.
fn hand_over(session: &mut dyn Session, call: Call, reach: &mut Reach) -> Vec<Answer> {
    let Asked { mut answers, refused } = ask(session, &call, call.tries, reach);
    if let Some((rest, why)) = refused {
        answers.extend(apart(session, rest, why, reach));
    }
    answers
}

/// The answers to `call`, which the server refused as one for `why`, asked again apart, for one message
/// it won't change not to undo what the person did to the rest: in [`PARTS`] parts, and those refused
/// among them in parts of their own, down to the messages it won't change. A change it refuses in
/// every part is refused whatever it names, and isn't asked of each of a thousand messages.
fn apart(session: &mut dyn Session, call: Call, why: ServerError, reach: &mut Reach) -> Vec<Answer> {
    if call.references.len() == 1 {
        return vec![refusal(session, call, why, reach)];
    }
    let (mut answers, mut refused) = (Vec::new(), Vec::new());
    for part in call.references.chunks(call.references.len().div_ceil(PARTS)) {
        let part = Call { references: part.to_vec(), ..call.clone() };
        // The server may have done part of it before it refused.
        let asked = ask(session, &part, part.tries + 1, reach);
        answers.extend(asked.answers);
        refused.extend(asked.refused);
    }
    if answers.is_empty() {
        return vec![refusal(session, call, why, reach)];
    }
    answers.extend(refused.into_iter().flat_map(|(part, why)| apart(session, part, why, reach)));
    answers
}

/// What asking a call came to.
struct Asked {
    /// Each way its messages came out, with those that did.
    answers: Vec<Answer>,
    /// The messages the server refused as one, when there are any, and why.
    refused: Option<(Call, ServerError)>,
}

/// Asks `call` of the server, as its `tries`th try, unless it is out of `reach`.
fn ask(session: &mut dyn Session, call: &Call, tries: u32, reach: &mut Reach) -> Asked {
    if let Reach::Lost(_) = reach {
        return Asked { answers: vec![Answer { call: call.clone(), reply: Reply::Later }], refused: None };
    }
    let Answered { each, rest } = session.perform(&Call { tries, ..call.clone() });
    if !each.is_empty() {
        reach.heard(None);
    }
    reach.heard(rest.as_ref());
    let told: HashSet<&RemoteRef> = each.iter().map(|(reference, _)| reference).collect();
    let untold: Vec<RemoteRef> = call.references.iter().filter(|named| !told.contains(named)).cloned().collect();
    let mut answers: Vec<Answer> = Vec::new();
    for (reference, fate) in each {
        sort(&mut answers, call, reference, fate);
    }
    let mut answers: Vec<Answer> = answers.into_iter().map(|answer| shown_as_kept(session, answer, reach)).collect();
    if untold.is_empty() {
        return Asked { answers, refused: None };
    }
    let untold = Call { references: untold, ..call.clone() };
    match rest {
        Some(why) if !why.stops_all() && !may_yet_be_read(&why, call.tries) => {
            Asked { answers, refused: Some((untold, why)) }
        }
        _ => {
            answers.push(Answer { call: untold, reply: Reply::Later });
            Asked { answers, refused: None }
        }
    }
}

/// Puts the message of `call` that its server calls `reference` among `answers`, by its `fate`: with those
/// that came out the same way.
fn sort(answers: &mut Vec<Answer>, call: &Call, reference: RemoteRef, fate: Fate) {
    let reply = match fate {
        Fate::Done { renamed } => Reply::Done(renamed.into_iter().map(|new| (reference.clone(), new)).collect()),
        Fate::Gone => Reply::Gone,
        Fate::Elsewhere => Reply::Elsewhere { read_back: None },
        Fate::Refused(why) if may_yet_be_read(&why, call.tries) => Reply::Later,
        Fate::Refused(why) => Reply::Refused { why, read_back: None },
    };
    let is_alike = |answer: &&mut Answer| match (&answer.reply, &reply) {
        (Reply::Done(_), Reply::Done(_)) => true,
        (one, other) => one == other,
    };
    match answers.iter_mut().find(is_alike) {
        Some(answer) => {
            answer.call.references.push(reference);
            if let (Reply::Done(renamed), Reply::Done(new)) = (&mut answer.reply, reply) {
                renamed.extend(new);
            }
        }
        None => answers.push(Answer { call: Call { references: vec![reference], ..call.clone() }, reply }),
    }
}

/// The answer to `call`, which the server refused as one for `why`. A change it refused so it is taken
/// to have made no part of.
fn refusal(session: &mut dyn Session, call: Call, why: ServerError, reach: &mut Reach) -> Answer {
    let deletes = call.work.deletes();
    let refused = Answer { call, reply: Reply::Refused { why, read_back: None } };
    if deletes { shown_as_kept(session, refused, reach) } else { refused }
}

/// `answer` with the messages it refuses, or that were changed elsewhere, read back, for them to show
/// here as the server keeps them. What it didn't delete is gone from here until then: until it can be
/// read back, the deletion is asked again later, and answered so again. A change that can't be is undone
/// here whole, and what the server made of it comes with a sync.
fn shown_as_kept(session: &mut dyn Session, answer: Answer, reach: &mut Reach) -> Answer {
    let Answer { call, reply } = answer;
    if !matches!(reply, Reply::Refused { .. } | Reply::Elsewhere { .. }) {
        return Answer { call, reply };
    }
    let read = match reach {
        Reach::Lost(_) => None,
        Reach::Held | Reach::InDoubt(_) => {
            let read = read_back(session, &call.references);
            reach.heard(read.as_ref().err());
            read.ok()
        }
    };
    let reply = match (reply, read) {
        (_, None) if call.work.deletes() => Reply::Later,
        (Reply::Refused { why, .. }, read_back) => Reply::Refused { why, read_back },
        (_, read_back) => Reply::Elsewhere { read_back },
    };
    Answer { call, reply }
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
        answers: answers.into_iter().flat_map(|(references, reply)| told_apart(references, reply)).collect(),
        failure: reach.failure(),
    }
}

/// The answer `reply` to being asked for the messages `references` names: those it left out, which the
/// server wouldn't say of now, are asked for again later.
fn told_apart(references: Vec<RemoteRef>, mut reply: DoubtReply) -> Vec<DoubtAnswer> {
    let mut left_out = HashSet::new();
    if let DoubtReply::Read(read_back) = &mut reply {
        left_out.extend(read_back.changes.iter_mut().flat_map(|changes| mem::take(&mut changes.left_out)));
    }
    let (later, told): (Vec<_>, Vec<_>) = references.into_iter().partition(|named| left_out.contains(named));
    let answers = [(told, reply), (later, DoubtReply::Later)].into_iter();
    let named = answers.filter(|(references, _)| !references.is_empty());
    named.map(|(references, reply)| DoubtAnswer { references, reply }).collect()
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
    /// Notes that the server answered one thing asked of it, or how that failed: a failure that
    /// doesn't stop everything is an answer.
    fn heard(&mut self, failure: Option<&ServerError>) {
        *self = match (mem::replace(self, Self::Held), failure.filter(|why| why.stops_all())) {
            (Self::Lost(why), _) => Self::Lost(why),
            (_, None) => Self::Held,
            (Self::Held, Some(why @ ServerError::Unavailable(_))) => Self::InDoubt(why.clone()),
            (Self::Held | Self::InDoubt(_), Some(why)) => Self::Lost(why.clone()),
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
        reach.heard(answered.as_ref().err());
        (item, answered.unwrap_or_else(|_| later()))
    });
    answered.collect()
}

/// How the server answers the upload of `save`, built here as its copy; a failure only when it
/// stops everything.
fn save_reply(session: &mut dyn Session, save: &DraftSave) -> Result<SaveReply, ServerError> {
    match session.save_draft(save, &build(&save.copy, Purpose::Draft, save.stamp_of_try())) {
        Ok(copy) => Ok(SaveReply::Saved(copy)),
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
