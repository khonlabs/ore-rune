use super::*;

fn chips(edit: &TextEdit) -> Vec<(&str, &str)> {
    edit.pills().map(|(range, id)| (&edit.text[range], id)).collect()
}

#[test]
fn each_address_opens_as_a_chip_by_name_and_what_names_none_as_words() {
    let edit = edit(r#""Doe, Jane" <jane@x.com>, bob@y.com, Ploy"#);
    assert_eq!(chips(&edit), [("Doe, Jane", r#""Doe, Jane" <jane@x.com>"#), ("bob@y.com", "bob@y.com")]);
    assert_eq!(edit.text, "Doe, Jane bob@y.com Ploy, ");
    assert_eq!(field(&edit), r#""Doe, Jane" <jane@x.com>, bob@y.com, Ploy"#, "kept as it goes");
}

#[test]
fn a_name_that_reads_as_another_address_shows_with_the_one_it_goes_to() {
    let label = |name: &str| label(&Address::new(name, "nok@evil.example"));
    assert_eq!(label("ploy@example.com"), "\"ploy@example.com\" <nok@evil.example>");
    assert_eq!([label("Nok@Evil.example"), label("Nok")], ["Nok@Evil.example", "Nok"]);
}

#[test]
fn an_entry_becomes_a_chip_once_finished_and_not_while_still_typed() {
    let mut edit = edit("Jane <jane@x.com>");
    edit.insert("ploy@x.co");
    assert!(!chip(&mut edit, false), "it may yet be ploy@x.com");
    assert_eq!(typing(&edit), "ploy@x.co");
    edit.insert("m,");
    assert!(chip(&mut edit, false));
    assert_eq!(chips(&edit).len(), 2);
    assert_eq!(field(&edit), "Jane <jane@x.com>, ploy@x.com");
    edit.insert("bo");
    assert_eq!(typing(&edit), "bo");

    edit.insert("b@y.com");
    assert!(chip(&mut edit, true), "leaving the field finishes it");
    assert_eq!(chips(&edit).len(), 3);
    assert_eq!(edit.range().0, edit.text.len(), "the caret after them");
}

/// Types `text` in `edit` a character at a time, as a person does.
fn type_in(edit: &mut TextEdit, text: &str) {
    for c in text.chars() {
        edit.insert(&c.to_string());
        chip(edit, false);
    }
}

#[test]
fn a_person_chosen_takes_the_place_of_what_is_typed() {
    let mut edit = edit("jane@x.com");
    edit.insert("plo");
    choose(&mut edit, &Address::new("Ploy Srisuk", "ploy@x.com"));
    assert_eq!(field(&edit), "jane@x.com, Ploy Srisuk <ploy@x.com>");
    assert_eq!(chips(&edit).last().map(|(label, _)| *label), Some("Ploy Srisuk"));
    edit.undo();
    assert_eq!(field(&edit), "jane@x.com, plo", "one step to take back");
}

#[test]
fn a_person_chosen_by_a_name_with_a_comma_takes_the_place_of_all_of_it() {
    let mut edit = edit("");
    type_in(&mut edit, "Nok, Doe, Ja");
    choose(&mut edit, &Address::new("Doe, Jane", "jane@x.com"));
    assert_eq!(field(&edit), r#"Nok, "Doe, Jane" <jane@x.com>"#);
}

#[test]
fn a_person_chosen_among_the_chips_goes_where_they_were_typed() {
    let mut edit = edit("Jane <jane@x.com>, bob@y.com");
    edit.set_caret(5);
    type_in(&mut edit, "plo");
    assert_eq!(typing(&edit), "plo", "what is typed is where the caret is, not after the last chip");
    choose(&mut edit, &Address::email("ploy@x.com"));
    assert_eq!(field(&edit), "Jane <jane@x.com>, ploy@x.com, bob@y.com");
    type_in(&mut edit, "kai@z.com ");
    assert_eq!(field(&edit), "Jane <jane@x.com>, ploy@x.com, kai@z.com, bob@y.com", "the caret stays there");
}

#[test]
fn an_address_typed_before_a_chip_is_typed_whole() {
    let mut edit = edit("Jane <jane@x.com>");
    edit.set_caret(0);
    type_in(&mut edit, "bob@y.com ");
    assert_eq!(field(&edit), "bob@y.com, Jane <jane@x.com>");
    assert_eq!(edit.range(), (10, 10), "the caret after it, before Jane");
}

#[test]
fn an_address_the_caret_moved_on_from_is_finished() {
    let mut edit = edit("Jane <jane@x.com>");
    edit.set_caret(0);
    type_in(&mut edit, "bob@y.com");
    edit.set_caret(edit.text.len());
    type_in(&mut edit, "k");
    assert_eq!(chips(&edit).len(), 2);
    assert_eq!(typing(&edit), "k");
}

#[test]
fn addresses_pasted_apart_by_spaces_are_each_a_chip() {
    let mut edit = edit("");
    edit.paste("a@x.com b@y.com Jane Doe c@z.com");
    chip(&mut edit, true);
    assert_eq!(field(&edit), "a@x.com, b@y.com, Jane Doe <c@z.com>");
    assert_eq!(chips(&edit).len(), 3);
}

#[test]
fn an_address_left_unfinished_stays_words_to_put_right() {
    let mut edit = edit("");
    edit.insert("ploy@");
    assert!(!chip(&mut edit, true));
    edit.insert("x.com");
    assert!(chip(&mut edit, true));
    assert_eq!(chips(&edit), [("ploy@x.com", "ploy@x.com")]);
}

#[test]
fn undoing_a_chip_gives_back_what_was_typed_and_redoing_it_the_chip() {
    let mut edit = edit("");
    type_in(&mut edit, "Jane <jane@x.com>");
    assert_eq!(edit.text, "Jane ");
    edit.undo();
    assert_eq!((edit.text.as_str(), chips(&edit).len()), ("Jane <jane@x.com>", 0));
    edit.redo();
    assert_eq!(chips(&edit), [("Jane", "Jane <jane@x.com>")]);
}

#[test]
fn entries_pasted_a_line_each_take_the_place_of_what_is_selected() {
    let mut edit = edit("Jane <jane@x.com>, bob@y.com");
    edit.set_selection(0, edit.text.len());
    paste(&mut edit, "kai@z.com\nploy@x.com\n");
    chip(&mut edit, false);
    assert_eq!(field(&edit), "kai@z.com, ploy@x.com");
    edit.insert("nok");
    paste(&mut edit, "a@x.com\nb@x.com");
    chip(&mut edit, false);
    assert_eq!(field(&edit), "kai@z.com, ploy@x.com, nok, a@x.com, b@x.com", "apart from what was being typed");
}

#[test]
fn return_ends_the_entry_the_caret_is_on() {
    let mut edit = edit("ploy@x.com");
    assert!(!end_entry(&mut edit), "nothing is typed after the chip");
    type_in(&mut edit, "nok@x.com");
    edit.set_caret(edit.text.len() - 3);
    assert!(end_entry(&mut edit) && chip(&mut edit, false), "from inside it too");
    assert_eq!(field(&edit), "ploy@x.com, nok@x.com");
    type_in(&mut edit, "Kai");
    assert!(end_entry(&mut edit));
    assert!(!end_entry(&mut edit), "once");
    type_in(&mut edit, "a@x.com");
    assert_eq!(field(&edit), "ploy@x.com, nok@x.com, Kai, a@x.com", "what names no address stays, apart");
}

mod in_a_composer {
    use rune::{ClipboardContent, Key, Runtime};

    use crate::tests::{Host, click, command, enter, only, settle, type_text, writing_new};
    use crate::writing::Field;

    fn chips(rt: &Runtime<Host>) -> usize {
        only(rt).edit(Field::To).pills().count()
    }

    #[test]
    fn return_after_each_address_makes_it_a_chip_and_the_next_one_its_own() {
        let mut rt = writing_new();
        for address in ["ploy@new.example", "nok@new.example"] {
            type_text(&mut rt, address);
            enter(&mut rt);
        }
        enter(&mut rt);
        assert_eq!(only(&rt).draft.to, "ploy@new.example, nok@new.example");
        assert_eq!(chips(&rt), 2);
    }

    #[test]
    fn undo_gives_back_what_was_typed_for_a_chip_and_it_stays_so() {
        let mut rt = writing_new();
        type_text(&mut rt, "ploy@ore.example");
        type_text(&mut rt, ",");
        assert_eq!(chips(&rt), 1);
        command(&mut rt, Key::Text("z".to_owned()), false, false);
        assert_eq!(chips(&rt), 0, "not made a chip again at once");
        assert_eq!(only(&rt).edit(Field::To).text, "ploy@ore.example,");
        assert_eq!(only(&rt).draft.to, "ploy@ore.example");
        command(&mut rt, Key::Text("z".to_owned()), true, false);
        assert_eq!(chips(&rt), 1);
    }

    #[test]
    fn a_column_pasted_over_the_recipients_selected_replaces_them() {
        let mut rt = writing_new();
        type_text(&mut rt, "ploy@ore.example, nok@ore.example,");
        command(&mut rt, Key::Command('a'), false, false);
        rt.paste_content(ClipboardContent::new("kai@ore.example\nmika@ore.example\n"));
        settle(&mut rt);
        assert_eq!(only(&rt).draft.to, "kai@ore.example, mika@ore.example");
        assert_eq!(chips(&rt), 2);
    }

    #[test]
    fn a_name_and_an_address_typed_bare_go_as_they_are_meant() {
        let mut rt = writing_new();
        type_text(&mut rt, "Ploy Srisuk ploy@ore.example nok@ore.example");
        rt.update(|host, _| {
            let id = host.dock.expanded().expect("expanded");
            let writing = host.dock.writing_mut(id).unwrap();
            writing.focus(Field::Body);
        });
        settle(&mut rt);
        type_text(&mut rt, "Lunch?");
        click(&mut rt, "composer-1-send");
        let [sent] = rt.state.sent.as_slice() else { panic!("one message sent") };
        assert_eq!(sent.to, "Ploy Srisuk <ploy@ore.example>, nok@ore.example");
    }
}
