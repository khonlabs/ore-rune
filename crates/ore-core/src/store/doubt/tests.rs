use jiff::SignedDuration;

use crate::store::sync::tests::{HOME, WORK, at, header, inbox, listed, mailbox, name, named, reference, upserts};
use crate::store::tests::delete_forever;
use crate::{
    Action, Category, ChangeSet, Cursors, Flags, Header, MailIntent, MailStore, Outcome, RemoteRef, Standing, Survey,
    SyncCursor, SyncScope,
};

fn cursor(at: &str) -> SyncCursor {
    SyncCursor::new(at)
}

/// Where a search asked with the Inbox read up to `at` stood.
fn asked_at(at: &str) -> Cursors {
    Cursors::from([(inbox(), cursor(at))])
}

/// The Inbox read on up to `at`, with nothing in it that Ore holds.
fn read_to(store: &mut MailStore, at: &str) {
    store.apply_changes(HOME, ChangeSet { cursor: Some(cursor(at)), ..ChangeSet::new(inbox()) }).unwrap();
}

/// "old", which sync never read, as a search of the Inbox finds it: unread.
fn found() -> Vec<ChangeSet> {
    vec![upserts(inbox(), vec![header("old", &["INBOX"], 5)])]
}

fn done() -> Outcome {
    Outcome::Done { renamed: Vec::new() }
}

fn old() -> Vec<RemoteRef> {
    vec![reference("old")]
}

#[test]
fn a_message_found_where_sync_reads_on_from_is_syncs_from_then_on() {
    let mut store = listed();
    read_to(&mut store, "A");
    store.take_thread(HOME, &asked_at("A"), found()).unwrap();
    assert_eq!(store.requests_due(HOME), None, "nothing is known to be missed yet");

    let state = store.read_on(HOME, &inbox(), at(10));
    assert!(state.known.contains(&reference("old")), "sync goes knowing it");
    assert_eq!(store.requests_due(HOME), None);
    read_to(&mut store, "B");
    store.read_on(HOME, &inbox(), at(20));
    assert_eq!(store.requests_due(HOME), None, "nor doubted later");
}

/// Sync read on from "A" without "old" while the search was out: whatever changed of it then, sync
/// passed over.
#[test]
fn a_message_sync_may_have_passed_over_is_asked_for_again() {
    let mut store = listed();
    read_to(&mut store, "A");
    read_to(&mut store, "B");
    store.take_thread(HOME, &asked_at("A"), found()).unwrap();
    store.read_on(HOME, &inbox(), at(10));
    assert_eq!(store.requests_due(HOME), Some(at(10)));
    assert_eq!(store.claim_doubtful(HOME, at(10)), old());
    assert_eq!(store.claim_doubtful(HOME, at(10)), [], "handed out once");

    let read = Header { flags: Flags::SEEN, ..header("old", &["Archive"], 5) };
    store.apply_changes(HOME, upserts(inbox(), vec![read])).unwrap();
    store.answer_doubtful(HOME, &old(), &done(), at(11));
    let message = store.message(named(&store, HOME, "old")).unwrap();
    assert!(message.is_read() && *message.mailboxes == [mailbox(&store, HOME, "Archive")], "{message:?}");
    assert_eq!(store.requests_due(HOME), None);
}

/// The sync under way when the search's answer came had gone without knowing the message, though
/// neither had read on by then.
#[test]
fn a_message_that_came_while_sync_was_reading_on_is_asked_for_again() {
    let mut store = listed();
    read_to(&mut store, "A");
    assert!(!store.read_on(HOME, &inbox(), at(10)).known.contains(&reference("old")));
    store.take_thread(HOME, &asked_at("A"), found()).unwrap();
    read_to(&mut store, "B");
    store.read_on(HOME, &inbox(), at(12));
    assert_eq!(store.claim_doubtful(HOME, at(12)), old());
}

