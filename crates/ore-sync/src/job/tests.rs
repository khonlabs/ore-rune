use ore_core::{
    AccountId, Call, Change, ChangeSet, Flags, RemoteMailbox, RemoteRef, ServerError, SyncScope, SyncState, Work,
};

use super::{Answer, Done, Job, Listing, Performed, ReadBack, Reply, run};
use crate::demo::tests::{header, listing, reference, server};
use crate::{Session, Synced};

fn call(work: Work, references: &[&str]) -> Call {
    Call { account: AccountId(1), work, references: references.iter().map(|r| reference(r)).collect(), tries: 1 }
}

fn read() -> Work {
    Work::Change(Change { set: Flags::SEEN, clear: Flags::empty(), refile: None })
}

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

#[test]
fn listing_gives_the_mailboxes_and_the_scopes_they_are_read_by() {
    let server = server();
    let done = run(&mut server.session(), Job::List);
    assert_eq!(done, Done::Listed(Ok(Listing { mailboxes: listing(), scopes: vec![SyncScope::Account] })));

    server.fail_with(Some(offline()));
    assert_eq!(run(&mut server.session(), Job::List), Done::Listed(Err(offline())));
}

#[test]
fn a_sync_reads_one_change_set() {
    let done = run(&mut server().session(), Job::Sync { scope: SyncScope::Account, state: SyncState::default() });
    let Done::Synced(Ok(Synced { changes, more: true })) = done else { panic!("{done:?}") };
    assert_eq!(changes.upserts.len(), 2);
}

#[test]
fn calls_are_answered_in_turn_each_as_the_server_answers_it() {
    let server = server();
    server.protect(reference("m2"));
    let calls = vec![call(read(), &["m1"]), call(read(), &["m2"]), call(Work::DeleteForever, &["m3"])];
    let Done::Performed(performed) = run(&mut server.session(), Job::Perform(calls.clone())) else { panic!() };
    assert_eq!(performed.failure, None);
    let replies: Vec<&Reply> = performed.answers.iter().map(|answer| &answer.reply).collect();
    assert_eq!(replies[0], &Reply::Done(Vec::new()));
    assert!(matches!(replies[1], Reply::Refused { why: ServerError::Refused(_), read_back: None }), "{replies:?}");
    assert_eq!(replies[2], &Reply::Done(Vec::new()));
    let answered: Vec<&Call> = performed.answers.iter().map(|answer| &answer.call).collect();
    assert_eq!(answered, calls.iter().collect::<Vec<_>>(), "in the order handed over");
    assert_eq!(server.message(&reference("m1")).unwrap().flags, Flags::SEEN);
}

#[test]
fn a_deletion_the_server_refuses_is_read_back_with_its_mailboxes() {
    let server = server();
    server.protect(reference("m1"));
    let deletion = call(Work::DeleteForever, &["m1"]);
    let done = run(&mut server.session(), Job::Perform(vec![deletion.clone()]));
    let Done::Performed(Performed { answers, failure: None }) = done else { panic!("{done:?}") };
    let [Answer { call, reply: Reply::Refused { why: ServerError::Refused(_), read_back: Some(read_back) } }] =
        answers.as_slice()
    else {
        panic!("{answers:?}")
    };
    assert_eq!(call, &deletion);
    let mut changes = ChangeSet::new(SyncScope::Account);
    changes.upserts.push(header("m1", "INBOX", 0));
    assert_eq!(read_back, &ReadBack { mailboxes: listing(), changes: vec![changes] });
}

#[test]
fn a_failure_that_stops_everything_leaves_the_calls_after_it_for_later() {
    let server = server();
    server.fail_with(Some(offline()));
    let calls = vec![call(read(), &["m1"]), call(Work::DeleteForever, &["m2"])];
    let done = run(&mut server.session(), Job::Perform(calls.clone()));
    let later: Vec<Answer> = calls.into_iter().map(|call| Answer { call, reply: Reply::Later }).collect();
    assert_eq!(done, Done::Performed(Performed { answers: later, failure: Some(offline()) }));
    assert_eq!(server.calls(), 1, "the second was never tried");
}

/// A server that refuses every call, and reads nothing back.
struct Stubborn {
    refetch: ServerError,
}

impl Session for Stubborn {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        Ok(listing())
    }

    fn scopes(&self, _: &[RemoteMailbox]) -> Vec<SyncScope> {
        vec![SyncScope::Account]
    }

    fn sync(&mut self, _: &SyncScope, _: &SyncState) -> Result<Synced, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }

    fn perform(&mut self, _: &Call) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }

    fn refetch(&mut self, _: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        Err(self.refetch.clone())
    }

    fn source(&mut self, _: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }
}

#[test]
fn a_refused_deletion_that_cant_be_read_back_is_asked_again_later() {
    let deletion = call(Work::DeleteForever, &["m1"]);
    let mut stubborn = Stubborn { refetch: ServerError::Garbled("What?".to_owned()) };
    let done = run(&mut stubborn, Job::Perform(vec![deletion.clone()]));
    let later = Answer { call: deletion.clone(), reply: Reply::Later };
    assert_eq!(done, Done::Performed(Performed { answers: vec![later.clone()], failure: None }));

    let mut stubborn = Stubborn { refetch: offline() };
    let done = run(&mut stubborn, Job::Perform(vec![deletion]));
    assert_eq!(done, Done::Performed(Performed { answers: vec![later], failure: Some(offline()) }));
}

#[test]
fn a_job_no_worker_could_do_fails_and_leaves_its_calls_for_later() {
    assert_eq!(Job::List.failed(offline()), Done::Listed(Err(offline())));
    let sync = Job::Sync { scope: SyncScope::Account, state: SyncState::default() };
    assert_eq!(sync.failed(offline()), Done::Synced(Err(offline())));

    let calls = vec![call(read(), &["m1"]), call(Work::DeleteForever, &["m2"])];
    let answers = calls.iter().map(|call| Answer { call: call.clone(), reply: Reply::Later }).collect();
    assert_eq!(Job::Perform(calls).failed(offline()), Done::Performed(Performed { answers, failure: Some(offline()) }));
}
