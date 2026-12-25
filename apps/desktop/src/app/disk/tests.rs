use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use ore_ai::{Answer, KeptChat};
use ore_calendar::store::{CalendarList, CalendarStore, EventPage};
use ore_calendar::{Calendar, CalendarId, Event, EventId, EventTime, Palette, Swatch};
use ore_core::{
    Account, AccountId, Address, Body, MailStore, Mailbox, MailboxId, MailboxRole, NewMessage, Provider, Scope, fixture,
};
use ore_store::Database;

use super::*;
use crate::testing::kept_at;

const HOME: AccountId = AccountId(1);
const INBOX: MailboxId = MailboxId(1);

/// What a disk [held up](Disk::hold_up) was sent meanwhile, and its thread.
pub(in crate::app) struct HeldUp {
    queued: Receiver<Job>,
    thread: Arc<Sender<Job>>,
}

impl Disk {
    /// Holds up what the disk is sent from here on, as a long job before it would, until it is
    /// [let go](Self::let_go).
    pub(in crate::app) fn hold_up(&mut self) -> HeldUp {
        let (jobs, queued) = mpsc::channel();
        HeldUp { queued, thread: self.jobs.replace(Arc::new(jobs)).expect("an open disk") }
    }

    /// Does what the disk was sent while `held` up, and what comes after.
    pub(in crate::app) fn let_go(&mut self, held: HeldUp) {
        for job in held.queued.try_iter() {
            assert!(held.thread.send(job).is_ok(), "the thread is there");
        }
        self.jobs = Some(held.thread);
    }

    /// Has the thread run into a problem of Ore's, which it doesn't outlive.
    pub(in crate::app) fn trip(&mut self) {
        self.send(Job::Trip);
    }
}

fn start(source: Source) -> Disk {
    Disk::start(source, Wake::default())
}

/// The next thing the disk finishes.
fn next(disk: &Disk) -> Done {
    disk.finished.recv_timeout(Duration::from_secs(10)).expect("the disk answers")
}

/// What the file at `path` holds, opened afresh.
fn open(path: &Path) -> (Disk, Loaded) {
    let disk = start(Source::File(path.to_owned()));
    match next(&disk) {
        Done::Loaded(loaded) => (disk, *loaded),
        Done::Unopened(unopened) => panic!("{}", unopened.why),
        _ => panic!("the file's mail comes first"),
    }
}

/// The mail the file at `path` holds, opened afresh.
fn reopen(path: &Path) -> (Disk, MailStore) {
    let (disk, loaded) = open(path);
    (disk, loaded.mail)
}

/// Writes what changed in the mail, the calendars unchanged.
fn save(disk: &mut Disk, mail: Changes) {
    disk.save(mail, CalendarChanges::default());
}

/// Closes the file, with nothing left to write.
fn close(disk: &mut Disk) {
    disk.close(Changes::default(), CalendarChanges::default());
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
        from: Address::new("Ploy", "ploy@example.com").into(),
        subject: subject.to_owned(),
        ..NewMessage::default()
    }
}

#[test]
fn a_body_is_read_back_after_the_save_that_wrote_it() {
    let mut store = fixture::demo();
    let mut disk = start(Source::Memory);
    save(&mut disk, store.take_changes());

    let newest = store.messages_in(Scope::AllInboxes)[0];
    store.set_body(newest, Body::text("Changed my mind: noon.")).unwrap();
    save(&mut disk, store.take_changes());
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
    save(&mut disk, store.take_changes());
    close(&mut disk);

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
    save(&mut disk, store.take_changes());
    assert!(matches!(next(&disk), Done::SaveFailed(_)));
    assert_eq!(body(&mut disk, message), Some(Body::text("Noon?")), "read from the save still to be written");

    save(&mut disk, account);
    close(&mut disk);
    let (mut disk, loaded) = reopen(&path);
    assert_eq!(loaded.message(message), store.message(message));
    assert_eq!(body(&mut disk, message), Some(Body::text("Noon?")));
}

