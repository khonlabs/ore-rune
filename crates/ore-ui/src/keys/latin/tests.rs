use super::*;

use PhysicalKeyCode::{Digit1, KeyD, KeyE, KeyI, KeyQ};

#[test]
fn on_a_latin_layout_a_key_means_what_it_types() {
    assert_eq!(shortcut_char("e", Some('e'), Some(KeyE), false), Some('e'));
    assert_eq!(shortcut_char("I", Some('i'), Some(KeyI), true), Some('I'));
    assert_eq!(shortcut_char("!", Some('1'), Some(Digit1), true), Some('!'));
    // Dvorak's E sits where QWERTY's D does, AZERTY's A where its Q does.
    assert_eq!(shortcut_char("e", Some('e'), Some(KeyD), false), Some('e'));
    assert_eq!(shortcut_char("a", Some('a'), Some(KeyQ), false), Some('a'));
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
fn a_key_with_no_layout_behind_it_means_what_it_typed() {
    assert_eq!(shortcut_char("e", None, None, false), Some('e'));
    assert_eq!(shortcut_char("ำ", None, Some(KeyE), false), Some('e'));
}

#[test]
fn only_a_single_character_is_a_shortcut() {
    assert_eq!(shortcut_char("", Some('e'), Some(KeyE), false), None);
    assert_eq!(shortcut_char("ee", Some('e'), Some(KeyE), false), None);
}
