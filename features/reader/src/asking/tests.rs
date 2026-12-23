use ore_core::document::{ColorScheme, Href};
use ore_core::{Attachment, Document, Scope, Unsubscribe, fixture};
use rune::{PointerPress, Runtime, Tx};

use super::*;
use crate::tests::{Host, carrying, reading, settle};
use crate::triage::Command;
use crate::{files, menu, triage};

/// What the reader is asked, about the open message.
type Ask = fn(&mut Host, MessageId, &mut Tx);

const SIZE: (f32, f32) = (900.0, 700.0);

fn at() -> PointerPress {
    PointerPress { x: 40.0, y: 40.0 }
}

/// The reader following what its store holds now: whether that ended what it asked.
fn follow(rt: &mut Runtime<Host>) -> bool {
    let mut ended = false;
    rt.update(|host, _| ended = follow_store(host));
    settle(rt);
    ended
}

/// The message goes, and all its account's mail with it.
fn gone(rt: &mut Runtime<Host>, message: MessageId) {
    rt.update(|host, _| {
        let account = host.store.message(message).unwrap().account;
        host.store.remove_account(account).unwrap();
    });
}

/// `ask` has the reader ask about the open message, in labelled mail with a file.
fn asked(ask: Ask) -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let scope = Scope::Mailbox(fixture::WORK_INBOX);
    let open = store.messages_in(scope)[0];
    let mut rt = reading(store, scope, open, Document::default());
    rt.update(|host, _| {
        host.store.read_files(open, vec![page("2")]).unwrap();
        host.unsubscribes.insert(open, Unsubscribe::Mail("mailto:leave@x.example".to_owned()));
    });
    rt.update(|host, tx| ask(host, open, tx));
    settle(&mut rt);
    assert!(rt.state.reader.is_asking(), "it asks");
    (rt, open)
}

fn page(part: &str) -> Attachment {
    Attachment {
        part: part.to_owned(),
        name: "statement.html".to_owned(),
        mime_type: "text/html".to_owned(),
        size: 1,
        ..Attachment::default()
    }
}

#[test]
fn whatever_the_reader_asks_ends_with_the_message_it_is_about_and_not_before() {
    let asks: [(&str, Ask); 10] = [
        ("a link", |host, open, tx| {
            let href = Href::parse("https://192.168.0.1/login").unwrap();
            crate::follow_link(host, open, ColorScheme::Light, &href, tx);
        }),
        ("a file", |host, open, tx| files::open(host, open, "2", tx)),
        ("moving", |host, _, _| assert!(triage::ask(host, Command::MoveTo))),
        ("labels", |host, _, _| assert!(triage::ask(host, Command::LabelAs))),
        ("snoozing", |host, _, _| assert!(triage::ask(host, Command::Snooze))),
        ("snoozing a row", |host, open, _| crate::open_snooze_menu(host, open, at())),
        ("a row's menu", |host, open, _| menu::open_menu(host, open, at())),
        ("a message's menu", |host, open, _| menu::open_on_message(host, open, None, at())),
        ("deleting", |host, open, _| host.reader.asking = Some(Asking::DeleteForever(vec![open]))),
        ("a list", |host, open, _| host.reader.asking = Some(Asking::Unsubscribe(open))),
    ];
    for (what, ask) in asks {
        let (mut rt, open) = asked(ask);
        assert!(!follow(&mut rt) && rt.state.reader.is_asking(), "{what}: its message is there");
        gone(&mut rt, open);
        assert!(follow(&mut rt), "{what}: its message is gone");
        assert!(!rt.state.reader.is_asking(), "{what}: nothing waits on a question no one sees");
        assert!(!follow(&mut rt), "{what}: and that is the end of it");
    }
}

#[test]
fn what_the_reader_asks_goes_on_about_the_message_that_took_the_place_of_its_own() {
    let [was, is, other] = [1, 2, 3].map(MessageId);
    let store = fixture::demo();
    let mut rt = reading(store, Scope::AllInboxes, was, Document::default());
    rt.update(|host, _| {
        menu::open_menu(host, was, at());
        host.reader.rename(|message| if message == was { is } else { message });
    });
    assert_eq!(rt.state.reader.menu_messages(), [is]);

    let mut asking = Asking::DeleteForever(vec![other, was]);
    asking.rename(|message| if message == was { is } else { message });
    assert_eq!(asking, Asking::DeleteForever(vec![other, is]));
}

#[test]
fn a_files_menu_and_a_question_about_it_end_once_its_message_no_longer_has_it() {
    for menu in [true, false] {
        let (mut rt, message) = carrying(vec![page("2")], SIZE);
        match menu {
            true => crate::tests::secondary_press(&mut rt, &format!("reader-file-{}-2", message.0)),
            false => rt.click(&format!("reader-file-{}-2", message.0)),
        }
        settle(&mut rt);
        assert!(!follow(&mut rt) && rt.state.reader.is_asking(), "as a menu: {menu}");

        rt.update(|host, _| host.store.read_files(message, Vec::new()).unwrap());
        assert!(follow(&mut rt), "as a menu: {menu}");
        assert!(rt.find("reader-file-check-dialog").is_none() && rt.find("reader-file-menu-open").is_none());
    }
}
