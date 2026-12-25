use std::sync::Arc;

use super::*;
use crate::StoreError;
use crate::fixture::{DAY0, stamp};
use crate::store::tests::delete_forever;
use crate::{Address, Flags, MailboxId, MailboxRole, NewMessage, Provider, Timestamp};

fn store() -> crate::MailStore {
    let mut store = crate::MailStore::new();
    let account = Account::new(AccountId(1), Provider::Imap(crate::fixture::servers()), "me@home.example", "Me");
    let inbox = Mailbox::new(MailboxId(1), AccountId(1), MailboxRole::Inbox, "INBOX");
    let trash = Mailbox::new(MailboxId(3), AccountId(1), MailboxRole::Trash, "Trash");
    store.add_account(account, vec![inbox, trash]).unwrap();
    store
}

fn arrive(store: &mut crate::MailStore) -> MessageId {
    store
        .ingest(NewMessage {
            account: AccountId(1),
            mailboxes: vec![MailboxId(1)],
            from: Address::new("Ploy", "ploy@example.com").into(),
            received: Timestamp::UNIX_EPOCH,
            ..NewMessage::default()
        })
        .unwrap()
}

#[test]
fn later_changes_stand_over_earlier_ones() {
    let mut store = store();
    let m = arrive(&mut store);
    store.set_body(m, Body::text("first")).unwrap();
    let mut changes = store.take_changes();

    let read = crate::MailIntent::one(crate::Action::MarkRead(true), m);
    store.apply(&read, DAY0).unwrap();
    store.set_body(m, Body::text("second")).unwrap();
    changes.merge(store.take_changes());

    assert_eq!(changes.accounts().count(), 1);
    let messages: Vec<&Message> = changes.messages().collect();
    assert_eq!(messages.len(), 1);
    assert!(messages[0].flags.contains(Flags::SEEN));
    assert_eq!(changes.bodies().collect::<Vec<_>>(), [(m, &Body::text("second"))]);
    assert_eq!(changes.body(m), Some(&Body::text("second")));
}

#[test]
fn a_message_gone_for_good_takes_its_body_with_it() {
    let mut store = store();
    let m = arrive(&mut store);
    store.set_body(m, Body::text("bye")).unwrap();
    let mut changes = store.take_changes();

    delete_forever(&mut store, &[m], DAY0);
    changes.merge(store.take_changes());

    assert_eq!(changes.messages().count(), 0);
    assert_eq!(changes.removed().collect::<Vec<_>>(), [m]);
    assert_eq!(changes.bodies().count(), 0);
    assert_eq!(changes.body(m), None);
    assert!(!changes.is_empty());
}

/// `store` with a message carrying the file `2`.
fn arrive_with_file(store: &mut crate::MailStore) -> MessageId {
    let file = crate::Attachment { part: "2".to_owned(), name: "plan.pdf".to_owned(), ..Default::default() };
    store
        .ingest(NewMessage {
            account: AccountId(1),
            mailboxes: vec![MailboxId(1)],
            received: Timestamp::UNIX_EPOCH,
            attachments: vec![file].into(),
            ..NewMessage::default()
        })
        .unwrap()
}

#[test]
fn a_file_waits_for_the_changes_and_only_for_a_part_its_message_has() {
    let mut store = store();
    let m = arrive_with_file(&mut store);
    let revision = store.revision();
    store.set_file(m, "2", Arc::from(&b"%PDF"[..])).unwrap();
    assert_eq!(store.revision(), revision, "nothing shows different");
    assert_eq!(
        store.set_file(m, "3", Arc::from(&b""[..])),
        Err(StoreError::UnknownPart { message: m, part: "3".into() })
    );
    assert_eq!(store.set_file(MessageId(99), "2", Arc::from(&b""[..])), Err(StoreError::UnknownMessage(MessageId(99))));

    let changes = store.take_changes();
    assert_eq!(changes.files().collect::<Vec<_>>(), [(m, "2", &b"%PDF"[..])]);
    assert_eq!(changes.file(m, "2").map(|data| &data[..]), Some(&b"%PDF"[..]));
    assert!(store.take_changes().is_empty(), "taken once");
}

