use super::*;

/// Six rows, messages 1 to 6 from the top.
fn rows() -> Rows {
    Rows::from((1..=6).map(MessageId).collect::<Vec<_>>())
}

/// `rows` alone, in that order.
fn listing<const N: usize>(rows: [u64; N]) -> Rows {
    Rows::from(rows.map(m).to_vec())
}

/// What is chosen once the mail changed by `cause`, which leaves the list `after`.
fn changed(selection: &Selection, before: &Rows, cause: Cause, after: &Rows) -> Selection {
    on(selection.clone(), Event::Changed { stood: selection.stood(before), cause }, after)
}

fn m(n: u64) -> MessageId {
    MessageId(n)
}

/// What `events` leave chosen, from nothing, as message numbers in order.
fn after(events: impl IntoIterator<Item = Event>) -> Selection {
    let mut selection = Selection::None;
    for event in events {
        selection = on(selection, event, &rows());
    }
    selection
}

/// `selection` moved on by `event` against `rows`, whatever the reader would do about it.
fn on(mut selection: Selection, event: Event, rows: &Rows) -> Selection {
    let _effect = step(&mut selection, event, rows);
    selection
}

fn chosen(selection: &Selection) -> Vec<u64> {
    let mut chosen: Vec<u64> = selection.messages().map(|m| m.0).collect();
    chosen.sort_unstable();
    chosen
}

#[test]
fn a_click_chooses_one_and_command_click_adds_and_takes_out() {
    assert_eq!(after([Event::Choose(m(2))]), Selection::One(m(2)));
    let two = after([Event::Choose(m(2)), Event::Toggle(m(4))]);
    assert_eq!(chosen(&two), [2, 4]);
    assert_eq!(two.open(), None, "several open nothing in the reader");

    let back_to_one = after([Event::Choose(m(2)), Event::Toggle(m(4)), Event::Toggle(m(2))]);
    assert_eq!(back_to_one, Selection::One(m(4)), "the one left opens");
    assert_eq!(after([Event::Choose(m(2)), Event::Toggle(m(2))]), Selection::Closed(m(2)), "closed, its place kept");
    assert_eq!(after([Event::Toggle(m(3))]), Selection::One(m(3)));
}

#[test]
fn shift_click_runs_from_the_anchor_and_redraws_the_run() {
    let run = after([Event::Choose(m(2)), Event::ExtendTo(m(4))]);
    assert_eq!(chosen(&run), [2, 3, 4]);
    let upward = after([Event::Choose(m(4)), Event::ExtendTo(m(2))]);
    assert_eq!(chosen(&upward), [2, 3, 4], "either way up");

    let redrawn = after([Event::Choose(m(2)), Event::ExtendTo(m(5)), Event::ExtendTo(m(3))]);
    assert_eq!(chosen(&redrawn), [2, 3], "the second run takes the first one's place");

    // ⌘ chooses 6 apart, then a run from 2 leaves it chosen.
    let apart = after([Event::Choose(m(6)), Event::Toggle(m(2)), Event::ExtendTo(m(3))]);
    assert_eq!(chosen(&apart), [2, 3, 6]);
}

#[test]
fn a_run_starts_from_a_row_command_took_out() {
    let selection = after([Event::Choose(m(1)), Event::ExtendTo(m(3)), Event::Toggle(m(3)), Event::ExtendTo(m(5))]);
    assert_eq!(chosen(&selection), [1, 2, 3, 4, 5]);
}

#[test]
fn shift_click_with_no_anchor_in_the_list_chooses_the_row_alone() {
    assert_eq!(after([Event::ExtendTo(m(3))]), Selection::One(m(3)));
    let selection = on(Selection::One(m(9)), Event::ExtendTo(m(3)), &rows());
    assert_eq!(selection, Selection::One(m(3)), "message 9 isn't listed");
}

