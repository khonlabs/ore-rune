//! An account kept in step with the demo server end to end: the state machine, the store and the
//! server, with the jobs run in turn as the account's worker would.

use jiff::SignedDuration;
use ore_core::filter::{Actions, Criteria, Filter};
use ore_core::new_mail::RECENT;
use ore_core::outbox::Failure;
use ore_core::request::HOLD;
use ore_core::sync::mail::{Ask, Event, State};
use ore_core::sync::{FULL_PASS_EVERY, Last};
use ore_core::{
    Account, AccountEdit, AccountId, Action, Address, Behind, Change, ChangeSet, Draft, DraftId, Flags, Header,
    MailIntent, MailStore, MailboxRole, MessageId, OutboxId, Prefill, Provider, Reading, RemoteMailbox, Scope,
    SenderAlias, ServerError, Stage, SyncCursor, SyncScope, Timestamp, Upload, fixture,
};

use super::{News, Older, Syncing};
use crate::demo::DemoServer;
use crate::demo::tests::{header, listing, name, reference, server};
use crate::imap::testing::{TestServer, named as imap_name, note};
use crate::job::tests::Dropping;
use crate::kept::{Kept, Turn};
use crate::{Done, DoubtReply, Job, Listing, Session, run};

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
fn work(syncing: &mut Syncing, store: &mut MailStore, server: &DemoServer, job: Option<Job>, now: Timestamp) -> News {
    work_with(syncing, store, &mut server.session(), job, now)
}

/// [`work`], through `session`.
fn work_with(
    syncing: &mut Syncing,
    store: &mut MailStore,
    session: &mut dyn Session,
    job: Option<Job>,
    now: Timestamp,
) -> News {
    let mut all = News::default();
    let mut job = job;
    while let Some(next) = job {
        let turn = syncing.finished(store, run(session, next), now);
        all.inserted.extend(turn.news.inserted);
        all.arrived.extend(turn.news.arrived);
        all.refused.extend(turn.news.refused);
        all.unsaved.extend(turn.news.unsaved);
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
    assert!(matches!(syncing.state(), State::Paused { until, failures: 1, .. } if *until == at(45)));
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
fn new_mail_and_other_changes_go_on_though_the_server_keeps_dropping_one() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let mut session = Dropping { session: server.session(), dropped: reference("m1") };
    store.apply(&MailIntent::one(Action::MarkRead(true), named(&store, "m1")), at(10)).unwrap();
    store.apply(&MailIntent::one(Action::Flag(true), named(&store, "m2")), at(10)).unwrap();
    server.put(header("m4", "INBOX", 9));

    // Ten minutes of the app's clock, each job done as soon as it is given.
    for second in 15..615 {
        let mut job = syncing.wake(&mut store, at(second));
        while let Some(next) = job {
            job = syncing.finished(&mut store, run(&mut session, next), at(second)).job;
        }
        if second == 60 {
            assert!(store.message_named(ACCOUNT, &reference("m4")).is_some(), "new mail comes: {:?}", syncing.state());
        }
    }
    assert!(server.message(&reference("m2")).unwrap().flags.contains(Flags::FLAGGED), "so does the other change go");
    let request = store.request(named(&store, "m1")).expect("still to be made");
    assert!(request.stage.tries() < 12, "it is asked less and less often: {request:?}");
}

/// A message of the account's that failed to go again and again, last at `now`: due again an hour on.
fn waiting_to_go(store: &mut MailStore, now: Timestamp) -> OutboxId {
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(ACCOUNT).unwrap());
    draft.to = "ploy@ore.example".to_owned();
    let id = store.queue(draft, fixture::stamp(now), now).unwrap();
    for _ in 0..9 {
        store.send_now(id, now);
        assert_eq!(store.ask_due(now), [id]);
        assert!(store.not_delivered(id, Failure::Later("No connection.".to_owned()), now));
    }
    assert_eq!(store.outbox_due(), Some(now + SignedDuration::from_hours(1)));
    id
}