/// A demo whose first save the file at `path` refuses, as a full disk would, until it is
/// [freed](free): kept by a disk that tries again after `again`.
fn refused_a_save(path: &Path, again: Duration) -> (Disk, MailStore) {
    let mut disk = Disk::trying_again_after(again, Source::File(path.to_owned()), Wake::default());
    assert!(matches!(next(&disk), Done::Loaded(_)));
    fill(path);
    let mut store = fixture::demo();
    save(&mut disk, store.take_changes());
    assert!(matches!(next(&disk), Done::SaveFailed(_)));
    (disk, store)
}

/// The file at `path` refuses the mail saved to it, as a full disk does.
fn fill(path: &Path) {
    let full = "CREATE TRIGGER full BEFORE INSERT ON message BEGIN SELECT RAISE(ABORT, 'disk full'); END";
    rusqlite::Connection::open(path).unwrap().execute_batch(full).unwrap();
}

/// The file at `path` takes what is saved to it again.
fn free(path: &Path) {
    rusqlite::Connection::open(path).unwrap().execute_batch("DROP TRIGGER full").unwrap();
}

#[test]
fn closing_writes_what_a_failed_save_left_though_nothing_changed_since() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, store) = refused_a_save(&path, Duration::from_secs(3600));
    free(&path);
    close(&mut disk);

    let (_, loaded) = reopen(&path);
    assert_eq!(loaded.messages_in(Scope::AllMail), store.messages_in(Scope::AllMail));
}

#[test]
fn a_failed_save_is_tried_again_by_the_clock_until_it_is_written() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (disk, store) = refused_a_save(&path, Duration::from_millis(20));
    // Tries that fail like the first are told no more.
    assert!(disk.finished.recv_timeout(Duration::from_millis(100)).is_err());
    free(&path);

    let deadline = rune::time::now() + Duration::from_secs(10);
    while kept_at(&path).accounts().is_empty() {
        assert!(rune::time::now() < deadline, "it is written with nothing else to save");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(kept_at(&path).messages_in(Scope::AllMail), store.messages_in(Scope::AllMail));
}

#[test]
fn closing_writes_the_last_changes_before_it_returns() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = reopen(&path);
    let mut store = fixture::demo();

    disk.close(store.take_changes(), CalendarChanges::default());
    close(&mut disk);
    save(&mut disk, Changes::default());

    let (_, loaded) = reopen(&path);
    assert_eq!(loaded.accounts(), store.accounts(), "written before closing returned");
}

#[test]
fn an_ore_opened_as_another_closes_waits_for_it_and_finds_what_it_saved_last() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut closing, _) = reopen(&path);
    let opening = start(Source::File(path.clone()));
    assert!(opening.finished.recv_timeout(Duration::from_millis(200)).is_err(), "not while the other has it open");

    let mut store = fixture::demo();
    closing.close(store.take_changes(), CalendarChanges::default());
    let Done::Loaded(loaded) = next(&opening) else { panic!("it opens once the other closed it") };
    assert_eq!(loaded.mail.accounts(), store.accounts());
}

/// Whether the files of the database at `path`, its log included, hold `bytes` anywhere.
fn holds(path: &Path, bytes: &[u8]) -> bool {
    let log = path.with_extension("sqlite-wal");
    let files = [path, log.as_path()].into_iter().filter_map(|file| std::fs::read(file).ok());
    files.into_iter().any(|read| read.windows(bytes.len()).any(|window| window == bytes))
}

#[test]
fn a_save_that_removes_an_account_leaves_nothing_of_its_mail_in_the_files() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = reopen(&path);
    let mut store = MailStore::new();
    let inbox = Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX");
    store.add_account(Account::new(HOME, Provider::Demo, "me@home.example", "Me"), vec![inbox]).unwrap();
    let message = store.ingest(arrival("Plans")).unwrap();
    store.set_body(message, Body::text("The zebraquokka plan.")).unwrap();
    save(&mut disk, store.take_changes());
    // The disk does its jobs in order: once the body comes back, the save before it is written.
    assert!(body(&mut disk, message).is_some());
    assert!(holds(&path, b"zebraquokka"));

    store.remove_account(HOME).unwrap();
    save(&mut disk, store.take_changes());
    assert_eq!(body(&mut disk, message), None);
    assert!(!holds(&path, b"zebraquokka"), "not even in the log, with the file still open");
    close(&mut disk);
}