#[test]
fn arrows_choose_the_next_row_and_stop_at_either_end() {
    assert_eq!(after([Event::Step(1)]), Selection::One(m(1)), "nothing chosen: the first row going down");
    assert_eq!(after([Event::Step(-1)]), Selection::One(m(6)), "and the last going up");
    assert_eq!(after([Event::Choose(m(3)), Event::Step(1)]), Selection::One(m(4)));
    assert_eq!(after([Event::Choose(m(3)), Event::Step(-1)]), Selection::One(m(2)));

    let mut bottom = Selection::One(m(6));
    assert_eq!(step(&mut bottom, Event::Step(1), &rows()), Effect::None);
    assert_eq!(bottom, Selection::One(m(6)));
}

#[test]
fn escape_closes_the_open_message_and_the_arrows_go_on_from_it() {
    let mut selection = Selection::One(m(3));
    assert_eq!(step(&mut selection, Event::Close, &rows()), Effect::Left, "the reader leaves");
    assert_eq!(selection, Selection::Closed(m(3)));
    assert_eq!(step(&mut selection, Event::Close, &rows()), Effect::None, "closed already");

    assert_eq!(on(selection.clone(), Event::Step(1), &rows()), Selection::One(m(4)), "the next one, not the first");
    assert_eq!(on(selection.clone(), Event::Step(-1), &rows()), Selection::One(m(2)));
    assert_eq!(on(selection.clone(), Event::ExtendBy(1), &rows()), Selection::One(m(4)), "a run starts there");
    assert_eq!(on(selection.clone(), Event::Choose(m(6)), &rows()), Selection::One(m(6)));
    assert_eq!(on(selection, Event::Clear, &rows()), Selection::None, "another scope's list has no place in it");

    let mut nothing = Selection::None;
    assert_eq!(step(&mut nothing, Event::Close, &rows()), Effect::None, "nothing to close");
    assert_eq!(nothing, Selection::None);
}

#[test]
fn escape_lets_go_of_several_and_keeps_the_end_of_the_run() {
    let run = after([Event::Choose(m(2)), Event::ExtendBy(1), Event::ExtendBy(1)]);
    assert_eq!(chosen(&run), [2, 3, 4]);
    let closed = on(run, Event::Close, &rows());
    assert_eq!(closed, Selection::Closed(m(4)));
    assert_eq!(on(closed, Event::Step(1), &rows()), Selection::One(m(5)));
}

#[test]
fn a_closed_message_keeps_its_place_through_changes_and_hands_it_on_when_it_leaves() {
    let closed = Selection::Closed(m(3));
    let without = |gone: u64| rows().only(|row| row.0 != gone);

    for cause in [Cause::Marked, Cause::Elsewhere] {
        assert_eq!(changed(&closed, &rows(), cause, &without(5)), closed, "another row left");
        let handed_on = changed(&closed, &rows(), cause, &without(3));
        assert_eq!(handed_on, Selection::Closed(m(4)), "it left: the row below takes its place");
    }
    assert_eq!(on(closed.clone(), Event::Relisted, &without(3)), closed, "a search shows other rows");
}

#[test]
fn from_several_arrows_leave_them_below_or_above() {
    let several = [Event::Choose(m(2)), Event::Toggle(m(4))];
    let down = after(several.iter().cloned().chain([Event::Step(1)]));
    assert_eq!(down, Selection::One(m(5)), "below the lowest");
    let up = after(several.iter().cloned().chain([Event::Step(-1)]));
    assert_eq!(up, Selection::One(m(1)), "above the highest");
}

