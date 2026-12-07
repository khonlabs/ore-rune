//! An account kept in step with the demo server end to end: the state machine, the store and the
//! server, with the jobs run in turn as the account's worker would.

use ore_core::request::HOLD;
use ore_core::sync::{FULL_PASS_EVERY, Last, State};
use ore_core::{
    Account, AccountId, Action, Change, Draft, DraftId, Flags, MailIntent, MailStore, MailboxRole, MessageId, Prefill,
    Provider, RemoteMailbox, Scope, SenderAlias, ServerError, Stage, SyncScope, Timestamp, Upload, fixture,
};

use super::{Older, Syncing, Turn};
use crate::demo::DemoServer;
use crate::demo::tests::{header, listing, name, reference, server};
use crate::{Done, Job, Listing, run};

const ACCOUNT: AccountId = AccountId(1);

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_428_800 + seconds).unwrap()
}

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

/// A store holding the demo account, nothing synced yet.
fn store() -> MailStore {
    let mut store = MailStore::new();
    store.add_account(Account::new(ACCOUNT, Provider::Demo, "me@demo.example", "Me"), Vec::new()).unwrap();
    store
}

/// Runs `job` and every job after it at `now`, as the account's worker and the app do: what came
/// of them all.
fn work(syncing: &mut Syncing, store: &mut MailStore, server: &DemoServer, job: Option<Job>, now: Timestamp) -> Turn {
    let mut session = server.session();
    let mut all = Turn::default();
    let mut job = job;
    while let Some(next) = job {
        let turn = syncing.finished(store, run(&mut session, next), now);
        all.inserted.extend(turn.inserted);
        all.arrived.extend(turn.arrived);
        all.refused.extend(turn.refused);
        all.unsaved.extend(turn.unsaved);
        job = turn.job;
    }
    all
}

/// The demo account with the first full pass with `server` done at 0.
fn synced(server: &DemoServer) -> (MailStore, Syncing) {
    let mut store = store();
    let mut syncing = Syncing::new(ACCOUNT, at(0));
    let job = syncing.wake(&mut store, at(0));
    work(&mut syncing, &mut store, server, job, at(0));
    (store, syncing)
}

fn named(store: &MailStore, remote: &str) -> MessageId {
    store.message_named(ACCOUNT, &reference(remote)).unwrap()
}

#[test]
fn the_first_full_pass_brings_the_servers_mailboxes_and_mail() {
    let server = server();
    let mut store = store();
    let mut syncing = Syncing::new(ACCOUNT, at(0));
    assert_eq!(syncing.next_wake(&store), Some(at(0)));
    let job = syncing.wake(&mut store, at(0));
    assert_eq!(job, Some(Job::List));
    let turn = work(&mut syncing, &mut store, &server, job, at(0));

    let inbox = store.mailbox_named(ACCOUNT, &name("INBOX")).unwrap().id;
    assert!(store.mailbox_named(ACCOUNT, &name("Projects")).is_some());
    let arrived: Vec<MessageId> = ["m1", "m2", "m3"].iter().map(|remote| named(&store, remote)).collect();
    assert_eq!(turn.inserted, arrived);
    assert!(turn.arrived.is_empty(), "the first pass reads what was there already");
    assert!(arrived.iter().all(|id| store.message(*id).unwrap().is_filed_in(inbox)));
    let last = Last::Synced { at: at(0), skipped: vec![] };
    assert_eq!(syncing.state(), &State::Resting { next: at(0) + FULL_PASS_EVERY, last });
    assert_eq!(syncing.next_wake(&store), Some(at(0) + FULL_PASS_EVERY));
    assert_eq!(server.calls(), 3, "listed, then read in two batches");
}

#[test]
fn the_senders_a_listing_brings_become_the_accounts_aliases_and_one_without_leaves_them() {
    let mut store = store();
    let mut syncing = Syncing::new(ACCOUNT, at(0));
    syncing.wake(&mut store, at(0));
    let senders = vec![SenderAlias::new("team@demo.example")];
    let listed = Listing { mailboxes: listing(), scopes: vec![SyncScope::Account], senders: Some(senders.clone()) };
    syncing.finished(&mut store, Done::Listed(Ok(listed)), at(0));
    assert_eq!(store.account(ACCOUNT).unwrap().aliases, senders);

    let mut syncing = Syncing::new(ACCOUNT, at(1));
    syncing.wake(&mut store, at(1));
    let listed = Listing { mailboxes: listing(), scopes: vec![SyncScope::Account], senders: None };
    syncing.finished(&mut store, Done::Listed(Ok(listed)), at(1));
    assert_eq!(store.account(ACCOUNT).unwrap().aliases, senders, "a server that doesn't say leaves them");
}

