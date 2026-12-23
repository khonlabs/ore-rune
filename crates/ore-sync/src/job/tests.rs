use ore_core::{
    AccountId, Call, Change, ChangeSet, DraftSave, Flags, MailboxRole, RemoteMailbox, RemoteRef, SavedCopy, SearchHits,
    SearchPage, ServerError, ServerSearch, SyncScope, SyncState, ThreadSearch, Work,
};
use ore_mime::builder::Built;

use super::{
    Answer, Done, DoubtAnswer, DoubtReply, Job, Listing, PARTS, Performed, ReadBack, Reply, Reread, SaveAnswer,
    SaveReply, TRIES_UNREAD, run,
};
use crate::demo::tests::{draft_save, header, listing, name, reference, server};
use crate::demo::{DemoServer, DemoSession};
use crate::graph::testing::{Failure, Graph, account, at, message};
use crate::{Answered, Session};

fn call(work: Work, references: &[&str]) -> Call {
    Call {
        account: AccountId(1),
        work,
        references: references.iter().map(|r| reference(r)).collect(),
        from: None,
        tries: 1,
    }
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

/// A demo server that holds `count` messages, `m0` on, in INBOX, and won't change `protected`.
fn holding(count: usize, protected: &[usize]) -> (DemoServer, Vec<RemoteRef>) {
    let server = DemoServer::new(listing());
    let names: Vec<RemoteRef> = (0..count).map(|n| reference(&format!("m{n}"))).collect();
    for (seconds, name) in (0..).zip(&names) {
        server.put(header(name.as_str(), "INBOX", seconds));
    }
    for n in protected {
        server.protect(names[*n].clone());
    }
    (server, names)
}

/// The messages of `answers` refused, and those done, each in order.
fn refused_and_done(answers: &[Answer]) -> (Vec<&RemoteRef>, Vec<&RemoteRef>) {
    let named = |refused: bool| {
        let of = answers.iter().filter(move |answer| matches!(answer.reply, Reply::Refused { .. }) == refused);
        of.flat_map(|answer| &answer.call.references).collect()
    };
    (named(true), named(false))
}

#[test]
fn a_message_the_server_wont_change_leaves_the_rest_of_its_call_done() {
    let (server, names) = holding(4, &[1]);
    let asked = Call { account: AccountId(1), work: read(), references: names.clone(), from: None, tries: 1 };
    let Done::Performed(done) = run(&mut server.session(), perform(vec![asked.clone()])) else { panic!() };
    let (refused, changed) = refused_and_done(&done.answers);
    assert_eq!((refused, changed), (vec![&names[1]], vec![&names[0], &names[2], &names[3]]));
    assert!(done.answers.iter().all(|answer| (&answer.call.work, answer.call.tries) == (&asked.work, 1)));
    assert_eq!(server.message(&names[3]).unwrap().flags, Flags::SEEN);
    assert_eq!((server.calls(), done.failure), (5, None), "asked together, then each on its own");

    let deletion = Call { work: Work::DeleteForever, ..asked };
    let Done::Performed(done) = run(&mut server.session(), perform(vec![deletion])) else { panic!() };
    let (refused, deleted) = refused_and_done(&done.answers);
    assert_eq!((refused, deleted.len()), (vec![&names[1]], 3));
    assert_eq!(server.message(&names[0]), None);
}

#[test]
fn one_message_among_a_thousand_is_found_in_a_few_asks_and_a_change_refused_of_all_in_fewer() {
    let (server, names) = holding(1_000, &[700]);
    let asked = Call { account: AccountId(1), work: read(), references: names.clone(), from: None, tries: 1 };
    let Done::Performed(done) = run(&mut server.session(), perform(vec![asked.clone()])) else { panic!() };
    let (refused, changed) = refused_and_done(&done.answers);
    assert_eq!((refused, changed.len()), (vec![&names[700]], 999));
    assert!(server.calls() < 40, "{} asks", server.calls());

    let mut stubborn = Stubborn::new(offline());
    let Done::Performed(done) = run(&mut stubborn, perform(vec![asked.clone()])) else { panic!() };
    let no = Reply::Refused { why: ServerError::Refused("No.".to_owned()), read_back: None };
    assert_eq!(done.answers, [Answer { call: asked, reply: no }]);
    assert_eq!(stubborn.performed, 1 + PARTS);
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
    let calls = vec![call(read(), &["m1"]), call(Work::DeleteForever, &["m2"]), call(read(), &["m3"])];
    let saves = vec![draft_save()];
    let done = run(&mut server.session(), Job::Perform { calls: calls.clone(), saves: saves.clone() });
    let later: Vec<Answer> = calls.iter().map(|call| Answer { call: call.clone(), reply: Reply::Later }).collect();
    let unsaved = saves.iter().map(|save| SaveAnswer { save: save.clone(), reply: SaveReply::Later }).collect();
    assert_eq!(done, Done::Performed(Performed { answers: later, saves: unsaved, failure: Some(offline()) }));
    assert_eq!(server.calls(), 2, "one more tells that it is the server, and nothing after it is tried");

    // One that asks Ore to slow down, or turns it away, says so for all of it.
    server.fail_with(Some(ServerError::RateLimited("Slow down.".to_owned())));
    run(&mut server.session(), Job::Perform { calls, saves });
    assert_eq!(server.calls(), 3);
}

#[test]
fn drafts_are_uploaded_after_the_calls_each_as_its_copy() {
    let server = server();
    let mut folders = listing();
    folders.push(RemoteMailbox::new(name("Drafts"), MailboxRole::Drafts, "Drafts"));
    server.list(folders);
    let first = draft_save();
    let nowhere = DraftSave { mailbox: name("Notes"), ..draft_save() };
    let job = Job::Perform { calls: vec![call(read(), &["m1"])], saves: vec![first.clone(), nowhere] };
    let Done::Performed(performed) = run(&mut server.session(), job) else { panic!() };

    assert_eq!(performed.answers[0].reply, Reply::Done(Vec::new()));
    let [SaveAnswer { save, reply: SaveReply::Saved(kept) }, refused] = performed.saves.as_slice() else {
        panic!("{:?}", performed.saves)
    };
    assert_eq!(save, &first);
    assert!(matches!(&refused.reply, SaveReply::Refused(ServerError::Refused(_))), "{refused:?}");
    assert_eq!(performed.failure, None);
    let copy = server.message(&kept.reference).unwrap();
    assert_eq!((copy.mailboxes, copy.flags), (vec![name("Drafts")], first.flags));
    assert_eq!((copy.subject, copy.draft_id), (first.copy.subject, first.copy.draft), "built as its copy");
}

/// A server that takes no call, for `why`, and reads nothing back but `reads`.
struct Stubborn {
    why: ServerError,
    refetch: ServerError,
    reads: Vec<RemoteRef>,
    /// How many calls it was asked.
    performed: usize,
}

impl Stubborn {
    /// One that refuses every call, and reads nothing back, for this reason.
    fn new(refetch: ServerError) -> Self {
        Self { why: ServerError::Refused("No.".to_owned()), refetch, reads: Vec::new(), performed: 0 }
    }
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

    fn perform(&mut self, _: &Call) -> Answered {
        self.performed += 1;
        Answered { each: Vec::new(), rest: Some(self.why.clone()) }
    }

    fn save_draft(&mut self, _: &DraftSave, _: &Built) -> Result<SavedCopy, ServerError> {
        Err(self.why.clone())
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        let reads = references.iter().all(|reference| self.reads.contains(reference));
        if reads { Ok(Vec::new()) } else { Err(self.refetch.clone()) }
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

/// A session with a demo server that answers all but what is asked of `dropped`, for which no answer
/// ever comes, as from a server that fails on one message.
pub(crate) struct Dropping {
    pub(crate) session: DemoSession,
    pub(crate) dropped: RemoteRef,
}

impl Session for Dropping {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        self.session.mailboxes()
    }

    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
        self.session.scopes(mailboxes)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        self.session.sync(scope, state)
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        self.session.older(scope, state)
    }

    fn perform(&mut self, call: &Call) -> Answered {
        if call.references.contains(&self.dropped) {
            return Answered { each: Vec::new(), rest: Some(offline()) };
        }
        self.session.perform(call)
    }

    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
        self.session.save_draft(save, message)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        self.session.refetch(references)
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        self.session.source(reference)
    }

    fn search(&mut self, search: &ServerSearch, found: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        self.session.search(search, found)
    }

    fn search_thread(&mut self, thread: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        self.session.search_thread(thread)
    }
}

