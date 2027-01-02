use super::*;

use PhysicalKeyCode::{Digit1, Digit2, Digit3, KeyD, KeyE, KeyI, KeyQ, Minus, Space};

/// What `read` reads while the person types on a layout macOS calls Thai's, or any of another script.
fn on_another_script<T>(read: impl FnOnce() -> T) -> T {
    follow_input_source(&InputSource::new().with_ascii_capable(false));
    let read = read();
    follow_input_source(&InputSource::UNKNOWN);
    read
}

#[test]
fn on_a_latin_layout_a_key_means_what_it_types() {
    assert_eq!(shortcut_char("e", Some('e'), Some(KeyE), false), Some('e'));
    assert_eq!(shortcut_char("I", Some('i'), Some(KeyI), true), Some('I'));
    assert_eq!(shortcut_char("!", Some('1'), Some(Digit1), true), Some('!'));
    // Dvorak's E sits where QWERTY's D does, AZERTY's A where its Q does.
    assert_eq!(shortcut_char("e", Some('e'), Some(KeyD), false), Some('e'));
    assert_eq!(shortcut_char("a", Some('a'), Some(KeyQ), false), Some('a'));
    // AZERTY has é where a US keyboard has 2, which takes Shift there, and a German one ? over ß.
    assert_eq!(shortcut_char("é", Some('é'), Some(Digit2), false), Some('é'));
    assert_eq!(shortcut_char("2", Some('é'), Some(Digit2), true), Some('2'));
    assert_eq!(shortcut_char("?", Some('ß'), Some(Minus), true), Some('?'));
}

#[test]
fn on_a_thai_layout_a_key_means_what_a_us_keyboard_has_there() {
    assert_eq!(shortcut_char("ำ", Some('ำ'), Some(KeyE), false), Some('e'));
    assert_eq!(shortcut_char("ณ", Some('ร'), Some(KeyI), true), Some('I'));
    // Shift-1 types "+" there: still the key of "!".
    assert_eq!(shortcut_char("+", Some('ๅ'), Some(Digit1), true), Some('!'));
    assert_eq!(shortcut_char("ำ", Some('ำ'), None, false), None, "nowhere to place it");
}

#[test]
fn a_latin_sign_or_digit_on_a_thai_layout_means_what_a_us_keyboard_has_there_too() {
    on_another_script(|| {
        // The 2 and 3 keys type / and - there, and Thai digits with Shift.
        assert_eq!(shortcut_char("/", Some('/'), Some(Digit2), false), Some('2'));
        assert_eq!(shortcut_char("๑", Some('/'), Some(Digit2), true), Some('@'));
        assert_eq!(shortcut_char("-", Some('-'), Some(Digit3), false), Some('3'));
        assert_eq!(shortcut_char("๒", Some('-'), Some(Digit3), true), Some('#'));
        assert_eq!(shortcut_char(" ", Some(' '), Some(Space), false), Some(' '), "no key of a US keyboard's alone");
    });
}

#[test]
fn a_layout_types_latin_when_the_system_says_so_or_its_keys_do() {
    let source = InputSource::new();
    let (thai, french) = (|place| (place == KeyE).then_some('ำ'), |place| (place == Digit2).then_some('É'));
    let says = |latin| source.clone().with_ascii_capable(latin);
    assert_eq!(script_of(&says(true), thai), Script::Latin, "macOS knows its own");
    assert_eq!(script_of(&says(false), french), Script::Other);
    assert_eq!(script_of(&source, thai), Script::Other);
    assert_eq!(script_of(&source, french), Script::Latin);
    assert_eq!(script_of(&InputSource::UNKNOWN, |_| None), Script::Latin, "where nothing tells");
    // An input method for Japanese types no Latin itself, from the keys of a layout that does.
    assert_eq!(script_of(&says(false).with_uses_ime(true), french), Script::Latin);
}

#[test]
fn a_key_with_no_layout_behind_it_means_what_it_typed() {
    assert_eq!(shortcut_char("e", None, None, false), Some('e'));
    assert_eq!(shortcut_char("ำ", None, Some(KeyE), false), Some('e'));
}

#[test]
fn only_a_single_character_is_a_shortcut() {
    assert_eq!(shortcut_char("", Some('e'), Some(KeyE), false), None);
    assert_eq!(shortcut_char("ee", Some('e'), Some(KeyE), false), None);
}