#[test]
fn a_change_made_here_reaches_the_server_once_its_hold_is_over() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let calls = server.calls();
    let m1 = named(&store, "m1");
    store.apply(&MailIntent::one(Action::MarkRead(true), m1), at(10)).unwrap();
    assert_eq!(syncing.next_wake(&store), Some(at(10) + HOLD));
    assert_eq!(syncing.wake(&mut store, at(12)), None, "held for Undo");

    let job = syncing.wake(&mut store, at(15));
    assert!(matches!(job, Some(Job::Perform { .. })), "{job:?}");
    work(&mut syncing, &mut store, &server, job, at(15));
    assert_eq!(server.message(&reference("m1")).unwrap().flags, Flags::SEEN);
    assert_eq!(server.calls(), calls + 1);
    assert_eq!((store.request(m1), store.waiting_since(m1)), (None, None));
    assert!(store.message(m1).unwrap().is_read());
    assert_eq!(syncing.next_wake(&store), Some(at(0) + FULL_PASS_EVERY), "resting as before");
}

#[test]
fn a_change_taken_back_within_its_hold_never_reaches_the_server() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let calls = server.calls();
    let m1 = named(&store, "m1");
    let undo = store.apply(&MailIntent::one(Action::Archive, m1), at(10)).unwrap();
    store.undo(&undo, at(12));
    assert_eq!(syncing.next_wake(&store), Some(at(0) + FULL_PASS_EVERY));
    assert_eq!(syncing.wake(&mut store, at(20)), None);
    assert_eq!(server.calls(), calls);
}

#[test]
fn what_changes_on_the_server_shows_here_at_the_next_full_pass() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.change(&reference("m2"), &Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: None });
    server.put(header("m4", "Projects", 9));
    server.delete(&reference("m3"));
    assert_eq!(syncing.wake(&mut store, at(299)), None, "not due yet");

    let job = syncing.wake(&mut store, at(300));
    let turn = work(&mut syncing, &mut store, &server, job, at(300));
    assert!(store.message(named(&store, "m2")).unwrap().is_flagged());
    assert_eq!(turn.inserted, [named(&store, "m4")]);
    assert_eq!(turn.arrived, turn.inserted, "read past where the first pass read up to");
    assert_eq!(store.message_named(ACCOUNT, &reference("m3")), None);
}

#[test]
fn an_unreachable_server_pauses_syncing_and_what_waits_goes_once_it_answers() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let m1 = named(&store, "m1");
    store.apply(&MailIntent::one(Action::MarkRead(true), m1), at(10)).unwrap();
    server.fail_with(Some(offline()));
    let job = syncing.wake(&mut store, at(15));
    work(&mut syncing, &mut store, &server, job, at(15));
    assert_eq!(syncing.state(), &State::Paused { until: at(45), error: offline(), failures: 1 });
    assert_eq!(syncing.next_wake(&store), Some(at(45)), "nothing that waits wakes it while paused");
    assert!(store.message(m1).unwrap().is_read(), "it still shows as changed here");

    server.fail_with(None);
    let job = syncing.wake(&mut store, at(45));
    assert_eq!(job, Some(Job::List));
    work(&mut syncing, &mut store, &server, job, at(45));
    assert_eq!(server.message(&reference("m1")).unwrap().flags, Flags::SEEN);
    assert!(matches!(syncing.state(), State::Resting { last: Last::Synced { .. }, .. }));
}

#[test]
fn a_change_the_server_refuses_is_undone_here_and_told() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.protect(reference("m1"));
    let m1 = named(&store, "m1");
    store.apply(&MailIntent::one(Action::MarkRead(true), m1), at(10)).unwrap();
    let job = syncing.wake(&mut store, at(15));
    let turn = work(&mut syncing, &mut store, &server, job, at(15));
    assert!(!store.message(m1).unwrap().is_read(), "back as the server has it");
    assert_eq!(turn.refused.len(), 1);
    assert!(matches!(turn.refused[0].1, ServerError::Refused(_)));
}

