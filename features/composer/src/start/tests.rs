use std::sync::Arc;

use ore_core::{Draft, DraftId, MessageId, Prefill, fixture};

use super::*;
use crate::asking::Asking;
use crate::tests::{Host, message};

fn only(host: &Host) -> (ComposerId, Option<&Writing>, Option<&Asking>) {
    let [composer] = host.dock.composers() else { panic!("one composer, not {}", host.dock.composers().len()) };
    (composer.id, composer.writing(), composer.questions.asked())
}

fn alert_title(asking: Option<&Asking>) -> Option<&str> {
    match asking {
        Some(Asking::Alert(alert)) => Some(&alert.title),
        _ => None,
    }
}

fn file(name: &str) -> OutgoingAttachment {
    OutgoingAttachment { name: name.to_owned(), mime_type: "text/plain".to_owned(), data: Arc::from(&b"hi"[..]) }
}

#[test]
fn a_new_message_starts_at_once_from_the_first_account_or_the_one_asked_for() {
    let mut host = Host::new();
    assert!(open(&mut host, Request::New(Box::default())));
    let (_, writing, _) = only(&host);
    assert_eq!(writing.unwrap().draft.account, fixture::PERSONAL);
    assert!(host.reads.is_empty());

    let mut host = Host::new();
    let prefill =
        Prefill { account: Some(fixture::WORK), to: Draft::addresses("ploy@ore.example"), ..Prefill::default() };
    assert!(open(&mut host, Request::New(Box::new(prefill))));
    let draft = &only(&host).1.unwrap().draft;
    assert_eq!((draft.account, draft.to.as_str()), (fixture::WORK, "ploy@ore.example"));
    assert!(draft.text.ends_with("Nok\nOre team"));
}

#[test]
fn without_an_account_there_is_nothing_to_write_from() {
    let mut host = Host::new();
    host.store = MailStore::new();
    assert!(!open(&mut host, Request::New(Box::default())));
    assert!(host.dock.is_empty());
}

#[test]
fn a_reply_quotes_what_was_read_of_its_original() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    assert!(open(&mut host, Request::Answer(lunch, Answer::ReplyAll)));
    let (id, writing, _) = only(&host);
    assert!(writing.is_none(), "waiting for the original");
    assert_eq!(host.reads, [(id, lunch, false)]);

    read(&mut host, id, Original { text: Some("Are you free?".to_owned()), ..Original::default() });
    let (_, writing, asking) = only(&host);
    let draft = &writing.unwrap().draft;
    assert_eq!(draft.in_reply_to.as_deref(), Some("lunch@example.org"));
    assert!(draft.quoted().contains("> Are you free?"));
    assert!(asking.is_none());

    read(&mut host, id, Original { text: Some("Something else".to_owned()), ..Original::default() });
    assert!(!only(&host).1.unwrap().draft.quoted().contains("Something else"), "it started once");
}

#[test]
fn a_reply_whose_original_cant_be_read_quotes_its_preview_and_says_so() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    open(&mut host, Request::Answer(lunch, Answer::Reply));
    let id = only(&host).0;
    read(&mut host, id, Original::default());
    let (_, writing, asking) = only(&host);
    let preview = host.store.message(lunch).unwrap().preview.clone();
    let first_words = preview.split_whitespace().next().unwrap();
    assert!(writing.unwrap().draft.quoted().contains(&format!("> {first_words}")));
    assert_eq!(alert_title(asking), Some("Reply Incomplete"));
}

#[test]
fn asking_again_for_an_answer_brings_its_composer_forward() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    open(&mut host, Request::Answer(lunch, Answer::Reply));
    open(&mut host, Request::New(Box::default()));
    assert!(open(&mut host, Request::Answer(lunch, Answer::Reply)));
    assert_eq!(host.dock.composers().len(), 2);
    assert_eq!(host.reads.len(), 1, "read once");
    assert_eq!(host.dock.expanded(), Some(host.dock.composers()[0].id));

    assert!(open(&mut host, Request::Answer(lunch, Answer::Forward)), "a forward is another message");
    assert_eq!(host.dock.composers().len(), 3);
}

