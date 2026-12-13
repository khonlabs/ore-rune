use ore_core::{Document, MailboxRole, Scope, fixture};
use rune::{Mods, Runtime};

use crate::tests::{Host, reading, settle, type_key};
use crate::triage::{Command, run};

/// The first message `scope` lists, open beside it.
fn open_first(scope: Scope) -> (Runtime<Host>, ore_core::MessageId) {
    let store = fixture::demo();
    let first = store.messages_in(scope)[0];
    (reading(store, scope, first, Document::default()), first)
}

#[test]
fn the_toolbars_snooze_offers_the_times_of_the_day_and_picking_one_sets_the_message_aside() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    rt.click("reader-snooze");
    settle(&mut rt);
    assert!(rt.state.reader.is_asking());
    // Each time offered today, which depends on the day: on a Sunday, next week is tomorrow.
    let offered = ore_core::later::Snooze::offered(ore_ui::format::now(), &ore_ui::format::zone());
    assert!(offered.iter().any(|(snooze, _)| *snooze == ore_core::later::Snooze::Tomorrow));
    for (snooze, _) in offered {
        let key = format!("reader-snooze-{}", super::key(snooze));
        assert!(rt.find(&key).is_some(), "{key} is offered");
    }

    rt.click("reader-snooze-tomorrow");
    settle(&mut rt);
    assert!(!rt.state.reader.is_asking(), "the menu closed");
    let store = &rt.state.store;
    assert!(store.snoozed_until(open).is_some());
    let message = store.message(open).unwrap();
    assert!(
        !message.mailboxes.iter().any(|&m| store.mailbox(m).is_some_and(|m| m.role == MailboxRole::Inbox)),
        "it left the inbox"
    );
}

#[test]
fn b_opens_snooze_with_single_keys_as_gmail_has_it() {
    let (mut rt, _) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    rt.update(|host, _| host.single_keys = true);
    settle(&mut rt);
    assert!(type_key(&mut rt, 'b'));
    settle(&mut rt);
    assert!(rt.find("reader-snooze-tomorrow").is_some());
    rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn mail_thrown_away_is_not_snoozed() {
    let (mut rt, _) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    rt.update(|host, tx| {
        run(host, Command::Trash, tx);
    });
    settle(&mut rt);
    assert!(rt.find("reader-snooze").is_none());
    let mut ran = true;
    rt.update(|host, tx| ran = run(host, Command::Snooze, tx));
    assert!(!ran);
}
