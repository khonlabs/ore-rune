use ore_core::Scope;
use rune::{Mods, Runtime};

use crate::tests::{Host, LEAD, click_row, has, page, rect};
use crate::{MessageListHost, close, row, rows};

/// A window short enough for All Mail's board to scroll.
const SIZE: (f32, f32) = (900.0, 480.0);

/// Lets what moves come to rest, and draws it.
fn rest(rt: &mut Runtime<Host>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Scrolls the board `down` points, as the wheel does.
fn scroll(rt: &mut Runtime<Host>, down: f32) {
    rt.wheel(SIZE.0 / 2.0, SIZE.1 / 2.0, -down);
    rt.frame(1.0);
    rest(rt);
}

/// A card that shows whole, the board scrolled down: its message and where it stands.
fn card_in_sight(rt: &Runtime<Host>) -> (ore_core::MessageId, [f32; 4]) {
    let whole = |card: [f32; 4]| card[1] >= 0.0 && card[1] + card[3] <= SIZE.1;
    let cards = rows(&rt.state).to_vec().into_iter().filter(|id| has(rt, &row::key(*id)));
    cards.map(|id| (id, rect(rt, &row::key(id)))).find(|(_, card)| whole(*card)).expect("a card whole on screen")
}

#[test]
fn the_board_shown_again_after_a_message_was_read_is_where_it_was_left() {
    let mut rt = page(Scope::AllMail, SIZE);
    scroll(&mut rt, 300.0);
    assert!(rect(&rt, LEAD)[1] < 0.0, "scrolled past what heads it");
    let (message, before) = card_in_sight(&rt);

    // Its card pressed, the host reads it and takes the board away.
    click_row(&mut rt, message, Mods::default());
    rest(&mut rt);
    assert_eq!(rt.state.selection().open(), Some(message));
    assert!(!has(&rt, LEAD), "the queue in the board's place");

    rt.update(|host, _| {
        close(host);
    });
    rt.frame(1.0 / 60.0);
    rest(&mut rt);
    assert!(has(&rt, LEAD), "the board again");
    assert_eq!(rect(&rt, &row::key(message)), before, "the card where it was pressed");
}

#[test]
fn the_board_of_another_list_starts_at_its_top() {
    let mut rt = page(Scope::AllMail, SIZE);
    let top = rect(&rt, LEAD)[1];
    scroll(&mut rt, 300.0);
    assert!(rect(&rt, LEAD)[1] < top);

    rt.update(|host, _| host.open_scope(Scope::AllInboxes));
    rt.frame(1.0 / 60.0);
    rest(&mut rt);
    assert_eq!(rect(&rt, LEAD)[1], top, "another scope's board from its top");

    // And the one left for it, come back to, from its top too: it was left for another list.
    rt.update(|host, _| host.open_scope(Scope::AllMail));
    rt.frame(1.0 / 60.0);
    rest(&mut rt);
    assert_eq!(rect(&rt, LEAD)[1], top);
}