#[test]
fn a_call_the_server_keeps_dropping_holds_up_none_after_it() {
    let server = server();
    let mut session = Dropping { session: server.session(), dropped: reference("m1") };
    let calls = vec![call(read(), &["m1"]), call(read(), &["m2"]), call(Work::DeleteForever, &["m3"])];
    let Done::Performed(done) = run(&mut session, perform(calls)) else { panic!() };
    let replies: Vec<&Reply> = done.answers.iter().map(|answer| &answer.reply).collect();
    assert_eq!(replies, [&Reply::Later, &Reply::Done(Vec::new()), &Reply::Done(Vec::new())]);
    assert_eq!(done.failure, None, "the server answered the rest: it is there");

    // On its own, nothing tells it from a server that is gone.
    let alone = call(read(), &["m1"]);
    let done = run(&mut session, perform(vec![alone.clone()]));
    assert_eq!(done, performed(vec![Answer { call: alone, reply: Reply::Later }], Some(offline())));
}

#[test]
fn a_refused_deletion_that_cant_be_read_back_is_asked_again_later() {
    let deletion = call(Work::DeleteForever, &["m1"]);
    let mut stubborn = Stubborn::new(ServerError::Garbled("What?".to_owned()));
    let done = run(&mut stubborn, perform(vec![deletion.clone()]));
    let later = Answer { call: deletion.clone(), reply: Reply::Later };
    assert_eq!(done, performed(vec![later.clone()], None));

    let mut stubborn = Stubborn::new(offline());
    let done = run(&mut stubborn, perform(vec![deletion]));
    assert_eq!(done, performed(vec![later], Some(offline())));
}

