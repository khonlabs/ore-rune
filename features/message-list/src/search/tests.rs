use std::collections::HashSet;

use ore_core::MessageId;

use super::*;

/// `search` after the person typed `input`, the store's text at `revision`, and what it asked.
fn typed(search: &mut Search, input: &str, revision: u64) -> Effect {
    step(search, Event::Typed { query: SearchQuery::parse(input), text_revision: revision })
}

/// What finding `effect`'s bodies asked for, answered with `message` holding every needle.
fn answer(effect: Effect, message: MessageId) -> Event {
    let Effect::Find(asked) = effect else { panic!("bodies are found: {effect:?}") };
    let mut hits = BodyHits::default();
    for needle in asked.needles() {
        hits.insert(needle.clone(), HashSet::from([message]));
    }
    Event::Found { asked, hits }
}

fn shown_input(search: &Search) -> Option<SearchQuery> {
    search.shown().map(|found| (*found.query).clone())
}

#[test]
fn a_query_shows_its_results_once_its_bodies_are_found() {
    let mut search = Search::Off;
    let effect = typed(&mut search, "budget from:ploy", 7);
    let Effect::Find(asked) = &effect else { panic!("{effect:?}") };
    assert_eq!(asked.needles().len(), 1, "only the free text is looked for in bodies");
    assert!(search.is_finding());
    assert_eq!(search.shown(), None, "the open scope stands until then");
    assert_eq!(search.query(), Some(&SearchQuery::parse("budget from:ploy")));

    assert_eq!(step(&mut search, answer(effect, MessageId(1))), Effect::None);
    let found = search.shown().expect("its results");
    assert!(!search.is_finding());
    assert_eq!(found.found_at, Some(7));
    let marked = |words: &[Needle]| words.iter().map(|word| word.text().to_owned()).collect::<Vec<_>>();
    assert_eq!(marked(&found.marks.body), ["budget"]);
    assert_eq!(marked(&found.marks.sender), ["budget", "ploy"]);
}

#[test]
fn the_results_shown_stand_while_the_next_query_is_found() {
    let mut search = Search::Off;
    let plan = typed(&mut search, "plan", 1);
    assert_eq!(step(&mut search, answer(plan, MessageId(1))), Effect::None);

    let plans = typed(&mut search, "plans", 1);
    assert!(matches!(plans, Effect::Find(_)));
    assert_eq!(shown_input(&search), Some(SearchQuery::parse("plan")));
    assert_eq!(step(&mut search, answer(plans, MessageId(2))), Effect::None);
    assert_eq!(shown_input(&search), Some(SearchQuery::parse("plans")));
}

#[test]
fn an_answer_to_a_query_typed_over_is_dropped() {
    let mut search = Search::Off;
    let plan = typed(&mut search, "plan", 1);
    let plans = typed(&mut search, "plans", 1);
    assert_eq!(step(&mut search, answer(plan, MessageId(1))), Effect::None);
    assert!(search.is_finding(), "still finding what the field asks for");
    assert_eq!(search.shown(), None);
    assert_eq!(step(&mut search, answer(plans, MessageId(2))), Effect::None);
    assert_eq!(shown_input(&search), Some(SearchQuery::parse("plans")));
}

#[test]
fn text_that_asks_for_the_same_finds_nothing_again() {
    let mut search = Search::Off;
    let plan = typed(&mut search, "plan", 1);
    assert_eq!(step(&mut search, answer(plan, MessageId(1))), Effect::None);
    let before = search.clone();
    assert_eq!(typed(&mut search, "plan ", 1), Effect::None);
    assert_eq!(search, before);
}

#[test]
fn emptying_the_field_ends_the_search() {
    let mut search = Search::Off;
    assert!(matches!(typed(&mut search, "plan", 1), Effect::Find(_)));
    // While its bodies are still being found, too.
    assert_eq!(typed(&mut search, "  ", 1), Effect::None);
    assert_eq!(search, Search::Off);
}

#[test]
fn a_query_that_looks_in_no_body_shows_at_once() {
    let mut search = Search::Off;
    assert_eq!(typed(&mut search, "is:unread from:ploy", 3), Effect::None);
    let found = search.shown().expect("shown at once");
    assert_eq!(found.found_at, None);
    // No change to the store adds to what it finds in bodies.
    assert_eq!(step(&mut search, Event::Changed { text_revision: 4 }), Effect::None);
}

#[test]
fn bodies_are_found_again_when_the_store_changes_the_results_standing_meanwhile() {
    let mut search = Search::Off;
    let plan = typed(&mut search, "plan", 1);
    assert_eq!(step(&mut search, answer(plan, MessageId(1))), Effect::None);
    assert_eq!(step(&mut search, Event::Changed { text_revision: 1 }), Effect::None, "unchanged");

    let again = step(&mut search, Event::Changed { text_revision: 2 });
    let Effect::Find(asked) = &again else { panic!("{again:?}") };
    assert_eq!(asked.text_revision, 2);
    assert_eq!(shown_input(&search), Some(SearchQuery::parse("plan")));
    assert_eq!(step(&mut search, answer(again, MessageId(5))), Effect::None);
    assert_eq!(search.shown().unwrap().found_at, Some(2));
}

#[test]
fn a_change_while_finding_asks_again_and_the_older_answer_is_dropped() {
    let mut search = Search::Off;
    let first = typed(&mut search, "plan", 1);
    let second = step(&mut search, Event::Changed { text_revision: 2 });
    assert!(matches!(second, Effect::Find(_)));
    assert_eq!(step(&mut search, answer(first, MessageId(1))), Effect::None);
    assert!(search.is_finding());
    assert_eq!(step(&mut search, answer(second, MessageId(1))), Effect::None);
    assert_eq!(search.shown().unwrap().found_at, Some(2));
}
