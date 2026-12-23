use ore_core::{Category, MailboxId, Undo, fixture};

use super::*;
use crate::app::history::{Change, History};

/// Two changes to report, as the history names them.
fn changes() -> (ChangeId, ChangeId) {
    let mut history = History::default();
    (history.record(Change::Mail(Undo::default())), history.record(Change::Mail(Undo::default())))
}

fn changed(what: &str, change: ChangeId) -> Notice {
    Notice::Changed { what: what.to_owned(), change }
}

fn shown(notices: &Notices) -> Vec<Notice> {
    notices.showing().map(|(_, notice)| notice.clone()).collect()
}

#[test]
fn a_change_shows_from_the_next_poll_and_closes_on_its_own_a_problem_stays() {
    let (archived, _) = changes();
    let mut notices = Notices::default();
    notices.say(changed("Archived", archived));
    notices.say(Notice::Problem("Couldn’t save your changes.".to_owned()));
    assert!(shown(&notices).is_empty(), "nothing shows before the poll");

    assert!(notices.poll(10.0, true));
    assert_eq!(shown(&notices).len(), 2);
    assert_eq!(notices.next_due(), Some(10.0 + CHANGE_SECS));
    assert!(!notices.poll(17.0, true), "nothing changed");
    assert!(notices.poll(10.0 + CHANGE_SECS, true));
    assert_eq!(shown(&notices), [Notice::Problem("Couldn’t save your changes.".to_owned())]);
    assert_eq!(notices.next_due(), None, "a problem waits for the person");
    let (problem, _) = notices.showing().next().unwrap();
    notices.dismiss(problem, 30.0);
    assert!(shown(&notices).is_empty());
}

#[test]
fn problems_that_come_up_together_are_all_told_of() {
    let problem = |why: &str| Notice::Problem(why.to_owned());
    let (archived, _) = changes();
    let mut notices = Notices::default();
    for why in ["Work is out of reach.", "Home refused a change.", "Work is out of reach."] {
        notices.say(problem(why));
    }
    notices.say(changed("Archived", archived));
    notices.poll(0.0, true);
    let together = problem("Work is out of reach. Home refused a change.");
    assert_eq!(shown(&notices), [together, changed("Archived", archived)]);
    notices.say(problem("Couldn’t save your changes."));
    notices.poll(1.0, true);
    assert_eq!(shown(&notices).len(), 2, "a later one takes their place");
}

#[test]
fn the_next_change_takes_the_place_of_the_last_and_its_time_starts_again() {
    let (archived, trashed) = changes();
    let mut notices = Notices::default();
    notices.say(changed("Archived", archived));
    notices.poll(0.0, true);
    notices.say(changed("Moved to Trash", trashed));
    assert!(notices.poll(5.0, true));
    assert_eq!(shown(&notices), [changed("Moved to Trash", trashed)]);
    assert_eq!(notices.next_due(), Some(5.0 + CHANGE_SECS));
}

#[test]
fn time_stands_still_while_the_pointer_rests_on_a_notice_or_the_window_is_hidden() {
    let (archived, _) = changes();
    let mut notices = Notices::default();
    notices.say(changed("Archived", archived));
    notices.poll(0.0, true);
    notices.hover(true, 2.0);
    assert!(!notices.poll(60.0, true));
    notices.hover(false, 60.0);
    // It had six seconds left, one of them at 65.
    assert!(!notices.poll(65.0, true));
    assert!(!notices.poll(65.0, false), "hidden, it waits");
    assert!(!notices.poll(600.0, false));
    assert!(!notices.poll(600.0, true));
    assert_eq!(notices.next_due(), Some(601.0));
    assert!(notices.poll(601.0, true));
    assert!(shown(&notices).is_empty());
}

#[test]
fn a_change_taken_back_takes_its_notice_with_it() {
    let (archived, trashed) = changes();
    let mut notices = Notices::default();
    notices.say(changed("Archived", archived));
    notices.poll(0.0, true);
    notices.withdraw(trashed, 1.0);
    assert_eq!(shown(&notices).len(), 1, "it reports another change");
    notices.withdraw(archived, 1.0);
    assert!(shown(&notices).is_empty());

    // Said and taken back within one frame, it never shows.
    notices.say(changed("Moved to Trash", trashed));
    notices.withdraw(trashed, 2.0);
    assert!(!notices.poll(2.0, true));
    assert!(shown(&notices).is_empty());
}

#[test]
fn a_notice_says_where_the_mail_went() {
    let store = fixture::demo();
    let said = |action: Action, count| what_changed(&store, &action, Counted::Messages(count));
    assert_eq!(said(Action::Archive, 1).as_deref(), Some("Archived"));
    assert_eq!(said(Action::Archive, 3).as_deref(), Some("Archived 3 messages"));
    assert_eq!(said(Action::Trash, 1).as_deref(), Some("Moved to Trash"));
    assert_eq!(said(Action::MarkJunk, 2).as_deref(), Some("Moved 2 messages to Junk"));
    assert_eq!(said(Action::MoveToInbox, 1).as_deref(), Some("Moved to Inbox"));
    let travel = Action::Move { to: fixture::TRAVEL_JAPAN, from: None };
    assert_eq!(said(travel, 1).as_deref(), Some("Moved to Japan 2027"));
    assert_eq!(said(Action::Move { to: MailboxId(404), from: None }, 1), None);
    assert_eq!(said(Action::Flag(true), 1), None, "a flag shows where it was set");
    assert_eq!(said(Action::DeleteForever, 1), None, "nothing to take back");
    assert_eq!(said(Action::Sort(Category::Promotions), 1).as_deref(), Some("Moved to Promotions"));

    // By conversation, the notice counts conversations, however many messages each holds.
    let conversations = |action: Action, count| what_changed(&store, &action, Counted::Conversations(count));
    assert_eq!(conversations(Action::Archive, 1).as_deref(), Some("Archived"));
    assert_eq!(conversations(Action::Archive, 2).as_deref(), Some("Archived 2 conversations"));
    assert_eq!(conversations(Action::Trash, 3).as_deref(), Some("Moved 3 conversations to Trash"));
}
