use crate::store::sync::tests::{HOME, WORK, at, header, inbox, listed, name, named, reference, upserts};
use crate::store::tests::delete_forever;
use crate::{
    Action, Cursors, Draft, DraftId, Flags, Header, MailIntent, MailStore, MessageId, Prefill, Request, Stage, Stamp,
    SyncCursor, SyncScope, Upload, Work, fixture,
};

/// Both accounts with mail, all of it saved: HOME's server holds "1" and "2", and WORK's "w1".
fn store() -> MailStore {
    let mut store = listed();
    let home = vec![header("1", &["INBOX"], 10), header("2", &["INBOX"], 20)];
    store.apply_changes(HOME, upserts(inbox(), home)).unwrap();
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![header("w1", &["INBOX"], 40)])).unwrap();
    store.take_changes();
    store
}

fn act(store: &mut MailStore, action: Action, message: MessageId) {
    store.apply(&MailIntent::one(action, message), at(0)).unwrap();
}

/// HOME's draft saved at 0, waiting to be uploaded.
fn save_draft(store: &mut MailStore) -> MessageId {
    let draft = Draft {
        subject: "Lunch".to_owned(),
        ..Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(HOME).unwrap())
    };
    let stamp: Stamp = fixture::stamp(at(0));
    store.save_draft(draft, None, stamp).unwrap()
}

/// "old", which a search of HOME's Inbox found while sync read on without it: in doubt from 0 on.
fn doubt_old(store: &mut MailStore) {
    let asked = Cursors::from([(inbox(), SyncCursor::new("A"))]);
    store.take_thread(HOME, &asked, vec![upserts(inbox(), vec![header("old", &["INBOX"], 5)])]).unwrap();
    store.read_on(HOME, &inbox(), at(0));
}

#[test]
fn what_a_server_was_asked_by_a_worker_that_stopped_is_asked_again_later_as_a_retry() {
    let mut store = store();
    let (read, deleted, other) = (named(&store, HOME, "1"), named(&store, HOME, "2"), named(&store, WORK, "w1"));
    act(&mut store, Action::MarkRead(true), read);
    delete_forever(&mut store, &[deleted], at(0));
    act(&mut store, Action::MarkRead(true), other);
    let draft = save_draft(&mut store);
    doubt_old(&mut store);
    assert_eq!(store.claim(HOME, at(5)).len(), 2);
    assert_eq!(store.claim_saves(HOME, at(5)).len(), 1);
    assert_eq!(store.claim_doubtful(HOME, at(5)), [reference("old")]);
    assert_eq!(store.claim(WORK, at(5)).len(), 1);
    assert_eq!(store.requests_due(HOME), None, "all of it asked");
    store.take_changes();

    store.lose_answers(HOME, at(6));
    let due = store.requests_due(HOME).expect("to be asked again");
    assert!(due > at(6), "later, as what fails for a reason that passes: {due}");
    let saved = store.take_changes();
    assert_eq!(saved.messages().count(), 2, "where the change and the upload stand is saved");
    assert_eq!(saved.doomed().count(), 1);

    let calls = store.claim(HOME, due);
    assert_eq!(calls.iter().map(|call| call.tries).collect::<Vec<_>>(), [2, 2], "the server may have done it already");
    assert_eq!(
        store.claim_saves(HOME, due).iter().map(|save| (save.message, save.tries)).collect::<Vec<_>>(),
        [(draft, 2)]
    );
    assert_eq!(store.claim_doubtful(HOME, due), [reference("old")]);
    let asked = |request: &Request| matches!(request.stage, Stage::Asked { tries: 1, .. });
    assert!(store.request(other).is_some_and(asked), "another account's worker is still at its own");
}

#[test]
fn what_waits_its_turn_is_as_it_was_once_answers_are_lost() {
    let mut store = store();
    let read = named(&store, HOME, "1");
    act(&mut store, Action::MarkRead(true), read);
    let draft = save_draft(&mut store);
    store.take_changes();

    store.lose_answers(HOME, at(1));
    assert!(store.take_changes().is_empty());
    assert_eq!(store.requests_due(HOME), Some(at(5)), "once the hold is over");
    assert!(matches!(store.upload(draft), Some(Upload::Going { stage: Stage::Due { tries: 0, .. }, .. })));
    assert!(store.message(read).unwrap().flags.contains(Flags::SEEN));
}

#[test]
fn a_copy_left_by_an_upload_whose_answer_was_lost_goes_with_its_draft() {
    let mut store = store();
    let draft = save_draft(&mut store);
    assert_eq!(store.claim_saves(HOME, at(5)).len(), 1);
    store.lose_answers(HOME, at(6));
    delete_forever(&mut store, &[draft], at(0));

    let copy = Header { draft_id: Some(DraftId::new("D-1")), ..header("d1", &["Drafts"], 5) };
    store.apply_changes(HOME, upserts(SyncScope::Mailbox(name("Drafts")), vec![copy])).unwrap();
    assert_eq!(store.message_named(HOME, &reference("d1")), None, "it was let go here");
    let calls = store.claim(HOME, at(60));
    assert_eq!(
        calls.iter().map(|call| (&call.work, call.references.as_slice())).collect::<Vec<_>>(),
        [(&Work::DeleteForever, [reference("d1")].as_slice())]
    );
}

#[test]
fn a_copy_left_of_a_draft_gone_before_its_answer_was_lost_goes_too() {
    let mut store = store();
    save_draft(&mut store);
    assert_eq!(store.claim_saves(HOME, at(5)).len(), 1);
    store.discard_draft(&DraftId::new("D-1"), None, at(6));
    store.lose_answers(HOME, at(7));
    store.settle_strays(HOME, &SyncScope::Account, at(8));

    let copy = Header { draft_id: Some(DraftId::new("D-1")), ..header("d1", &["Drafts"], 5) };
    store.apply_changes(HOME, upserts(SyncScope::Mailbox(name("Drafts")), vec![copy])).unwrap();
    assert_eq!(store.message_named(HOME, &reference("d1")), None);
}
