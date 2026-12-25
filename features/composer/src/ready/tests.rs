use ore_core::{Draft, DraftId, Prefill, fixture};
use rune::TextEdit;

use super::*;
use crate::dock::{Dock, Opened, Seat, Stage};
use crate::files::Place;

/// A dock with one message open in it, to no one yet.
fn written() -> (Dock, crate::ComposerId) {
    let store = fixture::demo();
    let draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(fixture::PERSONAL).unwrap());
    let mut dock = Dock::default();
    let id = dock.add(Opened::New, Seat::Corner, Stage::Writing(Box::new(Writing::new(draft, None))));
    (dock, id)
}

#[test]
fn what_the_person_has_to_see_to_is_said_before_what_only_takes_a_while() {
    let (mut dock, id) = written();
    dock.writing_mut(id).unwrap().expect(vec!["film.mov".to_owned()], Place::Files);
    assert_eq!(dock.ready(id), Err(NotYet::NoRecipients), "waiting for the file would change nothing");
    *dock.edit_mut(id, Field::To).unwrap() = TextEdit::new("ploy@ore.example".to_owned());
    assert_eq!(dock.ready(id), Err(NotYet::FilesComing));
}

#[test]
fn only_what_passes_by_itself_is_waited_for_and_all_else_is_said() {
    use NotYet::{AssistantWriting, FilesComing, NoRecipients, Opening, OriginalComing, VersionComing};
    for why in [Opening, NoRecipients, AssistantWriting, VersionComing, OriginalComing, FilesComing] {
        assert_eq!(why.alert().is_none(), why.is_waited_for(), "{why:?}");
        assert!(!why.help().is_empty());
    }
    let to = |why: NotYet| why.alert().and_then(|alert| alert.then);
    assert_eq!((to(NoRecipients), to(AssistantWriting)), (Some(Field::To), None), "the caret goes where it is wanted");
}
