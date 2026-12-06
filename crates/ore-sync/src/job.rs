//! The work an account's worker does for its syncing: one [`Job`] at a time through the account's
//! session ([`run`]), what came of it handed back as [`Done`] for the store.

use ore_core::{Call, ChangeSet, RemoteMailbox, RemoteRef, ServerError, SyncScope, SyncState, Work};

use crate::{Session, Synced};

/// One job for an account's worker, with what it needs from the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// List the mailboxes, and the scopes the server is read by.
    List,
    /// Hand these calls over, as the store claimed them.
    Perform(Vec<Call>),
    /// Read what changed in `scope` since `state`.
    Sync { scope: SyncScope, state: SyncState },
}

/// What came of a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Listed(Result<Listing, ServerError>),
    Performed(Performed),
    Synced(Result<Synced, ServerError>),
}

/// The account's mailboxes as the server lists them, and the scopes it is read by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub mailboxes: Vec<RemoteMailbox>,
    pub scopes: Vec<SyncScope>,
}

/// How the server answered the calls handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Performed {
    /// Every call, answered, in the order they were handed over.
    pub answers: Vec<Answer>,
    /// What stopped the calls short: those after it weren't tried, and wait for a later try.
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
    /// Not done, for a reason that passes: asked again later.
    Later,
    /// Refused for good, for this reason. Messages it wouldn't delete are read back, so they show
    /// here again.
    Refused { why: ServerError, read_back: Option<ReadBack> },
}

/// Messages read back from the server, with its mailboxes as they are now, so wherever it files
/// them is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadBack {
    pub mailboxes: Vec<RemoteMailbox>,
    pub changes: Vec<ChangeSet>,
}

impl Job {
    /// What came of this job when no worker could do it, for `error`: the calls it hands over are
    /// asked again later.
    pub fn failed(self, error: ServerError) -> Done {
        match self {
            Self::List => Done::Listed(Err(error)),
            Self::Perform(calls) => Done::Performed(Performed {
                answers: calls.into_iter().map(|call| Answer { call, reply: Reply::Later }).collect(),
                failure: Some(error),
            }),
            Self::Sync { .. } => Done::Synced(Err(error)),
        }
    }
}

/// Does `job` through `session`.
pub fn run(session: &mut dyn Session, job: Job) -> Done {
    match job {
        Job::List => {
            Done::Listed(session.mailboxes().map(|mailboxes| Listing { scopes: session.scopes(&mailboxes), mailboxes }))
        }
        Job::Perform(calls) => Done::Performed(perform(session, calls)),
        Job::Sync { scope, state } => Done::Synced(session.sync(&scope, &state)),
    }
}

/// Hands `calls` over in turn, until one meets a failure that stops everything.
fn perform(session: &mut dyn Session, calls: Vec<Call>) -> Performed {
    let mut answers = Vec::with_capacity(calls.len());
    let mut failure = None;
    for call in calls {
        let reply = match failure {
            Some(_) => Reply::Later,
            None => reply(session, &call).unwrap_or_else(|error| {
                failure = Some(error);
                Reply::Later
            }),
        };
        answers.push(Answer { call, reply });
    }
    Performed { answers, failure }
}

/// How the server answers `call`; a failure only when it stops everything.
fn reply(session: &mut dyn Session, call: &Call) -> Result<Reply, ServerError> {
    let why = match session.perform(call) {
        Ok(renamed) => return Ok(Reply::Done(renamed)),
        Err(error) if error.stops_all() => return Err(error),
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

/// The messages the server calls by `references`, read back with its mailboxes.
fn read_back(session: &mut dyn Session, references: &[RemoteRef]) -> Result<ReadBack, ServerError> {
    let mailboxes = session.mailboxes()?;
    let changes = session.refetch(references)?;
    Ok(ReadBack { mailboxes, changes })
}

#[cfg(test)]
mod tests;