#[test]
fn a_job_no_worker_could_do_fails_and_leaves_its_calls_and_drafts_for_later() {
    assert_eq!(Job::List.failed(offline()), Done::Listed(Err(offline())));
    let sync = Job::Sync { scope: SyncScope::Account, state: SyncState::default() };
    assert_eq!(sync.failed(offline()), Done::Synced(Err(offline())));

    let calls = vec![call(read(), &["m1"]), call(Work::DeleteForever, &["m2"])];
    let saves = vec![draft_save()];
    let answers = calls.iter().map(|call| Answer { call: call.clone(), reply: Reply::Later }).collect();
    let unsaved = saves.iter().map(|save| SaveAnswer { save: save.clone(), reply: SaveReply::Later }).collect();
    let failed = Job::Perform { calls, saves }.failed(offline());
    assert_eq!(failed, Done::Performed(Performed { answers, saves: unsaved, failure: Some(offline()) }));
}

#[test]
fn messages_in_doubt_are_read_again_together() {
    let server = server();
    let doubtful = vec![reference("m1"), reference("gone")];
    let Done::Reread(reread) = run(&mut server.session(), Job::Reread(doubtful.clone())) else { panic!() };
    let [DoubtAnswer { references, reply: DoubtReply::Read(read_back) }] = reread.answers.as_slice() else {
        panic!("{:?}", reread.answers)
    };
    assert_eq!((references, reread.failure), (&doubtful, None));
    let [changes] = read_back.changes.as_slice() else { panic!("{:?}", read_back.changes) };
    assert_eq!(changes.upserts, [server.message(&reference("m1")).unwrap()]);
    assert_eq!(changes.vanished, [reference("gone")]);

    let later = Done::Reread(Reread {
        answers: vec![DoubtAnswer { references: doubtful.clone(), reply: DoubtReply::Later }],
        failure: Some(offline()),
    });
    assert_eq!(run(&mut Stubborn::new(offline()), Job::Reread(doubtful.clone())), later);
    assert_eq!(Job::Reread(doubtful).failed(offline()), later);
}

