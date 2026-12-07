use ore_core::{Document, MailStore, NewMessage, Scope, fixture};
use ore_ui::Contrast;
use rune::Runtime;

use super::*;
use crate::tests::{Host, fill, logo, reading, settle, texts};

/// The message of `mailbox` from `email` open in the reader.
fn reading_from(store: MailStore, mailbox: ore_core::MailboxId, email: &str) -> (Runtime<Host>, MessageId) {
    let scope = Scope::Mailbox(mailbox);
    let open = *store
        .messages_in(scope)
        .iter()
        .find(|&&id| store.message(id).is_some_and(|m| m.from.is(email)))
        .expect("the demo has the message");
    (reading(store, scope, open, Document::default()), open)
}

#[test]
fn the_header_names_the_sender_and_everyone_the_message_went_to() {
    let (rt, _) = reading_from(fixture::demo(), fixture::RELEASE, "mika@ore.example");
    let shown = texts(&rt);
    for line in ["ML", "Mika Lindqvist", "<mika@ore.example>", "To", "Nok Chaiyo <nok@ore.example>", "Cc"] {
        assert!(shown.iter().any(|text| text == line), "{line}: {shown:?}");
    }
    assert!(shown.iter().any(|text| text == "Ploy Srisuk <ploy@ore.example>"));
    assert!(!shown.iter().any(|text| text == "Reply-To"), "replies go to the sender");
}

#[test]
fn replies_that_go_elsewhere_are_named() {
    let (rt, _) = reading_from(fixture::demo(), fixture::PERSONAL_INBOX, "news@rust-weekly.example");
    let shown = texts(&rt);
    assert!(shown.iter().any(|text| text == "Reply-To"));
    assert!(shown.iter().any(|text| text == "Rust Weekly editors <editors@rust-weekly.example>"));
}

#[test]
fn every_address_shows_and_a_bare_one_once() {
    let mut store = fixture::demo();
    let people = |n: usize| (0..n).map(|i| Address::new(format!("Person {i}"), format!("p{i}@x.com"))).collect();
    store
        .ingest(NewMessage {
            account: fixture::WORK,
            mailboxes: vec![fixture::WORK_INBOX],
            from: Address::email("ploy@ore.example"),
            to: people(12),
            bcc: vec![Address::email("archive@ore.example")],
            reply_to: vec![Address::new("Ploy", "PLOY@ore.example")],
            subject: "Everyone".into(),
            received: ore_ui::format::now(),
            ..NewMessage::default()
        })
        .unwrap();
    let (rt, _) = reading_from(store, fixture::WORK_INBOX, "ploy@ore.example");
    let shown = texts(&rt);
    assert!(shown.iter().any(|text| text == "ploy@ore.example"), "a sender who gave no name is their address alone");
    assert!(!shown.iter().any(|text| text == "<ploy@ore.example>"));
    let to = shown.iter().find(|text| text.starts_with("Person 0 <p0@x.com>, ")).unwrap();
    assert!(to.ends_with("Person 11 <p11@x.com>"), "every one of them: {to}");
    assert!(shown.iter().any(|text| text == "Bcc"));
    assert!(shown.iter().any(|text| text == "archive@ore.example"));
    assert!(
        !shown.iter().any(|text| text == "Reply-To"),
        "Reply-To naming the sender, whatever its case, says nothing"
    );
}

#[test]
fn a_closed_message_marks_its_files() {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let first = store.conversation(open)[0];
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default());
    settle(&mut rt);
    let header = format!("reader-message-{}-header", first.0);
    let marks: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|element| element.path.contains(&header))
        .filter_map(|element| element.label)
        .collect();
    assert!(marks.iter().any(|label| label == "Has files"), "{marks:?}");
}

#[test]
fn each_message_shows_its_senders_logo_where_the_host_has_one() {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default());
    settle(&mut rt);
    let senders: Vec<String> =
        conversation.iter().map(|&id| rt.state.store.message(id).unwrap().from.email.clone()).collect();
    assert!(senders.len() > 1);
    let faces: Vec<String> = crate::faces(&rt.state).into_iter().map(str::to_owned).collect();
    assert_eq!(faces, senders, "closed messages show faces too");
    let face = |id: MessageId| format!("reader-message-{}-face", id.0);
    let initials = fill(&rt, &face(open));

    let first = conversation[0];
    let sender = senders[0].clone();
    rt.update(|host, _| {
        host.logos.insert(sender, logo());
    });
    settle(&mut rt);
    assert_eq!(fill(&rt, &face(first)), rt.state.theme.scheme(false, Contrast::Standard).logo_ground);
    if senders.last() != senders.first() {
        assert_eq!(fill(&rt, &face(open)), initials, "another sender keeps their initials");
    }
}