#[test]
fn a_message_gone_for_good_takes_its_files_with_it() {
    let mut store = store();
    let m = arrive_with_file(&mut store);
    store.set_file(m, "2", Arc::from(&b"%PDF"[..])).unwrap();
    let mut changes = store.take_changes();
    delete_forever(&mut store, &[m], DAY0);
    changes.merge(store.take_changes());
    assert_eq!(changes.files().count(), 0);

    // Gone before its changes were taken, its file is never passed on.
    let m = arrive_with_file(&mut store);
    store.set_file(m, "2", Arc::from(&b"%PDF"[..])).unwrap();
    delete_forever(&mut store, &[m], DAY0);
    assert_eq!(store.take_changes().files().count(), 0);
}

#[test]
fn a_body_forgotten_takes_the_files_that_came_before_it_and_not_those_after() {
    let mut store = store();
    let m = arrive_with_file(&mut store);
    store.set_body(m, Body::text("first")).unwrap();
    store.set_file(m, "2", Arc::from(&b"first"[..])).unwrap();
    let mut changes = store.take_changes();
    store.forget_body(m);
    changes.merge(store.take_changes());
    assert_eq!(changes.forgotten_bodies().collect::<Vec<_>>(), [m]);
    assert_eq!((changes.bodies().count(), changes.files().count()), (0, 0));

    store.set_file(m, "2", Arc::from(&b"first"[..])).unwrap();
    store.forget_body(m);
    store.set_body(m, Body::text("second")).unwrap();
    store.set_file(m, "2", Arc::from(&b"second"[..])).unwrap();
    changes.merge(store.take_changes());
    assert_eq!(changes.forgotten_bodies().count(), 0, "read again");
    assert_eq!(changes.body(m), Some(&Body::text("second")));
    assert_eq!(changes.file(m, "2").map(|data| &data[..]), Some(&b"second"[..]));
}

#[test]
fn a_drafts_later_record_stands_and_goes_with_it() {
    let mut store = store();
    let drafts = Mailbox::new(MailboxId(2), AccountId(9), MailboxRole::Drafts, "Drafts");
    let account = Account::new(AccountId(9), Provider::Imap(crate::fixture::servers()), "me@x.example", "Me");
    store.add_account(account.clone(), vec![drafts]).unwrap();
    let mut draft = crate::Draft::start(crate::DraftId::new("D-1"), &crate::Prefill::default(), &account);
    let id = store.save_draft(draft.clone(), None, stamp(Timestamp::UNIX_EPOCH)).unwrap();
    let mut changes = store.take_changes();

    draft.subject = "Later".to_owned();
    store.save_draft(draft.clone(), None, stamp(Timestamp::UNIX_EPOCH)).unwrap();
    changes.merge(store.take_changes());
    assert_eq!(changes.draft(id), Some(&draft));

    store.discard_draft(&draft.id, None, Timestamp::UNIX_EPOCH);
    changes.merge(store.take_changes());
    assert_eq!((changes.draft(id), changes.removed().collect::<Vec<_>>()), (None, vec![id]));
}

#[test]
fn a_server_copy_and_how_far_a_scope_was_read_follow_their_later_records() {
    use crate::store::sync::tests::{HOME, header, inbox, named, store, upserts};
    use crate::{ChangeSet, RemoteRef, SyncCursor};

    let mut store = store();
    let first = ChangeSet { cursor: Some(SyncCursor::new("A")), ..upserts(inbox(), vec![header("1", &["INBOX"], 10)]) };
    store.apply_changes(HOME, first).unwrap();
    let id = named(&store, HOME, "1");
    let mut changes = store.take_changes();
    assert_eq!(changes.server_copy(id).map(|copy| copy.flags), Some(Flags::empty()));

    let later = ChangeSet {
        flags: vec![(RemoteRef::new("1"), Flags::SEEN)],
        cursor: Some(SyncCursor::new("B")),
        ..ChangeSet::new(inbox())
    };
    store.apply_changes(HOME, later).unwrap();
    changes.merge(store.take_changes());
    assert_eq!(changes.server_copy(id).map(|copy| copy.flags), Some(Flags::SEEN));
    let cursors: Vec<_> = changes.progress().map(|(_, _, progress)| progress.cursor.clone()).collect();
    assert_eq!(cursors, vec![Some(SyncCursor::new("B"))]);

    store.apply_changes(HOME, ChangeSet { reset: true, is_through: true, ..ChangeSet::new(inbox()) }).unwrap();
    changes.merge(store.take_changes());
    assert_eq!((changes.server_copy(id), changes.removed().collect::<Vec<_>>()), (None, vec![id]));
    assert_eq!(changes.progress().count(), 0);
    assert_eq!(
        changes.removed_progress().map(|(account, scope)| (account, scope.clone())).collect::<Vec<_>>(),
        vec![(HOME, inbox())]
    );
}