#[test]
fn a_message_found_before_its_mailbox_was_ever_read_is_asked_for_again() {
    let mut store = listed();
    store.take_thread(HOME, &Cursors::new(), found()).unwrap();
    store.read_on(HOME, &inbox(), at(10));
    assert_eq!(store.claim_doubtful(HOME, at(10)), old());
}

/// It came, and its server fails at it: it is asked for by its name, and told of as it comes.
#[test]
fn a_message_its_server_named_and_didnt_describe_is_asked_for_and_arrives_as_it_comes() {
    let mut store = listed();
    read_to(&mut store, "A");
    let unsaid = ChangeSet { left_out: old(), cursor: Some(cursor("B")), ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, unsaid).unwrap();
    assert_eq!(store.requests_due(HOME), None, "the pass that named it goes on first");

    store.read_on(HOME, &inbox(), at(10));
    assert_eq!(store.claim_doubtful(HOME, at(10)), old());
    store.answer_doubtful(HOME, &old(), &Outcome::Later, at(11));
    assert_eq!(store.claim_doubtful(HOME, at(11)), [], "asked again later");
    assert_eq!(store.claim_doubtful(HOME, at(100)), old());
    let applied = store.apply_changes(HOME, found().remove(0)).unwrap();
    store.answer_doubtful(HOME, &old(), &done(), at(101));
    assert_eq!(applied.arrived, applied.inserted);
    assert_eq!(store.requests_due(HOME), None);
}

