//! Which message goes when, what new mail is fetched ahead, and what the store keeps of a message
//! downloaded whole.

use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use ore_core::{
    Account, AccountId, Action, Attachment, Attachments, Body, ChangeSet, Draft, DraftId, DraftVersion, Header,
    MailIntent, MailStore, MailboxRole, Message, MessageId, NewMessage, Outcome, Prefill, Provider, RemoteMailbox,
    RemoteMailboxId, RemoteRef, Scope, Security, Server, ServerError, Servers, SyncScope, Timestamp, fixture,
};
use ore_mime::message::ParsedMessage;
use ore_sync::demo::DemoServer;
use ore_ui::format;

use super::{AHEAD, Downloads, Finished, LONG, Passing, Wanted, take_whole, worth_fetching};
use crate::app::random::stamp;
use crate::app::wake::Wake;

const ACCOUNT: AccountId = AccountId(1);

/// Downloads from a server in memory, looked at as the window does, each message called what its
/// server calls it.
struct Downloading {
    store: MailStore,
    server: DemoServer,
    /// Where a second session leads: to the server too, or to one that lets none in.
    beside: DemoServer,
    /// How many sessions were asked for past the first.
    more: usize,
    /// When sync last reached the server.
    synced: Option<Timestamp>,
    downloads: Downloads,
    woken: Receiver<()>,
}

/// Downloads from a server with `messages`, each called so and as long as it says.
fn downloading(messages: &[(&str, u64)]) -> Downloading {
    downloading_from(Provider::Demo, messages)
}

/// [`downloading`], from an account of `provider`'s.
fn downloading_from(provider: Provider, messages: &[(&str, u64)]) -> Downloading {
    let inbox = RemoteMailbox::new(RemoteMailboxId::new("INBOX"), MailboxRole::Inbox, "INBOX");
    let archive = RemoteMailbox::new(RemoteMailboxId::new("Archive"), MailboxRole::Archive, "Archive");
    let listing = vec![inbox.clone(), archive];
    let server = DemoServer::new(listing.clone());
    let mut changes = ChangeSet::new(SyncScope::Account);
    for &(remote, size) in messages {
        let listed = ParsedMessage::parse(WHOLE).listed(RemoteRef::new(remote), Timestamp::UNIX_EPOCH);
        let header = Header { mailboxes: vec![inbox.id.clone()], size: Some(size), ..listed };
        server.put_whole(header.clone(), WHOLE);
        changes.upserts.push(header);
    }
    let mut store = MailStore::new();
    store.add_account(Account::new(ACCOUNT, provider, "me@demo.example", "Me"), Vec::new()).unwrap();
    store.replace_mailboxes(ACCOUNT, listing).unwrap();
    store.apply_changes(ACCOUNT, changes).unwrap();
    let (wake, (wakes, woken)) = (Wake::default(), mpsc::channel());
    // Once a test is over, nobody listens.
    wake.set(std::sync::Arc::new(move || wakes.send(()).unwrap_or(())));
    let downloads = Downloads::start(ACCOUNT, Box::new(server.session()), &wake).unwrap();
    Downloading { store, beside: server.clone(), server, more: 0, synced: None, downloads, woken }
}

impl Downloading {
    fn want(&mut self, remote: &str, wanted: Wanted) {
        let message = self.store.message_named(ACCOUNT, &RemoteRef::new(remote)).unwrap();
        self.downloads.want(message, wanted);
    }

    /// Looks once: the messages that came, and those that couldn't be had, each with why.
    fn look(&mut self) -> Vec<String> {
        let mut finished = Finished::default();
        let (beside, more) = (&self.beside, &mut self.more);
        let session = |_: &Account| {
            *more += 1;
            Some(Box::new(beside.session()) as Box<dyn ore_sync::Session>)
        };
        self.downloads.poll(&mut self.store, self.synced, session, &mut finished).unwrap();
        let named = |message, failure: Option<String>| {
            let remote = self.store.server_copy(message).unwrap().reference.as_ref().unwrap().as_str();
            failure.map_or_else(|| remote.to_owned(), |why| format!("{remote}: {why}"))
        };
        let bodies = finished.downloaded.into_iter().map(|d| named(d.message, d.body.err().map(|why| why.to_string())));
        bodies.chain(finished.sourced.into_iter().map(|s| named(s.message, s.source.err()))).collect()
    }

