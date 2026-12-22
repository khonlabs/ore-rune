use ore_core::{Draft, DraftId, Prefill, fixture};

use super::*;
use crate::autosave::{Effect, Event, PAUSE};
use crate::writing::Place;

fn writing(id: &str) -> Stage {
    let store = fixture::demo();
    let draft = Draft::start(DraftId::new(id), &Prefill::default(), store.account(fixture::PERSONAL).unwrap());
    Stage::Writing(Box::new(Writing::new(draft, None)))
}

fn focused(dock: &Dock, id: ComposerId) -> Vec<Field> {
    let writing = dock.writing(id).unwrap();
    Field::ALL.into_iter().filter(|&field| writing.edit(field).focused).collect()
}

#[test]
fn a_composer_opens_expanded_and_the_one_before_it_minimizes() {
    let mut dock = Dock::default();
    let first = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    assert_eq!(dock.expanded(), Some(first));
    assert_eq!(focused(&dock, first), [Field::To]);

    let second = dock.add(Opened::New, Seat::Corner, writing("D-2"));
    assert_eq!(dock.expanded(), Some(second));
    assert!(focused(&dock, first).is_empty(), "only the expanded one has the keyboard");
    assert_eq!(focused(&dock, second), [Field::To]);
    assert_eq!(dock.composers().iter().map(|c| c.id).collect::<Vec<_>>(), [first, second], "oldest first");
}

#[test]
fn a_composer_expands_with_the_keyboard_where_it_was() {
    let mut dock = Dock::default();
    let first = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    dock.writing_mut(first).unwrap().focus(Field::Subject);
    let second = dock.add(Opened::New, Seat::Corner, writing("D-2"));

    dock.bring_forward(first);
    assert_eq!(focused(&dock, first), [Field::Subject]);
    assert!(focused(&dock, second).is_empty());

    dock.minimize(first);
    assert_eq!(dock.expanded(), None);
    assert!(focused(&dock, first).is_empty(), "the keyboard goes back to the window");
    dock.minimize(second);
    assert_eq!(dock.expanded(), None, "minimizing one already minimized changes nothing");
}

#[test]
fn sending_waits_for_someone_to_send_to_and_for_every_file_on_its_way() {
    let mut dock = Dock::default();
    let id = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    assert!(!dock.can_send(id));
    let written = dock.writing_mut(id).unwrap();
    written.draft.cc = "ploy@ore.example".to_owned();
    assert!(dock.can_send(id), "anyone in To, Cc or Bcc");

    let attempt = dock.writing_mut(id).unwrap().expect(vec!["film.mov".to_owned()], Place::Files);
    assert!(!dock.can_send(id), "one the person attached");
    dock.writing_mut(id).unwrap().stop(attempt, 0);
    assert!(dock.can_send(id));

    dock.composer_mut(id).unwrap().carrying = Carrying::Asked;
    assert!(!dock.can_send(id), "those of the message it forwards");
    dock.composer_mut(id).unwrap().carrying = Carrying::Carried(Vec::new());
    assert!(dock.can_send(id));
}

#[test]
fn filling_the_window_lasts_from_one_composer_to_the_next() {
    let mut dock = Dock::default();
    let first = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    dock.toggle_full_size();
    assert!(dock.is_full_size());

    let second = dock.add(Opened::New, Seat::Corner, writing("D-2"));
    assert!(dock.is_full_size());
    assert_eq!(dock.expanded(), Some(second));
    dock.bring_forward(first);
    assert!(dock.is_full_size());

    dock.exit_full_size();
    assert!(!dock.is_full_size());
    assert_eq!(dock.expanded(), Some(first));
    dock.minimize(first);
    dock.toggle_full_size();
    assert!(!dock.is_full_size(), "nothing to fill the window with");
}

#[test]
fn closing_the_expanded_composer_leaves_the_rest_minimized() {
    let mut dock = Dock::default();
    let first = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    let second = dock.add(Opened::New, Seat::Corner, writing("D-2"));
    assert!(dock.remove(second).is_some());
    assert_eq!(dock.expanded(), None);
    assert!(dock.remove(second).is_none());
    assert!(dock.remove(first).is_some());
    assert!(dock.is_empty());
}

#[test]
fn a_composer_that_starts_minimized_waits_for_the_keyboard() {
    let mut dock = Dock::default();
    let reply = dock.add(Opened::New, Seat::Corner, Stage::Preparing(Box::default()));
    let other = dock.add(Opened::New, Seat::Corner, writing("D-2"));
    let Stage::Writing(started) = writing("D-1") else { unreachable!() };
    dock.start(reply, *started);
    assert!(focused(&dock, reply).is_empty(), "typing elsewhere goes on");
    assert_eq!(focused(&dock, other), [Field::To]);
    dock.bring_forward(reply);
    assert_eq!(focused(&dock, reply), [Field::To]);
}

