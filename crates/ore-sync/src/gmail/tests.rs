use std::sync::Arc;

use ore_core::outbox::Failure;
use ore_core::{
    Account, AccountId, Draft, DraftId, Flags, MailStore, MailboxRole, MessageId, OutboxId, Prefill, Provider, Receipt,
    RemoteMailboxId, RemoteRef, ServerError, Stamp, SyncScope, SyncState, Timestamp,
};
use ore_mime::builder::{self, Purpose};

use crate::Session;
use crate::gmail::testing::{self, Gmail, message};
use crate::transport::testing::{prepared, send_ready};

mod in_step;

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

const ACCOUNT: AccountId = AccountId(1);

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_796_600_000 + seconds).unwrap()
}

/// A store holding the account on `gmail`, whose Inbox holds one message, read up to now; and the
/// message.
fn read_up_to_now(gmail: &Arc<Gmail>) -> (MailStore, MessageId) {
    let original = gmail.put(&message("ploy@example.com", "Hi", "hi@example.com"), &["INBOX"], at(0));
    let mut store = MailStore::new();
    store.add_account(Account::new(ACCOUNT, Provider::Gmail, "me@gmail.com", "Me"), Vec::new()).unwrap();
    store.replace_mailboxes(ACCOUNT, testing::account(gmail).session().mailboxes().unwrap()).unwrap();
    read_on(gmail, &mut store);
    let original = store.message_named(ACCOUNT, &RemoteRef::new(original)).unwrap();
    (store, original)
}

/// Reads what changed on `gmail` since `store` last did.
fn read_on(gmail: &Arc<Gmail>, store: &mut MailStore) {
    let state = store.sync_state(ACCOUNT, &SyncScope::Account);
    let changes = testing::account(gmail).session().sync(&SyncScope::Account, &state).unwrap();
    store.apply_changes(ACCOUNT, changes).unwrap();
}

/// Replies to `original` through `gmail`: the reply in the outbox, and what Gmail said as it took
/// it.
fn reply(gmail: &Arc<Gmail>, store: &mut MailStore, original: MessageId) -> (OutboxId, Receipt) {
    let answered = store.message(original).unwrap().message_id.as_deref().map(str::to_owned);
    let prefill =
        Prefill { in_reply_to: answered.clone(), references: answered.into_iter().collect(), ..Prefill::default() };
    let mut draft = Draft::start(DraftId::new("D-1"), &prefill, store.account(ACCOUNT).unwrap());
    draft.to = "ploy@example.com".to_owned();
    draft.subject = "Re: Hi".to_owned();
    draft.text.insert_str(0, "Sounds good.");
    let id = store.queue(draft, Stamp { date: at(10), unique: 7 }, at(10)).unwrap();
    assert_eq!(store.ask_due(at(10)), [id]);

    let queued = store.queued(id).unwrap();
    let outgoing = queued.draft.outgoing(store.account(ACCOUNT).unwrap()).unwrap();
    let built = builder::build(&outgoing, Purpose::Transmission, queued.stamp);
    gmail.is_at(at(10));
    let mut transport = testing::account(gmail).transport();
    let name = prepared(&mut transport, &built).unwrap();
    assert!(store.prepared(id, name.clone(), at(10)));
    (id, send_ready(&mut transport, &name, &built).unwrap())
}

/// The reply in the conversation `original` starts, which must hold the two alone.
fn only_reply(store: &MailStore, original: MessageId) -> MessageId {
    let conversation = store.conversation(original);
    let [first, reply] = conversation[..] else { panic!("the message and one reply: {conversation:?}") };
    assert_eq!(first, original);
    reply
}

#[test]
fn a_reply_is_in_its_conversation_once_though_gmail_sends_it_under_a_message_id_of_its_own() {
    let gmail = Gmail::new();
    let (mut store, original) = read_up_to_now(&gmail);
    let (id, receipt) = reply(&gmail, &mut store, original);
    store.delivered(id, &receipt, at(11));
    let stand_in = only_reply(&store, original);

    read_on(&gmail, &mut store);
    let copy = only_reply(&store, original);
    assert_ne!(copy, stand_in, "Gmail's copy, in the place of the one filed as it went");
    let copy = store.message(copy).unwrap();
    assert_ne!(copy.message_id.as_deref(), Some(&*receipt.message_id), "by the Message-ID answers to it name");
    read_on(&gmail, &mut store);
    only_reply(&store, original);
}

#[test]
fn a_reply_read_from_gmail_before_its_answer_is_taken_in_is_there_once() {
    let gmail = Gmail::new();
    let (mut store, original) = read_up_to_now(&gmail);
    let (id, receipt) = reply(&gmail, &mut store, original);
    read_on(&gmail, &mut store);
    let copy = only_reply(&store, original);
    assert_eq!(store.queued(id), None, "it went: Gmail has it");
    store.delivered(id, &receipt, at(11));
    assert_eq!(only_reply(&store, original), copy);
}

#[test]
fn a_reply_whose_answer_never_came_went_once_gmail_lists_it_under_a_message_id_of_its_own() {
    let gmail = Gmail::new();
    let (mut store, original) = read_up_to_now(&gmail);
    let (id, _) = reply(&gmail, &mut store, original);
    assert!(store.not_delivered(id, Failure::Uncertain("The connection was lost.".to_owned()), at(11)));
    read_on(&gmail, &mut store);
    assert_eq!(store.queued(id), None, "the person isn't asked to send it again");
    only_reply(&store, original);
    assert!(store.message(original).unwrap().flags.contains(Flags::ANSWERED));
}