#[test]
fn a_forward_carries_the_files_read_and_says_which_it_left_behind() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    open(&mut host, Request::Answer(lunch, Answer::Forward));
    let id = only(&host).0;
    assert_eq!(host.reads, [(id, lunch, true)], "with its files");

    let original = Original {
        text: Some("Hey!".to_owned()),
        files: vec![file("menu.txt")],
        missing: vec!["map.pdf".to_owned()],
        ..Original::default()
    };
    read(&mut host, id, original);
    let (_, writing, asking) = only(&host);
    assert_eq!(writing.unwrap().draft.files, [file("menu.txt")]);
    let Some(Asking::Alert(Alert { title, message, .. })) = asking else { panic!("an alert") };
    assert_eq!(title, "Forward Incomplete");
    assert_eq!(
        message,
        "Couldn’t attach “map.pdf” from the original message. Check your connection, then forward it again."
    );
}

#[test]
fn nothing_to_answer_opens_nothing() {
    let mut host = Host::new();
    assert!(!open(&mut host, Request::Answer(MessageId(999_999), Answer::Reply)));
    assert!(!open(&mut host, Request::Edit(MessageId(999_999))));
    assert!(host.dock.is_empty());
}

#[test]
fn a_draft_kept_here_opens_at_once_and_once() {
    let mut host = Host::new();
    let mut draft = Draft::start(DraftId::new("D-9"), &Prefill::default(), host.store.account(fixture::WORK).unwrap());
    draft.subject = "Plan".to_owned();
    let kept = host.store.save_draft(draft.clone(), None, fixture::stamp(fixture::DAY0)).unwrap();

    assert!(open(&mut host, Request::Edit(kept)));
    let (_, writing, _) = only(&host);
    assert_eq!(writing.unwrap().draft, draft);
    assert_eq!(writing.unwrap().filed, Some(kept));
    assert!(host.reads.is_empty());

    open(&mut host, Request::Edit(kept));
    assert_eq!(host.dock.composers().len(), 1, "the composer writing it comes forward");
}

#[test]
fn a_draft_written_elsewhere_is_taken_up_once_read() {
    let mut host = Host::new();
    let elsewhere = message(&host.store, "lunch-re@example.com");
    assert!(open(&mut host, Request::Edit(elsewhere)));
    let id = only(&host).0;
    assert_eq!(host.reads, [(id, elsewhere, true)]);

    read(&mut host, id, Original { text: Some("Friday works! 12:00?".to_owned()), ..Original::default() });
    let (_, writing, asking) = only(&host);
    let writing = writing.unwrap();
    assert_eq!(writing.filed, Some(elsewhere));
    assert_eq!(writing.draft.text, "Friday works! 12:00?");
    assert_eq!(writing.draft.signature, None);
    assert!(asking.is_none());
    assert!(open(&mut host, Request::Edit(elsewhere)));
    assert_eq!(host.dock.composers().len(), 1);
}

#[test]
fn a_draft_written_elsewhere_goes_as_it_is_sent_from_an_account_that_keeps_none() {
    let mut host = Host::new();
    let elsewhere = message(&host.store, "lunch-re@example.com");
    open(&mut host, Request::Edit(elsewhere));
    let id = only(&host).0;
    read(&mut host, id, Original { text: Some("Friday works!".to_owned()), ..Original::default() });
    let unlisted = crate::tests::added(&mut host, 9, false);
    let account = host.store.account(unlisted).expect("added").clone();
    let writing = host.dock.writing_mut(id).expect("writing");
    writing.send_from(&account, &account.email, 0.0);

    crate::leaving::send(&mut host, id);
    assert_eq!(host.sent.len(), 1);
    assert!(host.store.message(elsewhere).is_none(), "the draft it was is no draft any more");
}

