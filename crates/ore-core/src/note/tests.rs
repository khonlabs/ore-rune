use super::*;

fn note(text: &str) -> Note {
    Note { text: text.to_owned(), ..Note::new(NoteId(1), Timestamp::UNIX_EPOCH) }
}

#[test]
fn a_note_is_called_by_its_first_line_with_anything_on_it() {
    assert_eq!(note("\n  \nCall Ploy\nabout the hero").title().as_deref(), Some("Call Ploy"));
    assert_eq!(note("## Launch week").title().as_deref(), Some("Launch week"));
    assert_eq!(note("- [ ] Book the room").title().as_deref(), Some("Book the room"));
    assert_eq!(note("- \n- Rent").title().as_deref(), Some("Rent"), "an item with nothing in it names nothing");
}

#[test]
fn a_long_first_line_names_it_by_its_start() {
    let title = note(&"ก".repeat(200)).title().expect("it has words");
    assert_eq!(title.chars().count(), TITLE);
}

#[test]
fn a_note_of_spaces_alone_is_blank_and_has_no_name() {
    let blank = note(" \n\t");
    assert!(blank.is_blank());
    assert_eq!(blank.title(), None);
}