#[test]
fn shift_arrows_grow_the_run_and_shrink_it_back() {
    let grown = after([Event::Choose(m(3)), Event::ExtendBy(1), Event::ExtendBy(1)]);
    assert_eq!(chosen(&grown), [3, 4, 5]);
    assert_eq!(grown.focus(), Some(m(5)), "the list keeps the run's end in view");

    let shrunk = after([Event::Choose(m(3)), Event::ExtendBy(1), Event::ExtendBy(1), Event::ExtendBy(-1)]);
    assert_eq!(chosen(&shrunk), [3, 4]);
    let back = after([Event::Choose(m(3)), Event::ExtendBy(1), Event::ExtendBy(-1)]);
    assert_eq!(back, Selection::One(m(3)));

    assert_eq!(after([Event::ExtendBy(1)]), Selection::One(m(1)), "with nothing chosen, as an arrow");
    let past_the_end = after([Event::Choose(m(5)), Event::ExtendBy(1), Event::ExtendBy(1)]);
    assert_eq!(chosen(&past_the_end), [5, 6]);
}

#[test]
fn command_a_chooses_every_row() {
    let all = after([Event::Choose(m(2)), Event::All]);
    assert_eq!(chosen(&all), [1, 2, 3, 4, 5, 6]);

    let one = on(Selection::None, Event::All, &listing([7]));
    assert_eq!(one, Selection::One(m(7)), "a list of one opens it");
    let empty = on(Selection::One(m(2)), Event::All, &listing([]));
    assert_eq!(empty, Selection::One(m(2)), "an empty list chooses nothing new");
}

#[test]
fn after_a_change_what_left_the_list_is_no_longer_chosen() {
    let remaining = listing([1, 3, 5, 6]);
    let several = after([Event::Choose(m(2)), Event::ExtendTo(m(5))]);
    assert_eq!(chosen(&changed(&several, &rows(), Cause::Marked, &remaining)), [3, 5]);
    assert_eq!(changed(&Selection::One(m(3)), &rows(), Cause::Marked, &remaining), Selection::One(m(3)));
}

#[test]
fn the_next_message_opens_once_the_person_is_done_with_the_open_one() {
    let (open, remaining) = (Selection::One(m(4)), listing([1, 3, 5, 6]));
    for cause in [Cause::Filed, Cause::Marked] {
        let mut selection = open.clone();
        let event = Event::Changed { stood: open.stood(&rows()), cause };
        assert_eq!(step(&mut selection, event, &remaining), Effect::Opened(m(5)));
    }
    let gone_too = changed(&open, &rows(), Cause::Filed, &listing([1, 3, 6]));
    assert_eq!(gone_too, Selection::None, "the row to go on to left as well");
}

#[test]
fn nothing_opens_when_the_open_message_leaves_without_the_person() {
    let open = Selection::One(m(4));
    let mut selection = open.clone();
    let event = Event::Changed { stood: open.stood(&rows()), cause: Cause::Elsewhere };
    assert_eq!(step(&mut selection, event, &listing([1, 3, 5, 6])), Effect::Left);
    assert_eq!(selection, Selection::Closed(m(5)), "the place is kept");
    assert_eq!(on(selection, Event::Step(1), &listing([1, 3, 5, 6])), Selection::One(m(6)));
}

#[test]
fn nothing_opens_after_what_the_person_does_to_several() {
    let several = after([Event::Choose(m(2)), Event::Toggle(m(4))]);
    for cause in [Cause::Filed, Cause::Marked, Cause::Elsewhere] {
        assert_eq!(changed(&several, &rows(), cause, &listing([1, 3, 5, 6])), Selection::Closed(m(5)));
    }
}

#[test]
fn an_open_message_the_list_no_longer_shows_stays_open_until_the_person_files_it() {
    let open = Selection::One(m(3));
    // Its row would lie between those of 2 and 4.
    let rows = Rows::new([1, 2, 4, 5].map(m).to_vec(), Some(2));
    for cause in [Cause::Marked, Cause::Elsewhere] {
        assert_eq!(changed(&open, &rows, cause, &rows), open);
    }
    assert_eq!(changed(&open, &rows, Cause::Filed, &rows), Selection::One(m(4)), "the row below its place");
    let gone = listing([1, 2, 4, 5]);
    assert_eq!(changed(&open, &rows, Cause::Elsewhere, &gone), Selection::Closed(m(4)), "gone for good");
    assert_eq!(changed(&Selection::Closed(m(3)), &rows, Cause::Elsewhere, &rows), Selection::Closed(m(3)));
}

