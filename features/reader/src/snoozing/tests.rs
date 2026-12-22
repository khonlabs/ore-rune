use ore_core::{Document, MailboxRole, Scope, fixture};
use rune::{Mods, Runtime};

use crate::tests::{Host, answered, reading, settle, type_key};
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

/// By conversation, Snooze sets aside what is in the Inbox of the conversation too, however it is
/// opened: `b`, the toolbar's button, the row's own and its menu.
#[test]
fn snoozing_a_conversation_from_its_reply_in_sent_takes_it_out_of_the_inbox() {
    type Open = fn(&mut Runtime<Host>, ore_core::MessageId);
    let ways: [(&str, Open); 4] = [
        ("reader-snooze-tomorrow", |rt, _| assert!(type_key(rt, 'b'))),
        ("reader-snooze-tomorrow", |rt, _| rt.click("reader-snooze")),
        ("reader-snooze-at-tomorrow", |rt, row| {
            rt.update(|host, _| crate::open_snooze_menu(host, row, rune::PointerPress { x: 200.0, y: 120.0 }));
        }),
        ("reader-menu-snooze-tomorrow", |rt, row| {
            rt.update(|host, _| crate::open_menu(host, row, rune::PointerPress { x: 200.0, y: 120.0 }));
            settle(rt);
            rt.click("reader-menu-snooze");
        }),
    ];
    for (tomorrow, open) in ways {
        let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_SENT));
        open(&mut rt, reply);
        settle(&mut rt);
        assert!(rt.find(tomorrow).is_some(), "{tomorrow}: the times are offered");
        rt.click(tomorrow);
        settle(&mut rt);
        let store = &rt.state.store;
        assert!(!store.message(received).unwrap().mailboxes.contains(&fixture::WORK_INBOX), "{tomorrow}");
        assert!(store.snoozed_until(received).is_some(), "{tomorrow}: until then");
        assert!(!rt.state.reader.is_asking());
    }
}
