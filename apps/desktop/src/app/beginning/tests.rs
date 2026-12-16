use ore_core::{Selection, fixture};
use ore_feature_workspace::Stand;
use rune::Key;

use super::*;
use crate::testing::{click, command, demo, press, rows, scene, settle, window};

/// Ore with the assistant set up, in a new tab, home.
fn home() -> App {
    let app = scene("home");
    assert_eq!(panes(&app), [Shows::Page]);
    app
}

/// What the tab that shows has side by side.
fn panes(app: &App) -> Vec<Shows> {
    let panes = app.workspace.tab().panes().iter();
    panes.filter(|pane| pane.stand == Stand::Open).map(|pane| pane.shows).collect()
}

#[test]
fn what_is_begun_from_home_takes_its_place() {
    let begun = |quick| {
        let mut app = home();
        app.begin_from_home(quick, Vec::new());
        panes(&app)
    };
    assert_eq!(begun(Quick::Chat), [Shows::Chat]);
    assert_eq!(begun(Quick::Autopilot), [Shows::Autopilot]);
    assert!(matches!(begun(Quick::Compose)[..], [Shows::Draft(_)]));
    assert!(matches!(begun(Quick::Note)[..], [Shows::Note(_)]));
}

#[test]
fn begun_beside_an_open_message_it_stands_beside_it() {
    let mut app = demo();
    app.open_scope(Scope::AllInboxes);
    let first = rows(&app)[0];
    app.open_message(first);
    app.begin_from_home(Quick::Note, Vec::new());
    assert!(matches!(panes(&app)[..], [Shows::List, Shows::Page, Shows::Note(_)]));
}

#[test]
fn an_event_begins_in_the_calendar() {
    let mut app = home();
    app.begin_from_home(Quick::Schedule, Vec::new());
    assert_eq!(app.half(), Half::Calendar);
}

#[test]
fn a_question_about_nothing_added_is_about_the_newest_mail() {
    let mut app = home();
    app.ask_from_home("What needs me today?", Vec::new());
    assert_eq!(panes(&app), [Shows::Chat]);
    assert!(!app.read_for_assistant().is_empty(), "there is mail to answer from");
}

#[test]
fn what_needs_the_assistant_has_it_set_up_first_and_leaves_home_as_it_was() {
    let mut app = demo();
    app.new_tab();
    app.ask_from_home("What needs me today?", Vec::new());
    assert!(app.settings.is_open());
    assert_eq!(panes(&app), [Shows::Page]);
}

#[test]
fn a_search_from_home_finds_in_all_mail_in_its_place() {
    let mut app = home();
    app.search_from_home("reader");
    assert_eq!(panes(&app), [Shows::List]);
    assert_eq!(app.scope, Scope::AllMail);
    assert_eq!(message_list::searched(&app), "reader");
}

#[test]
fn an_answer_is_drafted_beside_the_conversation_it_is_to() {
    let mut app = home();
    let message = app.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    app.begin_from_home(Quick::Reply, vec![Source::Conversation(message)]);
    assert_eq!(app.selection.open(), Some(message));
    assert_eq!(panes(&app), [Shows::Page, Shows::Chat]);
}

#[test]
fn following_up_puts_the_conversation_off_until_then() {
    let mut app = demo();
    app.open_scope(Scope::Mailbox(fixture::WORK_INBOX));
    let message = rows(&app)[0];
    let until = ore_ui::format::now() + std::time::Duration::from_secs(86_400);
    app.follow_up_at(message, until);
    assert!(!rows(&app).contains(&message), "it left the Inbox");
    assert!(app.store.messages_in(Scope::Snoozed).contains(&message));
    assert_eq!(app.selection, Selection::None);
}

#[test]
fn what_the_autopilot_suggests_is_done_once_approved_and_taken_back_at_once() {
    let (mut rt, woken) = window(scene("autopilot-suggested"));
    settle(&mut rt, &woken);
    let filed = |app: &App| {
        let mail = app.store.messages_in(Scope::AllMail).to_vec();
        let as_it_is = |id: MessageId| app.store.message(id).map(|it| (id, it.mailboxes.clone(), it.flags));
        mail.into_iter().filter_map(as_it_is).collect::<Vec<_>>()
    };
    let before = filed(&rt.state);
    assert!(rt.find("autopilot-approve").is_some(), "it waits for the person");

    click(&mut rt, &woken, "autopilot-approve");
    let after = filed(&rt.state);
    assert_ne!(after, before);
    let trash = [fixture::PERSONAL_TRASH, fixture::WORK_TRASH];
    let trashed = |mail: &[(MessageId, Vec<ore_core::MailboxId>, ore_core::Flags)]| {
        mail.iter().filter(|(_, mailboxes, _)| mailboxes.iter().any(|id| trash.contains(id))).count()
    };
    assert_eq!(trashed(&after), trashed(&before), "nothing is thrown away");

    press(&mut rt, Key::Command('z'), command());
    settle(&mut rt, &woken);
    assert_eq!(filed(&rt.state), before, "all of it, in one");
}
