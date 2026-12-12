use ore_core::{Discarded, MessageId, Scope, Selection};
use rune::Mods;

use super::*;
use crate::rows;
use crate::tests::{click_row, window};

/// Moves the pointer over `key`'s element and presses it.
fn press(rt: &mut rune::Runtime<crate::tests::Host>, key: &str) {
    rt.click(key);
    rt.frame(1.0 / 60.0);
}

fn key(message: MessageId, part: &str) -> String {
    format!("message-{}-{part}", message.0)
}

#[test]
fn kept_mail_offers_archive_and_trash_and_mail_thrown_away_the_way_back() {
    let acts = |discarded, read| buttons(discarded, read).map(|(_, _, _, act)| act);
    assert_eq!(acts(None, false), [RowAct::Archive, RowAct::Trash, RowAct::MarkRead(true)]);
    assert_eq!(acts(Some(Discarded::Junk), true), [RowAct::MoveToInbox, RowAct::Trash, RowAct::MarkRead(false)]);
    let in_trash = buttons(Some(Discarded::Trash), true).map(|(_, _, label, _)| label);
    assert_eq!(in_trash, ["Move to Inbox", "Delete Forever…", "Mark as Unread"]);
}

#[test]
fn a_rows_buttons_act_on_it_alone_and_leave_what_is_chosen() {
    let mut rt = window(Scope::AllInboxes);
    let ids = rows(&rt.state);
    click_row(&mut rt, ids[0], Mods::default());
    press(&mut rt, &key(ids[2], "archive"));
    press(&mut rt, &key(ids[1], "read"));
    press(&mut rt, &key(ids[3], "flag"));
    let read = rt.state.store.message(ids[1]).unwrap().is_read();
    assert_eq!(
        rt.state.acts,
        [(ids[2], RowAct::Archive), (ids[1], RowAct::MarkRead(!read)), (ids[3], RowAct::ToggleFlag)]
    );
    assert_eq!(*rt.state.selection(), Selection::One(ids[0]), "the open message stays open");
}

#[test]
fn a_press_on_a_face_checks_its_row_and_a_tick_takes_the_faces_place() {
    let mut rt = window(Scope::AllInboxes);
    let ids = rows(&rt.state);
    click_row(&mut rt, ids[0], Mods::default());
    press(&mut rt, &key(ids[2], "check"));
    assert_eq!(rt.state.selection().messages().collect::<Vec<_>>(), [ids[2]]);
    assert_eq!(rt.state.selection().open(), None, "checking opens nothing");
    press(&mut rt, &key(ids[4], "check"));
    assert_eq!(rt.state.selection().len(), 2);
    press(&mut rt, &key(ids[2], "check"));
    assert_eq!(rt.state.selection().messages().collect::<Vec<_>>(), [ids[4]], "a second press unchecks");
}

#[test]
fn a_conversations_row_names_who_wrote_and_how_many_messages_it_holds() {
    let mut rt = window(Scope::AllMail);
    rt.update(|host, _| host.conversations = true);
    rt.frame(1.0 / 60.0);
    let ids = rows(&rt.state);
    let row = *ids.iter().find(|id| rt.state.store.conversation_at(**id).len() > 1).expect("a conversation");
    let count = rt.state.store.conversation_at(row).len();
    let shown = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&key(row, "count"))).and_then(|e| e.text);
    assert_eq!(shown, Some(count.to_string()));
    assert!(crate::stood_for(&rt.state, [row]).len() == count, "and stands for them all");
}

#[test]
fn a_kept_rows_clock_opens_snooze_under_it_and_mail_thrown_away_has_none() {
    let mut rt = window(Scope::AllInboxes);
    let ids = rows(&rt.state);
    press(&mut rt, &key(ids[1], "snooze"));
    assert_eq!(rt.state.snooze_menu.map(|(row, _)| row), Some(ids[1]));

    let mut rt = window(Scope::Mailbox(ore_core::fixture::PERSONAL_TRASH));
    let ids = rows(&rt.state);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(&key(ids[0], "snooze")).is_none());
}

#[test]
fn gmails_rows_carry_an_importance_marker_that_turns_it_over_and_folders_none() {
    let mut rt = window(Scope::Mailbox(ore_core::fixture::WORK_IMPORTANT));
    let important = rows(&rt.state)[0];
    assert!(rt.find(&key(important, "important")).is_some());
    press(&mut rt, &key(important, "important"));
    assert_eq!(rt.state.acts, [(important, RowAct::ToggleImportant)]);

    let rt = window(Scope::Mailbox(ore_core::fixture::PERSONAL_INBOX));
    assert!(rt.find(&key(rows(&rt.state)[0], "important")).is_none(), "IMAP folders mark no importance");
}