#[test]
fn a_scrub_a_quit_cut_off_is_done_when_the_file_next_opens() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = MailStore::new();
    let inbox = Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX");
    store.add_account(Account::new(HOME, Provider::Demo, "me@home.example", "Me"), vec![inbox]).unwrap();
    let message = store.ingest(arrival("Plans")).unwrap();
    store.set_body(message, Body::text("The zebraquokka plan.")).unwrap();
    // The removal is saved, and Ore quits before the scrub after it.
    let mut database = Database::open(&path).unwrap();
    database.save(&store.take_changes()).unwrap();
    store.remove_account(HOME).unwrap();
    database.save(&store.take_changes()).unwrap();
    drop(database);
    assert!(holds(&path, b"zebraquokka"), "search's index keeps its words");

    let (mut disk, _) = reopen(&path);
    // Done after the mail came to the window, and before any job asked for after.
    assert_eq!(body(&mut disk, message), None);
    assert!(!holds(&path, b"zebraquokka"));
    close(&mut disk);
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
    let Done::Loaded(loaded) = next(&disk) else { panic!("a new file opens") };
    assert!(loaded.mail.accounts().is_empty());
    let backup = folder.path().join("Backups").join("Mail 2026-12-05 19.30.07").join("Mail.sqlite");
    assert_eq!(std::fs::read(backup).unwrap(), b"Not a database: someone's notes.");

    // The new file keeps what is saved to it.
    let mut demo = fixture::demo();
    save(&mut disk, demo.take_changes());
    close(&mut disk);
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

const WORK: CalendarId = CalendarId(1);

/// The home account's own calendar, listed.
fn listed() -> CalendarStore {
    let mut calendars = CalendarStore::new();
    let work = Calendar { primary: true, ..Calendar::new(CalendarId(0), HOME, "work", "Work") };
    let list = CalendarList { calendars: vec![work], removed: Vec::new(), complete: true, token: None };
    calendars.apply_calendar_list(HOME, list);
    calendars
}

/// The home account's own calendar, with a review on it.
fn calendars() -> CalendarStore {
    let mut calendars = listed();
    calendars.apply_events(EventPage { calendar: WORK, events: vec![review()], removed: Vec::new(), listing: None });
    calendars
}

fn review() -> Event {
    let start = "2026-12-07T09:00:00Z".parse().unwrap();
    let end = "2026-12-07T10:00:00Z".parse().unwrap();
    Event { title: "Review".to_owned(), ..Event::new(WORK, "review", EventTime::timed(start, end, None)) }
}

fn review_id() -> EventId {
    review().id()
}

#[test]
fn calendars_are_kept_beside_the_mail_and_read_back_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, empty) = open(&path);
    assert!(empty.calendars.calendars().is_empty());
    assert!(empty.calendars_unread.is_none());

    let mut mail = fixture::demo();
    let mut kept = calendars();
    disk.close(mail.take_changes(), kept.take_changes());

    let (_, loaded) = open(&path);
    assert_eq!(loaded.mail.accounts(), mail.accounts());
    assert_eq!(loaded.calendars.calendars(), kept.calendars());
    assert_eq!(loaded.calendars.event(&review_id()).map(|row| row.title.as_str()), Some("Review"));
    assert!(loaded.calendars_unread.is_none());
}

