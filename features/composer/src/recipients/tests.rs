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

#[test]
fn a_person_chosen_takes_the_place_of_what_is_typed() {
    let mut edit = edit("jane@x.com");
    edit.insert("plo");
    choose(&mut edit, "Ploy Srisuk <ploy@x.com>");
    assert_eq!(field(&edit), "jane@x.com, Ploy Srisuk <ploy@x.com>");
    assert_eq!(chips(&edit).last().map(|(label, _)| *label), Some("Ploy Srisuk"));
}
