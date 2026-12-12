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
