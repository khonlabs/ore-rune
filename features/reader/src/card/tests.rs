use ore_core::document::{Block, Text};
use ore_core::{Document, MailStore, NewMessage, Scope, fixture};
use ore_ui::{Contrast, PaneStyle};
use rune::Runtime;

use super::*;
use crate::tests::{Host, carrying, fill, logo, reading, reading_sized, settle, texts};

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
            from: Address::email("ploy@ore.example").into(),
            to: people(12),
            bcc: [Address::email("archive@ore.example")].into(),
            reply_to: [Address::new("Ploy", "PLOY@ore.example")].into(),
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
    assert_eq!(
        fill(&rt, &face(first)),
        rt.state.theme.scheme(false, Contrast::Standard, PaneStyle::Separate).logo_ground
    );
    if senders.last() != senders.first() {
        assert_eq!(fill(&rt, &face(open)), initials, "another sender keeps their initials");
    }
}

/// The design conversation open in a reader `width` wide: Ploy's second answer in full, her first
/// message and Nok's reply closed above it.
fn design_at(width: f32) -> (Runtime<Host>, [MessageId; 3]) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    let messages = [conversation[0], conversation[1], open];
    (reading_sized(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default(), (width, 700.0)), messages)
}

/// Everything drawn in `key`, but what is on its way out.
fn inside(rt: &Runtime<Host>, key: &str) -> (rune::ElementInfo, Vec<rune::ElementInfo>) {
    let elements = rt.elements();
    let at = elements.iter().position(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} shows"));
    let under = |mut i: usize| {
        while let Some(parent) = elements[i].parent {
            if parent == at {
                return true;
            }
            i = parent;
        }
        false
    };
    let within = (0..elements.len()).filter(|&i| under(i) && !elements[i].exiting).map(|i| elements[i].clone());
    (elements[at].clone(), within.collect())
}

#[test]
fn a_narrow_header_keeps_everything_within_it_and_the_senders_name_whole() {
    // As wide as the reader is in Ore's narrowest window, and wider.
    for width in [265.0, 320.0, 420.0, 900.0] {
        let (rt, messages) = design_at(width);
        for message in messages {
            let header = format!("reader-message-{}-header", message.0);
            let (header, within) = inside(&rt, &header);
            let [x, _, w, _] = header.rect;
            for e in &within {
                let what = e.key.clone().or(e.text.clone()).unwrap_or_else(|| e.path.clone());
                let [left, _, wide, _] = e.rect;
                assert!(
                    left >= x - 0.5 && left + wide <= x + w + 0.5,
                    "{width}: {what} at {:?} past {x}..{}",
                    e.rect,
                    x + w
                );
            }
            let name = within.iter().find(|e| e.key == Some(format!("reader-message-{}-sender", message.0)));
            let name = name.unwrap_or_else(|| panic!("{width}: the sender's name shows"));
            assert!(!name.text_cut, "{width}: {:?} whole, its address giving way first", name.text);
        }
        let open = messages[2];
        for key in ["reply", "more"] {
            assert!(rt.find(&format!("reader-message-{}-{key}", open.0)).is_some(), "{width}: {key} shows");
        }
    }
}

#[test]
fn a_wide_header_keeps_its_name_when_and_buttons_on_one_line() {
    let (rt, messages) = design_at(900.0);
    let open = messages[2];
    let top = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect("shows").rect;
    let name = top(&format!("reader-message-{}-sender", open.0));
    let reply = top(&format!("reader-message-{}-reply", open.0));
    let middle = |[_, y, _, h]: [f32; 4]| y + h / 2.0;
    assert!((middle(name) - middle(reply)).abs() < 2.0, "{name:?} and {reply:?} on one line");
}

#[test]
fn a_narrow_header_moves_when_and_its_buttons_under_the_name() {
    let (rt, messages) = design_at(265.0);
    let open = messages[2];
    let top = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).expect("shows").rect;
    let name = top(&format!("reader-message-{}-sender", open.0));
    let reply = top(&format!("reader-message-{}-reply", open.0));
    assert!(reply[1] >= name[1] + name[3], "{reply:?} under {name:?}");
}

#[test]
fn an_encrypted_message_says_why_nothing_of_it_shows() {
    let of = |mime_type: &str| Attachment { part: "1".into(), mime_type: mime_type.into(), ..Attachment::default() };
    let locked = |rt: &Runtime<Host>, open: MessageId| rt.find(&format!("reader-encrypted-{}", open.0)).is_some();
    for (mime_type, says) in
        [("application/pkcs7-mime", true), ("application/pgp-encrypted", true), ("application/pdf", false)]
    {
        let (rt, open) = carrying(vec![of(mime_type)], (900.0, 700.0));
        assert_eq!(locked(&rt, open), says, "{mime_type}");
    }
    // One only signed says what it says.
    let (mut rt, open) = carrying(vec![of("application/pkcs7-mime")], (900.0, 700.0));
    let said = Document::new(vec![Block::Paragraph(Text::plain("Hello."))], Vec::new());
    rt.update(|host, _| drop(host.bodies.insert(open, Some(said))));
    settle(&mut rt);
    assert!(!locked(&rt, open));
}
