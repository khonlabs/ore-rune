use ore_core::{DraftId, Prefill, fixture};

use super::*;

/// A new message from the work account, whose signature goes under `body`.
fn from_work(body: &str) -> Writing {
    let store = fixture::demo();
    let prefill = Prefill { body: body.to_owned(), ..Prefill::default() };
    Writing::new(Draft::start(DraftId::new("D-1"), &prefill, store.account(fixture::WORK).unwrap()), None)
}

/// Types `text` over what `field` holds, at `now`.
fn type_in(writing: &mut Writing, field: Field, text: &str, now: f64) {
    writing.edit_mut(field).replace_text(text.to_owned());
    writing.typed(field, now);
}

fn focused(writing: &Writing) -> Vec<Field> {
    Field::ALL.into_iter().filter(|&field| writing.edit(field).focused).collect()
}

#[test]
fn the_keyboard_goes_to_to_while_it_is_empty_and_else_to_the_end_of_the_persons_text() {
    let mut new = from_work("");
    assert!(focused(&new).is_empty(), "not before the composer is given it");
    new.refocus();
    assert_eq!(focused(&new), [Field::To]);

    let store = fixture::demo();
    let prefill = Prefill {
        to: Draft::addresses("ploy@ore.example"),
        body: "Thanks!".to_owned(),
        enclosure: Some(fixture::quote("On Fri, Ploy wrote:", "Shipped.")),
        ..Prefill::default()
    };
    let mut reply =
        Writing::new(Draft::start(DraftId::new("D-2"), &prefill, store.account(fixture::WORK).unwrap()), None);
    reply.refocus();
    assert_eq!(focused(&reply), [Field::Body]);
    assert_eq!(reply.edit(Field::Body).range(), (7, 7), "after “Thanks!”, ahead of the signature");
}

#[test]
fn what_is_typed_goes_into_the_draft_and_waits_to_be_kept() {
    let mut writing = from_work("");
    type_in(&mut writing, Field::Subject, "Outbox", 1.0);
    assert_eq!(writing.draft.subject, "Outbox");
    assert_eq!(writing.saving.due(), Some(1.0 + crate::autosave::PAUSE));
    assert_eq!(writing.title(), "Outbox");

    writing.saving = Saving::Saved;
    writing.typed(Field::Subject, 2.0);
    assert_eq!(writing.saving, Saving::Saved, "nothing changed, nothing to keep");
}

#[test]
fn the_title_is_the_subject_once_there_is_one() {
    let mut writing = from_work("");
    assert_eq!(writing.title(), "New Message");
    type_in(&mut writing, Field::Subject, "   ", 1.0);
    assert_eq!(writing.title(), "New Message");
    type_in(&mut writing, Field::Subject, "  Release notes ", 1.0);
    assert_eq!(writing.title(), "Release notes");
}

#[test]
fn another_account_brings_its_signature_and_the_caret_stays_in_the_persons_text() {
    let store = fixture::demo();
    let personal = store.account(fixture::PERSONAL).unwrap();
    let mut writing = from_work("Hello");
    assert_eq!(writing.edit(Field::Body).text, "Hello\n\n-- \nNok\nOre team");
    writing.focus(Field::Body);
    writing.edit_mut(Field::Body).set_caret(2);

    writing.send_from(personal, &personal.email, 3.0);
    assert_eq!((writing.draft.account, writing.draft.from.as_str()), (fixture::PERSONAL, "nok@example.com"));
    assert_eq!(writing.edit(Field::Body).text, "Hello", "the personal account signs nothing");
    assert_eq!(writing.edit(Field::Body).range(), (2, 2));
    assert!(writing.edit(Field::Body).focused, "still typing");
    assert_eq!(writing.saving.due(), Some(3.0 + crate::autosave::PAUSE));

    // A caret in the signature that goes moves to the end of the person's text.
    let mut writing = from_work("Hello");
    let end = writing.edit(Field::Body).text.len();
    writing.edit_mut(Field::Body).set_caret(end);
    writing.send_from(personal, &personal.email, 3.0);
    assert_eq!(writing.edit(Field::Body).range(), (5, 5));
}

