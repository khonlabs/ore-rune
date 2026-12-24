use rune::Key;

use super::*;
use crate::editor::tests::{draft, key, press, type_into};
use crate::tests::{Host, click, host, settle, shown, window};
use crate::{Kind, actions};

/// The editor open on a new event, its guests field empty.
fn editing() -> rune::Runtime<Host> {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| {
        actions::new_event(host);
    });
    settle(&mut rt);
    rt
}

/// Whether the list shows under the field.
fn listed(rt: &rune::Runtime<Host>) -> bool {
    shown(rt, &format!("{}-content", list_key()))
}

fn row(email: &str) -> String {
    format!("{}-option-{email}", list_key())
}

/// The people suggested, by address, in order.
fn suggested(rt: &rune::Runtime<Host>) -> Vec<String> {
    match &rt.state.half.editor.editor().expect("the editor is open").suggesting {
        Suggesting::Hidden => Vec::new(),
        Suggesting::Shown { people, .. } => people.iter().map(|person| person.email.clone()).collect(),
    }
}

/// The guests on the event, each as `Name <address>`.
fn guests(rt: &rune::Runtime<Host>) -> Vec<String> {
    draft(rt).unwrap().guests().map(|guest| format!("{} <{}>", guest.display_name(), guest.email)).collect()
}

fn field(rt: &rune::Runtime<Host>) -> String {
    rt.state.half.editor.editor().unwrap().fields.edit(Field::Guests).text.clone()
}

#[test]
fn people_are_suggested_once_two_letters_are_typed_those_met_on_events_first_never_the_person() {
    let mut rt = editing();
    type_into(&mut rt, "guests-field", "p");
    assert!(suggested(&rt).is_empty() && !listed(&rt), "one letter is too few");
    press(&mut rt, Key::Text("i".to_owned()));
    assert_eq!(suggested(&rt), ["pim@ore.example"]);
    assert!(shown(&rt, &row("pim@ore.example")));

    press(&mut rt, Key::Backspace);
    press(&mut rt, Key::Backspace);
    type_into(&mut rt, "guests-field", "ore");
    assert_eq!(
        suggested(&rt),
        ["ploy@ore.example", "anan@ore.example", "pim@ore.example"],
        "Ploy, who invites the account to events, then the most written to; never the account itself"
    );
}

#[test]
fn return_invites_the_one_highlighted_under_their_name_and_the_arrows_move_the_highlight() {
    let mut rt = editing();
    type_into(&mut rt, "guests-field", "ore");
    for step in [Key::Down, Key::Down, Key::Down, Key::Up] {
        press(&mut rt, step);
    }
    assert_eq!(active_row(rt.state.half.editor.editor().unwrap()), Some(row("pim@ore.example")), "round past the end");
    press(&mut rt, Key::Enter);
    assert_eq!(guests(&rt), ["Pim <pim@ore.example>"]);
    assert_eq!(field(&rt), "");
    assert!(!listed(&rt) && shown(&rt, KEY), "Return invites; it doesn't save");
}

#[test]
fn choosing_someone_keeps_the_guests_typed_before_them_and_leaves_them_out_of_what_comes_next() {
    let mut rt = editing();
    type_into(&mut rt, "guests-field", "mika@ore.example, an");
    assert_eq!(suggested(&rt), ["anan@ore.example"]);
    click(&mut rt, &row("anan@ore.example"));
    assert_eq!(guests(&rt), ["mika@ore.example <mika@ore.example>", "Anan Wong <anan@ore.example>"]);
    assert_eq!(field(&rt), "", "the field empties");
    assert!(!listed(&rt));

    type_into(&mut rt, "guests-field", "an");
    assert!(suggested(&rt).is_empty(), "Anan is invited already");
}

#[test]
fn escape_sends_the_list_away_and_leaves_the_editor_open_until_the_next_letter() {
    let mut rt = editing();
    type_into(&mut rt, "guests-field", "an");
    assert!(listed(&rt));
    press(&mut rt, Key::Escape);
    assert!(!listed(&rt) && shown(&rt, KEY), "the list goes; the editor stays");
    assert_eq!(field(&rt), "an");

    press(&mut rt, Key::Text("a".to_owned()));
    assert_eq!(suggested(&rt), ["anan@ore.example"], "typing again suggests again");
    click(&mut rt, &key("title"));
    assert!(!listed(&rt), "a press elsewhere sends it away");
}

#[test]
fn tab_out_of_the_field_or_leaving_the_calendar_sends_the_list_away() {
    let mut rt = editing();
    type_into(&mut rt, "guests-field", "an");
    press(&mut rt, Key::Tab);
    assert!(!listed(&rt));

    type_into(&mut rt, "guests-field", "a");
    assert!(listed(&rt));
    rt.update(|host, _| host.half.dismiss());
    settle(&mut rt);
    assert!(!listed(&rt) && shown(&rt, KEY), "the editor stays, its field as typed");
    assert_eq!(field(&rt), "ana");
}