#[test]
fn a_draft_written_elsewhere_keeps_the_pictures_its_page_shows_as_files() {
    let mut host = Host::new();
    let elsewhere = message(&host.store, "lunch-re@example.com");
    open(&mut host, Request::Edit(elsewhere));
    let id = only(&host).0;
    let picture = InlineImage {
        content_id: "map@x".to_owned(),
        mime_type: "image/png".to_owned(),
        data: b"map".as_slice().into(),
    };
    let original = Original {
        text: Some("Here".to_owned()),
        html: Some("<p>Here</p><img src=\"cid:map@x\">".to_owned()),
        images: vec![picture],
        files: vec![file("menu.pdf")],
        ..Original::default()
    };
    read(&mut host, id, original);
    let writing = only(&host).1.expect("writing");
    let names: Vec<&str> = writing.draft.files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["menu.pdf", "image.png"], "saving it over the one written elsewhere loses none");
}

#[test]
fn what_a_draft_written_elsewhere_loses_is_said() {
    let mut host = Host::new();
    let elsewhere = message(&host.store, "lunch-re@example.com");
    open(&mut host, Request::Edit(elsewhere));
    let id = only(&host).0;
    read(
        &mut host,
        id,
        Original { text: Some("Hi".to_owned()), html: Some("<p>Hi</p>".to_owned()), ..Original::default() },
    );
    assert_eq!(alert_title(only(&host).2), Some("Formatting Not Kept"));

    let mut host = Host::new();
    open(&mut host, Request::Edit(elsewhere));
    let id = only(&host).0;
    read(
        &mut host,
        id,
        Original { text: Some("Hi".to_owned()), missing: vec!["a.txt".to_owned()], ..Original::default() },
    );
    assert_eq!(alert_title(only(&host).2), Some("Draft Incomplete"));
}

#[test]
fn a_draft_written_elsewhere_that_cant_be_read_starts_a_message_apart_from_it() {
    let mut host = Host::new();
    let elsewhere = message(&host.store, "lunch-re@example.com");
    open(&mut host, Request::Edit(elsewhere));
    let id = only(&host).0;
    read(&mut host, id, Original::default());
    let (_, writing, asking) = only(&host);
    assert_eq!(writing.unwrap().filed, None, "saving it leaves the one written elsewhere alone");
    assert_eq!(writing.unwrap().draft.account, fixture::PERSONAL);
    assert_eq!(alert_title(asking), Some("Draft Unavailable"));
}

#[test]
fn a_reading_for_a_composer_that_has_closed_is_dropped() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    open(&mut host, Request::Answer(lunch, Answer::Reply));
    let id = only(&host).0;
    host.dock.remove(id);
    read(&mut host, id, Original { text: Some("Hey!".to_owned()), ..Original::default() });
    assert!(host.dock.is_empty());
}

#[test]
fn names_are_listed_as_a_sentence_lists_them() {
    let names = |names: &[&str]| listed(&names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>());
    assert_eq!(names(&[]), "");
    assert_eq!(names(&["a"]), "“a”");
    assert_eq!(names(&["a", "b"]), "“a” and “b”");
    assert_eq!(names(&["a", "b", "c"]), "“a”, “b” and “c”");
}