#[test]
fn mail_waiting_to_be_tried_again_goes_as_soon_as_its_server_is_reached_again() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.fail_with(Some(offline()));
    let job = syncing.handle(&mut store, Event::Refresh, at(10));
    work(&mut syncing, &mut store, &server, job, at(10));
    waiting_to_go(&mut store, at(11));

    // The pause ends, and the server is out of reach still.
    let job = syncing.wake(&mut store, at(40));
    server.fail_with(Some(offline()));
    work(&mut syncing, &mut store, &server, job, at(40));
    assert!(store.outbox_due() > Some(at(41)), "no use trying");

    server.fail_with(None);
    let job = syncing.handle(&mut store, Event::Reconnect, at(50));
    assert!(store.outbox_due() > Some(at(51)), "not before the server answers");
    work(&mut syncing, &mut store, &server, job, at(50));
    assert_eq!(store.outbox_due(), Some(at(50)));
}

#[test]
fn mail_waiting_to_be_tried_again_goes_once_the_person_signs_in_again() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.fail_with(Some(ServerError::NoCredentials));
    let job = syncing.handle(&mut store, Event::Refresh, at(10));
    work(&mut syncing, &mut store, &server, job, at(10));
    assert_eq!(syncing.state(), &State::SignedOut);
    waiting_to_go(&mut store, at(11));
    server.fail_with(None);
    let job = syncing.handle(&mut store, Event::Refresh, at(20));
    work(&mut syncing, &mut store, &server, job, at(20));
    assert_eq!(store.outbox_due(), Some(at(20)));
}

#[test]
fn a_server_that_lists_but_drops_every_read_has_waiting_mail_keep_its_own_time() {
    // Answering once and gone again, over and over: mail hurried each time would be sent again
    // every half a minute, and a password its sending server refuses tried as often.
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    waiting_to_go(&mut store, at(11));
    let due = store.outbox_due();
    let mut job = syncing.handle(&mut store, Event::Reconnect, at(20));
    for round in 1..=5 {
        let now = at(20 + round * 30);
        assert_eq!(job, Some(Job::List));
        let listed = run(&mut server.session(), Job::List);
        let turn = syncing.finished(&mut store, listed, now);
        assert!(matches!(turn.job, Some(Job::Sync { .. })), "it answered: {turn:?}");
        syncing.finished(&mut store, Done::Synced(Err(offline())), now);
        assert!(matches!(syncing.state(), State::Paused { .. }));
        assert_eq!(store.outbox_due(), due, "round {round}");
        job = syncing.handle(&mut store, Event::Reconnect, now + SignedDuration::from_secs(10));
    }
}

#[test]
fn a_full_pass_with_a_server_in_reach_leaves_mail_waiting_its_turn() {
    // A sending server may refuse what the one mail is read from takes: asked again each time that
    // one answers, it would be asked without end.
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    waiting_to_go(&mut store, at(11));
    let job = syncing.handle(&mut store, Event::Refresh, at(20));
    work(&mut syncing, &mut store, &server, job, at(20));
    assert_eq!(store.outbox_due(), Some(at(11) + SignedDuration::from_hours(1)));
}

#[test]
fn an_answer_that_arrives_brings_back_the_conversation_snoozed_even_one_a_filter_reads() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let inbox = store.mailbox_named(ACCOUNT, &name("INBOX")).unwrap().id;
    let criteria = Criteria::from("ploy@example.com");
    let filter = Filter { criteria, actions: Actions { mark_read: true, ..Actions::default() } };
    for (remote, filters, seconds) in [("m1", Vec::new(), 10), ("m2", vec![filter], 40)] {
        store.edit_account(ACCOUNT, AccountEdit::Filters(filters)).unwrap();
        let snoozed = named(&store, remote);
        store.apply(&MailIntent::one(Action::Snooze { until: at(9_000) }, snoozed), at(seconds)).unwrap();
        let job = syncing.wake(&mut store, at(seconds + 5));
        work(&mut syncing, &mut store, &server, job, at(seconds + 5));
        assert!(!store.message(snoozed).unwrap().is_filed_in(inbox));

        let answered = server.message(&reference(remote)).unwrap();
        let answer = Header {
            subject: answered.subject.clone(),
            in_reply_to: answered.message_id,
            ..header(&format!("answer to {remote}"), "INBOX", 60)
        };
        server.put(answer);
        let job = syncing.handle(&mut store, Event::Refresh, at(seconds + 10));
        work(&mut syncing, &mut store, &server, job, at(seconds + 10));
        assert!(store.message(snoozed).unwrap().is_filed_in(inbox), "{remote}");
        assert_eq!(store.snoozed_until(snoozed), None, "{remote}");
    }
}

