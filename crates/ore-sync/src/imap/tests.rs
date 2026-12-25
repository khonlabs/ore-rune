use jiff::SignedDuration;
use ore_core::{
    Account, AccountId, Action, Address, Call, Change, ChangeSet, DraftSave, Flags, MailIntent, MailStore, MailboxRole,
    MessageId, Outcome, Provider, Refile, RemoteMailboxId, Scope, Security, Server, ServerError, Servers, SyncScope,
    SyncState, Timestamp, Work,
};
use ore_mime::builder::{self, Purpose};

use super::real::awkward;
use super::testing::{Held, PASSWORD, TestDial, TestServer, USERNAME, keeping, mailbox, named, note, scope};
use super::{Dial, ImapTransport};
use crate::demo::tests::{draft_save, note as sent_note};
use crate::smtp::testing::{TestSmtp, TestSubmission};
use crate::{Session, Transport};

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

#[test]
fn mail_is_listed_the_same_whatever_words_its_server_says_it_in() {
    let mail = awkward::mail();
    let listed = |server: TestServer| {
        let mut device = server.dial(keeping(Some(PASSWORD))).dial().unwrap();
        for (_, source) in &mail {
            device.append(b"INBOX", &["\\Seen"], None, source).unwrap();
        }
        let mut held = Held::default();
        held.sync_through(&mut server.session(), &scope("INBOX"));
        held.messages
    };
    let plain = listed(TestServer::new());
    for (whose, said) in
        [("freely", listed(TestServer::new().speaking_freely())), ("as iCloud", listed(TestServer::icloud()))]
    {
        for (uid, (what, _)) in (1..).zip(&mail) {
            let name = named("INBOX", 101, uid);
            assert_eq!(plain.get(&name), said.get(&name), "{what}, said {whose}");
        }
    }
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
            let changes = session.sync(&scope, &store.sync_state(ACCOUNT, &scope)).unwrap();
            let more = changes.more();
            store.apply_changes(ACCOUNT, changes).unwrap();
            if !more {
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
        let renamed = session.perform(call).renamed().unwrap();
        store.answer(call, Outcome::Done { renamed }, later);
    }
    assert_eq!((server.uids("INBOX"), server.uids("Archive")), (vec![1, 3], vec![1]));

    sync_all(&mut store, &mut session);
    assert_eq!(subjects_in(&store, "INBOX"), ["Note 1", "Note 3"]);
    assert_eq!(shown_in(&store, "Archive"), [("Note 2".to_owned(), second)], "the same message, once");
    assert!(store.claim(ACCOUNT, later + SignedDuration::from_mins(1)).is_empty(), "nothing left to ask");
}

#[test]
fn mail_deleted_elsewhere_before_it_was_archived_here_is_gone_from_the_archive_with_the_next_pass() {
    let server = TestServer::new();
    server.deliver("INBOX", &note(1), &[]);
    let (mut store, mut session) = (store(), server.session());
    // Read until nothing is left to read of any mailbox: each is passed over from then on.
    (0..3).for_each(|_| sync_all(&mut store, &mut session));

    let now = Timestamp::from_second(1_800_000_000).unwrap();
    let (_, first) = shown_in(&store, "INBOX").remove(0);
    store.apply(&MailIntent::one(Action::Archive, first), now).unwrap();
    server.expunge("INBOX", 1);
    let later = now + SignedDuration::from_mins(1);
    for call in &store.claim(ACCOUNT, later) {
        let renamed = session.perform(call).renamed().unwrap();
        assert!(renamed.is_empty(), "the server moved nothing");
        store.answer(call, Outcome::Done { renamed }, later);
    }
    assert_eq!(subjects_in(&store, "Archive"), ["Note 1"], "taken for moved until the Archive is read");

    sync_all(&mut store, &mut session);
    assert!(subjects_in(&store, "Archive").is_empty(), "the Archive never had it");
}

/// A transport for an account whose IMAP server is `server`, sending through `smtp`.
fn transport(server: &TestServer, smtp: &TestSmtp) -> ImapTransport<TestSubmission, TestDial> {
    ImapTransport::new(smtp.submission(keeping(Some(PASSWORD))), server.dial(keeping(Some(PASSWORD))))
}