#[test]
fn a_message_the_server_wont_delete_comes_back() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.protect(reference("m1"));
    store.apply(&MailIntent::one(Action::DeleteForever, named(&store, "m1")), at(10)).unwrap();
    assert_eq!(store.message_named(ACCOUNT, &reference("m1")), None);

    let job = syncing.wake(&mut store, at(10));
    assert!(matches!(job, Some(Job::Perform { .. })), "a deletion doesn't wait: it can't be undone");
    let turn = work(&mut syncing, &mut store, &server, job, at(10));
    assert_eq!(turn.inserted, [named(&store, "m1")]);
    assert!(turn.arrived.is_empty(), "read back, it was here before");
    assert_eq!(turn.refused.len(), 1);
    assert_eq!(store.pending_work(ACCOUNT).changes, 0);
}

#[test]
fn mail_filed_in_a_mailbox_made_since_the_listing_lists_them_again() {
    let server = server();
    let mut session = server.session();
    let mut store = store();
    let mut syncing = Syncing::new(ACCOUNT, at(0));
    let listed = syncing.wake(&mut store, at(0)).unwrap();
    let turn = syncing.finished(&mut store, run(&mut session, listed), at(0));

    // Made on the server as the account is read, with mail in it the second batch brings.
    let mut listing = listing();
    listing.push(RemoteMailbox::new(name("Receipts"), MailboxRole::Custom, "Receipts"));
    server.list(listing);
    server.put(header("m0", "Receipts", 9));
    work(&mut syncing, &mut store, &server, turn.job, at(0));

    let receipts = store.mailbox_named(ACCOUNT, &name("Receipts")).unwrap().id;
    assert!(store.message(named(&store, "m0")).unwrap().is_filed_in(receipts));
    assert!(matches!(syncing.state(), State::Resting { last: Last::Synced { skipped, .. }, .. } if skipped.is_empty()));
    assert_eq!(server.calls(), 5, "listed, read, refused for Receipts, listed again, read again");
}

#[test]
fn requests_that_come_due_while_the_account_is_read_go_before_the_next_batch() {
    let server = server();
    server.put(header("m4", "INBOX", 4));
    server.put(header("m5", "INBOX", 5));
    let mut session = server.session();
    let mut store = store();
    let mut syncing = Syncing::new(ACCOUNT, at(0));
    let listed = syncing.wake(&mut store, at(0)).unwrap();
    let read = syncing.finished(&mut store, run(&mut session, listed), at(0)).job.unwrap();
    let more = syncing.finished(&mut store, run(&mut session, read), at(0)).job.unwrap();

    store.apply(&MailIntent::one(Action::MarkRead(true), named(&store, "m1")), at(1)).unwrap();
    let turn = syncing.finished(&mut store, run(&mut session, more), at(6));
    assert!(matches!(turn.job, Some(Job::Perform { .. })), "{:?}", turn.job);
    let turn = syncing.finished(&mut store, run(&mut session, turn.job.unwrap()), at(6));
    assert!(matches!(turn.job, Some(Job::Sync { .. })), "then the last batch");
    assert_eq!(server.message(&reference("m1")).unwrap().flags, Flags::SEEN);
}

/// A server keeping drafts: [`server`], listing Drafts too.
fn keeping_drafts() -> DemoServer {
    let server = server();
    let drafts = RemoteMailbox::new(name("Drafts"), MailboxRole::Drafts, "Drafts");
    server.list(listing().into_iter().chain([drafts]).collect());
    server
}

/// The account's draft "Plans", saved at `seconds` saying `text`: the message it is filed as.
fn save_draft(store: &mut MailStore, text: &str, seconds: i64) -> MessageId {
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(ACCOUNT).unwrap());
    draft.to = "Ploy <ploy@example.com>".to_owned();
    draft.subject = "Plans".to_owned();
    draft.text = text.to_owned();
    store.save_draft(draft, None, fixture::stamp(at(seconds))).unwrap()
}

/// What the server calls the copy of the draft filed as `id`.
fn copy_of(store: &MailStore, id: MessageId) -> ore_core::RemoteRef {
    store.server_copy(id).expect("a copy on the server").reference.clone()
}