#[test]
fn a_forward_encloses_the_original_as_it_was_written_with_its_pictures() {
    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    open(&mut host, Request::Answer(lunch, Answer::Forward));
    let id = only(&host).0;
    let logo = ore_core::InlineImage {
        content_id: "logo@x".to_owned(),
        mime_type: "image/png".to_owned(),
        data: Arc::from(&b"png"[..]),
    };
    let original = Original {
        text: Some("Hey!".to_owned()),
        html: Some("<p>Hey! <img src=\"cid:logo@x\"></p>".to_owned()),
        images: vec![logo.clone()],
        ..Original::default()
    };
    read(&mut host, id, original);
    let writing = only(&host).1.unwrap();
    let enclosure = writing.draft.enclosure.as_ref().unwrap();
    assert_eq!(enclosure.kind, ore_core::Enclosed::Forward);
    assert!(enclosure.head.starts_with("---------- Forwarded message ----------"));
    assert_eq!(enclosure.said, "Hey!");
    assert_eq!(enclosure.html.as_deref(), Some("<p>Hey! <img src=\"cid:logo@x\"></p>"));
    assert_eq!(enclosure.images, [logo]);
    assert!(!writing.draft.text.contains("Forwarded message"), "apart from what the person writes");
    assert!(writing.shows_enclosure, "a forward shows what it carries at once");
}

#[test]
fn a_draft_written_elsewhere_whose_file_cant_be_read_keeps_that_file() {
    let mut host = Host::new();
    let elsewhere = message(&host.store, "lunch-re@example.com");
    open(&mut host, Request::Edit(elsewhere));
    let id = only(&host).0;
    let original = Original {
        text: Some("Hi".to_owned()),
        files: vec![file("menu.pdf")],
        missing: vec!["contract.pdf".to_owned()],
        ..Original::default()
    };
    read(&mut host, id, original.clone());
    let (_, writing, asking) = only(&host);
    let writing = writing.expect("a copy of it");
    assert_eq!((writing.draft.files.len(), writing.filed), (1, None), "apart from the draft");
    let Some(Asking::Alert(said)) = asking else { panic!("an alert") };
    assert_eq!(said.title, "Draft Incomplete");
    assert!(said.message.contains("“contract.pdf”") && said.message.contains("stays in Drafts"), "{}", said.message);

    // The person writes a word; the pause after it keeps the copy.
    host.dock.writing_mut(id).unwrap().insert("Hello", 0.0);
    assert!(crate::poll(&mut host, 60.0), "kept");
    assert!(host.store.draft(elsewhere).is_none(), "the draft that holds contract.pdf stays as it is");
    assert!(host.store.message(elsewhere).is_some_and(|message| host.store.is_draft(message.id)));

    // Opened again, it is that draft that opens, whose file may have come meanwhile.
    open(&mut host, Request::Edit(elsewhere));
    let again = host.dock.composers().last().unwrap().id;
    assert_ne!(again, id);
    read(
        &mut host,
        again,
        Original { files: vec![file("menu.pdf"), file("contract.pdf")], missing: vec![], ..original },
    );
    assert_eq!(host.dock.writing(again).map(|writing| writing.filed), Some(Some(elsewhere)));
}

#[test]
fn messages_forwarded_as_files_are_kept_at_once() {
    let mut host = Host::new();
    assert!(open_with_files(&mut host, &Prefill::default(), vec![file("lunch.eml")]));
    assert_eq!(host.saves, 1);
    let id = only(&host).0;
    crate::leaving::close(&mut host, id);
    assert!(host.store.draft_message(&DraftId::new("D-1")).is_some(), "closed without a word more, it is in Drafts");
    assert_eq!(host.finished, [DraftId::new("D-1")], "and goes to its server");
}

#[test]
fn what_the_assistant_wrote_is_kept_at_once() {
    let mut host = Host::new();
    assert!(open_saying(&mut host, Request::New(Box::default()), "Shall we meet on Friday?".to_owned(), 0.0));
    assert_eq!(host.saves, 1);

    let mut host = Host::new();
    let lunch = message(&host.store, "lunch@example.org");
    assert!(open_saying(&mut host, Request::Answer(lunch, Answer::Reply), "Friday works.".to_owned(), 0.0));
    let id = only(&host).0;
    read(&mut host, id, Original { text: Some("Lunch?".to_owned()), ..Original::default() });
    assert_eq!(host.saves, 1);
}
