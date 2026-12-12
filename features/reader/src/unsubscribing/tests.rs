use ore_core::{Document, Unsubscribe};

use super::what_happens;
use crate::tests::{runtime, settle, texts};

#[test]
fn a_lists_message_offers_unsubscribe_beside_its_sender_and_asks_first() {
    let (mut rt, open) = runtime(Document::default());
    let button = format!("reader-message-{}-unsubscribe", open.0);
    assert!(rt.find(&button).is_none(), "mail that names no list has none");

    rt.update(|host, _| {
        host.unsubscribes.insert(open, Unsubscribe::OneClick("https://list.example/u".to_owned()));
    });
    settle(&mut rt);
    rt.click(&button);
    settle(&mut rt);
    assert!(rt.find("reader-unsubscribe-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("reader-unsubscribe-cancel"), "keeping on is the default");
    let sender = rt.state.store.message(open).unwrap().from.display_name().to_owned();
    assert!(texts(&rt).contains(&format!("Unsubscribe from {sender}?")));

    rt.click("reader-unsubscribe-cancel");
    settle(&mut rt);
    assert!(rt.find("reader-unsubscribe-dialog").is_none());
    assert!(rt.state.unsubscribed.is_empty());

    rt.click(&button);
    settle(&mut rt);
    rt.click("reader-unsubscribe-confirm");
    settle(&mut rt);
    assert_eq!(rt.state.unsubscribed, [open]);
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn the_question_says_what_unsubscribing_will_do() {
    let store = ore_core::fixture::demo();
    let message = store.message(store.messages_in(ore_core::Scope::AllMail)[0]).unwrap();
    let sender = message.from.display_name();
    let said = |way| what_happens(message, &way);
    assert!(said(Unsubscribe::OneClick("https://x.example/u".into())).contains(&format!("ask {sender} to stop")));
    assert!(said(Unsubscribe::Mail("mailto:x@x.example".into())).contains("send"));
    let page = said(Unsubscribe::Page("https://lists.example.com/u?id=1".into()));
    assert!(page.ends_with("lists.example.com."), "{page}");
}
