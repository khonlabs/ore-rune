use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_core::fixture::DAY0;
use ore_core::search::{BodyIndex, BodyTexts};
use ore_core::{
    Account, AccountId, Action, Address, Body, MailIntent, MailStore, Mailbox, MailboxId, MailboxRole, NewMessage,
    Provider, Scope, SearchQuery, ServerHits,
};

use super::*;
use crate::Database;
use crate::tests::delete_forever;

const HOME: AccountId = AccountId(1);
const INBOX: MailboxId = MailboxId(1);
const TRASH: MailboxId = MailboxId(2);

fn now() -> Timestamp {
    Timestamp::from_second(1_796_428_800).unwrap()
}

/// The needles `input` looks for in bodies.
fn needles(input: &str) -> Vec<Needle> {
    SearchQuery::parse(input).body_needles()
}

fn store() -> MailStore {
    let mut store = MailStore::new();
    let inbox = Mailbox::new(INBOX, HOME, MailboxRole::Inbox, "INBOX");
    let trash = Mailbox::new(TRASH, HOME, MailboxRole::Trash, "Trash");
    store
        .add_account(
            Account::new(HOME, Provider::Imap(ore_core::fixture::servers()), "me@home.example", "Me"),
            vec![inbox, trash],
        )
        .unwrap();
    store
}

fn add(store: &mut MailStore, preview: &str) -> MessageId {
    store
        .ingest(NewMessage {
            account: HOME,
            mailboxes: vec![INBOX],
            from: Address::new("Ploy", "ploy@example.com").into(),
            subject: "Hello".to_owned(),
            preview: preview.to_owned(),
            received: now(),
            ..NewMessage::default()
        })
        .unwrap()
}

/// Whether the database finds `input`'s one needle in `message`'s body.
fn finds(database: &Database, input: &str, message: MessageId) -> bool {
    let needles = needles(input);
    let [needle] = needles.as_slice() else { panic!("{input:?} looks for one needle") };
    database.search_bodies([needle]).unwrap().has(message, needle)
}

/// For mail with bodies and previews in English, Thai and both, every needle a query looks for is
/// found in just the messages `BodyTexts` finds it in, and a search finds the same mail.
#[test]
fn the_database_finds_what_bodies_in_memory_would() {
    let texts = [
        (Some("The Q4 budget is attached."), "Budget"),
        (Some("q4, budget revised for the explanation"), "Revised"),
        (None, "Planning the café opening"),
        (Some("Café au lait, a plan"), "Coffee"),
        (Some("สรุปวาระการประชุมงบประมาณ ครั้งที่ 2"), "สรุป"),
        (None, "นัดประชุม2ครั้ง ไปประชุมพรุ่งนี้"),
        (Some("ไป ประชุม เลย, e-mail me"), "Thai and English"),
        (Some("#hashtag, and nothing else"), "Tags"),
        (Some(""), "An empty body"),
    ];
    let mut store = store();
    let mut bodies = BodyTexts::default();
    let mut messages = Vec::new();
    for (body, preview) in texts {
        let message = add(&mut store, preview);
        if let Some(body) = body {
            store.set_body(message, Body::text(body)).unwrap();
        }
        bodies.insert(message, body.unwrap_or(preview));
        messages.push(message);
    }
    let mut database = Database::in_memory().unwrap();
    database.save(&store.take_changes()).unwrap();

    let mut held = 0;
    for input in [
        "plan",
        "PLANS",
        "budget -plan",
        r#""q4 budget""#,
        r#""q4, budget""#,
        "cafe",
        "café opening",
        "ประชุม",
        "ไป",
        "ประ",
        "ประชุม2",
        "ครั้งที่",
        r#""ไป ประชุม""#,
        r#""e-mail""#,
        r##""#hashtag""##,
        r#""!!""#,
        "e",
        "explanation OR nothing",
    ] {
        let query = SearchQuery::parse(input);
        let needles = query.body_needles();
        let hits = database.search_bodies(&needles).unwrap();
        for needle in &needles {
            for &message in &messages {
                held += usize::from(bodies.has(message, needle));
                assert_eq!(
                    hits.has(message, needle),
                    bodies.has(message, needle),
                    "{input:?}: {needle:?} in {message:?}"
                );
            }
        }
        assert_eq!(
            store.search(&query, Scope::AllMail, now(), &TimeZone::UTC, &hits, ServerHits::default()),
            store.search(&query, Scope::AllMail, now(), &TimeZone::UTC, &bodies, ServerHits::default()),
            "{input:?}"
        );
    }
    assert!(held >= 20, "the needles are held in many of the texts, not just left out of all: {held}");
}

#[test]
fn thai_is_found_inside_the_words_it_is_written_into() {
    let mut store = store();
    let meeting = add(&mut store, "วาระการประชุมผู้ถือหุ้น");
    let mut database = Database::in_memory().unwrap();
    database.save(&store.take_changes()).unwrap();

    assert!(finds(&database, "ประชุม", meeting), "a word inside a compound");
    assert!(finds(&database, "ถือ", meeting), "a short word, shorter than the index reaches");
    assert!(finds(&database, "หุ้น", meeting));
    assert!(!finds(&database, "ประชาชน", meeting));
}

#[test]
fn the_preview_is_searched_until_the_body_comes_then_the_body_alone() {
    let mut store = store();
    let lunch = add(&mut store, "Lunch at noon?");
    let mut database = Database::in_memory().unwrap();
    database.save(&store.take_changes()).unwrap();
    assert!(finds(&database, "noon", lunch));

    assert_eq!(database.search_text(lunch).unwrap().as_deref(), Some("Lunch at noon?"));

    store.set_body(lunch, Body::text("Dinner instead, at eight.")).unwrap();
    database.save(&store.take_changes()).unwrap();
    assert!(finds(&database, "dinner", lunch));
    assert!(!finds(&database, "noon", lunch), "the body stands in place of the preview");
    assert_eq!(database.search_text(lunch).unwrap().as_deref(), Some("Dinner instead, at eight."));
    assert_eq!(database.search_text(MessageId(404)).unwrap(), None);

    // Saved again when it is read, the message keeps its body as what search reads.
    store.apply(&MailIntent::one(Action::MarkRead(true), lunch), DAY0).unwrap();
    database.save(&store.take_changes()).unwrap();
    assert!(finds(&database, "dinner", lunch));
    assert!(!finds(&database, "noon", lunch));
}

#[test]
fn a_message_gone_for_good_is_found_no_more() {
    let mut store = store();
    let lunch = add(&mut store, "Lunch at noon?");
    let mut database = Database::in_memory().unwrap();
    database.save(&store.take_changes()).unwrap();

    delete_forever(&mut store, lunch, DAY0);
    database.save(&store.take_changes()).unwrap();
    assert!(!finds(&database, "noon", lunch));
}

#[test]
fn mail_from_before_the_indexes_is_found_once_the_file_is_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let mut store = store();
    let numbers = add(&mut store, "Numbers");
    store.set_body(numbers, Body::text("The quarterly numbers are in.")).unwrap();
    let lunch = add(&mut store, "สรุปการประชุม at noon");
    Database::open(&path).unwrap().save(&store.take_changes()).unwrap();
    // As the Ore before search kept its indexes left it.
    crate::tests::as_left_by(&path, 1);

    let database = Database::open(&path).unwrap();
    assert!(finds(&database, "quarterly", numbers), "a body");
    assert!(finds(&database, "noon", lunch), "a preview");
    assert!(finds(&database, "ประชุม", lunch), "Thai");
    assert!(!finds(&database, "numbers", lunch));
}
