use jiff::SignedDuration;
use ore_core::{
    Account, AccountId, Action, MailIntent, MailStore, MailboxRole, MessageId, Outcome, Provider, Scope, Security,
    Server, ServerError, Servers, SyncScope, SyncState, Timestamp,
};

use super::testing::{TestServer, USERNAME, mailbox, note, scope};
use crate::Session;

#[test]
fn the_server_lists_its_mailboxes_each_for_what_it_is_for_and_reads_them_in_turn() {
    let server = TestServer::new();
    server.add_mailbox("Projects", &[]);
    let mut session = server.session();
    let mailboxes = session.mailboxes().unwrap();
    let roles: Vec<(&str, MailboxRole)> = mailboxes.iter().map(|mailbox| (mailbox.id.as_str(), mailbox.role)).collect();
    let expected = vec![
        ("INBOX", MailboxRole::Inbox),
        ("Sent", MailboxRole::Sent),
        ("Drafts", MailboxRole::Drafts),
        ("Archive", MailboxRole::Archive),
        ("Junk", MailboxRole::Junk),
        ("Trash", MailboxRole::Trash),
        ("Projects", MailboxRole::Custom),
    ];
    assert_eq!(roles, expected);
    let order = ["INBOX", "Sent", "Drafts", "Archive", "Projects", "Junk", "Trash"];
    assert_eq!(session.scopes(&mailboxes), order.map(scope));
}

#[test]
fn a_server_is_read_a_mailbox_at_a_time() {
    let synced = TestServer::new().session().sync(&SyncScope::Account, &SyncState::default());
    assert!(matches!(synced, Err(ServerError::Refused(_))), "{synced:?}");
}

const ACCOUNT: AccountId = AccountId(1);

/// A store holding the account the test server keeps the mail of, with nothing read yet.
fn store() -> MailStore {
    let servers = Servers {
        imap: Server::new("imap.example.com", 993, Security::Tls, USERNAME),
        smtp: Server::new("smtp.example.com", 587, Security::StartTls, USERNAME),
    };
    let mut store = MailStore::new();
    store.add_account(Account::new(ACCOUNT, Provider::Imap(servers), USERNAME, "Me"), Vec::new()).unwrap();
    store
}

/// Lists the mailboxes and syncs each of them until its pass ends, the store taking each change
/// set, as an account's worker does.
fn sync_all(store: &mut MailStore, session: &mut impl Session) {
    let mailboxes = session.mailboxes().unwrap();
    store.replace_mailboxes(ACCOUNT, mailboxes.clone()).unwrap();
    for scope in session.scopes(&mailboxes) {
        loop {
            let synced = session.sync(&scope, &store.sync_state(ACCOUNT, &scope)).unwrap();
            store.apply_changes(ACCOUNT, synced.changes).unwrap();
            if !synced.more {
                break;
            }
        }
    }
}

/// The messages the store shows in the mailbox the server calls `remote`, by subject.
fn shown_in(store: &MailStore, remote: &str) -> Vec<(String, MessageId)> {
    let id = store.mailbox_named(ACCOUNT, &mailbox(remote)).unwrap().id;
    let mut shown: Vec<(String, MessageId)> = store
        .messages_in(Scope::Mailbox(id))
        .iter()
        .map(|&message| (store.message(message).unwrap().subject.clone(), message))
        .collect();
    shown.sort();
    shown
}

fn subjects_in(store: &MailStore, remote: &str) -> Vec<String> {
    shown_in(store, remote).into_iter().map(|(subject, _)| subject).collect()
}

#[test]
fn mail_archived_here_is_archived_on_the_server_and_kept_here_once() {
    let server = TestServer::new();
    for n in 1..=3 {
        server.deliver("INBOX", &note(n), &[]);
    }
    let mut store = store();
    let mut session = server.session();
    sync_all(&mut store, &mut session);
    assert_eq!(subjects_in(&store, "INBOX"), ["Note 1", "Note 2", "Note 3"]);

    let now = Timestamp::from_second(1_800_000_000).unwrap();
    let (_, second) = shown_in(&store, "INBOX").swap_remove(1);
    store.apply(&MailIntent::one(Action::Archive, second), now).unwrap();
    assert_eq!(subjects_in(&store, "Archive"), ["Note 2"], "shown archived at once");

    let later = now + SignedDuration::from_mins(1);
    let calls = store.claim(ACCOUNT, later);
    assert_eq!(calls.len(), 1);
    for call in &calls {
        let renamed = session.perform(call).unwrap();
        store.answer(call, Outcome::Done { renamed }, later);
    }
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![1, 3], vec![1]));

    sync_all(&mut store, &mut session);
    assert_eq!(subjects_in(&store, "INBOX"), ["Note 1", "Note 3"]);
    assert_eq!(shown_in(&store, "Archive"), [("Note 2".to_owned(), second)], "the same message, once");
    assert!(store.claim(ACCOUNT, later + SignedDuration::from_mins(1)).is_empty(), "nothing left to ask");
}