#[test]
fn the_arrows_go_on_from_where_the_row_of_an_unlisted_message_was() {
    let rows = Rows::new([1, 2, 4, 5].map(m).to_vec(), Some(2));
    for selection in [Selection::One(m(3)), Selection::Closed(m(3))] {
        assert_eq!(on(selection.clone(), Event::Step(1), &rows), Selection::One(m(4)));
        assert_eq!(on(selection.clone(), Event::Step(2), &rows), Selection::One(m(5)));
        assert_eq!(on(selection.clone(), Event::Step(-1), &rows), Selection::One(m(2)));
        assert_eq!(on(selection.clone(), Event::Cursor(1), &rows), Selection::One(m(4)));
        assert_eq!(on(selection, Event::ExtendBy(-1), &rows), Selection::One(m(2)));
    }
    let below_all = Rows::new([1, 2].map(m).to_vec(), Some(2));
    assert_eq!(on(Selection::One(m(3)), Event::Step(1), &below_all), Selection::One(m(2)), "none lies below");
    let above_all = Rows::new([4, 5].map(m).to_vec(), Some(0));
    assert_eq!(on(Selection::One(m(3)), Event::Step(-1), &above_all), Selection::One(m(4)), "none lies above");
}

#[test]
fn rows_left_out_keep_the_place_among_the_rest() {
    let rows = Rows::new([1, 2, 4, 5].map(m).to_vec(), Some(2)).only(|row| row != m(1));
    assert_eq!(rows, Rows::new([2, 4, 5].map(m).to_vec(), Some(1)));
    assert_eq!(rows.around(m(3)), Some((&[m(2)][..], &[m(4), m(5)][..])));
    assert_eq!(rows.around(m(4)), Some((&[m(2)][..], &[m(5)][..])), "above and below its own row");
    assert_eq!(listing([1, 2]).around(m(3)), None);
}

#[test]
fn other_rows_keep_several_to_the_listed_and_the_open_message_open() {
    let found = listing([2, 6]);
    let several = on(after([Event::Choose(m(1)), Event::ExtendTo(m(3))]), Event::Relisted, &found);
    assert_eq!(chosen(&several), [2]);
    assert_eq!(several.open(), None, "one left stays chosen, not opened (and read) by the list changing");

    let mut none_listed = after([Event::Choose(m(3)), Event::Toggle(m(4))]);
    assert_eq!(step(&mut none_listed, Event::Relisted, &found), Effect::Left);
    assert_eq!(none_listed, Selection::None);

    let mut open = Selection::One(m(4));
    assert_eq!(step(&mut open, Event::Relisted, &found), Effect::None, "the reader still shows it");
    assert_eq!(open, Selection::One(m(4)));
}

#[test]
fn a_change_taken_back_chooses_what_it_brings_back() {
    let mut selection = on(Selection::One(m(1)), Event::These(vec![m(5), m(3), m(9)]), &rows());
    assert_eq!(chosen(&selection), [3, 5], "the listed ones");
    selection = on(selection, Event::These(vec![m(9)]), &rows());
    assert_eq!(chosen(&selection), [3, 5], "none listed: nothing changes");
    selection = on(selection, Event::These(vec![m(2)]), &rows());
    assert_eq!(selection, Selection::One(m(2)));
}

#[test]
fn the_row_to_go_on_to_is_below_the_last_chosen_or_else_above() {
    let rows = rows();
    let next = |selection: &Selection| selection.stood(&rows).next;
    let several = after([Event::Choose(m(2)), Event::Toggle(m(4))]);
    assert_eq!(several.stood(&rows), Stood { listed: true, next: Some(m(5)) });
    assert_eq!(next(&Selection::One(m(6))), Some(m(5)), "from the last row, the one above");
    assert_eq!(next(&after([Event::Choose(m(5)), Event::ExtendTo(m(6))])), Some(m(4)));
    assert_eq!(next(&after([Event::All])), None, "every row chosen");
    assert_eq!(Selection::One(m(9)).stood(&rows), Stood::default(), "no place in the list");
    assert_eq!(Selection::None.stood(&rows), Stood::default());
}

