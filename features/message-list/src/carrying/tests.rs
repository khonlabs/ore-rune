use ore_core::{MessageId, Scope, fixture};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::HELD;
use crate::tests::{Host, TAKER, click_row, rect, window_beside_taker};
use crate::{MessageListHost, row, rows};

/// The middle of the element keyed `key`.
pub(crate) fn middle(rt: &Runtime<Host>, key: &str) -> (f32, f32) {
    let [x, y, width, height] = rect(rt, key);
    (x + width / 2.0, y + height / 2.0)
}

/// Lets what shows come to rest: a row turns faint, and back, over a moment.
pub(crate) fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

/// Presses `message`'s row and carries it to the middle of what `over` keys, without letting go.
pub(crate) fn carry(rt: &mut Runtime<Host>, message: MessageId, over: &str) {
    let (x, y) = middle(rt, &row::key(message));
    let to = middle(rt, over);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 24.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to.0, to.1);
    settle(rt);
}

/// Lets go of what the pointer carries, over what `over` keys.
pub(crate) fn let_go(rt: &mut Runtime<Host>, over: &str) {
    let (x, y) = middle(rt, over);
    rt.pointer_up(x, y);
    settle(rt);
}

/// How faint `message`'s row shows.
fn opacity(rt: &Runtime<Host>, message: MessageId) -> f32 {
    let key = row::key(message);
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key)).expect("the row").opacity
}

#[test]
fn a_row_carried_out_of_the_list_is_let_go_on_what_takes_mail_and_chooses_nothing() {
    let mut rt = window_beside_taker(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&rt.state);
    click_row(&mut rt, ids[0], Mods::default());

    carry(&mut rt, ids[2], TAKER);
    assert!(rt.is_app_dragging());
    assert_eq!(opacity(&rt, ids[2]), HELD, "the row stays in its place, faint");
    assert_eq!(opacity(&rt, ids[0]), 1.0, "the chosen row isn’t carried with it");

    let_go(&mut rt, TAKER);
    assert_eq!(rt.state.taken, [vec![ids[2]]]);
    assert_eq!(opacity(&rt, ids[2]), 1.0);
    assert_eq!(rt.state.selection().open(), Some(ids[0]), "carrying a row doesn’t choose it");
}

#[test]
fn a_chosen_row_carries_every_chosen_row_with_it() {
    let mut rt = window_beside_taker(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&rt.state);
    click_row(&mut rt, ids[0], Mods::default());
    click_row(&mut rt, ids[2], Mods { shift: true, ..Mods::default() });

    carry(&mut rt, ids[1], TAKER);
    assert!(ids[..3].iter().all(|id| opacity(&rt, *id) == HELD));
    let_go(&mut rt, TAKER);

    let mut taken = rt.state.taken.concat();
    taken.sort_unstable();
    let mut chosen = ids[..3].to_vec();
    chosen.sort_unstable();
    assert_eq!(taken, chosen);
    assert_eq!(rt.state.selection().len(), 3, "they stay chosen");
}

#[test]
fn rows_let_go_where_nothing_takes_them_or_put_back_with_escape_go_nowhere() {
    let mut rt = window_beside_taker(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&rt.state);

    // Over the list itself, which takes no mail.
    carry(&mut rt, ids[0], &row::key(ids[2]));
    let_go(&mut rt, &row::key(ids[2]));
    assert!(!rt.is_app_dragging());
    assert_eq!(opacity(&rt, ids[0]), 1.0);

    carry(&mut rt, ids[0], TAKER);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!rt.is_app_dragging());
    assert_eq!(opacity(&rt, ids[0]), 1.0);
    let_go(&mut rt, TAKER);

    assert!(rt.state.taken.is_empty());
    assert_eq!(rt.state.selection().len(), 0, "a press that carried a row chose nothing");
}

#[test]
fn a_press_that_doesnt_travel_still_chooses_its_row() {
    let mut rt = window_beside_taker(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let ids = rows(&rt.state);
    click_row(&mut rt, ids[1], Mods::default());
    assert_eq!(rt.state.selection().open(), Some(ids[1]));
    assert!(rt.state.taken.is_empty());
}