#[test]
fn what_comes_to_a_muted_conversation_is_filtered_and_junked_as_any_other_mail() {
    let filter = Filter {
        criteria: Criteria::from("news@example.com"),
        actions: Actions { mark_read: true, ..Actions::default() },
    };
    for (edit, role, is_read) in [
        (AccountEdit::Filters(vec![filter]), MailboxRole::Archive, true),
        (AccountEdit::Blocked(vec!["news@example.com".to_owned()]), MailboxRole::Junk, false),
    ] {
        let server = server();
        server.list([listing(), vec![RemoteMailbox::new(name("Junk"), MailboxRole::Junk, "Junk")]].concat());
        let (mut store, mut syncing) = synced(&server);
        store.edit_account(ACCOUNT, edit).unwrap();
        store.apply(&MailIntent::one(Action::Mute(true), named(&store, "m1")), at(1)).unwrap();
        server.put(Header {
            from: Address::new("News", "news@example.com"),
            subject: "Re: About m1".to_owned(),
            references: vec!["<m1@example.com>".to_owned()],
            cc: vec![Address::new("Mika", "mika@example.com")],
            ..header("answer", "INBOX", 60)
        });
        let job = syncing.handle(&mut store, Event::Refresh, at(10));
        assert_eq!(work(&mut syncing, &mut store, &server, job, at(10)).arrived, [], "without a word");
        let answer = store.message(named(&store, "answer")).unwrap();
        let mailbox = store.mailbox_with_role(ACCOUNT, role).unwrap().id;
        assert!(answer.is_filed_in(mailbox) && answer.is_read() == is_read, "{role:?}: {answer:?}");
    }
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
fn a_message_the_server_wont_change_undoes_nothing_of_what_was_done_to_the_rest_with_it() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.protect(reference("m2"));
    let all = ["m1", "m2", "m3"].map(|remote| named(&store, remote));
    store.apply(&MailIntent::new(Action::MarkRead(true), all), at(10)).unwrap();
    let job = syncing.wake(&mut store, at(15));
    let turn = work(&mut syncing, &mut store, &server, job, at(15));
    assert_eq!(all.map(|id| store.message(id).unwrap().is_read()), [true, false, true]);
    assert_eq!(turn.refused.len(), 1);
    assert_eq!(turn.refused[0].0.references, [reference("m2")]);
    assert_eq!(store.pending_work(ACCOUNT).changes, 0);
}

#[test]
fn a_message_the_server_wont_delete_comes_back() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.protect(reference("m1"));
    let m1 = named(&store, "m1");
    for action in [Action::Trash, Action::DeleteForever] {
        store.apply(&MailIntent::one(action, m1), at(10)).unwrap();
    }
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

/// Has message `remote` read on the server without a word of it to sync, and the store doubt what it
/// holds unlike the server.
fn read_unsaid(store: &mut MailStore, server: &DemoServer, remote: &str, now: Timestamp) {
    server.change_unsaid(&reference(remote), &Change { set: Flags::SEEN, clear: Flags::empty(), refile: None });
    let survey = server.session().survey(&store.sync_state(ACCOUNT, &SyncScope::Account)).unwrap().unwrap();
    assert_eq!(store.doubt_unlike(ACCOUNT, &survey, now), 1);
}

#[test]
fn what_the_person_changes_is_answered_before_anything_in_doubt_is_read_again() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let (m1, m2) = (named(&store, "m1"), named(&store, "m2"));
    store.apply(&MailIntent::one(Action::MarkRead(true), m1), at(10)).unwrap();
    read_unsaid(&mut store, &server, "m2", at(15));

    let mut session = server.session();
    let job = syncing.wake(&mut store, at(15)).unwrap();
    assert!(matches!(&job, Job::Perform { calls, .. } if calls.len() == 1), "{job:?}");
    assert!(syncing.is_handing_over());
    let turn = syncing.finished(&mut store, run(&mut session, job), at(15));
    assert_eq!(server.message(&reference("m1")).unwrap().flags, Flags::SEEN);
    assert_eq!(store.waiting_since(m1), None, "answered, with m2 still in doubt");
    assert!(!store.message(m2).unwrap().is_read());

    assert_eq!(turn.job, Some(Job::Reread(vec![reference("m2")])));
    assert!(!syncing.is_handing_over(), "no one waits for that");
    work(&mut syncing, &mut store, &server, turn.job, at(15));
    assert!(store.message(m2).unwrap().is_read());
    assert_eq!(syncing.next_wake(&store), Some(at(0) + FULL_PASS_EVERY), "nothing is in doubt any longer");
}