#[test]
fn a_failed_calendar_save_is_kept_and_written_with_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = open(&path);
    let mut kept = listed();
    let calendar = kept.take_changes();
    kept.apply_events(EventPage { calendar: WORK, events: vec![review()], removed: Vec::new(), listing: None });

    // The event before its calendar: the file has nowhere to put it.
    disk.save(Changes::default(), kept.take_changes());
    assert!(matches!(next(&disk), Done::SaveFailed(_)));
    let retitled = Event { title: "Design review".to_owned(), ..review() };
    kept.apply_events(EventPage { calendar: WORK, events: vec![retitled], removed: Vec::new(), listing: None });
    disk.save(Changes::default(), kept.take_changes());

    disk.close(Changes::default(), calendar);
    let (_, loaded) = open(&path);
    assert_eq!(loaded.calendars.calendars(), kept.calendars());
    let title = loaded.calendars.event(&review_id()).map(|row| row.title.clone());
    assert_eq!(title.as_deref(), Some("Design review"), "the later copy stands");
}

#[test]
fn what_cant_be_read_of_the_calendars_is_let_go_and_the_rest_opens_as_ever() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = open(&path);
    let mut mail = fixture::demo();
    let mut kept = calendars();
    let swatch = Swatch { background: "#ac725e".to_owned(), foreground: "#1d1d1d".to_owned() };
    kept.set_palette(HOME, Palette { calendars: BTreeMap::from([("1".to_owned(), swatch)]), ..Palette::default() });
    disk.close(mail.take_changes(), kept.take_changes());
    // Colours no Ore writes.
    let file = rusqlite::Connection::open(&path).unwrap();
    file.execute_batch("UPDATE calendar_account SET palette = '[]'").unwrap();
    drop(file);

    let (mut disk, loaded) = open(&path);
    assert_eq!(loaded.mail.accounts(), mail.accounts());
    assert!(loaded.calendars.account(HOME).is_none(), "to be read again from their service");
    assert_eq!(loaded.calendars.calendars(), kept.calendars());
    assert!(loaded.calendars.event(&review_id()).is_some());
    let why = loaded.calendars_unread.unwrap();
    assert!(why.starts_with("Ore couldn’t read some of what it kept of your calendars"), "{why}");
    assert!(!why.contains("lost"), "{why}");
    close(&mut disk);

    let (_, again) = open(&path);
    assert!(again.calendars_unread.is_none(), "they were let go");
    assert_eq!(again.calendars.calendars(), kept.calendars());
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
    close(&mut disk);

    let (mut disk, _) = reopen(&path);
    assert_eq!(recall(&mut disk, "studio.example"), Some(logo));
    assert_eq!(recall(&mut disk, "shop.example"), Some(lacking), "a domain without one is kept too");

    disk.clear_logos();
    assert_eq!(recall(&mut disk, "studio.example"), None);
    assert_eq!(recall(&mut disk, "shop.example"), None);
}

/// A chat about `open` that read `account`'s mail, one question answered in it.
fn chat(id: u64, open: MessageId, account: AccountId) -> KeptChat {
    KeptChat {
        id,
        about: Some(ore_ai::Source::Conversation(open)),
        added: Vec::new(),
        numbers: [open].into_iter().collect(),
        accounts: vec![account],
        exchanges: vec![ore_ai::Exchange {
            question: "What is asked of me?".to_owned(),
            answer: Answer::new("To confirm Friday [1].".to_owned()),
            left_out: 0,
            at: "2026-12-01T09:00:00Z".parse().unwrap(),
        }],
    }
}

#[test]
fn chats_are_kept_beside_the_mail_and_go_with_an_account_whose_mail_they_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, empty) = open(&path);
    assert!(empty.chats.is_empty() && empty.chats_unread.is_none());

    let mut mail = fixture::demo();
    save(&mut disk, mail.take_changes());
    let open_at = |scope| mail.messages_in(Scope::Mailbox(scope))[0];
    let (work, personal) = (open_at(fixture::WORK_INBOX), open_at(fixture::PERSONAL_INBOX));
    let mut kept = [chat(1, work, fixture::WORK), chat(2, personal, fixture::PERSONAL), chat(3, work, fixture::WORK)];
    kept[1].exchanges[0].answer = Answer::new("About the zebraquokka dinner [1].".to_owned());
    disk.keep_chats(kept.iter().cloned().map(ChatChange::Keep).collect());
    disk.keep_chats(vec![ChatChange::Forget(3)]);
    disk.keep_chats(Vec::new());
    close(&mut disk);

    let (mut disk, loaded) = open(&path);
    assert_eq!(loaded.chats, kept[..2]);
    assert!(loaded.chats_unread.is_none());
    assert!(holds(&path, b"zebraquokka"));

    mail.remove_account(fixture::PERSONAL).unwrap();
    disk.close(mail.take_changes(), CalendarChanges::default());
    assert!(!holds(&path, b"zebraquokka"), "an answer may say what the account's mail says");
    let (_, loaded) = open(&path);
    assert_eq!(loaded.chats, kept[..1]);
}

