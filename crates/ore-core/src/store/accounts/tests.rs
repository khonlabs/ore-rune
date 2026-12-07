use std::collections::BTreeSet;

use jiff::Timestamp;

use super::*;
use crate::fixture::{self, PERSONAL, PERSONAL_INBOX, WORK, WORK_INBOX};
use crate::{Body, Changes, Draft, DraftId, Prefill, Scope, Stamp};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(fixture::DAY0.as_second() + seconds).unwrap()
}

fn store() -> MailStore {
    let mut store = fixture::demo();
    store.take_changes();
    store
}

fn draft(store: &MailStore, account: AccountId, id: &str) -> Draft {
    let mut draft = Draft::start(DraftId::new(id), &Prefill::default(), store.account(account).unwrap());
    draft.to = "ploy@ore.example".to_owned();
    draft.subject = "Lunch".to_owned();
    draft
}

fn order(store: &MailStore) -> Vec<AccountId> {
    store.accounts().iter().map(|a| a.id).collect()
}

/// The accounts the mailboxes belong to, in sidebar order, each once.
fn mailbox_order(store: &MailStore) -> Vec<AccountId> {
    let mut accounts: Vec<AccountId> = store.mailboxes().iter().map(|m| m.account).collect();
    accounts.dedup();
    accounts
}

fn positions(changes: &Changes) -> Vec<(AccountId, usize)> {
    changes.accounts().map(|record| (record.account.id, record.position)).collect()
}

#[test]
fn an_edit_is_journaled_only_when_it_changes_something() {
    let mut store = store();
    let revision = store.revision();

    store.edit_account(WORK, AccountEdit::Nickname("Office".into())).unwrap();

    assert_eq!(store.account(WORK).unwrap().title(), "Office");
    assert!(store.revision() > revision);
    let changes = store.take_changes();
    assert_eq!(changes.accounts().map(|record| record.account.title()).collect::<Vec<_>>(), ["Office"]);

    let revision = store.revision();
    store.edit_account(WORK, AccountEdit::Nickname("Office".into())).unwrap();
    assert_eq!(store.revision(), revision);
    assert!(store.take_changes().is_empty());
    let unknown = store.edit_account(AccountId(99), AccountEdit::Signature("—".into()));
    assert_eq!(unknown, Err(StoreError::UnknownAccount(AccountId(99))));
}

#[test]
fn a_moved_account_takes_its_mailboxes_along_and_each_account_it_passed_is_journaled() {
    let mut store = store();
    assert_eq!(order(&store), [PERSONAL, WORK]);

    store.move_account(WORK, 0).unwrap();

    assert_eq!(order(&store), [WORK, PERSONAL]);
    assert_eq!(mailbox_order(&store), [WORK, PERSONAL]);
    assert_eq!(positions(&store.take_changes()), [(PERSONAL, 1), (WORK, 0)]);

    store.move_account(WORK, 99).unwrap();
    assert_eq!(order(&store), [PERSONAL, WORK]);
    assert_eq!(mailbox_order(&store), [PERSONAL, WORK]);
    store.take_changes();

    let revision = store.revision();
    store.move_account(WORK, 1).unwrap();
    assert_eq!(store.revision(), revision);
    assert!(store.take_changes().is_empty());
    assert_eq!(store.move_account(AccountId(99), 0), Err(StoreError::UnknownAccount(AccountId(99))));
}

#[test]
fn pending_work_counts_what_an_account_holds_here_alone() {
    let mut store = store();
    assert!(store.pending_work(PERSONAL).is_empty());

    store.save_draft(draft(&store, PERSONAL, "D-1"), None, fixture::stamp(at(60))).unwrap();
    let sent = draft(&store, PERSONAL, "D-2");
    store.queue(sent, Stamp { date: at(90), unique: 7 }, at(95)).unwrap();

    assert_eq!(store.pending_work(PERSONAL), PendingWork { unsent: 1, drafts: 1, changes: 0 });
    assert!(store.pending_work(WORK).is_empty());
}

#[test]
fn a_removed_account_takes_all_it_held_and_leaves_the_rest_as_it_was() {
    let mut store = store();
    store.save_draft(draft(&store, PERSONAL, "D-1"), None, fixture::stamp(at(60))).unwrap();
    let queued = store.queue(draft(&store, PERSONAL, "D-2"), Stamp { date: at(90), unique: 7 }, at(95)).unwrap();
    store.take_changes();
    let held: BTreeSet<MessageId> = store.messages.values().filter(|m| m.account == PERSONAL).map(|m| m.id).collect();
    let work_inbox = store.messages_in(Scope::Mailbox(WORK_INBOX)).into_owned();
    let work_unread = store.unread_count(Scope::Mailbox(WORK_INBOX));
    let work_conversation = store.conversation(work_inbox[0]);
    // A body comes while the account is being removed: it goes too.
    let read = *held.first().unwrap();
    store.set_body(read, Body::text("too late")).unwrap();
    let (revision, text_revision) = (store.revision(), store.text_revision());

    store.remove_account(PERSONAL).unwrap();

    assert_eq!(order(&store), [WORK]);
    assert_eq!(mailbox_order(&store), [WORK]);
    assert!(store.messages.values().all(|m| m.account == WORK));
    assert!(store.messages_in(Scope::Mailbox(PERSONAL_INBOX)).is_empty());
    assert_eq!(store.messages_in(Scope::AllInboxes).into_owned(), work_inbox);
    assert_eq!(store.unread_count(Scope::AllInboxes), work_unread);
    assert_eq!(store.conversation(work_inbox[0]), work_conversation);
    assert_eq!((store.outbox().count(), store.pending_work(PERSONAL)), (0, PendingWork::default()));
    assert!(store.revision() > revision && store.text_revision() > text_revision);

    let changes = store.take_changes();
    assert_eq!(changes.removed_accounts().collect::<Vec<_>>(), [PERSONAL]);
    assert_eq!(positions(&changes), [(WORK, 0)]);
    assert_eq!(changes.removed().collect::<BTreeSet<_>>(), held);
    assert_eq!(changes.messages().count(), 0);
    assert_eq!(changes.unqueued().collect::<Vec<_>>(), [queued]);
    assert_eq!(changes.bodies().count(), 0);
    assert_eq!(changes.secrets_to_forget().collect::<Vec<_>>(), [PERSONAL]);
    assert_eq!(store.secrets_to_forget().collect::<Vec<_>>(), [PERSONAL], "its password is still to forget");
    assert_eq!(store.remove_account(PERSONAL), Err(StoreError::UnknownAccount(PERSONAL)));
}

