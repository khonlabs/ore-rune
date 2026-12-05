use super::*;
use crate::{Address, Flags, MailboxId, MailboxRole, NewMessage, Provider, Timestamp};

fn store() -> crate::MailStore {
    let mut store = crate::MailStore::new();
    let account = Account::new(AccountId(1), Provider::Imap, "me@home.example", "Me");
    let inbox = Mailbox::new(MailboxId(1), AccountId(1), MailboxRole::Inbox, "INBOX");
    store.add_account(account, vec![inbox]).unwrap();
    store
}

fn arrive(store: &mut crate::MailStore) -> MessageId {
    store
        .ingest(NewMessage {
            account: AccountId(1),
            mailboxes: vec![MailboxId(1)],
            from: Address::new("Ploy", "ploy@example.com"),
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
    store.apply(&read).unwrap();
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

    store.apply(&crate::MailIntent::one(crate::Action::DeleteForever, m)).unwrap();
    changes.merge(store.take_changes());

    assert_eq!(changes.messages().count(), 0);
    assert_eq!(changes.removed().collect::<Vec<_>>(), [m]);
    assert_eq!(changes.bodies().count(), 0);
    assert_eq!(changes.body(m), None);
    assert!(!changes.is_empty());
}