    /// Looks each time a worker wakes the window, until `done`, for what came by then.
    fn until(&mut self, done: impl Fn(&Self, &[String]) -> bool) -> Vec<String> {
        let mut came = self.look();
        while !done(self, &came) {
            self.woken.recv_timeout(Duration::from_secs(10)).expect("a download done wakes the window");
            came.extend(self.look());
        }
        came
    }

    /// The next that comes, or couldn't be had.
    fn next(&mut self) -> Vec<String> {
        self.until(|_, came| !came.is_empty())
    }

    /// Everything still to come.
    fn rest(&mut self) -> Vec<String> {
        self.until(|this, _| this.downloads.is_idle())
    }
}

fn unreachable() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

#[test]
fn a_message_the_person_waits_for_doesnt_wait_for_a_long_one_under_way() {
    let mut mail = downloading(&[("big", 100 * LONG), ("small", 900), ("note", 900)]);
    let hold = mail.server.hold(RemoteRef::new("big"));
    mail.want("big", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);
    assert_eq!(mail.more, 0, "nothing to pass it yet");

    mail.want("small", Wanted::Now);
    assert_eq!(mail.next(), ["small"]);
    mail.want("note", Wanted::Source);
    assert_eq!(mail.next(), ["note"], "nor does what the person saves");
    assert_eq!(mail.more, 1, "one session does");

    drop(hold);
    assert_eq!(mail.next(), ["big"]);
    assert!(matches!(mail.downloads.passing, Passing::Closed), "no connection held for nothing to pass");
}

#[test]
fn only_a_long_message_is_passed_and_only_by_what_someone_waits_for() {
    let mut mail = downloading(&[("first", LONG), ("second", 900), ("big", LONG + 1), ("new", 900), ("read", 900)]);
    let hold = mail.server.hold(RemoteRef::new("first"));
    mail.want("first", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);
    mail.want("second", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);
    drop(hold);
    assert_eq!(mail.rest(), ["first", "second"]);

    let hold = mail.server.hold(RemoteRef::new("big"));
    mail.want("big", Wanted::Now);
    mail.want("new", Wanted::Ahead);
    mail.want("read", Wanted::Again);
    assert_eq!(mail.look(), [""; 0]);
    assert_eq!(mail.more, 0, "no session more for any of these");
    drop(hold);
    assert_eq!(mail.rest(), ["big", "read", "new"]);
}

#[test]
fn a_message_of_a_length_its_server_didnt_say_is_passed_and_passes_unless_it_carries_files() {
    let mut mail = downloading(&[("unsaid", 900), ("plain", 900), ("files", 900)]);
    for (remote, files) in [("unsaid", false), ("plain", false), ("files", true)] {
        let listed = ParsedMessage::parse(WHOLE).listed(RemoteRef::new(remote), Timestamp::UNIX_EPOCH);
        let message_id = Some(format!("<{remote}@example.com>"));
        let attachments = Attachments::Unlisted { files };
        let header = Header {
            mailboxes: vec![RemoteMailboxId::new("INBOX")],
            subject: "Said less of".to_owned(),
            message_id,
            size: None,
            attachments,
            ..listed
        };
        let changes = ChangeSet { upserts: vec![header], ..ChangeSet::new(SyncScope::Account) };
        mail.store.apply_changes(ACCOUNT, changes).unwrap();
    }
    let hold = mail.server.hold(RemoteRef::new("unsaid"));
    mail.want("unsaid", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);
    mail.want("files", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);
    mail.want("plain", Wanted::Now);
    assert_eq!(mail.next(), ["plain"]);
    drop(hold);
    assert_eq!(mail.rest(), ["unsaid", "files"]);
}

#[test]
fn long_messages_someone_waits_for_go_one_after_the_other() {
    let mut mail = downloading(&[("big", 2 * LONG), ("bigger", 3 * LONG), ("small", 900)]);
    let hold = mail.server.hold(RemoteRef::new("big"));
    mail.want("big", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);
    mail.want("small", Wanted::Now);
    mail.want("bigger", Wanted::Now);
    assert_eq!(mail.next(), ["small"], "asked for before it, and passing both");
    assert_eq!(mail.look(), [""; 0]);
    drop(hold);
    assert_eq!(mail.rest(), ["big", "bigger"]);
}

#[test]
fn a_long_message_read_again_holds_up_nothing_someone_waits_for() {
    let mut mail = downloading(&[("shown", 2 * LONG), ("big", 2 * LONG)]);
    let _hold = mail.server.hold(RemoteRef::new("shown"));
    mail.want("shown", Wanted::Again);
    assert_eq!(mail.look(), [""; 0]);
    mail.want("big", Wanted::Now);
    assert_eq!(mail.next(), ["big"], "as long as it is");
}

