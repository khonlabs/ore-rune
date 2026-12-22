use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::tests::{click, command, only, settle, type_text, writing_new};

fn press(rt: &mut rune::Runtime<crate::tests::Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn shown(rt: &rune::Runtime<crate::tests::Host>) -> Vec<String> {
    match &only(rt).suggesting {
        Suggesting::Hidden => Vec::new(),
        Suggesting::Shown { people, .. } => people.iter().map(|person| person.email.clone()).collect(),
    }
}

fn id(rt: &rune::Runtime<crate::tests::Host>) -> ComposerId {
    rt.state.dock.composers()[0].id
}

#[test]
fn typing_part_of_a_name_suggests_whom_the_person_writes_with_and_return_puts_them_in() {
    let mut rt = writing_new();
    type_text(&mut rt, "p");
    assert!(shown(&rt).is_empty(), "one letter is too few");
    type_text(&mut rt, "l");
    assert_eq!(shown(&rt), ["ploy@ore.example"]);
    let ploy = format!("{}-option-ploy@ore.example", list_key(id(&rt)));
    assert!(rt.find(&ploy).is_some(), "the list hangs under To");

    press(&mut rt, Key::Enter);
    assert_eq!(only(&rt).draft.to, "Ploy Srisuk <ploy@ore.example>");
    assert!(shown(&rt).is_empty());

    type_text(&mut rt, "pl");
    assert!(shown(&rt).is_empty(), "someone the message goes to already is not suggested again");
}

#[test]
fn escape_sends_the_list_away_and_a_press_on_someone_puts_them_in() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy");
    assert!(!shown(&rt).is_empty());
    press(&mut rt, Key::Escape);
    assert!(shown(&rt).is_empty());
    assert_eq!(only(&rt).draft.to, "ploy", "what was typed stays");

    type_text(&mut rt, " ");
    let ploy = format!("{}-option-ploy@ore.example", list_key(id(&rt)));
    click(&mut rt, &ploy);
    assert_eq!(only(&rt).draft.to, "Ploy Srisuk <ploy@ore.example>");
}

#[test]
fn the_subject_suggests_no_one() {
    assert!(Field::Cc.takes_people() && Field::Bcc.takes_people());
    assert!(!Field::Subject.takes_people() && !Field::Body.takes_people());
}

#[test]
fn the_list_goes_as_the_keyboard_leaves_the_field_it_suggests_for() {
    let mut rt = writing_new();
    type_text(&mut rt, "pl");
    assert!(!shown(&rt).is_empty());
    command(&mut rt, Key::Command('4'), false, true);
    assert!(shown(&rt).is_empty(), "nothing is typed in To any more");
    let ploy = format!("{}-option-ploy@ore.example", list_key(id(&rt)));
    assert!(rt.find(&ploy).is_none());
}
