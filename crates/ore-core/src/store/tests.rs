use jiff::Timestamp;

use super::*;
use crate::Address;

const INBOX: MailboxId = MailboxId(1);
const ARCHIVE: MailboxId = MailboxId(2);

fn message(id: u64, mailbox: MailboxId, seconds: i64) -> Message {
    Message {
        id: MessageId(id),
        mailbox,
        from: Address::new("", "someone@example.com"),
        subject: format!("Message {id}"),
        preview: String::new(),
        body: String::new(),
        received: Timestamp::from_second(seconds).unwrap(),
        read: false,
        flagged: false,
    }
}

fn store() -> MailStore {
    MailStore::new(
        vec![Mailbox::new(INBOX, MailboxRole::Inbox, "Inbox"), Mailbox::new(ARCHIVE, MailboxRole::Archive, "All Mail")],
        vec![message(1, INBOX, 100), message(2, INBOX, 300), message(3, INBOX, 200), message(4, ARCHIVE, 250)],
    )
    .unwrap()
}

#[test]
fn mailboxes_list_their_messages_newest_first() {
    let store = store();
    assert_eq!(store.messages_in(INBOX), &[MessageId(2), MessageId(3), MessageId(1)]);
    assert_eq!(store.messages_in(MailboxId(99)), &[]);
}

#[test]
fn building_rejects_messages_in_unknown_mailboxes_and_repeated_ids() {
    let inbox = || vec![Mailbox::new(INBOX, MailboxRole::Inbox, "Inbox")];
    assert_eq!(MailStore::new(inbox(), vec![message(1, ARCHIVE, 0)]).unwrap_err(), StoreError::UnknownMailbox(ARCHIVE));
    assert_eq!(
        MailStore::new(inbox(), vec![message(1, INBOX, 0), message(1, INBOX, 5)]).unwrap_err(),
        StoreError::DuplicateMessage(MessageId(1))
    );
}

#[test]
fn reading_and_flagging_change_only_that_message() {
    let mut store = store();
    store.apply(MailIntent::SetRead { message: MessageId(2), read: true }).unwrap();
    store.apply(MailIntent::SetFlagged { message: MessageId(3), flagged: true }).unwrap();
    assert_eq!(store.unread_count(INBOX), 2);
    assert!(store.message(MessageId(3)).unwrap().flagged);
    assert!(!store.message(MessageId(1)).unwrap().flagged);
}

#[test]
fn archiving_moves_the_message_to_the_archive_role_in_date_order() {
    let mut store = store();
    store.apply(MailIntent::Archive { message: MessageId(3) }).unwrap();
    assert_eq!(store.messages_in(INBOX), &[MessageId(2), MessageId(1)]);
    assert_eq!(store.messages_in(ARCHIVE), &[MessageId(4), MessageId(3)]);
    assert_eq!(store.message(MessageId(3)).unwrap().mailbox, ARCHIVE);

    // Archiving again is already true: nothing moves.
    store.apply(MailIntent::Archive { message: MessageId(3) }).unwrap();
    assert_eq!(store.messages_in(ARCHIVE), &[MessageId(4), MessageId(3)]);
}

#[test]
fn intents_for_missing_things_fail_and_change_nothing() {
    let mut store = store();
    assert_eq!(
        store.apply(MailIntent::SetRead { message: MessageId(9), read: true }),
        Err(StoreError::UnknownMessage(MessageId(9)))
    );

    let mut no_archive =
        MailStore::new(vec![Mailbox::new(INBOX, MailboxRole::Inbox, "Inbox")], vec![message(1, INBOX, 0)]).unwrap();
    assert_eq!(
        no_archive.apply(MailIntent::Archive { message: MessageId(1) }),
        Err(StoreError::NoMailboxWithRole(MailboxRole::Archive))
    );
    assert_eq!(no_archive.messages_in(INBOX), &[MessageId(1)]);
}