#[test]
fn where_a_server_lets_no_second_session_in_what_waits_goes_after_the_long_message() {
    let mut mail = downloading(&[("big", 2 * LONG), ("small", 900), ("bigger", 2 * LONG), ("note", 900)]);
    let full = DemoServer::new(Vec::new());
    full.fail_with(Some(ServerError::SignInRefused("Too many simultaneous connections.".to_owned())));
    let lets_in = std::mem::replace(&mut mail.beside, full);

    let hold = mail.server.hold(RemoteRef::new("big"));
    mail.want("big", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);
    mail.want("small", Wanted::Now);
    let told = mail.until(|mail, _| matches!(mail.downloads.passing, Passing::TurnedAway));
    assert_eq!(told, [""; 0], "that it was turned away is no one's to know");
    drop(hold);
    assert_eq!(mail.rest(), ["big", "small"]);
    assert_eq!(mail.more, 1, "asked once for one long message");

    mail.beside = lets_in;
    let _hold = mail.server.hold(RemoteRef::new("bigger"));
    mail.want("bigger", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);
    mail.want("note", Wanted::Now);
    assert_eq!(mail.next(), ["note"], "tried anew for the next");
}

#[test]
fn a_server_out_of_reach_is_tried_for_what_someone_waits_for_and_gives_the_rest_once_sync_reached_it() {
    let mut mail = downloading(&[("first", 900), ("second", 900), ("new", 900), ("newer", 900), ("read", 900)]);
    mail.server.fail_with(Some(unreachable()));
    for (remote, wanted) in
        [("new", Wanted::Ahead), ("newer", Wanted::Ahead), ("first", Wanted::Now), ("second", Wanted::Now)]
    {
        mail.want(remote, wanted);
    }
    assert_eq!(mail.rest(), ["second: No connection.", "first: No connection."]);
    assert_eq!(mail.server.calls(), 2);

    mail.server.fail_with(None);
    mail.want("read", Wanted::Again);
    assert_eq!(mail.rest(), [""; 0], "nothing has reached it since, for all Ore knows");
    mail.synced = Some(format::now());
    assert_eq!(mail.rest(), ["read", "new", "newer"]);
}

#[test]
fn mail_fetched_ahead_that_the_connection_dropped_on_goes_on_from_there() {
    let mut mail = downloading(&[("new", 900), ("newer", 900)]);
    mail.server.fail_with(Some(unreachable()));
    mail.want("new", Wanted::Ahead);
    mail.want("newer", Wanted::Ahead);
    assert_eq!(mail.rest(), [""; 0], "no one waits for it");
    assert_eq!(mail.server.calls(), 1);

    mail.server.fail_with(None);
    mail.synced = Some(format::now());
    assert_eq!(mail.rest(), ["new", "newer"]);
}

#[test]
fn a_server_that_turns_ore_away_is_asked_no_more_and_everyone_waiting_is_told_why() {
    let mut mail = downloading(&[("first", 900), ("second", 900), ("new", 900)]);
    mail.server.fail_with(Some(ServerError::SignInRefused("Wrong password.".to_owned())));
    mail.want("new", Wanted::Ahead);
    mail.want("first", Wanted::Source);
    mail.want("second", Wanted::Now);
    let mut told = mail.rest();
    told.sort_unstable();
    assert_eq!(told, ["first: Wrong password.", "second: Wrong password."]);
    assert_eq!(mail.server.calls(), 1, "each sign-in refused brings the account closer to being locked");
}

#[test]
fn a_message_fetched_ahead_that_the_reader_comes_to_show_is_waited_for_from_then_on() {
    let mut mail = downloading(&[("new", 900)]);
    let _hold = mail.server.hold(RemoteRef::new("new"));
    mail.want("new", Wanted::Ahead);
    assert_eq!(mail.look(), [""; 0]);
    mail.want("new", Wanted::Now);
    mail.server.fail_with(Some(unreachable()));
    assert_eq!(mail.rest(), ["new: No connection."]);
    assert_eq!(mail.server.calls(), 1, "one download for both");
}

