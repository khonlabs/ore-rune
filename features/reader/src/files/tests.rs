use ore_core::{Attachment, Document, MailStore, fixture};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{Host, reading, settle, texts};

/// The message in `scope` with the file `name` open beside it: the message and the file's part.
fn reading_file(scope: ore_core::Scope, name: &str) -> (Runtime<Host>, MessageId, String) {
    let store = fixture::demo();
    let (message, part) = with_file(&store, scope, name);
    (reading(store, scope, message, Document::default()), message, part)
}

fn with_file(store: &MailStore, scope: ore_core::Scope, name: &str) -> (MessageId, String) {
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
    let (mut rt, message, part) = reading_file(ore_core::Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    let chip = chip_key(message, &part);
    let label = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&chip)).unwrap().label.unwrap();
    assert!(label.starts_with("Open sync-notes.pdf, "), "{label}");
    click(&mut rt, &chip);
    assert_eq!(rt.state.opened_files, [(message, part)]);
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn a_file_that_could_harm_the_person_opens_only_once_they_say_so() {
    let (mut rt, message, part) = reading_file(ore_core::Scope::Mailbox(fixture::WORK_SPAM), "claim-formfdp.html");
    let chip = chip_key(message, &part);
    click(&mut rt, &chip);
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

    click(&mut rt, &chip);
    click(&mut rt, "reader-file-open-anyway");
    assert_eq!(rt.state.opened_files, [(message, part)]);
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn the_save_button_saves_and_a_spinner_stands_in_for_it_while_it_does() {
    let (mut rt, message, part) = reading_file(ore_core::Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    let (save, busy) = (format!("{}-save", chip_key(message, &part)), format!("{}-busy", chip_key(message, &part)));
    click(&mut rt, &save);
    assert_eq!(rt.state.saved_files, [(message, part.clone())]);
    assert!(rt.state.opened_files.is_empty(), "saving opens nothing");

    rt.update(|host, _| {
        host.files.insert((message, part.clone()), FileState::Saving);
    });
    settle(&mut rt);
    assert!(rt.find(&save).is_none());
    assert!(rt.find(&busy).is_some());
    rt.update(|host, _| host.files.clear());
    settle(&mut rt);
    assert!(rt.find(&save).is_some());
}

#[test]
fn a_files_context_menu_opens_and_saves_it_too() {
    let (mut rt, message, part) = reading_file(ore_core::Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    let chip = chip_key(message, &part);
    let secondary_press = |rt: &mut Runtime<Host>| {
        let ([x, y, w, h], _) = rt.presented(&chip).unwrap();
        rt.secondary_down(x + w / 2.0, y + h / 2.0);
        rt.secondary_up(x + w / 2.0, y + h / 2.0);
        settle(rt);
    };
    secondary_press(&mut rt);
    assert!(rt.find("reader-file-menu-open").is_some());
    click(&mut rt, "reader-file-menu-save");
    assert_eq!(rt.state.saved_files, [(message, part.clone())]);
    assert!(rt.find("reader-file-menu-open").is_none(), "choosing closes the menu");

    secondary_press(&mut rt);
    click(&mut rt, "reader-file-menu-open");
    assert_eq!(rt.state.opened_files, [(message, part)]);
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn a_files_context_menu_gives_it_to_the_assistant_once_there_is_one_to_read_it() {
    let (mut rt, message, part) = reading_file(ore_core::Scope::Mailbox(fixture::RELEASE), "sync-notes.pdf");
    let chip = chip_key(message, &part);
    let secondary_press = |rt: &mut Runtime<Host>| {
        let ([x, y, w, h], _) = rt.presented(&chip).unwrap();
        rt.secondary_down(x + w / 2.0, y + h / 2.0);
        rt.secondary_up(x + w / 2.0, y + h / 2.0);
        settle(rt);
    };
    for offer in [ore_ai::Offer::Off, ore_ai::Offer::Unready] {
        rt.update(|host, _| host.assistant = crate::tests::offering(offer));
        secondary_press(&mut rt);
        assert!(rt.find("reader-file-menu-open").is_some());
        assert!(rt.find("reader-file-menu-assistant").is_none(), "{offer:?}");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        settle(&mut rt);
    }

    rt.update(|host, _| host.assistant = crate::tests::offering(ore_ai::Offer::Ready));
    secondary_press(&mut rt);
    click(&mut rt, "reader-file-menu-assistant");
    assert_eq!(rt.state.files_added_to_assistant, [(message, part)]);
    assert!(rt.find("reader-file-menu-open").is_none(), "choosing closes the menu");
    assert!(rt.state.opened_files.is_empty() && rt.state.saved_files.is_empty());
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