#[test]
fn the_reader_opens_one_and_leaves_for_several_or_none() {
    let rows = rows();
    let mut selection = Selection::None;
    assert_eq!(step(&mut selection, Event::Choose(m(2)), &rows), Effect::Opened(m(2)));
    assert_eq!(step(&mut selection, Event::Choose(m(2)), &rows), Effect::None);
    assert_eq!(step(&mut selection, Event::ExtendTo(m(3)), &rows), Effect::Left);
    assert_eq!(step(&mut selection, Event::ExtendTo(m(3)), &rows), Effect::None, "the same messages");
    assert_eq!(step(&mut selection, Event::Toggle(m(2)), &rows), Effect::Opened(m(3)));
    assert_eq!(step(&mut selection, Event::Clear, &rows), Effect::Left);
    assert_eq!(step(&mut selection, Event::Clear, &rows), Effect::None);
}

#[test]
fn a_menu_on_a_chosen_row_acts_on_all_chosen_and_on_another_row_on_it_alone() {
    let several = after([Event::Choose(m(2)), Event::ExtendTo(m(4))]);
    let mut on_chosen = several.menu_targets(m(3));
    on_chosen.sort_unstable();
    assert_eq!(on_chosen, [2, 3, 4].map(m));
    assert_eq!(several.menu_targets(m(6)), [m(6)], "what is chosen stays chosen");
    assert_eq!(Selection::One(m(1)).menu_targets(m(1)), [m(1)]);
    assert_eq!(Selection::None.menu_targets(m(5)), [m(5)]);
}

#[test]
fn a_drag_begun_on_a_chosen_row_carries_all_chosen_and_on_another_row_it_alone() {
    let several = after([Event::Choose(m(2)), Event::ExtendTo(m(4))]);
    let Carried(mut from_chosen) = several.carried(m(3));
    from_chosen.sort_unstable();
    assert_eq!(from_chosen, [2, 3, 4].map(m));
    assert_eq!(several.carried(m(6)), Carried(vec![m(6)]), "what is chosen stays chosen");
    assert_eq!(Selection::None.carried(m(5)), Carried(vec![m(5)]));
}

#[test]
fn what_is_chosen_answers_for_itself() {
    let several = after([Event::Choose(m(2)), Event::ExtendTo(m(4))]);
    assert_eq!(several.len(), 3);
    assert!(several.contains(m(3)) && !several.contains(m(5)));
    assert!(!several.is_empty());
    assert!(Selection::None.is_empty());
    assert_eq!(Selection::None.len(), 0);
    assert_eq!(Selection::One(m(1)).len(), 1);

    let closed = Selection::Closed(m(1));
    assert!(closed.is_empty() && !closed.contains(m(1)), "nothing is chosen");
    assert_eq!((closed.open(), closed.focus(), closed.closed()), (None, None, Some(m(1))));
    assert_eq!(Selection::One(m(1)).closed(), None);
}

#[test]
fn x_checks_the_open_row_and_j_moves_on_with_it_kept_checked() {
    let checked = after([Event::Choose(m(2)), Event::Check(m(2))]);
    assert_eq!(chosen(&checked), [2]);
    assert_eq!(checked.open(), None, "a checked row is not open");
    assert_eq!(checked.focus(), Some(m(2)));

    let on_to_four = after([Event::Choose(m(2)), Event::Check(m(2)), Event::Cursor(1), Event::Cursor(1)]);
    assert_eq!(chosen(&on_to_four), [2], "moving checks nothing");
    assert_eq!(on_to_four.focus(), Some(m(4)), "the keyboard is on 4");

    let both = on(on_to_four, Event::Check(m(4)), &rows());
    assert_eq!(chosen(&both), [2, 4]);
    let back = on(both, Event::Cursor(-2), &rows());
    assert_eq!(back.focus(), Some(m(2)));
    let unchecked = on(back, Event::Check(m(2)), &rows());
    assert_eq!(chosen(&unchecked), [4], "one checked row stays checked, not open");
    assert_eq!(unchecked.open(), None);
}