#[test]
fn a_message_the_server_wont_say_of_leaves_the_rest_read_again() {
    let refused = ServerError::Refused("No.".to_owned());
    let mut session = Stubborn { reads: ["m1", "m3"].map(reference).into(), ..Stubborn::new(refused) };
    let Done::Reread(reread) = run(&mut session, Job::Reread(["m1", "m2", "m3"].map(reference).into())) else {
        panic!()
    };
    let read: Vec<(&str, bool)> = reread
        .answers
        .iter()
        .map(|answer| (answer.references[0].as_str(), matches!(answer.reply, DoubtReply::Read(_))))
        .collect();
    assert_eq!(read, [("m1", true), ("m2", false), ("m3", true)]);
    assert_eq!(reread.failure, None);
}

#[test]
fn a_message_the_server_says_nothing_of_as_it_reads_others_is_asked_for_again_apart() {
    let graph = Graph::new();
    let source = message("ploy@example.com", "Hi", "1@x");
    let ids = [0, 1].map(|n| RemoteRef::new(graph.put(&source, "f-inbox", at(n))));
    graph.fail(Failure::refusing(500, "ErrorInternalServerError").at(&format!("/me/messages/{}?", ids[0])));

    let Done::Reread(reread) = run(&mut account(&graph).session(), Job::Reread(ids.to_vec())) else { panic!() };

    let [read, unsaid] = reread.answers.as_slice() else { panic!("{:?}", reread.answers) };
    let DoubtReply::Read(read_back) = &read.reply else { panic!("{read:?}") };
    let found: Vec<_> = read_back.changes.iter().flat_map(|changes| &changes.upserts).collect();
    assert_eq!((read.references.as_slice(), &found[0].reference, found.len()), (&ids[1..], &ids[1], 1));
    assert_eq!(*unsaid, DoubtAnswer { references: ids[..1].to_vec(), reply: DoubtReply::Later });
    assert_eq!(reread.failure, None);
}

#[test]
fn a_draft_the_server_refuses_is_answered_so_and_the_job_goes_on() {
    let saves = vec![draft_save(), draft_save()];
    let mut stubborn = Stubborn::new(offline());
    let Done::Performed(performed) = run(&mut stubborn, Job::Perform { calls: Vec::new(), saves }) else { panic!() };
    let replies: Vec<&SaveReply> = performed.saves.iter().map(|answer| &answer.reply).collect();
    let no = SaveReply::Refused(ServerError::Refused("No.".to_owned()));
    assert_eq!((replies, performed.failure), (vec![&no, &no], None));
}

#[test]
fn an_answer_ore_cant_read_is_no_refusal_until_it_has_come_time_after_time() {
    let garbled = ServerError::Garbled("What?".to_owned());
    let mut server = Stubborn { why: garbled.clone(), ..Stubborn::new(offline()) };
    let mut tried = |tries| {
        let calls = vec![Call { tries, ..call(read(), &["m1"]) }];
        let saves = vec![DraftSave { tries, ..draft_save() }];
        let Done::Performed(mut done) = run(&mut server, Job::Perform { calls, saves }) else { panic!() };
        assert_eq!(done.failure, None, "the server goes on serving the rest");
        (done.answers.remove(0).reply, done.saves.remove(0).reply)
    };
    for tries in 1..TRIES_UNREAD {
        assert_eq!(tried(tries), (Reply::Later, SaveReply::Later), "try {tries}");
    }
    let given_up = Reply::Refused { why: garbled.clone(), read_back: None };
    assert_eq!(tried(TRIES_UNREAD), (given_up, SaveReply::Refused(garbled)));
}
