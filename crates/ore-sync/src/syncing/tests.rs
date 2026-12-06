//! An account kept in step with the demo server end to end: the state machine, the store and the
//! server, with the jobs run in turn as the account's worker would.

use ore_core::request::HOLD;
use ore_core::sync::{FULL_PASS_EVERY, Last, State};
use ore_core::{
    Account, AccountId, Action, Change, Flags, MailIntent, MailStore, MailboxRole, MessageId, Provider, RemoteMailbox,
    ServerError, Timestamp,
};

use super::{Syncing, Turn};
use crate::demo::DemoServer;
use crate::demo::tests::{header, listing, name, reference, server};
use crate::{Job, run};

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
        all.refused.extend(turn.refused);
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
    assert!(arrived.iter().all(|id| store.message(*id).unwrap().is_filed_in(inbox)));
    let last = Last::Synced { at: at(0), skipped: vec![] };
    assert_eq!(syncing.state(), &State::Resting { next: at(0) + FULL_PASS_EVERY, last });
    assert_eq!(syncing.next_wake(&store), Some(at(0) + FULL_PASS_EVERY));
    assert_eq!(server.calls(), 3, "listed, then read in two batches");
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
    assert!(matches!(job, Some(Job::Perform(_))), "{job:?}");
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
    assert!(matches!(job, Some(Job::Perform(_))), "a deletion doesn't wait: it can't be undone");
    let turn = work(&mut syncing, &mut store, &server, job, at(10));
    assert_eq!(turn.inserted, [named(&store, "m1")]);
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
    assert!(matches!(turn.job, Some(Job::Perform(_))), "{:?}", turn.job);
    let turn = syncing.finished(&mut store, run(&mut session, turn.job.unwrap()), at(6));
    assert!(matches!(turn.job, Some(Job::Sync { .. })), "then the last batch");
    assert_eq!(server.message(&reference("m1")).unwrap().flags, Flags::SEEN);
}
