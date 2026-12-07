use ore_core::{
    AccountId, Call, Change, ChangeSet, DraftSave, Flags, MailboxRole, RemoteMailbox, RemoteRef, SearchHits,
    SearchPage, ServerError, ServerSearch, SyncScope, SyncState, ThreadSearch, Work,
};

use super::{Answer, Done, Job, Listing, Performed, ReadBack, Reply, SaveAnswer, SaveReply, run};
use crate::Session;
use crate::demo::tests::{draft_save, header, listing, name, reference, server};

fn call(work: Work, references: &[&str]) -> Call {
    Call { account: AccountId(1), work, references: references.iter().map(|r| reference(r)).collect(), tries: 1 }
}

fn read() -> Work {
    Work::Change(Change { set: Flags::SEEN, clear: Flags::empty(), refile: None })
}

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

/// The job handing `calls` over, with no draft to upload.
fn perform(calls: Vec<Call>) -> Job {
    Job::Perform { calls, saves: Vec::new() }
}

/// How `calls` and no draft were answered, stopped short by `failure`.
fn performed(answers: Vec<Answer>, failure: Option<ServerError>) -> Done {
    Done::Performed(Performed { answers, saves: Vec::new(), failure })
}

#[test]
fn listing_gives_the_mailboxes_and_the_scopes_they_are_read_by() {
    let server = server();
    let done = run(&mut server.session(), Job::List);
    assert_eq!(
        done,
        Done::Listed(Ok(Listing { mailboxes: listing(), scopes: vec![SyncScope::Account], senders: None }))
    );

    server.fail_with(Some(offline()));
    assert_eq!(run(&mut server.session(), Job::List), Done::Listed(Err(offline())));
}

#[test]
fn a_sync_reads_one_change_set() {
    let done = run(&mut server().session(), Job::Sync { scope: SyncScope::Account, state: SyncState::default() });
    let Done::Synced(Ok(changes)) = done else { panic!("{done:?}") };
    assert!(changes.more());
    assert_eq!(changes.upserts.len(), 2);
}

#[test]
fn calls_are_answered_in_turn_each_as_the_server_answers_it() {
    let server = server();
    server.protect(reference("m2"));
    let calls = vec![call(read(), &["m1"]), call(read(), &["m2"]), call(Work::DeleteForever, &["m3"])];
    let Done::Performed(performed) = run(&mut server.session(), perform(calls.clone())) else { panic!() };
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
    let done = run(&mut server.session(), perform(vec![deletion.clone()]));
    let Done::Performed(Performed { answers, saves, failure: None }) = done else { panic!("{done:?}") };
    assert_eq!(saves, Vec::new());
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
fn a_failure_that_stops_everything_leaves_the_calls_and_drafts_after_it_for_later() {
    let server = server();
    server.fail_with(Some(offline()));
    let calls = vec![call(read(), &["m1"]), call(Work::DeleteForever, &["m2"])];
    let saves = vec![draft_save(Some("d1"))];
    let done = run(&mut server.session(), Job::Perform { calls: calls.clone(), saves: saves.clone() });
    let later: Vec<Answer> = calls.into_iter().map(|call| Answer { call, reply: Reply::Later }).collect();
    let unsaved = saves.into_iter().map(|save| SaveAnswer { save, reply: SaveReply::Later }).collect();
    assert_eq!(done, Done::Performed(Performed { answers: later, saves: unsaved, failure: Some(offline()) }));
    assert_eq!(server.calls(), 1, "nothing after the first was tried");
}

#[test]
fn drafts_are_uploaded_after_the_calls_each_as_its_copy_and_in_place_of_the_one_before() {
    let server = server();
    let mut folders = listing();
    folders.push(RemoteMailbox::new(name("Drafts"), MailboxRole::Drafts, "Drafts"));
    server.list(folders);
    server.put(header("d1", "Drafts", 9));
    let first = draft_save(Some("d1"));
    let nowhere = DraftSave { mailbox: name("Notes"), ..draft_save(None) };
    let job = Job::Perform { calls: vec![call(read(), &["m1"])], saves: vec![first.clone(), nowhere] };
    let Done::Performed(performed) = run(&mut server.session(), job) else { panic!() };

    assert_eq!(performed.answers[0].reply, Reply::Done(Vec::new()));
    let [SaveAnswer { save, reply: SaveReply::Saved(kept) }, refused] = performed.saves.as_slice() else {
        panic!("{:?}", performed.saves)
    };
    assert_eq!(save, &first);
    assert!(matches!(&refused.reply, SaveReply::Refused(ServerError::Refused(_))), "{refused:?}");
    assert_eq!(performed.failure, None);
    let copy = server.message(kept).unwrap();
    assert_eq!((copy.mailboxes, copy.flags), (vec![name("Drafts")], first.flags));
    assert_eq!((copy.subject, copy.draft_id), (first.copy.subject, first.copy.draft), "built as its copy");
    assert_eq!(server.message(&reference("d1")), None, "the copy it replaced is gone");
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

    fn sync(&mut self, _: &SyncScope, _: &SyncState) -> Result<ChangeSet, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }

    fn older(&mut self, _: &SyncScope, _: &SyncState) -> Result<ChangeSet, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }

    fn perform(&mut self, _: &Call) -> Result<Vec<(RemoteRef, RemoteRef)>, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }

    fn save_draft(&mut self, _: &DraftSave, _: &[u8]) -> Result<RemoteRef, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }

    fn refetch(&mut self, _: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        Err(self.refetch.clone())
    }

    fn source(&mut self, _: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }

    fn search(&mut self, _: &ServerSearch, _: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }

    fn search_thread(&mut self, _: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        Err(ServerError::Refused("No.".to_owned()))
    }
}