#[test]
fn the_same_address_again_changes_nothing() {
    let store = fixture::demo();
    let work = store.account(fixture::WORK).unwrap();
    let mut writing = from_work("Hello");
    writing.send_from(work, &work.email, 3.0);
    assert_eq!(writing.saving, Saving::Saved);
}

#[test]
fn bcc_shows_when_asked_for_and_while_anyone_is_in_it() {
    let mut writing = from_work("");
    assert!(!writing.shows_bcc());
    writing.focus(Field::Bcc);
    assert!(writing.shows_bcc());
    writing.hide_bcc();
    assert!(!writing.shows_bcc());
    assert_eq!(focused(&writing), [Field::To], "the keyboard leaves the row with it");

    type_in(&mut writing, Field::Bcc, "mika@ore.example", 1.0);
    assert!(writing.shows_bcc() && writing.has_bcc());
    writing.hide_bcc();
    assert!(writing.shows_bcc(), "who gets the message stays in sight");
}

#[test]
fn the_keyboard_goes_back_to_the_field_it_was_in_last() {
    let mut writing = from_work("");
    writing.focus(Field::Subject);
    writing.blur();
    assert!(focused(&writing).is_empty());
    writing.refocus();
    assert_eq!(focused(&writing), [Field::Subject]);

    // However the keyboard got there: a click, or Tab.
    writing.blur();
    writing.entered(Field::Cc);
    writing.refocus();
    assert_eq!(focused(&writing), [Field::Cc]);
}

#[test]
fn sending_waits_for_someone_to_send_to_and_for_files_on_their_way() {
    let mut writing = from_work("Hello");
    assert!(!writing.can_send());
    type_in(&mut writing, Field::Cc, "ploy@ore.example", 1.0);
    assert!(writing.can_send(), "anyone in To, Cc or Bcc");

    let attempt = writing.expect(vec!["plan.pdf".to_owned(), "film.mov".to_owned()], Place::Files);
    assert!(!writing.can_send());
    let unreadable = || Err(Unattached::Unreadable("plan.pdf".to_owned()));
    assert_eq!(writing.came(attempt, 0, unreadable(), 2.0), [], "said once the last has come");
    assert!(!writing.can_send(), "one is still on its way");
    assert_eq!(writing.came(attempt, 0, unreadable(), 2.0), [], "it came once");
    assert_eq!(writing.stop(attempt, 1), [Unattached::Unreadable("plan.pdf".to_owned())]);
    assert!(writing.can_send(), "the person stopped the last");
    assert_eq!(writing.stop(attempt, 1), [], "stopped once");
}

#[test]
fn a_file_comes_off_by_what_it_holds() {
    let file = |name: &str, data: &[u8]| OutgoingAttachment {
        name: name.to_owned(),
        mime_type: "text/plain".to_owned(),
        data: Arc::from(data),
    };
    let mut writing = from_work("");
    // Two files with the same name and bytes are still two files.
    writing.attach(vec![file("a.txt", b"same"), file("a.txt", b"same")], 1.0);
    let second = Arc::clone(&writing.draft.files[1].data);
    writing.saving = Saving::Saved;

    writing.remove_file(&second, 2.0);
    assert_eq!(writing.draft.files.len(), 1);
    assert!(!Arc::ptr_eq(&writing.draft.files[0].data, &second));
    assert_eq!(writing.saving.due(), Some(2.0 + crate::autosave::PAUSE));

    writing.saving = Saving::Saved;
    writing.remove_file(&second, 3.0);
    assert_eq!((writing.draft.files.len(), writing.saving), (1, Saving::Saved), "gone already");
}
