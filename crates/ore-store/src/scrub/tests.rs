use std::path::Path;
use std::sync::Arc;

use ore_core::search::BodyIndex;
use ore_core::{
    AccountId, Address, Attachment, Body, MailStore, Mailbox, MailboxId, MailboxRole, NewMessage, SearchQuery,
};

use crate::Database;
use crate::tests::account;

const LEAVING: AccountId = AccountId(1);
const STAYING: AccountId = AccountId(2);

/// What only the account removed held: its correspondent's address, a word of its body, its Thai,
/// and a file long enough to take pages of its own.
const ADDRESS: &str = "ploy@leaving.example";
const WORD: &str = "zebraquokka";
const THAI: &str = "ทุเรียนหมอนทอง";
const FILE: &[u8] = b"PLAN-OF-THE-ACCOUNT-REMOVED;";

/// A store with an account to remove, holding all of the above, and one that stays.
fn store() -> MailStore {
    let mut store = MailStore::new();
    for (id, mailbox) in [(LEAVING, MailboxId(1)), (STAYING, MailboxId(2))] {
        store.add_account(account(id), vec![Mailbox::new(mailbox, id, MailboxRole::Inbox, "INBOX")]).unwrap();
    }
    let leaving = store
        .ingest(NewMessage {
            account: LEAVING,
            mailboxes: vec![MailboxId(1)],
            from: Address::new("Ploy", ADDRESS).into(),
            subject: "Plans".to_owned(),
            attachments: vec![Attachment {
                part: "2".to_owned(),
                name: "plan.txt".to_owned(),
                ..Attachment::default()
            }]
            .into(),
            ..NewMessage::default()
        })
        .unwrap();
    store.set_body(leaving, Body::text(format!("The {WORD} plan, {THAI}."))).unwrap();
    store.set_file(leaving, "2", Arc::from(FILE.repeat(1_000))).unwrap();
    let staying =
        store.ingest(NewMessage { account: STAYING, mailboxes: vec![MailboxId(2)], ..NewMessage::default() }).unwrap();
    store.set_body(staying, Body::text("Lunch at noon, as ever.")).unwrap();
    store
}

/// The message of the account that stays.
fn staying(store: &MailStore) -> ore_core::MessageId {
    store.messages_in(ore_core::Scope::AllInboxes)[0]
}

/// Whether the database's files at `path`, its log included, hold `bytes` anywhere.
fn holds(path: &Path, bytes: &[u8]) -> bool {
    let log = path.with_extension("sqlite-wal");
    [path, log.as_path()]
        .iter()
        .filter_map(|file| std::fs::read(file).ok())
        .any(|read| read.windows(bytes.len()).any(|window| window == bytes))
}

#[test]
fn nothing_of_a_removed_accounts_mail_can_be_read_back_from_the_files_once_scrubbed() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let mut db = Database::open(&path).unwrap();
    db.save(&store.take_changes()).unwrap();
    let traces = [ADDRESS.as_bytes(), WORD.as_bytes(), THAI.as_bytes(), "ทุเ".as_bytes(), FILE];
    assert!(traces.iter().all(|trace| holds(&path, trace)), "each is there to look for");

    assert!(!db.scrub_due().unwrap(), "nothing was removed yet");

    store.remove_account(LEAVING).unwrap();
    db.save(&store.take_changes()).unwrap();
    assert!(holds(&path, WORD.as_bytes()), "the log keeps the pages as they were");
    assert!(db.scrub_due().unwrap());
    db.scrub().unwrap();
    assert!(!db.scrub_due().unwrap());

    for trace in traces {
        assert!(!holds(&path, trace), "{} is gone", String::from_utf8_lossy(trace));
    }
    assert!(holds(&path, b"Lunch at noon"), "what stays, stays");
    let needles = SearchQuery::parse("lunch").body_needles();
    assert!(db.search_bodies(&needles).unwrap().has(staying(&store), &needles[0]), "and search still finds it");
}

#[test]
fn a_scrub_cut_off_by_a_quit_is_owed_when_the_file_next_opens() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let mut db = Database::open(&path).unwrap();
    db.save(&store.take_changes()).unwrap();
    store.remove_account(LEAVING).unwrap();
    db.save(&store.take_changes()).unwrap();
    drop(db);

    let mut db = Database::open(&path).unwrap();
    assert!(db.scrub_due().unwrap());
    db.scrub().unwrap();
    assert!(!holds(&path, WORD.as_bytes()));
    drop(db);
    assert!(!Database::open(&path).unwrap().scrub_due().unwrap(), "and once done, it isn't owed again");
}

#[test]
fn a_scrub_another_program_holds_back_fails_and_stays_owed() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let mut db = Database::open(&path).unwrap();
    db.save(&store.take_changes()).unwrap();
    store.remove_account(LEAVING).unwrap();
    db.save(&store.take_changes()).unwrap();

    // A backup, say, in the middle of reading the file.
    let reader = rusqlite::Connection::open(&path).unwrap();
    reader.execute_batch("BEGIN; SELECT count(*) FROM message;").unwrap();
    let err = db.scrub().unwrap_err();
    assert!(err.to_string().contains("another program is reading the mail database"), "{err}");
    assert!(db.scrub_due().unwrap());

    reader.execute_batch("COMMIT;").unwrap();
    db.scrub().unwrap();
    assert!(!holds(&path, WORD.as_bytes()));
    assert!(!db.scrub_due().unwrap());
}
