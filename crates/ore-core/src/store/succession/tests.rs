use crate::store::outbox::tests::{filing, sending_from, stamp, unnamed};
use crate::store::sync::tests::{HOME, WORK, at, header, inbox, listed, mailbox, name, named, reference, upserts};
use crate::{
    Action, Address, Call, Change, ChangeSet, Draft, DraftId, Flags, Header, MailIntent, MailStore, MessageId, Outcome,
    Prefill, Refile, SyncScope, Work,
};

fn act(store: &mut MailStore, action: Action, id: MessageId, seconds: i64) {
    store.apply(&MailIntent::one(action, id), at(seconds)).unwrap();
}

/// WORK's message "w1" in its Inbox, saying what it said at `seconds`.
fn w1(seconds: i64) -> ChangeSet {
    upserts(SyncScope::Account, vec![header("w1", &["INBOX"], seconds)])
}

/// The copy HOME's server keeps, as "2", of the message sent as "abc@home.example".
fn sent_copy() -> Header {
    Header { message_id: Some("<abc@home.example>".to_owned()), flags: Flags::SEEN, ..header("2", &["Sent"], 6) }
}

#[test]
fn what_the_person_did_to_a_message_goes_on_when_its_server_says_something_else_of_it() {
    let mut store = listed();
    store.apply_changes(WORK, w1(10)).unwrap();
    let old = named(&store, WORK, "w1");
    act(&mut store, Action::MarkRead(true), old, 0);
    let asked = store.claim(WORK, at(5));
    act(&mut store, Action::Mute(true), old, 6);
    act(&mut store, Action::Snooze { until: at(9_000) }, old, 7);

    // Under the same name, received at another time: another message to the store.
    store.apply_changes(WORK, w1(11)).unwrap();
    let new = named(&store, WORK, "w1");
    assert_ne!(new, old);
    let message = store.message(new).unwrap();
    assert!(message.is_read() && message.mailboxes.is_empty(), "read and out of the Inbox still: {message:?}");
    assert_eq!((store.snoozed_until(new), store.is_muted(new)), (Some(at(9_000)), true));

    store.answer(&asked[0], Outcome::Done { renamed: Vec::new() }, at(8));
    assert_eq!(store.request(new), None, "the answer to what was asked of it finds it");
    let refile = Refile::Labels { add: Vec::new(), remove: vec![name("INBOX")] };
    let archive = Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(refile) };
    let call =
        Call { account: WORK, work: Work::Change(archive), references: vec![reference("w1")], from: None, tries: 1 };
    assert_eq!(store.claim(WORK, at(12)), [call], "and what waited is asked after it");
}

#[test]
fn a_message_put_back_in_the_inbox_as_it_changed_is_snoozed_no_more() {
    let mut store = listed();
    store.apply_changes(WORK, w1(10)).unwrap();
    let old = named(&store, WORK, "w1");
    act(&mut store, Action::Snooze { until: at(9_000) }, old, 0);
    let asked = store.claim(WORK, at(5));
    store.answer(&asked[0], Outcome::Done { renamed: Vec::new() }, at(6));

    store.apply_changes(WORK, w1(11)).unwrap();
    assert_eq!(store.snoozed_until(named(&store, WORK, "w1")), None, "back already, put there elsewhere");
}

#[test]
fn what_the_person_did_to_a_message_just_sent_goes_on_with_its_servers_copy() {
    let mut store = filing();
    let sending = sending_from(&mut store, HOME);
    let stand_in = store.delivered(sending, &unnamed("abc@home.example"), at(6)).unwrap();
    act(&mut store, Action::Flag(true), stand_in, 7);
    act(&mut store, Action::Trash, stand_in, 8);

    store.apply_changes(HOME, upserts(SyncScope::Mailbox(name("Sent")), vec![sent_copy()])).unwrap();
    let copy = named(&store, HOME, "2");
    let message = store.message(copy).unwrap();
    assert!(message.is_flagged() && message.is_filed_in(mailbox(&store, HOME, "Trash")), "{message:?}");

    let to_trash = Refile::To(vec![name("Trash")]);
    let change = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: Some(to_trash) };
    let call =
        Call { account: HOME, work: Work::Change(change), references: vec![reference("2")], from: None, tries: 1 };
    assert_eq!(store.claim(HOME, at(20)), [call], "its server hears of it now that it has a name there");
}

