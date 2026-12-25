use ore_core::{Draft, DraftId, Prefill, fixture};

use super::*;
use crate::dock::{Opened, Stage};
use crate::writing::{Field, Writing};

fn writing(id: &str) -> Stage {
    let prefill =
        Prefill { to: Vec::new(), subject: id.to_owned(), body: "Khao soi?".to_owned(), ..Prefill::default() };
    let store = fixture::demo();
    let draft = Draft::start(DraftId::new(id), &prefill, store.account(fixture::PERSONAL).unwrap());
    Stage::Writing(Box::new(Writing::new(draft, None)))
}

#[test]
fn a_composer_whose_message_comes_back_is_as_the_person_left_it() {
    let mut dock = Dock::default();
    let sent = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    let other = dock.add(Opened::New, Seat::Corner, writing("D-2"));
    dock.bring_forward(sent);
    dock.toggle_full_size();
    let writing = dock.writing_mut(sent).unwrap();
    writing.focus(Field::Body);
    writing.edit_mut(Field::Body).set_caret(4);

    let draft = dock.send_off(sent).unwrap();
    assert_eq!((dock.front(), dock.composers().len()), (None, 1), "it closed");
    assert_eq!(dock.sent().collect::<Vec<_>>(), [&draft.id]);

    assert_eq!(dock.take_back(&draft), Some(sent));
    assert!(dock.is_full_size() && dock.front() == Some(sent), "as large as it was");
    assert_eq!(dock.composers().iter().map(|composer| composer.id).collect::<Vec<_>>(), [sent, other], "in its place");
    let body = dock.writing(sent).unwrap().edit(Field::Body);
    assert_eq!((body.focused, body.range().1), (true, 4), "with the caret where it was");
    assert_eq!(dock.sent().count(), 0);
}

#[test]
fn a_message_that_went_brings_no_composer_back() {
    let mut dock = Dock::default();
    let id = dock.add(Opened::New, Seat::Corner, writing("D-1"));
    let draft = dock.send_off(id).unwrap();
    dock.forget_sent(&draft.id);
    assert_eq!(dock.take_back(&draft), None, "it went, and its composer with it");
    assert!(dock.is_empty());
}
