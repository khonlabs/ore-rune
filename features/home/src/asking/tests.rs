use ore_ai::Offer;
use ore_core::Scope;

use super::{Asking, Event, Suggestion, step};
use crate::tests::{host, offered};

fn offering(active: usize) -> Asking {
    Asking::Offering { offered: vec![Suggestion::Ask, Suggestion::Search], active }
}

#[test]
fn the_highlight_goes_round_from_either_end_to_the_other() {
    let mut asking = Asking::default();
    step(&mut asking, Event::Typed(vec![Suggestion::Ask, Suggestion::Search]));
    assert_eq!(asking, offering(0), "the likeliest first");
    step(&mut asking, Event::Move { forward: true });
    assert_eq!(asking, offering(1));
    step(&mut asking, Event::Move { forward: true });
    assert_eq!(asking, offering(0));
    step(&mut asking, Event::Move { forward: false });
    assert_eq!(asking, offering(1));
}

#[test]
fn choosing_takes_the_one_pressed_or_else_the_one_highlighted() {
    let mut asking = offering(1);
    assert_eq!(step(&mut asking, Event::Choose(None)), Some(Suggestion::Search));
    assert_eq!(step(&mut asking, Event::Choose(Some(0))), Some(Suggestion::Ask));
    assert_eq!(step(&mut asking, Event::Choose(Some(7))), None, "a row gone since the press");
}

#[test]
fn with_nothing_typed_nothing_is_offered_and_no_key_takes_anything() {
    let mut asking = offering(1);
    step(&mut asking, Event::Typed(Vec::new()));
    assert!(asking.is_idle());
    for event in [Event::Move { forward: true }, Event::Highlight(0), Event::Choose(None)] {
        assert_eq!(step(&mut asking, event), None);
        assert!(asking.is_idle());
    }
}

#[test]
fn asking_comes_first_where_the_assistant_is_ready_and_isnt_offered_where_there_is_none() {
    let first_two = |offer| offered(&mut host(offer), "lunch").into_iter().take(2).collect::<Vec<_>>();
    assert_eq!(first_two(Offer::Ready), [Suggestion::Ask, Suggestion::Search]);
    assert_eq!(first_two(Offer::Unready), [Suggestion::Search, Suggestion::Ask]);
    let without = offered(&mut host(Offer::Off), "lunch");
    assert_eq!(without[0], Suggestion::Search);
    assert!(!without.contains(&Suggestion::Ask));
}

#[test]
fn words_find_the_mailboxes_they_begin_and_each_conversation_once() {
    let mailboxes = offered(&mut host(Offer::Ready), "fla");
    assert!(mailboxes.contains(&Suggestion::Mailbox(Scope::Flagged)), "{mailboxes:?}");

    let mut host = host(Offer::Ready);
    let found: Vec<_> = offered(&mut host, "reader")
        .into_iter()
        .filter_map(|suggestion| match suggestion {
            Suggestion::Conversation(message) => Some(host.store.message(message).unwrap().thread),
            _ => None,
        })
        .collect();
    assert!(!found.is_empty(), "the demo has mail about the Reader");
    let distinct: std::collections::HashSet<_> = found.iter().collect();
    assert_eq!(distinct.len(), found.len(), "a conversation of several messages shows once");
}