#[test]
fn a_secret_is_listed_to_forget_until_the_credential_store_keeps_none_or_its_account_comes() {
    let mut store = store();
    let signing_in = AccountId(77);

    store.list_secret_to_forget(signing_in);
    store.list_secret_to_forget(WORK);

    assert_eq!(store.secrets_to_forget().collect::<Vec<_>>(), [signing_in], "an account here keeps its own");
    let changes = store.take_changes();
    assert_eq!(changes.secrets_to_forget().collect::<Vec<_>>(), [signing_in]);
    assert_eq!(changes.accounts().count(), 0);

    let added = Account::new(signing_in, crate::Provider::Demo, "new@ore.example", "New");
    store.add_account(added, Vec::new()).unwrap();
    assert_eq!(store.secrets_to_forget().count(), 0, "a secret kept for an account added is its own");
    assert_eq!(store.take_changes().secrets_forgotten().collect::<Vec<_>>(), [signing_in]);

    store.remove_account(signing_in).unwrap();
    store.take_changes();
    store.secret_forgotten(signing_in);
    assert_eq!(store.secrets_to_forget().count(), 0);
    assert_eq!(store.take_changes().secrets_forgotten().collect::<Vec<_>>(), [signing_in]);
    store.secret_forgotten(signing_in);
    assert!(store.take_changes().is_empty(), "forgetting what isn't listed changes nothing");
}

#[test]
fn secrets_to_forget_are_restored_and_follow_merged_changes() {
    let mut store = store();
    store.remove_account(PERSONAL).unwrap();
    let mut changes = store.take_changes();

    let restored = MailStore::restore(crate::store::tests::saved(&changes)).unwrap();
    assert_eq!(restored.secrets_to_forget().collect::<Vec<_>>(), [PERSONAL]);

    store.secret_forgotten(PERSONAL);
    changes.merge(store.take_changes());
    assert_eq!(changes.secrets_to_forget().count(), 0, "the later record stands");
    assert_eq!(changes.secrets_forgotten().collect::<Vec<_>>(), [PERSONAL]);
}

#[test]
fn changes_that_missed_a_removal_catch_up_with_it() {
    let mut store = store();
    let message = store.messages_in(Scope::Mailbox(PERSONAL_INBOX))[0];
    store.edit_account(PERSONAL, AccountEdit::Nickname("Home".into())).unwrap();
    store.set_body(message, Body::text("hello")).unwrap();
    let mut changes = store.take_changes();

    store.remove_account(PERSONAL).unwrap();
    changes.merge(store.take_changes());

    assert_eq!(changes.removed_accounts().collect::<Vec<_>>(), [PERSONAL]);
    assert_eq!(changes.accounts().count(), 1);
    assert!(changes.removed().any(|id| id == message));
    assert_eq!(changes.body(message), None);
}

#[test]
fn a_fresh_account_id_is_random_over_63_bits_and_never_one_an_account_here_has() {
    let mut store = store();
    store.list_secret_to_forget(AccountId(5));
    let mut drawn = vec![u64::MAX, 0, 1, PERSONAL.0 << 1, 5 << 1, 0x1234_5678_9abc_def0].into_iter();
    let first = store.fresh_account_id(|| drawn.next().unwrap());
    assert_eq!(first, AccountId(u64::MAX >> 1), "kept to what a stored id holds");
    let next = store.fresh_account_id(|| drawn.next().unwrap());
    assert_eq!(next, AccountId(0x1234_5678_9abc_def0 >> 1), "neither none, an account's own nor a secret's to forget");
}

#[test]
fn the_senders_a_server_lists_replace_the_accounts_aliases_journaled_only_when_they_change() {
    let mut store = store();
    let listed = || vec![SenderAlias::new("nok@ore.example"), SenderAlias::new("team@ore.example")];

    store.list_senders(WORK, listed()).unwrap();

    assert_eq!(store.account(WORK).unwrap().aliases, [SenderAlias::new("team@ore.example")], "its own counts once");
    assert_eq!(store.take_changes().accounts().count(), 1);
    store.list_senders(WORK, listed()).unwrap();
    assert!(store.take_changes().is_empty(), "the same list again changes nothing");
    store.list_senders(WORK, Vec::new()).unwrap();
    assert!(store.account(WORK).unwrap().aliases.is_empty(), "an address the server no longer lists is gone");
    assert_eq!(store.list_senders(AccountId(99), listed()), Err(StoreError::UnknownAccount(AccountId(99))));
}
