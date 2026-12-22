use super::*;

fn m(n: u64) -> MessageId {
    MessageId(n)
}

/// The messages `read`, read, and `unread`, unread.
fn holding(read: &[u64], unread: &[u64]) -> Vec<Held> {
    let held = |n: &u64, unread| Held { message: m(*n), unread };
    read.iter().map(|n| held(n, false)).chain(unread.iter().map(|n| held(n, true))).collect()
}

fn opened(read: &[u64], unread: &[u64]) -> OpenConversation {
    let mut conversation = OpenConversation::Unmet;
    assert_eq!(step(&mut conversation, Event::Opened(holding(read, unread))), Effect::None);
    conversation
}

/// Has `conversation` hold `held`, before the person where it is `seen`.
fn holds(conversation: &mut OpenConversation, held: Vec<Held>, seen: bool) -> Effect {
    step(conversation, Event::Holds { held, seen })
}

fn new(conversation: &OpenConversation) -> Vec<u64> {
    (1..=9).filter(|n| conversation.is_new(m(*n))).collect()
}

#[test]
fn what_was_unread_as_it_opened_is_new_however_it_is_marked_since() {
    let mut conversation = opened(&[1], &[2, 3]);
    assert_eq!(new(&conversation), [2, 3]);
    for held in [holding(&[1, 2, 3], &[]), holding(&[], &[1, 2, 3])] {
        assert_eq!(holds(&mut conversation, held, true), Effect::None, "what was met is never read again");
        assert_eq!(new(&conversation), [2, 3]);
    }
}

#[test]
fn what_comes_is_new_and_read_once_the_person_sees_it() {
    let mut conversation = opened(&[1], &[]);
    assert_eq!(holds(&mut conversation, holding(&[1], &[2]), false), Effect::None, "they are elsewhere");
    assert_eq!(new(&conversation), [2]);
    assert_eq!(holds(&mut conversation, holding(&[1], &[2, 3]), true), Effect::Read(vec![m(2), m(3)]));
    assert_eq!(holds(&mut conversation, holding(&[1], &[2, 3]), true), Effect::None, "marked unread, it stays so");
    assert_eq!(new(&conversation), [2, 3]);
}

#[test]
fn what_comes_read_isnt_new() {
    let mut conversation = opened(&[1], &[]);
    assert_eq!(holds(&mut conversation, holding(&[1, 2], &[]), true), Effect::None, "their own answer, say");
    assert_eq!(new(&conversation), []);
}

#[test]
fn read_elsewhere_before_they_see_it_it_is_new_all_the_same() {
    let mut conversation = opened(&[1], &[]);
    assert_eq!(holds(&mut conversation, holding(&[1], &[2]), false), Effect::None);
    assert_eq!(holds(&mut conversation, holding(&[1, 2], &[]), false), Effect::None);
    assert_eq!(new(&conversation), [2]);
}

#[test]
fn a_message_gone_and_back_is_the_one_they_knew() {
    let mut conversation = opened(&[1, 2], &[]);
    assert_eq!(holds(&mut conversation, holding(&[1], &[]), true), Effect::None);
    assert_eq!(holds(&mut conversation, holding(&[1], &[2]), true), Effect::None, "back out of Trash, unread");
    assert_eq!(new(&conversation), []);
}

#[test]
fn chosen_again_what_is_unread_is_new_beside_what_was() {
    let mut conversation = opened(&[1, 2], &[3]);
    assert_eq!(holds(&mut conversation, holding(&[1, 2, 3], &[4]), false), Effect::None);
    assert_eq!(step(&mut conversation, Event::Opened(holding(&[1, 3, 4], &[2]))), Effect::None);
    assert_eq!(new(&conversation), [2, 3, 4]);
    assert_eq!(holds(&mut conversation, holding(&[], &[1, 2, 3, 4]), true), Effect::None, "they have all been seen");
}

#[test]
fn one_taken_up_again_knows_what_the_person_had_seen_and_meets_the_rest() {
    let mut left = opened(&[1], &[2]);
    assert_eq!(holds(&mut left, holding(&[1, 2], &[3]), false), Effect::None);
    let mut conversation = OpenConversation::taken_up(left.met());
    assert_eq!(new(&conversation), [2]);
    assert_eq!(holds(&mut conversation, holding(&[2], &[1, 3, 4]), true), Effect::Read(vec![m(3), m(4)]));
    assert_eq!(new(&conversation), [2, 3, 4]);
}

#[test]
fn one_kept_without_what_was_met_opens_as_it_is() {
    let mut conversation = OpenConversation::taken_up([]);
    assert_eq!(conversation, OpenConversation::Unmet);
    assert_eq!(holds(&mut conversation, holding(&[1], &[2]), true), Effect::None, "marked unread, maybe");
    assert_eq!(new(&conversation), [2]);
}

#[test]
fn a_message_that_gave_way_to_another_is_known_as_that_one() {
    let mut conversation =
        opened(&[1], &[2]).renamed(|message| if message.0 < 3 { MessageId(message.0 + 6) } else { message });
    assert_eq!(new(&conversation), [8]);
    assert_eq!(holds(&mut conversation, holding(&[], &[7, 8]), true), Effect::None, "marked unread since");
}

#[test]
fn what_is_gone_for_good_is_forgotten() {
    let mut conversation = opened(&[1, 2], &[]);
    conversation.forget(|message| message == m(2));
    assert_eq!(holds(&mut conversation, holding(&[1], &[2]), true), Effect::Read(vec![m(2)]), "another by its id");
}