/// Gmail and Yahoo file what they send through SMTP themselves, without a word of who it went to unseen.
#[test]
fn whom_a_message_went_to_unseen_is_known_still_once_its_servers_copy_names_no_one() {
    let mut store = filing();
    let mut draft = Draft::start(DraftId::new("D-9"), &Prefill::default(), store.account(HOME).unwrap());
    (draft.to, draft.bcc) = ("ploy@ore.example".to_owned(), "Boss <boss@ore.example>".to_owned());
    let sending = store.queue(draft, stamp(), at(0)).unwrap();
    store.send_due(at(5));
    store.delivered(sending, &unnamed("abc@home.example"), at(6)).unwrap();
    let sent = || upserts(SyncScope::Mailbox(name("Sent")), vec![sent_copy()]);
    store.apply_changes(HOME, sent()).unwrap();

    let copy = named(&store, HOME, "2");
    let boss = [Address::new("Boss", "boss@ore.example")];
    assert_eq!(*store.message(copy).unwrap().bcc, boss);
    store.apply_changes(HOME, sent()).unwrap();
    assert_eq!(named(&store, HOME, "2"), copy, "listed again without it, it is the same message");
    assert_eq!(*store.message(copy).unwrap().bcc, boss);

    let auditor = vec![Address::email("auditor@ore.example")];
    let naming = Header { bcc: auditor.clone(), ..sent_copy() };
    store.apply_changes(HOME, upserts(SyncScope::Mailbox(name("Sent")), vec![naming])).unwrap();
    assert_eq!(*store.message(named(&store, HOME, "2")).unwrap().bcc, *auditor, "a server that says is believed");
}

#[test]
fn someone_taken_out_of_the_bcc_of_a_draft_elsewhere_is_out_of_it() {
    let mut store = listed();
    let draft = |bcc: Vec<Address>| Header { flags: Flags::DRAFT, bcc, ..header("w1", &["INBOX"], 10) };
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![draft(vec![Address::email("a@b.example")])])).unwrap();
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![draft(Vec::new())])).unwrap();
    assert!(store.message(named(&store, WORK, "w1")).unwrap().bcc.is_empty());
}

#[test]
fn a_message_no_one_touched_gives_way_with_nothing_to_go_on() {
    let mut store = listed();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 11)])).unwrap();
    let one = named(&store, HOME, "1");
    assert_eq!((store.waiting_since(one), store.request(one), store.requests_due(HOME)), (None, None, None));
}

#[test]
fn what_was_done_to_a_message_just_sent_is_taken_back_of_its_servers_copy() {
    let mut store = filing();
    let sending = sending_from(&mut store, HOME);
    let stand_in = store.delivered(sending, &unnamed("abc@home.example"), at(6)).unwrap();
    let undo = store.apply(&MailIntent::one(Action::Trash, stand_in), at(7)).unwrap();
    store.apply_changes(HOME, upserts(SyncScope::Mailbox(name("Sent")), vec![sent_copy()])).unwrap();
    let copy = named(&store, HOME, "2");
    assert_eq!((store.goes_on_as(stand_in), store.goes_on_as(copy)), (copy, copy));

    store.undo(&undo, at(8));
    assert_eq!(*store.message(copy).unwrap().mailboxes, [mailbox(&store, HOME, "Sent")]);
    assert_eq!(store.claim(HOME, at(20)), [], "back where its server has it, there is nothing to ask");
}

#[test]
fn a_snooze_is_taken_back_of_the_message_its_server_says_anew_each_time_it_does() {
    let mut store = listed();
    store.apply_changes(WORK, w1(10)).unwrap();
    let first = named(&store, WORK, "w1");
    let undo = store.apply(&MailIntent::one(Action::Snooze { until: at(9_000) }, first), at(0)).unwrap();
    store.apply_changes(WORK, w1(11)).unwrap();
    store.apply_changes(WORK, w1(12)).unwrap();
    let last = named(&store, WORK, "w1");
    assert_eq!((store.goes_on_as(first), store.snoozed_until(last)), (last, Some(at(9_000))));

    store.undo(&undo, at(1));
    assert_eq!(*store.message(last).unwrap().mailboxes, [mailbox(&store, WORK, "INBOX")]);
    assert_eq!(store.snoozed_until(last), None);
}
