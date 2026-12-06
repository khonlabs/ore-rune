use ore_core::{MailboxRole, RemoteMailboxId, RemoteRef, ServerError, SyncScope, SyncState, Timestamp};

use crate::Session;
use crate::gmail::testing::{self, Gmail, message};

fn label_reads(gmail: &Gmail) -> usize {
    gmail.asked().iter().filter(|request| request.url.ends_with("/gmail/v1/users/me/labels")).count()
}

#[test]
fn a_session_reads_the_whole_account_by_its_labels() {
    let gmail = Gmail::new();
    gmail.label("Label_1", "Travel/Japan");
    let mut session = testing::account(&gmail).session();
    let mailboxes = session.mailboxes().unwrap();
    let roles: Vec<(&str, MailboxRole)> = mailboxes.iter().map(|mailbox| (mailbox.id.as_str(), mailbox.role)).collect();
    assert!(roles.contains(&("INBOX", MailboxRole::Inbox)));
    assert!(roles.contains(&("STARRED", MailboxRole::Flagged)));
    assert!(roles.contains(&("ore:all-mail", MailboxRole::AllMail)));
    let travel = mailboxes.iter().find(|mailbox| mailbox.id == RemoteMailboxId::new("Label_1")).unwrap();
    assert_eq!(travel.path, ["Travel", "Japan"]);
    assert_eq!(session.scopes(&mailboxes), [SyncScope::Account]);

    let inbox = SyncScope::Mailbox(RemoteMailboxId::new("INBOX"));
    let refused = Err(ServerError::Refused("Gmail is read as a whole account.".to_owned()));
    assert_eq!(session.sync(&inbox, &SyncState::default()), refused);
    assert_eq!(session.older(&inbox, &SyncState::default()), refused);
}

#[test]
fn the_labels_are_read_once_and_again_with_the_mailboxes() {
    let gmail = Gmail::new();
    let id = gmail.put(
        &message("ploy@example.com", "Hi", "hi@example.com"),
        &["INBOX"],
        Timestamp::from_second(1_796_600_000).unwrap(),
    );
    let mut session = testing::account(&gmail).session();
    session.sync(&SyncScope::Account, &SyncState::default()).unwrap();
    session.refetch(&[RemoteRef::new(id.as_str())]).unwrap();
    assert_eq!(label_reads(&gmail), 1, "read when first needed, then kept");
    session.mailboxes().unwrap();
    session.mailboxes().unwrap();
    assert_eq!(label_reads(&gmail), 3, "the mailboxes are read as Gmail lists them now");
}

#[test]
fn messages_read_again_come_as_one_change_set() {
    let gmail = Gmail::new();
    let id = gmail.put(
        &message("ploy@example.com", "Hi", "hi@example.com"),
        &["INBOX"],
        Timestamp::from_second(1_796_600_000).unwrap(),
    );
    let mut session = testing::account(&gmail).session();
    let refetched = session.refetch(&[RemoteRef::new(id.as_str()), RemoteRef::new("gone")]).unwrap();
    let [changes] = refetched.as_slice() else { panic!("{refetched:?}") };
    assert_eq!(changes.upserts.len(), 1);
    assert_eq!(changes.vanished, [RemoteRef::new("gone")]);
}

#[test]
fn a_session_turned_away_by_google_asks_to_be_signed_in_again() {
    let gmail = Gmail::new();
    gmail.fail_with(403, r#"{"error":{"code":403,"message":"Request had insufficient authentication scopes.","errors":[{"reason":"insufficientPermissions"}]}}"#);
    let mut session = testing::account(&gmail).session();
    let refused = session.mailboxes().unwrap_err();
    assert!(refused.wants_sign_in(), "{refused:?}");
}
