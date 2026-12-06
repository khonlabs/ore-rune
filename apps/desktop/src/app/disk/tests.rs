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
        Done::Unopened(unopened) => panic!("{}", unopened.why),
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
    store
        .add_account(
            Account::new(HOME, Provider::Imap(ore_core::fixture::servers()), "me@home.example", "Me"),
            vec![inbox],
        )
        .unwrap();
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
    let Done::Unopened(unopened) = next(&disk) else { panic!("it can't be opened") };
    assert_eq!(unopened.path, path);
    assert!(unopened.why.contains(&path.display().to_string()), "{}", unopened.why);
    assert_eq!(std::fs::read(&path).unwrap(), b"Not a database: someone's notes.");
}

#[test]
fn starting_over_sets_the_file_aside_and_opens_a_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    std::fs::write(&path, b"Not a database: someone's notes.").unwrap();
    let mut disk = start(Source::File(path.clone()));
    assert!(matches!(next(&disk), Done::Unopened(_)));

    disk.start_over(path.clone(), "2026-12-05 19.30.07".to_owned());
    let Done::Loaded(store) = next(&disk) else { panic!("a new file opens") };
    assert!(store.accounts().is_empty());
    let backup = folder.path().join("Backups").join("Mail 2026-12-05 19.30.07").join("Mail.sqlite");
    assert_eq!(std::fs::read(backup).unwrap(), b"Not a database: someone's notes.");

    // The new file keeps what is saved to it.
    let mut demo = fixture::demo();
    disk.save(demo.take_changes());
    disk.close(Changes::default());
    let (_, loaded) = reopen(&path);
    assert_eq!(loaded.accounts(), demo.accounts());
}

#[test]
fn a_file_that_cant_be_set_aside_stays_as_it_was_and_says_why() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    std::fs::write(&path, b"Not a database: someone's notes.").unwrap();
    // A file where the folder of backups would go.
    std::fs::write(folder.path().join("Backups"), b"In the way.").unwrap();
    let mut disk = start(Source::File(path.clone()));
    assert!(matches!(next(&disk), Done::Unopened(_)));

    disk.start_over(path.clone(), "2026-12-05 19.30.07".to_owned());
    let Done::Unopened(unopened) = next(&disk) else { panic!("it can't be set aside") };
    assert_eq!(unopened.path, path);
    assert!(unopened.why.starts_with("Ore couldn’t set your mail file aside"), "{}", unopened.why);
    assert!(unopened.why.ends_with("Nothing was moved."), "{}", unopened.why);
    assert_eq!(std::fs::read(&path).unwrap(), b"Not a database: someone's notes.");
}

/// What the disk recalls of `domain`'s logo.
fn recall(disk: &mut Disk, domain: &str) -> Option<Kept> {
    disk.recall_logo(domain.to_owned());
    match next(disk) {
        Done::Logo(recalled, kept) if recalled == domain => kept,
        _ => panic!("the logo of {domain} comes next"),
    }
}

#[test]
fn a_logo_kept_is_recalled_by_the_next_run_until_forgotten() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = reopen(&path);
    let checked = "2026-12-01T09:00:00Z".parse().unwrap();
    let logo = Kept { logo: Some(Arc::from(&b"<svg/>"[..])), checked };
    let lacking = Kept { logo: None, checked };
    assert_eq!(recall(&mut disk, "studio.example"), None, "nothing kept yet");

    disk.keep_logo("studio.example".to_owned(), logo.clone());
    disk.keep_logo("shop.example".to_owned(), lacking.clone());
    disk.close(Changes::default());

    let (mut disk, _) = reopen(&path);
    assert_eq!(recall(&mut disk, "studio.example"), Some(logo));
    assert_eq!(recall(&mut disk, "shop.example"), Some(lacking), "a domain without one is kept too");

    disk.clear_logos();
    assert_eq!(recall(&mut disk, "studio.example"), None);
    assert_eq!(recall(&mut disk, "shop.example"), None);
}
