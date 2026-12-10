use super::*;

/// Six rows, messages 1 to 6 from the top.
fn rows() -> Vec<MessageId> {
    (1..=6).map(MessageId).collect()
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
fn on(mut selection: Selection, event: Event, rows: &[MessageId]) -> Selection {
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
    let without = |gone: u64| -> Vec<MessageId> { rows().into_iter().filter(|row| row.0 != gone).collect() };

    let fallback = closed.fallback(&rows());
    assert_eq!(fallback, Some(m(4)), "the row below takes its place");
    assert_eq!(on(closed.clone(), Event::Changed { fallback }, &without(5)), closed, "another row left");
    assert_eq!(on(closed.clone(), Event::Changed { fallback }, &without(3)), Selection::Closed(m(4)), "it left");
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

    let one = on(Selection::None, Event::All, &[m(7)]);
    assert_eq!(one, Selection::One(m(7)), "a list of one opens it");
    let empty = on(Selection::One(m(2)), Event::All, &[]);
    assert_eq!(empty, Selection::One(m(2)), "an empty list chooses nothing new");
}

#[test]
fn after_a_change_what_left_the_list_is_no_longer_chosen() {
    let remaining: Vec<MessageId> = [1, 3, 5, 6].map(m).to_vec();
    let several =
        on(after([Event::Choose(m(2)), Event::ExtendTo(m(5))]), Event::Changed { fallback: Some(m(6)) }, &remaining);
    assert_eq!(chosen(&several), [3, 5]);

    let gone =
        on(after([Event::Choose(m(2)), Event::Toggle(m(4))]), Event::Changed { fallback: Some(m(5)) }, &remaining);
    assert_eq!(gone, Selection::One(m(5)), "none left: the fallback");

    let mut open = Selection::One(m(4));
    assert_eq!(step(&mut open, Event::Changed { fallback: Some(m(5)) }, &remaining), Effect::Opened(m(5)));
    let unlisted_fallback = on(Selection::One(m(4)), Event::Changed { fallback: Some(m(2)) }, &remaining);
    assert_eq!(unlisted_fallback, Selection::None);

    let mut kept = Selection::One(m(3));
    assert_eq!(step(&mut kept, Event::Changed { fallback: Some(m(5)) }, &remaining), Effect::None);
}

#[test]
fn other_rows_keep_several_to_the_listed_and_the_open_message_open() {
    let found: Vec<MessageId> = [2, 6].map(m).to_vec();
    let several = on(after([Event::Choose(m(1)), Event::ExtendTo(m(3))]), Event::Relisted, &found);
    assert_eq!(several, Selection::One(m(2)));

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
fn the_fallback_is_below_the_last_chosen_row_or_else_above() {
    let rows = rows();
    let several = after([Event::Choose(m(2)), Event::Toggle(m(4))]);
    assert_eq!(several.fallback(&rows), Some(m(5)));
    assert_eq!(Selection::One(m(6)).fallback(&rows), Some(m(5)), "the last row falls back on the one above");
    let bottom = after([Event::Choose(m(5)), Event::ExtendTo(m(6))]);
    assert_eq!(bottom.fallback(&rows), Some(m(4)));
    assert_eq!(after([Event::All]).fallback(&rows), None, "every row chosen");
    assert_eq!(Selection::One(m(9)).fallback(&rows), None, "not listed");
    assert_eq!(Selection::None.fallback(&rows), None);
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