#[test]
fn a_message_goes_through_smtp_and_its_copy_is_filed_in_sent_once_bcc_and_all() {
    let (server, smtp) = (TestServer::new(), TestSmtp::new(PASSWORD));
    let mut transport = transport(&server, &smtp);
    let message = sent_note(Address::email("anan@example.org"));
    transport.send(&message).unwrap();
    assert_eq!(smtp.taken().len(), 1);
    assert!(server.uids("Sent").is_empty(), "an SMTP server keeps no copy");

    transport.file_sent(&message, &mailbox("Sent")).unwrap();
    assert_eq!(server.uids("Sent"), [1]);
    assert_eq!(server.flags("Sent", 1), ["\\Seen"]);
    let copy = server.source("Sent", 1).unwrap();
    assert!(copy.contains("Bcc: anan@example.org"), "the sender's copy names Bcc:\n{copy}");
    assert!(copy.contains("Noon at the usual place?\r\n") && copy.ends_with("--\r\n"), "the message whole");

    transport.file_sent(&message, &mailbox("Sent")).unwrap();
    assert_eq!(server.uids("Sent"), [1], "a try made again files nothing more");
    assert_eq!(server.connections(), 1, "one IMAP connection for both");
}

#[test]
fn a_copy_larger_than_the_server_takes_is_refused_before_any_of_it_goes() {
    let (server, smtp) = (TestServer::new().offering("APPENDLIMIT=100"), TestSmtp::new(PASSWORD));
    let filed = transport(&server, &smtp).file_sent(&sent_note(Address::email("anan@example.org")), &mailbox("Sent"));
    assert!(matches!(&filed, Err(ServerError::Refused(why)) if why.contains("the server takes")), "{filed:?}");
    assert!(server.uids("Sent").is_empty());
    assert!(server.take_commands().iter().all(|command| !command.contains("APPEND")), "nothing was sent for nothing");
}

#[test]
fn a_copy_a_server_filed_itself_is_left_as_it_is_and_one_only_like_it_is_another() {
    let (server, smtp) = (TestServer::new(), TestSmtp::new(PASSWORD));
    let message = sent_note(Address::email("anan@example.org"));
    let kept = String::from_utf8(message.bytes()).unwrap();
    let longer_id = kept.replace(&message.message_id, &format!("{}.2", message.message_id));
    server.deliver("Sent", &longer_id, &[]);
    transport(&server, &smtp).file_sent(&message, &mailbox("Sent")).unwrap();
    assert_eq!(server.uids("Sent"), [1, 2], "a Message-ID that holds this one names another message");

    let server = TestServer::new();
    server.deliver("Sent", &kept, &["\\Seen"]);
    transport(&server, &smtp).file_sent(&message, &mailbox("Sent")).unwrap();
    assert_eq!(server.uids("Sent"), [1], "filed already");
}

#[test]
fn the_copy_a_server_files_itself_while_ores_is_on_its_way_is_the_one_kept() {
    let (server, smtp) = (TestServer::new(), TestSmtp::new(PASSWORD));
    let message = sent_note(Address::email("anan@example.org"));
    let kept = String::from_utf8(message.bytes()).unwrap();
    server.deliver("Sent", &kept.replace(&message.message_id, "another@example.org"), &["\\Deleted"]);
    server.filing_its_own(kept.clone());
    transport(&server, &smtp).file_sent(&message, &mailbox("Sent")).unwrap();
    assert_eq!(server.uids("Sent"), [1, 3], "Ore's went by its name, and nothing with it");
    assert_eq!(server.source("Sent", 3), Some(kept));

    // One that doesn't name what it was given to file isn't asked to delete anything.
    let server = TestServer::new().without("UIDPLUS");
    server.filing_its_own(String::from_utf8(message.bytes()).unwrap());
    transport(&server, &smtp).file_sent(&message, &mailbox("Sent")).unwrap();
    assert_eq!(server.uids("Sent"), [1, 2]);
}