#[test]
fn unchecking_the_last_leaves_the_place_and_x_needs_a_row() {
    let none = after([Event::Choose(m(3)), Event::Check(m(3)), Event::Check(m(3))]);
    assert_eq!(none, Selection::Closed(m(3)));
    assert_eq!(after([Event::Check(m(9))]), Selection::None, "a row the list doesn't show");
    let from_closed = after([Event::Choose(m(3)), Event::Close, Event::Check(m(3))]);
    assert_eq!(chosen(&from_closed), [3]);
}

#[test]
fn a_press_on_a_face_checks_that_row_wherever_the_keyboard_was() {
    let other = after([Event::Choose(m(2)), Event::Check(m(5))]);
    assert_eq!(chosen(&other), [5], "the open message is let go, the pressed row checked");
    assert_eq!((other.open(), other.focus()), (None, Some(m(5))));
    let two = on(other, Event::Check(m(1)), &rows());
    assert_eq!(chosen(&two), [1, 5]);
    assert_eq!(two.focus(), Some(m(1)), "the keyboard follows the press");
    assert_eq!(chosen(&after([Event::Check(m(4))])), [4], "from nothing chosen");
}

#[test]
fn cursor_steps_as_arrows_do_unless_several_are_chosen() {
    assert_eq!(after([Event::Choose(m(2)), Event::Cursor(1)]), Selection::One(m(3)));
    assert_eq!(after([Event::Cursor(1)]), Selection::One(m(1)));
    let edge = after([Event::Choose(m(6)), Event::Check(m(6)), Event::Cursor(1)]);
    assert_eq!(edge.focus(), Some(m(6)), "the keyboard stays on the last row");
}

#[test]
fn pick_checks_the_listed_ones_and_none_leaves_the_place() {
    let picked = after([Event::Choose(m(2)), Event::Pick(vec![m(5), m(1), m(9)])]);
    assert_eq!(chosen(&picked), [1, 5], "only listed rows");
    assert_eq!(picked.open(), None);
    assert_eq!(picked.focus(), Some(m(2)), "the keyboard stays where it was");

    let one = after([Event::Pick(vec![m(4)])]);
    assert_eq!(chosen(&one), [4]);
    assert_eq!(one.open(), None, "one picked row is checked, not opened");

    assert_eq!(after([Event::Choose(m(2)), Event::Pick(vec![])]), Selection::Closed(m(2)));
    assert_eq!(after([Event::Pick(vec![m(9)])]), Selection::None);
}

#[test]
fn checking_the_open_message_leaves_it_and_picking_one_does_too() {
    let mut selection = Selection::One(m(2));
    assert_eq!(step(&mut selection, Event::Check(m(2)), &rows()), Effect::Left);
    let mut selection = Selection::None;
    assert_eq!(step(&mut selection, Event::Pick(vec![m(2)]), &rows()), Effect::Left);
}

#[test]
fn what_is_chosen_goes_on_as_the_messages_that_took_its_place() {
    let now = |message: MessageId| if message == m(2) { m(9) } else { message };
    assert_eq!(after([Event::Choose(m(2))]).renamed(now), Selection::One(m(9)));
    assert_eq!(after([Event::Choose(m(2)), Event::Close]).renamed(now), Selection::Closed(m(9)));

    let run = after([Event::Choose(m(2)), Event::ExtendTo(m(4))]).renamed(now);
    assert_eq!(chosen(&run), [3, 4, 9]);
    let listed = listing([1, 9, 3, 4, 5]);
    assert_eq!(chosen(&on(run, Event::ExtendTo(m(5)), &listed)), [3, 4, 5, 9], "a run still starts from it");
}