#[test]
fn chats_that_cant_be_read_are_let_go_and_the_mail_opens_as_ever() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = open(&path);
    let mut mail = fixture::demo();
    let open_in_work = mail.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    disk.keep_chats(vec![ChatChange::Keep(chat(1, open_in_work, fixture::WORK))]);
    disk.close(mail.take_changes(), CalendarChanges::default());
    // A chat no Ore writes.
    let file = rusqlite::Connection::open(&path).unwrap();
    file.execute_batch("UPDATE chat SET kept = '[]'").unwrap();
    drop(file);

    let (mut disk, loaded) = open(&path);
    assert_eq!(loaded.mail.accounts(), mail.accounts());
    assert!(loaded.chats.is_empty());
    let why = loaded.chats_unread.unwrap();
    assert!(why.starts_with("Ore couldn’t read the chats with the assistant it kept"), "{why}");
    close(&mut disk);

    let (_, again) = open(&path);
    assert!(again.chats_unread.is_none() && again.chats.is_empty(), "they were let go");
}

#[test]
fn a_message_may_go_only_once_it_is_written_that_it_does() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = refused_a_save(&path, Duration::from_secs(3600));
    let going = vec![OutboxId(1)];
    assert!(disk.note(going.clone()) && disk.is_noting());
    let answer = disk.finished_by(rune::time::now() + Duration::from_secs(10));
    assert!(matches!(answer, Some(Done::Unnoted(ids, why)) if ids == going && why.contains("disk full")));
    assert!(!disk.is_noting(), "answered for");

    free(&path);
    save(&mut disk, fixture::demo().take_changes());
    assert!(disk.note(going.clone()));
    let mut next = || disk.finished_by(rune::time::now() + Duration::from_secs(10));
    assert!(matches!(next(), Some(Done::SavedAgain)));
    assert!(matches!(next(), Some(Done::Noted(ids)) if ids == going));
}

#[test]
fn the_disk_says_whether_it_has_all_that_it_was_given() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut disk, _) = refused_a_save(&path, Duration::from_secs(3600));
    let ask = |disk: &mut Disk| {
        disk.ask();
        assert_eq!(disk.keeps(), Keeps::Asked);
        while disk.keeps() == Keeps::Asked {
            disk.finished_by(rune::time::now() + Duration::from_secs(10)).expect("it answers");
        }
        disk.keeps()
    };
    assert_eq!(ask(&mut disk), Keeps::Not);
    free(&path);
    assert_eq!(ask(&mut disk), Keeps::All, "it is tried once more");

    fill(&path);
    save(&mut disk, fixture::demo().take_changes());
    assert_eq!(ask(&mut disk), Keeps::Not, "what was given before it was asked counts");

    disk.trip();
    assert_eq!(ask(&mut disk), Keeps::Not, "one that stopped writes no more");
}

#[test]
fn the_window_hears_at_once_that_the_thread_stopped() {
    let mut disk = start(Source::Memory);
    disk.trip();
    let going = vec![OutboxId(1)];
    // Where the thread has yet to come to the trip, it takes this, never to answer.
    let waiting = if disk.note(going.clone()) { going } else { Vec::new() };
    assert!(matches!(next(&disk), Done::Failed(why) if why.contains("stopped unexpectedly")));
    assert!(!disk.note(vec![OutboxId(2)]), "it takes nothing more");
    assert_eq!(disk.take_noting(), waiting);
}