#[test]
fn messages_a_list_of_all_the_account_holds_left_out_are_asked_for_by_their_names() {
    let mut store = listed();
    let mail = ["here", "left out", "gone"].map(|remote| header(remote, &["INBOX"], 5));
    let read = |changes| ChangeSet { cursor: Some(cursor("A")), ..changes };
    store.apply_changes(WORK, read(upserts(SyncScope::Account, mail.into()))).unwrap();
    let left_out = ["gone", "left out"].map(reference);
    let listed = ChangeSet { left_out: left_out.to_vec(), ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(WORK, read(listed)).unwrap();
    assert!(store.message_named(WORK, &left_out[0]).is_some(), "neither is taken for gone");

    store.read_on(WORK, &SyncScope::Account, at(10));
    assert_eq!(store.claim_doubtful(WORK, at(10)), left_out);
    store
        .apply_changes(WORK, ChangeSet { vanished: left_out[..1].into(), ..ChangeSet::new(SyncScope::Account) })
        .unwrap();
    store.answer_doubtful(WORK, &left_out, &done(), at(11));
    assert!(store.message_named(WORK, &left_out[0]).is_none(), "its server hasn't got it");
    assert!(store.message_named(WORK, &left_out[1]).is_some());
    assert_eq!(store.requests_due(WORK), None);
}

#[test]
fn a_message_the_server_cant_say_of_is_asked_for_later_and_one_it_wont_is_let_be() {
    let mut store = listed();
    store.take_thread(HOME, &Cursors::new(), found()).unwrap();
    store.read_on(HOME, &inbox(), at(0));
    store.claim_doubtful(HOME, at(0));
    store.answer_doubtful(HOME, &old(), &Outcome::Later, at(1));
    assert!(store.requests_due(HOME).is_some_and(|due| due > at(1)));
    assert_eq!(store.claim_doubtful(HOME, at(1)), []);

    store.hurry(HOME, at(2));
    assert_eq!(store.claim_doubtful(HOME, at(2)), old(), "the way to the server opened again");
    store.answer_doubtful(HOME, &old(), &Outcome::Refused, at(3));
    assert_eq!(store.requests_due(HOME), None);
}

#[test]
fn a_message_gone_meanwhile_is_asked_for_no_more() {
    let mut store = listed();
    store.take_thread(HOME, &Cursors::new(), found()).unwrap();
    store.read_on(HOME, &inbox(), at(0));
    store.apply_changes(HOME, ChangeSet { vanished: old(), ..ChangeSet::new(inbox()) }).unwrap();
    assert_eq!(store.claim_doubtful(HOME, at(0)), []);
    assert_eq!(store.requests_due(HOME), None);
}

/// A search asked before the message came here says how it stood then.
#[test]
fn what_a_search_says_of_a_message_here_by_now_is_left() {
    let mut store = listed();
    read_to(&mut store, "A");
    let read = Header { flags: Flags::SEEN, ..header("old", &["INBOX"], 5) };
    store.apply_changes(HOME, upserts(inbox(), vec![read])).unwrap();
    assert_eq!(store.take_thread(HOME, &asked_at("A"), found()).unwrap(), []);
    assert!(store.message(named(&store, HOME, "old")).unwrap().is_read());
}

/// A search asked before the person deleted a message for good answers after Gmail had it in its
/// Trash: it says how the message stood then.
#[test]
fn what_a_search_says_of_a_message_deleted_for_good_since_doesnt_bring_it_back() {
    let mut store = listed();
    let mail = || upserts(SyncScope::Account, vec![header("w1", &["INBOX"], 5)]);
    store.apply_changes(WORK, mail()).unwrap();
    let deleted = named(&store, WORK, "w1");
    delete_forever(&mut store, &[deleted], at(0));
    assert_eq!(store.take_thread(WORK, &Cursors::new(), vec![mail()]).unwrap(), [], "yet to be asked");
    let calls = store.claim(WORK, at(0));
    store.answer(&calls[0], done(), at(1));
    assert_eq!(store.take_thread(WORK, &Cursors::new(), vec![mail()]).unwrap(), [], "in Gmail's Trash");
    assert!(store.message_named(WORK, &reference("w1")).is_none());

    store.apply_changes(WORK, mail()).unwrap();
    assert!(store.message_named(WORK, &reference("w1")).is_some(), "sync says it was put back");
}

/// How the message `header` describes stands on its server.
fn standing(header: &Header) -> (RemoteRef, Standing) {
    let standing =
        Standing { mailboxes: header.mailboxes.clone(), flags: header.flags, category: Some(header.category) };
    (header.reference.clone(), standing)
}

#[test]
fn messages_a_survey_has_otherwise_are_asked_for_again() {
    let mut store = listed();
    let mail: Vec<Header> =
        ["alike", "read", "moved", "sorted", "gone"].map(|remote| header(remote, &["INBOX"], 5)).into();
    store.apply_changes(HOME, upserts(inbox(), mail.clone())).unwrap();
    // What the person changed here and its server is yet to be asked is no doubt of the server's.
    let alike = named(&store, HOME, "alike");
    store.apply(&MailIntent::one(Action::Archive, alike), at(0)).unwrap();

    let [alike, read, moved, sorted, _] = mail.try_into().unwrap();
    let standings = [
        standing(&Header { flags: Flags::ANSWERED, ..alike }),
        standing(&Header { flags: Flags::SEEN, ..read }),
        standing(&header("moved", &["Archive"], 5)),
        standing(&Header { category: Category::Updates, ..sorted }),
        standing(&header("lacking", &["INBOX"], 5)),
    ];
    let survey = Survey { standings: standings.into(), ..Survey::default() };
    assert_eq!(moved.mailboxes, [name("INBOX")]);
    assert_eq!(store.doubt_unlike(HOME, &survey, at(1)), 4);
    assert_eq!(store.claim_doubtful(HOME, at(1)), ["gone", "moved", "read", "sorted"].map(reference));
    assert_eq!(store.doubt_unlike(HOME, &survey, at(1)), 4);
    assert_eq!(store.claim_doubtful(HOME, at(1)), [], "those asked for already aren't again");
}

#[test]
fn what_a_survey_doesnt_say_of_a_message_is_no_doubt() {
    let mut store = listed();
    let mail = ["unsorted", "unsaid"].map(|remote| header(remote, &["INBOX"], 5));
    store.apply_changes(HOME, upserts(inbox(), mail.clone().into())).unwrap();
    let (unsorted, stands) = standing(&mail[0]);
    let survey = Survey {
        standings: [(unsorted, Standing { category: None, ..stands })].into(),
        unsaid: [reference("unsaid")].into(),
        ..Survey::default()
    };
    assert_eq!(store.doubt_unlike(HOME, &survey, at(1)), 0);
}

#[test]
fn mail_a_survey_finds_ore_lacks_is_asked_for_unless_sync_brings_it_first() {
    let mut store = listed();
    let mail = ["deleted", "here"].map(|remote| header(remote, &["INBOX"], 5));
    store.apply_changes(HOME, upserts(inbox(), mail.into())).unwrap();
    let deleted = named(&store, HOME, "deleted");
    delete_forever(&mut store, &[deleted], at(0));

    let mail = ["deleted", "here", "missed", "late"].map(|remote| header(remote, &["INBOX"], 5));
    let survey = Survey {
        standings: mail.iter().map(standing).collect(),
        lacking: mail.iter().map(|header| header.reference.clone()).collect(),
        ..Survey::default()
    };
    assert_eq!(store.doubt_unlike(HOME, &survey, at(1)), 2, "one is here, and one was deleted here");
    let [_, _, missed, late] = mail;
    store.apply_changes(HOME, upserts(inbox(), vec![late])).unwrap();
    assert_eq!(store.claim_doubtful(HOME, at(1)), std::slice::from_ref(&missed.reference));

    store.apply_changes(HOME, upserts(inbox(), vec![missed.clone()])).unwrap();
    store.answer_doubtful(HOME, &[missed.reference], &done(), at(2));
    assert!(store.message_named(HOME, &reference("missed")).is_some());
    assert_eq!(store.requests_due(HOME), Some(at(0)), "only the deletion is left to ask");
}

/// A survey reads one label after another, so a message moving meanwhile may be in none it read.
#[test]
fn a_survey_only_points_out_a_message_deleted_for_good_and_reading_it_decides() {
    let mut store = listed();
    let mail = |mailbox| vec![header("w1", &[mailbox], 5)];
    store.apply_changes(WORK, ChangeSet { cursor: Some(cursor("A")), ..ChangeSet::new(SyncScope::Account) }).unwrap();
    store.apply_changes(WORK, upserts(SyncScope::Account, mail("INBOX"))).unwrap();
    let w1 = named(&store, WORK, "w1");
    delete_forever(&mut store, &[w1], at(0));
    let calls = store.claim(WORK, at(0));
    store.answer(&calls[0], done(), at(1));

    let nowhere = standing(&Header { mailboxes: Vec::new(), ..header("w1", &[], 5) });
    let survey = Survey { standings: [nowhere].into(), lacking: vec![reference("w1")], ..Survey::default() };
    assert_eq!(store.doubt_unlike(WORK, &survey, at(2)), 1);
    let is_let_go = |store: &MailStore| store.sync_state(WORK, &SyncScope::Account).let_go.contains(&reference("w1"));
    assert!(is_let_go(&store), "nothing is decided yet");

    let asked = store.claim_doubtful(WORK, at(2));
    store.apply_changes(WORK, upserts(SyncScope::Account, mail("TRASH"))).unwrap();
    store.answer_doubtful(WORK, &asked, &done(), at(3));
    assert!(is_let_go(&store) && store.message_named(WORK, &reference("w1")).is_none(), "in the Trash, it stays gone");

    store.doubt_unlike(WORK, &survey, at(4));
    let applied = store.apply_changes(WORK, upserts(SyncScope::Account, mail("INBOX"))).unwrap();
    assert!(!is_let_go(&store) && store.message_named(WORK, &reference("w1")).is_some(), "put back, it is wanted");
    assert!(applied.arrived.is_empty(), "as mail that had come before");
}

#[test]
fn mail_ore_was_found_to_lack_arrives_when_it_came_since_the_account_was_first_read() {
    let mut store = listed();
    let read =
        |mail| ChangeSet { came: Some(Vec::new()), cursor: Some(cursor("A")), ..upserts(SyncScope::Account, mail) };
    store.apply_changes(WORK, read(vec![header("newest", &["INBOX"], 5)])).unwrap();

    let missed = [header("before", &["INBOX"], 4), header("since", &["INBOX"], 6)];
    let survey = Survey {
        standings: missed.iter().map(standing).collect(),
        lacking: missed.iter().map(|header| header.reference.clone()).collect(),
        ..Survey::default()
    };
    store.doubt_unlike(WORK, &survey, at(10));
    let applied = store.apply_changes(WORK, upserts(SyncScope::Account, missed.into())).unwrap();
    assert_eq!(applied.inserted.len(), 2);
    assert_eq!(applied.arrived, [named(&store, WORK, "since")], "the other was there all along");
}

/// A search says a message is there, not that it came: reading it by its name tells that, whichever
/// of them brings it.
#[test]
fn mail_ore_was_found_to_lack_that_a_search_brings_first_arrives_once_it_is_read() {
    let mut store = listed();
    let read =
        |mail| ChangeSet { came: Some(Vec::new()), cursor: Some(cursor("A")), ..upserts(SyncScope::Account, mail) };
    store.apply_changes(WORK, read(vec![header("newest", &["INBOX"], 5)])).unwrap();
    let missed = || header("missed", &["INBOX"], 6);
    let survey = Survey {
        standings: [header("newest", &["INBOX"], 5), missed()].iter().map(standing).collect(),
        lacking: vec![missed().reference],
        ..Survey::default()
    };
    store.doubt_unlike(WORK, &survey, at(10));

    let cursors = Cursors::from([(SyncScope::Account, cursor("A"))]);
    let brought = store.take_thread(WORK, &cursors, vec![upserts(SyncScope::Account, vec![missed()])]).unwrap();
    let id = named(&store, WORK, "missed");
    assert_eq!(brought, [id]);

    let due = store.requests_due(WORK).unwrap();
    assert_eq!(store.claim_doubtful(WORK, due), [missed().reference], "it is read all the same");
    let applied = store.apply_changes(WORK, upserts(SyncScope::Account, vec![missed()])).unwrap();
    assert_eq!((applied.inserted, applied.arrived), (Vec::new(), vec![id]));
    store.answer_doubtful(WORK, &[missed().reference], &done(), due);

    let said = ChangeSet { came: Some(vec![missed().reference]), ..read(vec![missed()]) };
    assert_eq!(store.apply_changes(WORK, said).unwrap().arrived, [], "once, whatever says so later");
}

#[test]
fn messages_in_doubt_are_asked_for_a_few_at_a_time() {
    let mut store = listed();
    let mail = (0..30).map(|n| header(&format!("{n:02}"), &["INBOX"], n)).collect();
    store.apply_changes(HOME, upserts(inbox(), mail)).unwrap();
    store.doubt_unlike(HOME, &Survey::default(), at(100));
    assert_eq!(store.claim_doubtful(HOME, at(100)).len(), 20);
    let next = at(100) + SignedDuration::from_secs(30);
    store.hurry(HOME, at(101));
    assert_eq!(store.requests_due(HOME), Some(next), "the rest in their turn");
    assert_eq!(store.claim_doubtful(HOME, next).len(), 10);
}

/// What an account is read back beside sync goes by no mailbox.
#[test]
fn messages_left_out_of_what_was_read_back_are_asked_for_once_any_mailbox_is_read_on() {
    let mut store = listed();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 1)])).unwrap();
    let left_out = ChangeSet { left_out: vec![reference("1")], ..ChangeSet::new(SyncScope::Account) };
    store.apply_changes(HOME, left_out).unwrap();
    assert_eq!(store.claim_doubtful(HOME, at(9)), []);

    store.read_on(HOME, &inbox(), at(10));
    assert_eq!(store.claim_doubtful(HOME, at(10)), [reference("1")]);
}