#[test]
fn a_message_in_doubt_filed_where_ore_doesnt_know_yet_is_read_again_later() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let m2 = named(&store, "m2");
    read_unsaid(&mut store, &server, "m2", at(15));
    let job = syncing.wake(&mut store, at(15));
    assert_eq!(job, Some(Job::Reread(vec![reference("m2")])));
    let mut session = server.session();
    let Done::Reread(mut reread) = run(&mut session, job.unwrap()) else { panic!("read again") };
    // Filed in a mailbox made after the server listed them, before it said how the message stands.
    let DoubtReply::Read(read_back) = &mut reread.answers[0].reply else { panic!("the server has it") };
    read_back.changes[0].upserts[0].mailboxes = vec![name("Made since")];

    let turn = syncing.finished(&mut store, Done::Reread(reread), at(15));
    assert_eq!(turn.job, None);
    assert!(matches!(syncing.state(), State::Resting { .. }), "the account goes on: {:?}", syncing.state());
    assert!(!store.message(m2).unwrap().is_read());
    let again = syncing.next_wake(&store).unwrap();
    assert!(again < at(0) + FULL_PASS_EVERY, "still in doubt");
    let job = syncing.wake(&mut store, again);
    work(&mut syncing, &mut store, &server, job, again);
    assert!(store.message(m2).unwrap().is_read());
}

/// The account's server is asked how its mail stands, and what Ore is found to lack is read at
/// `now`: what came of it.
fn read_lacking(syncing: &mut Syncing, store: &mut MailStore, server: &DemoServer, now: Timestamp) -> News {
    let survey = server.session().survey(&store.sync_state(ACCOUNT, &SyncScope::Account)).unwrap().unwrap();
    store.doubt_unlike(ACCOUNT, &survey, now);
    let job = syncing.wake(store, now);
    work(syncing, store, server, job, now)
}

#[test]
fn mail_a_server_never_said_came_arrives_as_any_other_once_it_is_found_lacking() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let archived = Actions { skip_inbox: true, ..Actions::default() };
    let filter = Filter { criteria: Criteria::from("news@example.com"), actions: archived };
    store.edit_account(ACCOUNT, AccountEdit::Filters(vec![filter])).unwrap();
    store.apply(&MailIntent::one(Action::Mute(true), named(&store, "m1")), at(1)).unwrap();

    server.put_unsaid(header("plans", "INBOX", 60));
    server.put_unsaid(Header { from: Address::new("News", "news@example.com"), ..header("news", "INBOX", 61) });
    server.put_unsaid(Header {
        subject: "Re: About m1".to_owned(),
        references: vec!["<m1@example.com>".to_owned()],
        cc: vec![Address::new("Mika", "mika@example.com")],
        ..header("muted", "INBOX", 62)
    });
    // There when Ore first read the account, and passed over then.
    server.put_unsaid(Header { flags: Flags::FLAGGED, ..header("old", "INBOX", -60) });

    let turn = read_lacking(&mut syncing, &mut store, &server, at(70));
    assert_eq!(turn.inserted.len(), 4);
    assert_eq!(turn.arrived, [named(&store, "plans")]);
    let is_filed = |remote, role| {
        let mailbox = store.mailbox_with_role(ACCOUNT, role).unwrap().id;
        store.message(named(&store, remote)).unwrap().is_filed_in(mailbox)
    };
    assert!(is_filed("news", MailboxRole::Archive), "as its filter says");
    assert!(is_filed("muted", MailboxRole::Archive), "kept out of the Inbox with its conversation");
    assert!(is_filed("old", MailboxRole::Inbox), "neither filtered nor told of");
}

#[test]
fn mail_found_lacking_arrives_once_though_its_server_says_later_that_it_came() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.put_unsaid(header("late", "INBOX", 60));
    let turn = read_lacking(&mut syncing, &mut store, &server, at(70));
    assert_eq!(turn.arrived, [named(&store, "late")]);

    server.put(header("late", "INBOX", 60));
    let job = syncing.handle(&mut store, Event::Refresh, at(80));
    assert_eq!(work(&mut syncing, &mut store, &server, job, at(80)).arrived, []);
}

