use ore_core::{Attachment, Document, MailStore, Scope, fixture};
use rune::Runtime;

use super::*;
use crate::files::file_key;
use crate::tests::{Host, reading, settle, texts};

/// The message in `scope` with the file `name` open beside it: the message and the file's part.
fn reading_file(scope: Scope, name: &str) -> (Runtime<Host>, MessageId, String) {
    let store = fixture::demo();
    let (message, part) = with_file(&store, scope, name);
    (reading(store, scope, message, Document::default()), message, part)
}

fn with_file(store: &MailStore, scope: Scope, name: &str) -> (MessageId, String) {
    store
        .messages_in(scope)
        .iter()
        .find_map(|&id| {
            let file = store.message(id)?.attachments.listed().iter().find(|file| file.name == name)?;
            Some((id, file.part.clone()))
        })
        .expect("the demo has the file")
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn file(name: &str, mime_type: &str, sent_as: Option<&str>) -> Attachment {
    Attachment {
        part: "2".into(),
        name: name.into(),
        sent_as: sent_as.map(str::to_owned),
        mime_type: mime_type.into(),
        size: 1,
        content_id: None,
        inline: false,
    }
}

#[test]
fn a_file_that_is_what_it_says_opens_when_pressed() {
    let (mut rt, message, part) = reading_file(Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    click(&mut rt, &file_key(message, &part));
    assert_eq!(rt.state.opened_files, [(message, part)]);
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn a_file_that_could_harm_the_person_opens_only_once_they_say_so() {
    let (mut rt, message, part) = reading_file(Scope::Mailbox(fixture::WORK_SPAM), "claim-formfdp.html");
    let tile = file_key(message, &part);
    click(&mut rt, &tile);
    assert!(rt.state.opened_files.is_empty(), "nothing opens before the person says so");
    assert!(rt.find("reader-file-check-dialog").is_some());
    let shown = texts(&rt);
    for line in [
        "“claim-formfdp.html” isn’t the kind of file the sender says it is.",
        "The sender labelled it a PDF document, but its extension .html opens it as a web page.",
        "The sender named it “claim-form[U+202E]fdp.html”.",
        "Open it only if you trust the sender and were expecting this file.",
    ] {
        assert!(shown.iter().any(|text| text == line), "{line}");
    }

    click(&mut rt, "reader-file-cancel");
    assert!(rt.find("reader-file-check-dialog").is_none());
    assert!(rt.state.opened_files.is_empty());

    click(&mut rt, &tile);
    click(&mut rt, "reader-file-open-anyway");
    assert_eq!(rt.state.opened_files, [(message, part)]);
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn each_risk_says_what_the_file_is_and_what_to_weigh() {
    let script = file("Invoice.jar", "application/pdf", None);
    assert_eq!(
        reasons(FileRisk::RunsCode, &script),
        [
            "“Invoice.jar” can run code or open another app.",
            "Its extension is .jar (a Java program).",
            "Open it only if you trust the sender and were expecting this file.",
        ]
    );
    let page = file("statement.htm", "text/html", Some("statement[U+200B].htm"));
    assert_eq!(
        reasons(FileRisk::OpensInBrowser, &page),
        [
            "“statement.htm” opens as a web page in your browser.",
            "A page opened from this computer can look like any site, a sign-in form included. Don’t enter a \
             password or card number in it.",
            "The sender named it “statement[U+200B].htm”.",
            "Open it only if you trust the sender and were expecting this file.",
        ]
    );
}
