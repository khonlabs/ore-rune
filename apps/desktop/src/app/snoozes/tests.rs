use std::time::Duration;

use ore_core::{Action, MailIntent, MessageId, Scope, Selection, fixture};
use ore_ui::format;
use rune::Runtime;

use crate::App;
use crate::testing::{self, click, reading, rows, settle, told, window};

fn in_inbox(app: &App, message: MessageId) -> bool {
    app.store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX)).contains(&message)
}

fn read(app: &App, message: MessageId) -> bool {
    app.store.message(message).is_some_and(|m| m.is_read())
}

/// The personal inbox open in a window, its first message read.
fn open() -> (Runtime<App>, std::sync::mpsc::Receiver<()>, MessageId) {
    let (app, first) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (rt, woken) = window(app);
    (rt, woken, first)
}

#[test]
fn snoozing_from_the_toolbar_sets_the_message_aside_says_until_when_and_undo_brings_it_back() {
    let (mut rt, woken, first) = open();
    click(&mut rt, &woken, "reader-snooze");
    click(&mut rt, &woken, "reader-snooze-tomorrow");

    let until = rt.state.store.snoozed_until(first).expect("snoozed");
    let said = format!("Snoozed until {}", format::coming(until, format::now()));
    assert_eq!(told(&rt).iter().map(|(_, said)| said.clone()).collect::<Vec<_>>(), [said]);
    assert!(!in_inbox(&rt.state, first));
    assert!(!testing::rows(&rt.state).contains(&first), "out of the list");
    assert_eq!(rt.state.store.messages_in(Scope::Snoozed).to_vec(), [first]);

    let (id, _) = told(&rt)[0].clone();
    click(&mut rt, &woken, &format!("notice-{id}-undo"));
    assert!(in_inbox(&rt.state, first));
    assert_eq!(rt.state.store.snoozed_until(first), None);
    assert!(rt.state.store.messages_in(Scope::Snoozed).is_empty());
}

#[test]
fn snoozed_mail_comes_back_to_the_inbox_unread_at_its_time() {
    let (mut rt, woken, first) = open();
    rt.update(|app, _| {
        let until = format::now() + Duration::from_millis(500);
        app.perform(MailIntent::new(Action::Snooze { until }, [first]));
    });
    settle(&mut rt, &woken);
    assert!(!in_inbox(&rt.state, first), "set aside");

    std::thread::sleep(Duration::from_millis(550));
    rt.frame(1.0);
    settle(&mut rt, &woken);
    assert!(in_inbox(&rt.state, first), "back");
    assert!(!read(&rt.state, first), "unread, as new");
    assert_eq!(rt.state.store.snoozed_until(first), None);
    assert!(rows(&rt.state).contains(&first));
}

#[test]
fn a_snooze_coming_due_on_the_open_message_opens_nothing_in_its_place() {
    let mut app = testing::demo();
    app.open_scope(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let snoozed = [rows(&app)[0], rows(&app)[1]];
    let soon = format::now() + Duration::from_millis(500);
    for (message, until) in [(snoozed[0], soon), (snoozed[1], soon + Duration::from_secs(3600))] {
        app.store.apply(&MailIntent::one(Action::Snooze { until }, message), format::now()).unwrap();
        app.store.apply(&MailIntent::one(Action::MarkRead(false), message), format::now()).unwrap();
    }
    app.open_scope(Scope::Snoozed);
    app.open_message(snoozed[0]);
    let (mut rt, woken) = window(app);

    std::thread::sleep(Duration::from_millis(550));
    rt.frame(1.0);
    settle(&mut rt, &woken);
    assert!(in_inbox(&rt.state, snoozed[0]), "back");
    assert_eq!(rt.state.selection, Selection::Closed(snoozed[1]), "the list keeps its place");
    assert!(!read(&rt.state, snoozed[1]), "nothing opened, so nothing read");
}