/// What the worker answers a read of the account with: `mail`, each by its name and when it came,
/// and more to read, all that came since `all_since` read.
fn read_part(mail: &[(&str, i64)], all_since: Option<Timestamp>) -> Done {
    let mut changes = ChangeSet::new(SyncScope::Account);
    changes.upserts = mail.iter().map(|&(remote, received)| header(remote, "INBOX", received)).collect();
    changes.cursor = Some(SyncCursor::new("part"));
    changes.reading = Reading::On { more: true };
    changes.all_since = all_since;
    Done::Synced(Ok(Box::new(changes)))
}

#[test]
fn new_mail_waits_for_the_rest_of_its_burst_and_not_for_older_mail() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    let now = at(0) + 2 * RECENT;
    let ago = |hours: i64| now.as_second() - at(0).as_second() - hours * 3_600;
    let told = |store: &MailStore, turn: &Turn<Syncing>| -> Vec<String> {
        assert!(matches!(turn.job, Some(Job::Sync { .. })), "it reads on");
        assert_eq!(turn.news.inserted, turn.news.arrived);
        turn.news
            .arrived
            .iter()
            .map(|id| store.server_copy(*id).unwrap().reference.as_ref().unwrap().to_string())
            .collect()
    };
    syncing.handle(&mut store, Event::Asked(Ask::Pushed(SyncScope::Account)), now);

    // More came than one batch lists, over a day and more: one burst.
    let turn = syncing.finished(&mut store, read_part(&[("a", ago(1)), ("b", ago(2))], None), now);
    assert_eq!(told(&store, &turn), [""; 0]);
    let turn = syncing.finished(&mut store, read_part(&[("c", ago(30))], Some(now - RECENT / 2)), now);
    assert_eq!(told(&store, &turn), [""; 0]);
    // Then what is too old to be news, for a long while.
    let long_ago = now - RECENT - SignedDuration::from_hours(1);
    let turn = syncing.finished(&mut store, read_part(&[("d", ago(70)), ("e", ago(73))], Some(long_ago)), now);
    assert_eq!(told(&store, &turn), ["a", "b", "c", "d", "e"]);
    let turn = syncing.finished(&mut store, read_part(&[("f", ago(80))], Some(at(60))), now);
    assert_eq!(told(&store, &turn), [""; 0], "no news in it");
    // What comes meanwhile is told of as it comes.
    let turn = syncing.finished(&mut store, read_part(&[("g", ago(0))], Some(at(60))), now);
    assert_eq!(told(&store, &turn), ["f", "g"]);
}

#[test]
fn what_came_before_a_pass_ended_short_is_told_of_at_once_and_fetched_once_its_server_is_back() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    syncing.handle(&mut store, Event::Asked(Ask::Pushed(SyncScope::Account)), at(70));
    let turn = syncing.finished(&mut store, read_part(&[("a", 60)], None), at(70));
    assert_eq!((turn.news.inserted, turn.news.arrived), (Vec::new(), Vec::new()));
    let turn = syncing.finished(&mut store, Done::Synced(Err(offline())), at(70));
    assert!(matches!(syncing.state(), State::Paused { .. }));
    let a = named(&store, "a");
    assert_eq!((turn.news.inserted, turn.news.arrived), (Vec::new(), vec![a]));

    let job = syncing.handle(&mut store, Event::Refresh, at(80));
    let turn = work(&mut syncing, &mut store, &server, job, at(80));
    assert_eq!((turn.inserted, turn.arrived), (vec![a], Vec::new()), "told of once");
}

#[test]
fn what_came_before_its_worker_stopped_is_told_of_once_another_reads_on() {
    let server = server();
    let (mut store, mut syncing) = synced(&server);
    server.put(header("a", "INBOX", 60));
    syncing.handle(&mut store, Event::Asked(Ask::Pushed(SyncScope::Account)), at(70));
    let turn = syncing.finished(&mut store, read_part(&[("a", 60)], None), at(70));
    assert_eq!(turn.news.arrived, [], "more of its burst may come");

    syncing.lost_worker(&mut store, offline(), at(71));
    let job = syncing.wake(&mut store, at(71));
    assert_eq!(job, Some(Job::List), "read whole again");
    assert_eq!(work(&mut syncing, &mut store, &server, job, at(71)).arrived, [named(&store, "a")]);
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
    store.server_copy(id).expect("a copy on the server").reference.clone().expect("a name there")
}

