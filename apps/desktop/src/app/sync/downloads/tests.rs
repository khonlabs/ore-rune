//! What new mail is fetched ahead, and what the store keeps of a message downloaded whole.

use ore_core::{
    Attachment, Attachments, Body, Draft, DraftId, MailStore, MailboxRole, Message, MessageId, NewMessage, Prefill,
    Scope, Timestamp, fixture,
};
use ore_mime::message::ParsedMessage;

use super::{AHEAD, take_whole, worth_fetching};
use crate::app::random::stamp;

/// Every message of the demo, thrown away or kept.
fn every_message(store: &MailStore) -> Vec<MessageId> {
    let mut all = store.messages_in(Scope::AllMail).into_owned();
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