#[test]
fn a_draft_saved_here_reaches_the_servers_drafts_and_each_save_takes_the_last_ones_place() {
    let server = keeping_drafts();
    let (mut store, mut syncing) = synced(&server);
    let id = save_draft(&mut store, "Half", 10);
    assert_eq!(syncing.next_wake(&store), Some(at(10) + HOLD));
    assert_eq!(syncing.wake(&mut store, at(12)), None, "held for the next keystrokes");

    let job = syncing.wake(&mut store, at(15));
    assert!(matches!(&job, Some(Job::Perform { calls, saves }) if calls.is_empty() && saves.len() == 1), "{job:?}");
    work(&mut syncing, &mut store, &server, job, at(15));
    let first = copy_of(&store, id);
    let copy = server.message(&first).unwrap();
    assert_eq!((copy.mailboxes, copy.subject.as_str()), (vec![name("Drafts")], "Plans"));
    assert_eq!((store.upload(id), store.pending_work(ACCOUNT).drafts), (None, 0), "the server has it");

    let id = save_draft(&mut store, "Whole", 20);
    assert_eq!(store.pending_work(ACCOUNT).drafts, 1, "here alone until uploaded");
    let job = syncing.wake(&mut store, at(25));
    work(&mut syncing, &mut store, &server, job, at(25));
    let second = copy_of(&store, id);
    assert_ne!(second, first);
    assert_eq!(server.message(&first), None, "the copy before is gone");

    let job = syncing.wake(&mut store, at(300));
    let turn = work(&mut syncing, &mut store, &server, job, at(300));
    assert_eq!(turn.inserted, [], "its own copy is no new mail");
    assert_eq!(store.message_named(ACCOUNT, &second), Some(id));
    assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Whole"));
}

#[test]
fn a_draft_waits_out_a_server_out_of_reach_and_goes_once_it_answers() {
    let server = keeping_drafts();
    let (mut store, mut syncing) = synced(&server);
    let id = save_draft(&mut store, "Half", 10);
    server.fail_with(Some(offline()));
    let job = syncing.wake(&mut store, at(15));
    work(&mut syncing, &mut store, &server, job, at(15));
    let stage = store.upload(id).and_then(Upload::stage);
    assert!(matches!(stage, Some(Stage::Due { tries: 1, .. })), "{:?}", store.upload(id));

    server.fail_with(None);
    let job = syncing.wake(&mut store, at(45));
    assert_eq!(job, Some(Job::List), "the pause over");
    work(&mut syncing, &mut store, &server, job, at(45));
    assert_eq!(store.upload(id), None, "hurried once the server answered");
    assert!(server.message(&copy_of(&store, id)).is_some());
}

#[test]
fn a_draft_the_server_wont_keep_stays_here_and_is_told() {
    let server = keeping_drafts();
    let (mut store, mut syncing) = synced(&server);
    server.list(listing());
    let id = save_draft(&mut store, "Half", 10);
    let job = syncing.wake(&mut store, at(15));
    let turn = work(&mut syncing, &mut store, &server, job, at(15));
    let [(save, ServerError::Refused(why))] = turn.unsaved.as_slice() else { panic!("{:?}", turn.unsaved) };
    assert_eq!((save.message, save.copy.subject.as_str()), (id, "Plans"));
    assert_eq!(store.upload(id), Some(&Upload::Refused { why: why.clone() }), "it waits in the Outbox");
    assert_eq!(store.server_copy(id), None);
    assert_eq!(store.draft(id).map(|draft| draft.text.as_str()), Some("Half"), "still here as saved");
    assert_eq!(syncing.next_wake(&store), Some(at(0) + FULL_PASS_EVERY), "not tried again until saved again");
}

#[test]
fn a_refusal_of_a_draft_saved_again_meanwhile_isnt_told_and_the_newer_save_goes_up() {
    let server = keeping_drafts();
    let (mut store, mut syncing) = synced(&server);
    server.list(listing());
    let id = save_draft(&mut store, "Half", 10);
    let job = syncing.wake(&mut store, at(15));
    assert_eq!(save_draft(&mut store, "Whole", 16), id, "saved again while the first save is on its way");
    let turn = syncing.finished(&mut store, run(&mut server.session(), job.expect("the upload")), at(17));
    assert_eq!(turn.unsaved, [], "the newer save may yet be kept");
    assert!(matches!(store.upload(id), Some(Upload::Going { .. })), "{:?}", store.upload(id));

    server.list(
        listing().into_iter().chain([RemoteMailbox::new(name("Drafts"), MailboxRole::Drafts, "Drafts")]).collect(),
    );
    let job = syncing.wake(&mut store, at(17) + HOLD);
    work(&mut syncing, &mut store, &server, job, at(17) + HOLD);
    assert_eq!(store.upload(id), None, "kept");
    assert_eq!(server.message(&copy_of(&store, id)).map(|copy| copy.subject), Some("Plans".to_owned()));
}