#[test]
fn a_copy_is_filed_on_a_new_connection_when_the_server_dropped_the_one_kept() {
    let (server, smtp) = (TestServer::new(), TestSmtp::new(PASSWORD));
    let mut transport = transport(&server, &smtp);
    let message = sent_note(Address::email("anan@example.org"));
    transport.file_sent(&message, &mailbox("Sent")).unwrap();
    server.hang_up();
    transport.file_sent(&message, &mailbox("Sent")).unwrap();
    assert_eq!((server.uids("Sent"), server.connections()), (vec![1], 2), "asked again, filed once");

    let refused = transport.file_sent(&message, &mailbox("Sent Items"));
    assert!(matches!(refused, Err(ServerError::Refused(_))), "no such mailbox: {refused:?}");
}

/// The id of the mailbox `session` offers for `role`.
fn offered(session: &mut impl Session, role: MailboxRole) -> RemoteMailboxId {
    session.mailboxes().unwrap().into_iter().find(|mailbox| mailbox.role == role).expect("one of each").id
}

#[test]
fn a_new_account_has_its_mailboxes_made_as_mail_is_first_filed_there() {
    for prefix in ["", "INBOX/"] {
        let (server, smtp) = (TestServer::bare(prefix), TestSmtp::new(PASSWORD));
        server.deliver("INBOX", &note(1), &[]);
        let mut session = server.session();
        let roles =
            [MailboxRole::Sent, MailboxRole::Drafts, MailboxRole::Archive, MailboxRole::Junk, MailboxRole::Trash];
        let [sent, drafts, archive, junk, trash] = roles.map(|role| offered(&mut session, role));
        assert_eq!(archive.as_str(), format!("{prefix}Archive"));

        let mut held = Held::default();
        let read = held.sync(&mut session, &SyncScope::Mailbox(archive.clone()));
        let nothing = ChangeSet { is_through: true, ..ChangeSet::new(SyncScope::Mailbox(archive.clone())) };
        assert_eq!(read, nothing, "nothing is there to read yet");
        assert!(!server.take_commands().iter().any(|command| command.starts_with("CREATE")), "nor made for it");

        let refile = Some(Refile::To(vec![archive.clone()]));
        let work = Work::Change(Change { set: Flags::empty(), clear: Flags::empty(), refile });
        let call = Call { account: AccountId(1), work, references: vec![named("INBOX", 101, 1)], from: None, tries: 2 };
        assert_eq!(session.perform(&call).renamed().unwrap().len(), 1);
        assert_eq!((server.uids("INBOX"), server.uids(archive.as_str())), (vec![], vec![1]));

        let save = DraftSave { mailbox: drafts.clone(), ..draft_save() };
        session.save_draft(&save, &builder::build(&save.copy, Purpose::Draft, save.stamp)).unwrap();
        assert_eq!(server.uids(drafts.as_str()), [1]);
        let mut transport = transport(&server, &smtp);
        for _ in 0..2 {
            transport.file_sent(&sent_note(Address::email("anan@example.org")), &sent).unwrap();
        }
        assert_eq!(server.uids(sent.as_str()), [1], "made, and filed there once");
        let made = server.take_commands().iter().filter(|command| command.starts_with("CREATE")).count();
        assert_eq!(made, 3, "{} and {} are yet to be needed", junk.as_str(), trash.as_str());
        assert_eq!(offered(&mut session, MailboxRole::Archive), archive, "the same mailbox once it is there");
    }
}

#[test]
fn an_account_that_misses_no_mailbox_is_listed_with_one_command() {
    let server = TestServer::new().offering("NAMESPACE");
    let mut session = server.session();
    session.mailboxes().unwrap();
    server.take_commands();
    session.mailboxes().unwrap();
    assert_eq!(server.take_commands().len(), 1);
}

#[test]
fn a_folder_of_the_persons_own_deleted_elsewhere_isnt_made_again() {
    let server = TestServer::bare("");
    server.deliver("INBOX", &note(1), &[]);
    let refile = Some(Refile::To(vec![mailbox("Receipts")]));
    let work = Work::Change(Change { set: Flags::empty(), clear: Flags::empty(), refile });
    let call = Call { account: AccountId(1), work, references: vec![named("INBOX", 101, 1)], from: None, tries: 1 };
    assert!(matches!(server.session().perform(&call).renamed(), Err(ServerError::Refused(_))));
    assert_eq!(server.uids("INBOX"), [1]);
    assert!(!server.take_commands().iter().any(|command| command.starts_with("CREATE")));
}
