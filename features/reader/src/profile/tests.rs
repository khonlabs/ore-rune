use ore_core::selection::{self, Effect, Event};
use ore_core::{Action, Document, MailIntent, MailStore, MessageId, Scope, Timestamp, fixture};
use ore_ui::{Contrast, format};
use rune::{Cx, El, ElementInfo, Env, Runtime};

use super::*;
use crate::tests::{Host, host_reading, settle};

/// The profile alone, as the host stands it beside the reader.
fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard);
    rune_kit::root(col().w(400.0).children(profile(host, scheme)), Vec::new())
}

/// The profile beside `open`, open in the reader on `store`.
fn beside(store: MailStore, scope: Scope, open: MessageId) -> Runtime<Host> {
    let host = host_reading(store, scope, open, Document::default());
    let mut rt = Runtime::new(host, view, (400.0, 600.0), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// The profile beside the newest message of the demo's inboxes, and that message.
fn demo() -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::AllInboxes)[0];
    (beside(store, Scope::AllInboxes, open), open)
}

fn find(rt: &Runtime<Host>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(key))
}

fn said(rt: &Runtime<Host>, key: &str) -> String {
    find(rt, key).and_then(|element| element.text).unwrap_or_else(|| panic!("{key} says something"))
}

fn label(rt: &Runtime<Host>, key: &str) -> String {
    find(rt, key).and_then(|element| element.label).unwrap_or_else(|| panic!("{key} is named"))
}

#[test]
fn it_shows_who_the_open_message_is_from_and_since_when_they_write() {
    let (rt, open) = demo();
    let store = &rt.state.store;
    let from = &store.message(open).expect("the open message").from;
    let held = Correspondence::with(store, &from.email);

    assert_eq!(said(&rt, "reader-profile-name"), from.display_name());
    assert_eq!(said(&rt, "reader-profile-address"), from.email);
    let since = format::month(held.since.expect("they wrote"));
    assert_eq!(said(&rt, "reader-profile-since"), format!("Writing since {since}"));
    assert_eq!(label(&rt, "reader-profile"), format!("From {}", from.display_name()));
}

#[test]
fn it_counts_what_the_person_keeps_of_their_mail() {
    let (rt, open) = demo();
    let store = &rt.state.store;
    let held = Correspondence::with(store, &store.message(open).expect("the open message").from.email);
    assert!(held.messages > 1, "the demo's newest sender wrote more than once");

    assert_eq!(label(&rt, "reader-profile-messages"), format!("{} Messages", held.messages));
    assert_eq!(label(&rt, "reader-profile-unread"), format!("{} Unread", held.unread));
    assert_eq!(label(&rt, "reader-profile-files"), format!("{} With files", held.with_files));
}

#[test]
fn the_counts_follow_the_mail_as_it_changes() {
    let (mut rt, open) = demo();
    let email = rt.state.store.message(open).expect("the open message").from.email.clone();
    let before = Correspondence::with(&rt.state.store, &email);

    rt.update(|host, _| {
        host.store.apply(&MailIntent::new(Action::Trash, [open]), Timestamp::UNIX_EPOCH).unwrap();
    });
    settle(&mut rt);

    let left = before.messages - 1;
    let counts = if left == 1 { "Message" } else { "Messages" };
    assert_eq!(label(&rt, "reader-profile-messages"), format!("{left} {counts}"));
}

#[test]
fn the_button_lists_all_their_mail() {
    let (mut rt, open) = demo();
    let from = rt.state.store.message(open).expect("the open message").from.clone();
    let first = from.display_name().split_whitespace().next().expect("a name").to_owned();
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(&*format!("All mail from {first}"))));

    rt.click("reader-profile-all");
    settle(&mut rt);

    assert_eq!(rt.state.shown_from, [from.email]);
}

#[test]
fn a_message_the_person_wrote_shows_who_it_went_to() {
    let store = fixture::demo();
    let own = |email: &str| store.accounts().iter().any(|account| account.owns(email));
    let sent = store
        .messages_in(Scope::AllSent)
        .iter()
        .copied()
        .find(|&id| store.message(id).is_some_and(|m| m.to.iter().any(|to| !own(&to.email))))
        .expect("the demo has mail the person sent to someone");
    let to = store.message(sent).unwrap().to.iter().find(|to| !own(&to.email)).unwrap().clone();

    let rt = beside(store, Scope::AllSent, sent);

    assert_eq!(said(&rt, "reader-profile-address"), to.email);
}

#[test]
fn with_several_messages_chosen_or_none_open_there_is_no_one_to_show() {
    let (mut rt, open) = demo();
    let rows = rt.state.store.messages_in(Scope::AllInboxes).into_owned();
    assert!(find(&rt, "reader-profile").is_some());

    rt.update(|host, _| {
        assert_eq!(selection::step(&mut host.selection, Event::ExtendTo(rows[1]), &rows), Effect::Left);
    });
    settle(&mut rt);
    assert!(find(&rt, "reader-profile").is_none(), "several chosen");

    rt.update(|host, _| {
        assert_eq!(selection::step(&mut host.selection, Event::Choose(open), &rows), Effect::Opened(open));
        assert_eq!(selection::step(&mut host.selection, Event::Close, &rows), Effect::Left);
    });
    settle(&mut rt);
    assert!(find(&rt, "reader-profile").is_none(), "closed");
}