/// A server holding m1 to m5 in INBOX whose first read lists the newest two, and whose reads back
/// give two at a time.
fn windowed() -> DemoServer {
    let server = DemoServer::new(listing()).window(2).batches_of(2);
    for n in 1..=5 {
        server.put(header(&format!("m{n}"), "INBOX", n));
    }
    server
}

fn here(store: &MailStore, remote: &str) -> bool {
    store.message_named(ACCOUNT, &reference(remote)).is_some()
}

#[test]
fn older_mail_asked_for_is_read_back_a_batch_at_a_time_and_the_ask_settles() {
    let server = windowed();
    let (mut store, mut syncing) = synced(&server);
    assert!(here(&store, "m4") && !here(&store, "m3"));
    assert_eq!(store.older_mail(Scope::AllInboxes), [(ACCOUNT, SyncScope::Account)]);

    let job = syncing.load_older(&mut store, SyncScope::Account, at(10));
    assert!(matches!(job, Some(Job::Older { .. })));
    assert_eq!(syncing.older(&SyncScope::Account), Some(&Older::Loading));
    let turn = work(&mut syncing, &mut store, &server, job, at(10));
    assert!(turn.inserted.is_empty(), "older mail isn't fetched ahead");
    assert!(turn.arrived.is_empty());
    assert_eq!(syncing.older(&SyncScope::Account), None, "read");
    assert!(here(&store, "m3") && here(&store, "m2") && !here(&store, "m1"));

    let job = syncing.load_older(&mut store, SyncScope::Account, at(11));
    work(&mut syncing, &mut store, &server, job, at(11));
    assert!(here(&store, "m1"));
    assert!(store.older_mail(Scope::AllInboxes).is_empty(), "back to the oldest");
    assert!(matches!(syncing.state(), State::Resting { .. }));
}

#[test]
fn older_mail_asked_for_while_paused_fails_at_once_and_asking_again_ends_the_pause() {
    let server = windowed();
    let (mut store, mut syncing) = synced(&server);
    server.fail_with(Some(offline()));
    let job = syncing.wake(&mut store, at(0) + FULL_PASS_EVERY);
    work(&mut syncing, &mut store, &server, job, at(0) + FULL_PASS_EVERY);
    assert!(matches!(syncing.state(), State::Paused { .. }));

    assert_eq!(syncing.load_older(&mut store, SyncScope::Account, at(301)), None);
    assert_eq!(syncing.older(&SyncScope::Account), Some(&Older::Failed(offline())));

    server.fail_with(None);
    let job = syncing.retry_older(&mut store, SyncScope::Account, at(302));
    assert_eq!(job, Some(Job::List), "a full pass, the older mail first in it");
    assert_eq!(syncing.older(&SyncScope::Account), Some(&Older::Loading));
    work(&mut syncing, &mut store, &server, job, at(302));
    assert_eq!(syncing.older(&SyncScope::Account), None);
    assert!(here(&store, "m3"));
}

#[test]
fn older_mail_that_cant_be_read_fails_for_its_reason_until_the_person_turns_away() {
    let server = windowed();
    let (mut store, mut syncing) = synced(&server);
    let refused = ServerError::Refused("Not now.".to_owned());
    server.fail_with(Some(refused.clone()));
    let job = syncing.load_older(&mut store, SyncScope::Account, at(10));
    work(&mut syncing, &mut store, &server, job, at(10));
    assert_eq!(syncing.older(&SyncScope::Account), Some(&Older::Failed(refused)));
    assert_eq!(syncing.state().status(), ore_core::sync::Status::Updated(Some(at(0))), "the account is as it was");

    syncing.forget_failed_older();
    assert_eq!(syncing.older(&SyncScope::Account), None);
}
