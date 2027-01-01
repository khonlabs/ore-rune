use rune::{InputSource, Key, KeyEvent, Mods};

use super::from_browser;
use crate::keys::follow_input_source;

#[test]
fn a_key_over_a_page_is_the_one_the_window_hears() {
    let typed = |key: &str| Some(Key::Text(key.to_owned()));
    let press = |key, code, mods| from_browser(key, code, mods).map(|event: KeyEvent| event.key.clone());
    assert_eq!(press("e", "KeyE", Mods::NONE), typed("e"));
    assert_eq!(press("?", "Slash", Mods { shift: true, ..Mods::NONE }), typed("?"));
    assert_eq!(press("PageDown", "PageDown", Mods::NONE), Some(Key::PageDown));
    assert_eq!(press("ArrowDown", "ArrowDown", Mods::NONE), Some(Key::Down));
    assert_eq!(press(" ", "Space", Mods::NONE), typed(" "));
    assert_eq!(press("Unidentified", "", Mods::NONE), None);
}

#[test]
fn a_chord_over_a_page_is_a_command_whatever_shift_does_to_its_letter() {
    let held = Mods { cmd: true, ctrl: true, shift: true, ..Mods::NONE };
    assert_eq!(from_browser("N", "KeyN", held), Some(KeyEvent { key: Key::Command('n'), mods: held }));
}

#[test]
fn a_key_in_another_script_is_the_one_a_us_keyboard_has_there() {
    let typed = |key: &str| Some(Key::Text(key.to_owned()));
    let press = |key, code, mods| from_browser(key, code, mods).map(|event: KeyEvent| event.key.clone());
    assert_eq!(press("ำ", "KeyE", Mods::NONE), typed("e"));
    assert_eq!(press("ฎ", "KeyE", Mods { shift: true, ..Mods::NONE }), typed("E"));
    assert_eq!(press("ำ", "", Mods::NONE), None, "nowhere to place it");

    follow_input_source(&InputSource::new().with_ascii_capable(false));
    assert_eq!(press("/", "Digit2", Mods::NONE), typed("2"), "a sign of Latin too, once the layout is known");
    follow_input_source(&InputSource::UNKNOWN);
}