#[test]
fn a_draft_its_server_changed_while_it_downloaded_is_downloaded_again() {
    let mut mail = downloading(&[("draft", 900)]);
    let hold = mail.server.hold(RemoteRef::new("draft"));
    mail.want("draft", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);

    let changed =
        Header { version: Some(DraftVersion::new("2")), ..mail.server.message(&RemoteRef::new("draft")).unwrap() };
    let changes = ChangeSet { upserts: vec![changed], ..ChangeSet::new(SyncScope::Account) };
    mail.store.apply_changes(ACCOUNT, changes).unwrap();
    drop(hold);
    assert_eq!(mail.rest(), ["draft"], "told once");
    assert_eq!(mail.server.calls(), 2, "what came first may be from before");
}

#[test]
fn a_message_moved_while_it_downloads_is_downloaded_by_the_name_it_has_since() {
    let there = Server::new("mail.example.com", 993, Security::Tls, "me");
    let mut mail =
        downloading_from(Provider::Imap(Servers { imap: there.clone(), smtp: there }), &[("INBOX:1:1", 900)]);
    let was = RemoteRef::new("INBOX:1:1");
    let message = mail.store.message_named(ACCOUNT, &was).unwrap();
    let hold = mail.server.hold(was.clone());
    mail.want("INBOX:1:1", Wanted::Now);
    assert_eq!(mail.look(), [""; 0]);

    let now = Timestamp::UNIX_EPOCH;
    mail.store.apply(&MailIntent::one(Action::Archive, message), now).unwrap();
    mail.store.end_hold(now);
    let call = mail.store.claim(ACCOUNT, now).remove(0);
    let header = Header { mailboxes: vec![RemoteMailboxId::new("Archive")], ..mail.server.message(&was).unwrap() };
    mail.server.delete(&was);
    drop(hold);
    assert_eq!(mail.until(|mail, _| mail.downloads.main.at.is_none()), [""; 0], "it may only have moved");
    mail.store.answer(&call, Outcome::Done { renamed: Vec::new() }, now);
    assert_eq!(mail.look(), [""; 0], "its name is yet to be known");

    let header = Header { reference: RemoteRef::new("Archive:1:1"), ..header };
    mail.server.put_whole(header.clone(), WHOLE);
    let archive = SyncScope::Mailbox(RemoteMailboxId::new("Archive"));
    mail.store.apply_changes(ACCOUNT, ChangeSet { upserts: vec![header], ..ChangeSet::new(archive) }).unwrap();
    assert_eq!(mail.next(), ["Archive:1:1"]);
}

#[test]
fn a_message_no_longer_shown_isnt_read_again() {
    let mut mail = downloading(&[("shown", 900), ("left", 900), ("new", 900)]);
    let shown = mail.store.message_named(ACCOUNT, &RemoteRef::new("shown")).unwrap();
    assert!(!mail.downloads.reads_again());
    mail.want("new", Wanted::Ahead);
    mail.want("left", Wanted::Again);
    mail.want("shown", Wanted::Again);
    assert!(mail.downloads.reads_again());
    mail.downloads.read_again_only(&[shown]);
    assert_eq!(mail.rest(), ["shown", "new"]);
}

/// Every message of the demo, thrown away or kept.
fn every_message(store: &MailStore) -> Vec<MessageId> {
    let mut all = store.messages_in(Scope::AllMail);
    for trash in [fixture::PERSONAL_TRASH, fixture::PERSONAL_JUNK, fixture::WORK_TRASH] {
        all.extend(store.messages_in(Scope::Mailbox(trash)).iter().copied());
    }
    all.sort_unstable();
    all.dedup();
    all
}

fn in_inbox(store: &MailStore, message: &Message) -> bool {
    message.mailboxes.iter().any(|&id| store.mailbox(id).is_some_and(|mailbox| mailbox.role == MailboxRole::Inbox))
}

#[test]
fn new_mail_fetched_ahead_is_what_came_to_an_inbox_first_newest_first_then_the_rest_kept() {
    let store = fixture::demo();
    let arrived = every_message(&store);
    assert!(arrived.len() > AHEAD, "more than are fetched ahead");
    let thrown_away = arrived.iter().filter(|&&id| store.is_discarded(store.message(id).unwrap())).count();
    assert!(thrown_away > 0, "the demo has some thrown away");

    let worth = worth_fetching(&store, &arrived);
    assert_eq!(worth.len(), AHEAD);
    let messages: Vec<&Message> = worth.iter().map(|&id| store.message(id).unwrap()).collect();
    assert!(messages.iter().all(|message| !store.is_discarded(message)), "none thrown away");
    let inboxes = messages.iter().take_while(|message| in_inbox(&store, message)).count();
    assert!(inboxes > 0 && messages[inboxes..].iter().all(|message| !in_inbox(&store, message)), "an Inbox's first");
    for part in [&messages[..inboxes], &messages[inboxes..]] {
        assert!(part.windows(2).all(|pair| pair[0].received >= pair[1].received), "newest first");
    }
}