#[test]
fn a_draft_saved_here_reaches_the_servers_drafts_and_each_save_takes_the_last_ones_place() {
    let server = keeping_drafts();
    let (mut store, mut syncing) = synced(&server);
    let id = save_draft(&mut store, "Half", 10);
    assert_eq!(syncing.next_wake(&store), Some(at(10) + HOLD));
    assert_eq!(syncing.wake(&mut store, at(12)), None, "held for the next keystrokes");

    let job = syncing.wake(&mut store, at(15));
    assert!(matches!(&job, Some(Job::Perform { calls, saves, .. }) if calls.is_empty() && saves.len() == 1), "{job:?}");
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
    assert_eq!(turn.news.unsaved, [], "the newer save may yet be kept");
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
    let newest = store.message_named(ACCOUNT, &reference("m5")).and_then(|id| store.message(id)).unwrap().received;
    let behind = Behind { account: ACCOUNT, scope: SyncScope::Account, read_to: Some(newest) };
    assert_eq!(store.older_mail(Scope::AllInboxes), [behind]);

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

/// An IMAP account on `server`, with its first full pass done at 0.
fn on_imap(server: &TestServer) -> (MailStore, Syncing) {
    let mut store = MailStore::new();
    let there = ore_core::Server::new("mail.example.com", 993, ore_core::Security::Tls, "me");
    let provider = Provider::Imap(ore_core::Servers { imap: there.clone(), smtp: there });
    store.add_account(Account::new(ACCOUNT, provider, "me@example.com", "Me"), Vec::new()).unwrap();
    let mut syncing = Syncing::new(ACCOUNT, at(0));
    wakes(&mut syncing, &mut store, server, 0);
    (store, syncing)
}

/// Does all there is to do for the account on `server` at `seconds`.
fn wakes(syncing: &mut Syncing, store: &mut MailStore, server: &TestServer, seconds: i64) {
    let job = syncing.wake(store, at(seconds));
    work_with(syncing, store, &mut server.session(), job, at(seconds));
}

fn act(store: &mut MailStore, action: Action, message: MessageId, seconds: i64) {
    store.apply(&MailIntent::one(action, message), at(seconds)).unwrap();
}

#[test]
fn a_message_whose_new_name_its_server_doesnt_say_is_found_at_once_and_what_waited_is_done_to_it() {
    let server = TestServer::new().without("UIDPLUS");
    server.deliver("INBOX", &note(1), &[]);
    let (mut store, mut syncing) = on_imap(&server);
    let message = store.message_named(ACCOUNT, &imap_name("INBOX", 101, 1)).unwrap();
    act(&mut store, Action::Archive, message, 10);
    wakes(&mut syncing, &mut store, &server, 15);
    assert_eq!(copy_of(&store, message), imap_name("Archive", 104, 1));

    act(&mut store, Action::Flag(true), message, 16);
    act(&mut store, Action::Trash, message, 16);
    wakes(&mut syncing, &mut store, &server, 21);
    assert_eq!((server.uids("Archive"), server.flags("Trash", 1)), (vec![], vec!["\\Flagged".to_owned()]));

    store.apply(&MailIntent::one(Action::DeleteForever, message), at(22)).unwrap();
    wakes(&mut syncing, &mut store, &server, 22);
    assert!(server.uids("Trash").is_empty() && !store.has_unsent(ACCOUNT));
}

#[test]
fn what_was_done_to_mail_of_a_mailbox_numbered_anew_is_done_once_it_is_found_again() {
    let server = TestServer::new();
    for n in 1..=3 {
        server.deliver("INBOX", &note(n), &[]);
    }
    let (mut store, mut syncing) = on_imap(&server);
    let [one, two] = [1, 2].map(|uid| store.message_named(ACCOUNT, &imap_name("INBOX", 101, uid)).unwrap());
    act(&mut store, Action::Flag(true), one, 10);
    act(&mut store, Action::Archive, two, 10);
    server.renumber("INBOX");
    wakes(&mut syncing, &mut store, &server, 15);
    let validity = server.validity("INBOX");
    assert_eq!(copy_of(&store, one), imap_name("INBOX", validity, 1), "the same message, called otherwise");
    assert!(store.message(one).unwrap().is_flagged(), "as the person left it");

    let due = store.requests_due(ACCOUNT).unwrap().as_second() - at(0).as_second();
    wakes(&mut syncing, &mut store, &server, due);
    assert_eq!(server.flags("INBOX", 1), ["\\Flagged"]);
    assert_eq!((server.uids("INBOX"), copy_of(&store, two)), (vec![1, 3], imap_name("Archive", 104, 1)));
    assert!(!store.has_unsent(ACCOUNT));
}