#[test]
fn a_refused_deletion_that_cant_be_read_back_is_asked_again_later() {
    let deletion = call(Work::DeleteForever, &["m1"]);
    let mut stubborn = Stubborn { refetch: ServerError::Garbled("What?".to_owned()) };
    let done = run(&mut stubborn, perform(vec![deletion.clone()]));
    let later = Answer { call: deletion.clone(), reply: Reply::Later };
    assert_eq!(done, performed(vec![later.clone()], None));

    let mut stubborn = Stubborn { refetch: offline() };
    let done = run(&mut stubborn, perform(vec![deletion]));
    assert_eq!(done, performed(vec![later], Some(offline())));
}

#[test]
fn a_job_no_worker_could_do_fails_and_leaves_its_calls_and_drafts_for_later() {
    assert_eq!(Job::List.failed(offline()), Done::Listed(Err(offline())));
    let sync = Job::Sync { scope: SyncScope::Account, state: SyncState::default() };
    assert_eq!(sync.failed(offline()), Done::Synced(Err(offline())));

    let calls = vec![call(read(), &["m1"]), call(Work::DeleteForever, &["m2"])];
    let saves = vec![draft_save(None)];
    let answers = calls.iter().map(|call| Answer { call: call.clone(), reply: Reply::Later }).collect();
    let unsaved = saves.iter().map(|save| SaveAnswer { save: save.clone(), reply: SaveReply::Later }).collect();
    let failed = Job::Perform { calls, saves }.failed(offline());
    assert_eq!(failed, Done::Performed(Performed { answers, saves: unsaved, failure: Some(offline()) }));
}

#[test]
fn a_draft_the_server_refuses_is_answered_so_and_the_job_goes_on() {
    let saves = vec![draft_save(None), draft_save(Some("d1"))];
    let mut stubborn = Stubborn { refetch: offline() };
    let Done::Performed(performed) = run(&mut stubborn, Job::Perform { calls: Vec::new(), saves }) else { panic!() };
    let replies: Vec<&SaveReply> = performed.saves.iter().map(|answer| &answer.reply).collect();
    let no = SaveReply::Refused(ServerError::Refused("No.".to_owned()));
    assert_eq!((replies, performed.failure), (vec![&no, &no], None));
}
