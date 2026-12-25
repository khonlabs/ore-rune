use ore_core::SearchQuery;
use ore_core::search::Field;

use super::*;

/// The words a search for `typed` marks in bodies.
fn words(typed: &str) -> Vec<Needle> {
    SearchQuery::parse(typed).shown_words(Field::Any)
}

const A: MessageId = MessageId(1);
const B: MessageId = MessageId(2);

#[test]
fn each_excerpt_is_asked_for_once() {
    let mut excerpts = Excerpts::default();
    let plan = words("plan");
    let request = excerpts.ask(&plan, Some(1), [A, B]).expect("both asked");
    assert_eq!(request.messages(), [A, B]);
    assert_eq!(request.words(), plan);
    assert_eq!(excerpts.ask(&plan, Some(1), [B, A]), None, "asked already");
    assert!(!excerpts.is_settled());

    assert!(excerpts.cut(request, vec![Some("…the plan".to_owned()), None]));
    assert!(excerpts.is_settled());
    assert_eq!(excerpts.get(&plan, A), Round::Words("…the plan"));
    assert_eq!(excerpts.get(&plan, B), Round::Nothing, "its body doesn't hold the words");
    assert_eq!(excerpts.ask(&plan, Some(1), [A, B]), None, "cut already, either way");
}

#[test]
fn excerpts_around_other_words_are_let_go_and_come_too_late() {
    let mut excerpts = Excerpts::default();
    let (plan, budget) = (words("plan"), words("budget"));
    let for_plan = excerpts.ask(&plan, Some(1), [A]).unwrap();
    let for_budget = excerpts.ask(&budget, Some(1), [A]).expect("asked again, around the new words");

    assert!(!excerpts.cut(for_plan, vec![Some("…the plan".to_owned())]), "the search moved on");
    assert_eq!(excerpts.get(&budget, A), Round::Coming);
    assert!(excerpts.cut(for_budget, vec![Some("…the budget".to_owned())]));
    assert_eq!(excerpts.get(&budget, A), Round::Words("…the budget"));
    assert_eq!(excerpts.get(&plan, A), Round::Coming);
}

#[test]
fn a_body_without_the_words_is_looked_through_again_in_later_text() {
    let mut excerpts = Excerpts::default();
    let plan = words("plan");
    let request = excerpts.ask(&plan, Some(1), [A, B]).expect("both asked");
    assert!(excerpts.cut(request, vec![Some("…the plan".to_owned()), None]));

    let again = excerpts.ask(&plan, Some(2), [A, B]).expect("the body may have come since");
    assert_eq!(again.messages(), [B], "the other has its words");
    assert_eq!(excerpts.get(&plan, B), Round::Nothing, "its row stands as it did meanwhile");
    assert_eq!(excerpts.ask(&plan, Some(2), [A, B]), None, "asked already");
    assert!(excerpts.cut(again, vec![Some("a plan…".to_owned())]));
    assert_eq!(excerpts.get(&plan, B), Round::Words("a plan…"));
}
