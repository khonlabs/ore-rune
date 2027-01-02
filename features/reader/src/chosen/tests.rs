use ore_core::selection::{self, Event};
use ore_core::{Action, Document, MailIntent, Scope, fixture};
use rune::Runtime;

use super::*;
use crate::tests::{Host, reading};

/// Every message of all inboxes chosen.
fn all() -> Runtime<Host> {
    let store = fixture::demo();
    let open = store.messages_in(Scope::AllInboxes)[0];
    let mut rt = reading(store, Scope::AllInboxes, open, Document::default());
    rt.update(|host, _| {
        let rows = host.rows().to_vec().into();
        let _effect = selection::step(&mut host.selection, Event::All, &rows);
    });
    rt
}

#[test]
fn what_is_chosen_is_worked_out_once_until_it_or_the_mail_changes() {
    let mut rt = all();
    let before = standing(&rt.state);
    assert_eq!(before.messages, rt.state.store.messages_in(Scope::AllInboxes), "newest first");
    assert!(offer(&rt.state, Command::MarkRead(true)).enabled);
    assert!(Rc::ptr_eq(&before, &standing(&rt.state)), "nothing changed");

    rt.update(|host, _| {
        let all = MailIntent::new(Action::MarkRead(true), host.selection.messages());
        host.store.apply(&all, ore_ui::format::now()).unwrap();
    });
    assert!(!offer(&rt.state, Command::MarkRead(true)).enabled, "all read since");

    let (newest, next) = (before.messages[0], before.messages[1]);
    assert_eq!(super::newest(&rt.state).map(|message| message.id), Some(newest));
    rt.update(|host, _| {
        let rows = host.rows().to_vec().into();
        let _effect = selection::step(&mut host.selection, Event::Toggle(newest), &rows);
    });
    assert_eq!(super::newest(&rt.state).map(|message| message.id), Some(next), "the newest taken out");
}