#[test]
fn the_window_wakes_for_the_draft_due_first() {
    let mut dock = Dock::default();
    let first = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    let second = dock.add(Opened::New, Seat::Corner, writing("D-2"));
    assert_eq!(dock.next_due(), None);
    assert_eq!(dock.writing_mut(second).unwrap().saving.step(Event::Edited { now: 2.0 }), Effect::None);
    assert_eq!(dock.writing_mut(first).unwrap().saving.step(Event::Edited { now: 1.0 }), Effect::None);
    assert_eq!(dock.next_due(), Some(1.0 + PAUSE));
}

#[test]
fn only_the_composer_in_front_asks_over_the_window() {
    let mut dock = Dock::default();
    let first = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    dock.composer_mut(first).unwrap().questions.ask(Asking::Discard);
    assert!(dock.is_asking());
    let _second = dock.add(Opened::New, Seat::Corner, writing("D-2"));
    assert!(!dock.is_asking(), "its question waits until it is in front again");
}

#[test]
fn typing_that_reaches_a_closed_composer_stays_nowhere() {
    let mut dock = Dock::default();
    let id = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    dock.remove(id);
    dock.edit_mut(id, Field::To).replace_text("lost".to_owned());
    assert_eq!(dock.edit_mut(id, Field::To).text, "");
}

#[test]
fn an_answer_or_a_draft_has_one_composer() {
    let mut dock = Dock::default();
    let message = ore_core::MessageId(7);
    let reply =
        dock.add(Opened::Answer(message, ore_core::Answer::Reply), Seat::Corner, Stage::Preparing(Box::default()));
    let _new = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    assert_eq!(dock.opened_for(Opened::Answer(message, ore_core::Answer::Reply)), Some(reply));
    assert_eq!(dock.opened_for(Opened::Answer(message, ore_core::Answer::Forward)), None);
    assert!(dock.writing_draft(&DraftId::new("D-1")).is_some());
    assert_eq!(dock.composer(reply).unwrap().title(), "New Message");
}

#[test]
fn the_dock_settles_once_nothing_it_waits_for_is_on_its_way() {
    let mut dock = Dock::default();
    assert!(dock.is_settled(), "nothing open, nothing awaited");
    let answer = dock.add(
        Opened::Answer(ore_core::MessageId(1), ore_core::Answer::Reply),
        Seat::Corner,
        Stage::Preparing(Box::default()),
    );
    assert!(!dock.is_settled(), "the message it answers is being read");

    let Stage::Writing(started) = writing("D-1") else { unreachable!() };
    dock.start(answer, *started);
    assert!(dock.is_settled());

    let attempt = dock.writing_mut(answer).unwrap().expect(vec!["notes.pdf".to_owned()], crate::writing::Place::Files);
    assert!(!dock.is_settled(), "a file is on its way");
    let unreadable = Err(crate::Unattached::Unreadable("notes.pdf".to_owned()));
    assert_eq!(dock.writing_mut(answer).unwrap().came(attempt, 0, unreadable, 1.0).len(), 1);
    assert!(dock.is_settled());
}

#[test]
fn a_composer_prepares_from_opening_until_it_starts_or_closes() {
    let mut dock = Dock::default();
    let reply = dock.add(
        Opened::Answer(ore_core::MessageId(1), ore_core::Answer::Reply),
        Seat::Corner,
        Stage::Preparing(Box::default()),
    );
    let forward = dock.add(
        Opened::Answer(ore_core::MessageId(1), ore_core::Answer::Forward),
        Seat::Corner,
        Stage::Preparing(Box::default()),
    );
    assert!(dock.is_preparing(reply) && dock.is_preparing(forward));

    let Stage::Writing(started) = writing("D-1") else { unreachable!() };
    dock.start(reply, *started);
    assert!(!dock.is_preparing(reply), "started");
    dock.remove(forward);
    assert!(!dock.is_preparing(forward), "closed");
}

#[test]
fn an_answer_under_its_conversation_comes_in_front_without_a_corner_expanded() {
    let mut dock = Dock::default();
    let new = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    dock.toggle_full_size();
    let answer =
        dock.add(Opened::Answer(ore_core::MessageId(1), ore_core::Answer::Reply), Seat::Inline, writing("D-2"));
    assert_eq!(dock.front(), Some(answer));
    assert_eq!(dock.expanded(), None, "nothing in the corner covers what is written under the conversation");
    assert!(dock.covers_foot(), "its title bar still lies along the foot");
    assert!(focused(&dock, new).is_empty(), "the one in the corner let go of the keyboard");
    dock.toggle_full_size();
    assert_eq!(dock.front(), Some(answer), "only one in the corner fills the window");

    dock.bring_forward(new);
    assert_eq!((dock.front(), dock.expanded()), (Some(new), Some(new)));
    assert!(!dock.is_full_size(), "it comes back to the corner, as the one in front was in none");
    assert!(focused(&dock, answer).is_empty());
    dock.minimize(new);
    assert_eq!(dock.front(), None);
}
