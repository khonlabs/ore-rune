use super::*;

fn reading(message: u64) -> Visit {
    Visit { scope: Scope::AllInboxes, open: Some(MessageId(message)) }
}

#[test]
fn going_back_and_forward_again_passes_every_place_once() {
    let mut trail = Trail::default();
    [1, 2, 3].into_iter().for_each(|message| trail.follow(reading(message)));

    assert_eq!(trail.go(Way::Back), Some(reading(2)));
    assert_eq!(trail.go(Way::Back), Some(reading(1)));
    assert_eq!(trail.go(Way::Back), None);
    assert!(!trail.can_go(Way::Back) && trail.can_go(Way::Forward));
    assert_eq!(trail.go(Way::Forward), Some(reading(2)));
    assert_eq!(trail.go(Way::Forward), Some(reading(3)));
    assert!(!trail.can_go(Way::Forward));
}

#[test]
fn staying_where_one_is_adds_nothing_and_going_elsewhere_forgets_what_was_ahead() {
    let mut trail = Trail::default();
    trail.follow(reading(1));
    trail.follow(reading(1));
    assert!(!trail.can_go(Way::Back));

    trail.follow(reading(2));
    trail.go(Way::Back);
    trail.follow(reading(1));
    assert!(trail.can_go(Way::Forward), "it arrived where going back took it");
    trail.follow(reading(3));
    assert!(!trail.can_go(Way::Forward));
}

#[test]
fn the_oldest_places_are_forgotten_past_the_most_it_remembers() {
    let mut trail = Trail::default();
    (0..=MOST as u64 + 5).for_each(|message| trail.follow(reading(message)));

    let gone = std::iter::from_fn(|| trail.go(Way::Back)).count();
    assert_eq!(gone, MOST);
}

#[test]
fn several_messages_chosen_are_no_place_of_their_own() {
    let mut selection = Selection::One(MessageId(1));
    let rows = [MessageId(1), MessageId(2)];
    let effect = ore_core::selection::step(&mut selection, ore_core::selection::Event::Toggle(MessageId(2)), &rows);

    assert_eq!(effect, ore_core::selection::Effect::Left);
    assert_eq!(Visit::of(Scope::AllMail, &selection), None);
    assert_eq!(Visit::of(Scope::AllMail, &Selection::None), Some(Visit { scope: Scope::AllMail, open: None }));
}
