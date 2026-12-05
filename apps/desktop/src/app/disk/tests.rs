use std::path::Path;
use std::time::Duration;

use ore_core::{
    Account, AccountId, Address, Body, Mailbox, MailboxId, MailboxRole, NewMessage, Provider, Scope, fixture,
};

use super::*;

const HOME: AccountId = AccountId(1);
const INBOX: MailboxId = MailboxId(1);

fn start(source: Source) -> Disk {
    Disk::start(source, Wake::default())
}

/// The next thing the disk finishes.
fn next(disk: &Disk) -> Done {
    disk.finished.recv_timeout(Duration::from_secs(10)).expect("the disk answers")
}

/// The store the file at `path` holds, opened afresh.
fn reopen(path: &Path) -> (Disk, MailStore) {
    let disk = start(Source::File(path.to_owned()));
    match next(&disk) {
        Done::Loaded(store) => (disk, *store),
        Done::Failed(why) => panic!("{why}"),
        _ => panic!("the file's mail comes first"),
    }
}

fn body(disk: &mut Disk, message: MessageId) -> Option<Body> {
    disk.body(message);
    match next(disk) {
        Done::Body(id, body) if id == message => body.unwrap(),
        _ => panic!("the body of {message:?} comes next"),
    }
}

fn arrival(subject: &str) -> NewMessage {
    NewMessage {
        account: HOME,
        mailboxes: vec![INBOX],
        from: Address::new("Ploy", "ploy@example.com"),
        subject: subject.to_owned(),
        ..NewMessage::default()
    }
}

#[test]
fn a_body_is_read_back_after_the_save_that_wrote_it() {
    let mut store = fixture::demo();
    let mut disk = start(Source::Memory);
    disk.save(store.take_changes());

    let newest = store.messages_in(Scope::AllInboxes)[0];
    store.set_body(newest, Body::text("Changed my mind: noon.")).unwrap();
    disk.save(store.take_changes());
    assert_eq!(body(&mut disk, newest), Some(Body::text("Changed my mind: noon.")));
    assert_eq!(body(&mut disk, MessageId(404)), None, "never saved");
}

#[test]
fn a_new_file_opens_empty_and_keeps_what_is_saved_to_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Ore").join("Mail.sqlite");
    let (mut disk, empty) = reopen(&path);
    assert!(empty.accounts().is_empty());

    let mut store = fixture::demo();
    disk.save(store.take_changes());
    disk.close(Changes::default());

    let (mut disk, loaded) = reopen(&path);
    assert_eq!(loaded.accounts(), store.accounts());
    assert_eq!(loaded.messages_in(Scope::AllMail), store.messages_in(Scope::AllMail));
    let newest = store.messages_in(Scope::AllInboxes)[0];
    assert!(body(&mut disk, newest).is_some());
}

#[test]
fn a_failed_save_is_kept_and_written_with_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = reopen(&path);

    let mut store = MailStore::new();
    let inbox = Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX");
    store.add_account(Account::new(HOME, Provider::Imap, "me@home.example", "Me"), vec![inbox]).unwrap();
    let account = store.take_changes();
    let message = store.ingest(arrival("Lunch")).unwrap();
    store.set_body(message, Body::text("Noon?")).unwrap();

    // The message before its account: the file has nowhere to put it.
    disk.save(store.take_changes());
    assert!(matches!(next(&disk), Done::SaveFailed(_)));
    assert_eq!(body(&mut disk, message), Some(Body::text("Noon?")), "read from the save still to be written");

    disk.save(account);
    disk.close(Changes::default());
    let (mut disk, loaded) = reopen(&path);
    assert_eq!(loaded.message(message), store.message(message));
    assert_eq!(body(&mut disk, message), Some(Body::text("Noon?")));
}

#[test]
fn closing_writes_the_last_changes_before_it_returns() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = reopen(&path);
    let mut store = fixture::demo();

    disk.close(store.take_changes());
    disk.close(Changes::default());
    disk.save(Changes::default());

    let (_, loaded) = reopen(&path);
    assert_eq!(loaded.accounts(), store.accounts(), "written before closing returned");
}

#[test]
fn a_file_that_isnt_mail_is_refused_and_left_as_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    std::fs::write(&path, b"Not a database: someone's notes.").unwrap();

    let disk = start(Source::File(path.clone()));
    let Done::Failed(why) = next(&disk) else { panic!("it can't be opened") };
    assert!(why.contains(&path.display().to_string()), "{why}");
    assert_eq!(std::fs::read(&path).unwrap(), b"Not a database: someone's notes.");
}
