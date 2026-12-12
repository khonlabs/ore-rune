use ore_core::{Action, MailIntent, MessageId, Scope, Timestamp, fixture};
use ore_ui::space;
use rune::{Mods, Runtime};

use super::{GAP, HEIGHT, LEAST, MOST, columns};
use crate::tests::{Host, LEAD, LEAD_HEIGHT, board, click_row, has, rect, texts};
use crate::{MessageListHost, OlderMail, refresh, row, rows};

/// How wide the board's cards have between them in a window `width` points wide: the page's
/// width less its margins.
fn room(width: f32) -> f32 {
    width - 2.0 * space::LG
}

fn card(rt: &Runtime<Host>, message: MessageId) -> [f32; 4] {
    rect(rt, &row::key(message))
}

#[test]
fn as_many_cards_stand_side_by_side_as_fit_at_their_narrowest_and_share_the_width() {
    assert_eq!(columns(Some(LEAST)), (1, LEAST));
    assert_eq!(columns(Some(2.0 * LEAST + GAP - 1.0)).0, 1, "a point short of two");
    let (two, each) = columns(Some(2.0 * LEAST + GAP));
    assert_eq!((two, each), (2, LEAST));
    let (three, each) = columns(Some(1000.0));
    assert_eq!(three, 3);
    assert!((3.0 * each + 2.0 * GAP - 1000.0).abs() < 3.0, "they share what there is: {each}");
}

#[test]
fn a_board_never_holds_more_columns_than_the_eye_keeps_a_row_in_nor_fewer_than_one() {
    assert_eq!(columns(Some(10_000.0)).0, MOST);
    assert_eq!(columns(Some(40.0)).0, 1, "narrower than a card: one, as wide as there is");
    assert_eq!(columns(Some(40.0)).1, 40.0);
    assert_eq!(columns(Some(0.0)).0, columns(None).0, "before it was ever laid out");
    assert_eq!(columns(Some(f32::NAN)).0, columns(None).0);
}

#[test]
fn every_message_is_a_card_in_rows_of_as_many_as_the_page_has_room_for() {
    let rt = board(Scope::AllInboxes, (1200.0, 900.0));
    let ids = rows(&rt.state);
    let (count, width) = columns(Some(room(1200.0)));
    assert_eq!(count, 4);

    let first = card(&rt, ids[0]);
    assert!((first[2] - width).abs() < 0.5 && (first[3] - HEIGHT).abs() < 0.5, "{first:?}");
    for (at, &id) in ids.iter().enumerate() {
        let [x, y, ..] = card(&rt, id);
        #[expect(clippy::cast_precision_loss, reason = "a few cards")]
        let (across, down) = ((at % count) as f32, (at / count) as f32);
        assert!((x - (first[0] + across * (width + GAP))).abs() < 0.5, "card {at} across: {x}");
        assert!((y - (first[1] + down * (HEIGHT + GAP))).abs() < 0.5, "card {at} down: {y}");
    }
}

#[test]
fn a_narrow_page_stacks_its_cards_in_one_column() {
    let rt = board(Scope::AllInboxes, (420.0, 900.0));
    let ids = rows(&rt.state);

    let (first, second) = (card(&rt, ids[0]), card(&rt, ids[1]));
    assert!((first[2] - room(420.0)).abs() < 0.5, "as wide as the page: {first:?}");
    assert!((second[0] - first[0]).abs() < 0.5 && second[1] > first[1], "one under the other");
}

#[test]
fn what_heads_the_page_scrolls_away_with_the_cards_under_it() {
    let mut rt = board(Scope::AllInboxes, (420.0, 600.0));
    let first = rows(&rt.state)[0];
    let (lead, top) = (rect(&rt, LEAD), card(&rt, first));
    assert!((lead[3] - LEAD_HEIGHT).abs() < 0.5 && top[1] > lead[1] + lead[3], "the lead, then the cards");

    rt.wheel(210.0, 300.0, -400.0);
    rt.frame(1.0);
    assert!(rect(&rt, LEAD)[1] < lead[1] - 100.0, "one page scrolls them both");
}

#[test]
fn a_press_on_a_card_opens_its_message() {
    let mut rt = board(Scope::AllInboxes, (1200.0, 900.0));
    let second = rows(&rt.state)[1];

    click_row(&mut rt, second, Mods::default());

    assert_eq!(rt.state.selection().open(), Some(second));
}

#[test]
fn the_cards_on_screen_are_the_messages_the_list_has_seen() {
    let rt = board(Scope::AllInboxes, (1200.0, 900.0));
    let ids = rows(&rt.state);

    assert_eq!(rt.state.list.visible, 0..ids.len(), "every card shows, in two rows of four");
    assert_eq!(crate::faces(&rt.state).len(), ids.len(), "each sender's face is asked for");
}

#[test]
fn a_card_says_what_its_message_came_with_and_how_long_its_conversation_is() {
    let rt = board(Scope::AllInboxes, (1200.0, 900.0));
    let store = &rt.state.store;
    let ids = rows(&rt.state);
    let with_file = ids.iter().filter_map(|&id| store.message(id)).find(|m| m.files().count() == 1).expect("one file");
    let name = with_file.files().next().unwrap().file_name(ore_core::Platform::current());
    let threaded = ids.iter().copied().find(|&id| store.conversation(id).len() > 1).expect("a conversation");

    let said = texts(&rt);
    assert!(said.contains(&name), "the file by name: {name}");
    assert!(said.contains(&store.conversation(threaded).len().to_string()), "how many messages it runs to");
}

#[test]
fn an_unread_card_says_so_by_name_until_it_is_read() {
    let mut rt = board(Scope::AllInboxes, (1200.0, 900.0));
    let ids = rows(&rt.state);
    let unread = ids.iter().copied().find(|&id| !rt.state.store.message(id).unwrap().is_read()).expect("unread mail");
    let named = |rt: &Runtime<Host>| {
        let key = row::key(unread);
        rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&*key)).and_then(|card| card.label)
    };
    assert!(named(&rt).is_some_and(|name| name.starts_with("Unread, ")));

    rt.update(|s, _| {
        s.store.apply(&MailIntent::new(Action::MarkRead(true), [unread]), Timestamp::UNIX_EPOCH).unwrap();
    });
    rt.frame(1.0);

    assert!(named(&rt).is_some_and(|name| !name.starts_with("Unread")));
}

#[test]
fn what_follows_the_last_card_runs_under_every_column() {
    let mut rt = board(Scope::AllInboxes, (1200.0, 1400.0));
    rt.update(|s, _| {
        s.set_older(OlderMail::Loading);
        refresh(s, 0.0);
    });
    rt.frame(1.0 / 60.0);
    let last = *rows(&rt.state).last().unwrap();

    let footer = rect(&rt, crate::older::FOOTER);
    assert!((footer[2] - room(1200.0)).abs() < 0.5, "as wide as the board: {footer:?}");
    assert!(footer[1] >= card(&rt, last)[1] + HEIGHT, "under the last row of cards");
}

#[test]
fn an_empty_board_says_so_under_what_heads_the_page() {
    let rt = board(Scope::Mailbox(fixture::WORK_TRASH), (1200.0, 900.0));

    assert!(has(&rt, LEAD) && has(&rt, "message-list-empty"));
    assert!(texts(&rt).iter().any(|said| said.ends_with("is empty")));
}