#[test]
fn mail_whose_files_are_large_downloads_only_when_shown() {
    let mut store = fixture::demo();
    let newest = store.messages_in(Scope::AllInboxes)[0];
    let mut copy = NewMessage::from(store.message(newest).unwrap().clone());
    let file = Attachment {
        part: "2".to_owned(),
        name: "video.mov".to_owned(),
        sent_as: None,
        mime_type: "video/quicktime".to_owned(),
        size: 3 * 1024 * 1024,
        content_id: None,
        inline: false,
    };
    copy.attachments = vec![file].into();
    copy.message_id = None;
    let large = store.ingest(copy).unwrap();

    assert_eq!(worth_fetching(&store, &[newest, large]), vec![newest]);
}

/// A copy of the demo's newest message, from a server that only says whether it carries files.
fn unlisted(store: &mut MailStore, files: bool) -> MessageId {
    let newest = store.messages_in(Scope::AllInboxes)[0];
    let mut copy = NewMessage::from(store.message(newest).unwrap().clone());
    copy.attachments = Attachments::Unlisted { files };
    copy.message_id = None;
    store.ingest(copy).unwrap()
}

#[test]
fn mail_whose_files_are_of_a_size_its_server_didnt_say_downloads_only_when_shown() {
    let mut store = fixture::demo();
    let without = unlisted(&mut store, false);
    let with = unlisted(&mut store, true);

    assert_eq!(worth_fetching(&store, &[without, with]), vec![without]);
}

/// A message saying "Hello from the server.", with a PDF as part 2 and another file as part 3.
const WHOLE: &[u8] = b"Subject: Notes\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\
\r\n\
--b\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Hello from the server.\r\n\
--b\r\n\
Content-Type: application/pdf; name=\"notes.pdf\"\r\n\
Content-Disposition: attachment; filename=\"notes.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0=\r\n\
--b\r\n\
Content-Type: text/csv; name=\"extra.csv\"\r\n\
Content-Disposition: attachment; filename=\"extra.csv\"\r\n\
\r\n\
a,b\r\n\
--b--\r\n";

#[test]
fn a_message_downloaded_whole_keeps_its_body_and_every_file_it_carries_whatever_its_server_listed() {
    let mut store = fixture::demo();
    let listed_with_one = every_message(&store)
        .into_iter()
        .find(|&id| store.message(id).unwrap().files().map(|file| file.part.as_str()).eq(["2"]))
        .expect("a message listed with one file");
    for message in [listed_with_one, unlisted(&mut store, true)] {
        store.take_changes();

        let body = take_whole(&mut store, message, ParsedMessage::parse(WHOLE).content()).unwrap();
        assert_eq!(body, Body::text("Hello from the server."));
        let names: Vec<&str> = store.message(message).unwrap().files().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["notes.pdf", "extra.csv"]);
        let changes = store.take_changes();
        assert_eq!(changes.body(message), Some(&body), "on its way to the disk");
        let saved = changes.messages().find(|saved| saved.id == message).expect("its files on their way there");
        assert_eq!(saved.files().count(), 2);
        assert_eq!(changes.file(message, "2").map(|data| &data[..]), Some(b"%PDF-".as_slice()));
        assert_eq!(changes.file(message, "3").map(|data| &data[..]), Some(b"a,b".as_slice()));
    }
}

#[test]
fn a_draft_gone_on_with_here_while_it_downloaded_stays_as_it_is_here() {
    let mut store = fixture::demo();
    let account = store.accounts()[0].clone();
    let draft =
        Draft { subject: "Plan".to_owned(), ..Draft::start(DraftId::new("d@x"), &Prefill::default(), &account) };
    let message = store.save_draft(draft, None, stamp(Timestamp::UNIX_EPOCH)).unwrap();
    store.take_changes();

    take_whole(&mut store, message, ParsedMessage::parse(WHOLE).content()).unwrap();
    assert_eq!(store.message(message).unwrap().files().count(), 0);
    assert!(store.take_changes().is_empty());
}

#[test]
fn a_message_gone_from_here_keeps_nothing_of_what_was_downloaded() {
    let mut store = MailStore::new();
    assert!(take_whole(&mut store, MessageId(1), ParsedMessage::parse(WHOLE).content()).is_err());
    assert!(store.take_changes().is_empty());
}
