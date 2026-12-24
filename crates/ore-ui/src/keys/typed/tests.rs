use rune::{Env, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime, el};

use super::*;

/// What a window read of the last key pressed in it.
#[derive(Default)]
struct Heard {
    single: Option<char>,
    chord: Option<Chord>,
    /// Whether the chord it is answers to the press itself.
    answers: bool,
}

/// What pressing the key at `code`, which types `typed` as it is and `base` with nothing held, reads
/// as; the key a script presses, with no keyboard behind it, for no `code`.
fn press(key: Key, mods: Mods, on_layout: Option<(PhysicalKeyCode, char)>) -> Heard {
    let view = |_: &Heard, _: &mut rune::Cx<Heard>| {
        el().key("field").w_full().h_full().focusable(true).on_key(|heard: &mut Heard, event, tx| {
            let chord = typed_chord(event, tx);
            let answers = chord.is_some_and(|chord| chord.matches_tx(event, tx));
            *heard = Heard { single: typed_single(event, tx), chord, answers };
            true
        })
    };
    let mut rt = Runtime::new(Heard::default(), view, (100.0, 100.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("field", false));
    rt.frame(1.0 / 60.0);
    let event = KeyEvent { key, mods };
    match on_layout {
        Some((code, base)) => {
            let text = match &event.key {
                Key::Text(typed) => Some(typed.clone()),
                _ => None,
            };
            let physical = PhysicalInput::Key {
                key: code,
                mods,
                pressed: true,
                repeat: false,
                text,
                consumed_mods: Mods { shift: mods.shift, ..Mods::default() },
            };
            rt.physical_key_input(physical, event, Some(base));
        }
        None => rt.key(event),
    }
    rt.frame(1.0 / 60.0);
    std::mem::take(&mut rt.state)
}

fn text(typed: &str) -> Key {
    Key::Text(typed.to_owned())
}

fn written(heard: &Heard) -> Option<String> {
    heard.chord.map(|chord| chord.to_string())
}

#[test]
fn a_key_on_its_own_is_a_single_key_and_one_held_with_others_a_chord() {
    let e = press(text("e"), Mods::NONE, Some((PhysicalKeyCode::KeyE, 'e')));
    assert_eq!(e.single, Some('e'));
    let capital = press(text("E"), Mods::SHIFT, Some((PhysicalKeyCode::KeyE, 'e')));
    assert_eq!(capital.single, Some('E'));

    let held = press(Key::Command('e'), Mods::CMD, Some((PhysicalKeyCode::KeyE, 'e')));
    assert_eq!((held.single, written(&held).as_deref()), (None, Some("mod+e")));
    assert!(held.answers, "pressed again, it is the shortcut");
    let shifted = press(Key::Command('e'), Mods { shift: true, ..Mods::CMD }, Some((PhysicalKeyCode::KeyE, 'e')));
    assert_eq!(written(&shifted).as_deref(), Some("mod+shift+e"));
    assert!(shifted.answers);
}

#[test]
fn on_a_thai_layout_a_chord_is_named_by_the_key_a_us_keyboard_has_there() {
    let archive = press(text("ำ"), Mods::ALT, Some((PhysicalKeyCode::KeyE, 'ำ')));
    assert_eq!(written(&archive).as_deref(), Some("alt+e"));
    assert!(archive.answers);
}

#[test]
fn keys_that_type_nothing_are_chords_with_or_without_others_held() {
    for (key, name) in
        [(Key::Function(5), "f5"), (Key::Down, "down"), (Key::Backspace, "backspace"), (Key::PageUp, "pageup")]
    {
        let pressed = press(key, Mods::NONE, None);
        assert_eq!((pressed.single, written(&pressed).as_deref()), (None, Some(name)));
        assert!(pressed.answers, "{name}");
    }
    let options = press(Key::Up, Mods::ALT, None);
    assert_eq!(written(&options).as_deref(), Some("alt+up"));
}

#[test]
fn what_no_shortcut_can_have_is_no_chord() {
    assert_eq!(press(Key::CapsLock, Mods::NONE, None).chord, None);
    assert_eq!(press(text("สวัสดี"), Mods::NONE, None).chord, None, "a word an input method typed");
}

#[test]
fn a_key_is_bare_without_the_modifiers_that_make_it_a_command() {
    let bare = |key, mods| is_bare(&KeyEvent { key, mods });
    assert!(bare(text("e"), Mods::NONE));
    assert!(bare(text("E"), Mods::SHIFT));
    assert!(bare(Key::Down, Mods::SHIFT), "it moves the caret");
    assert!(!bare(Key::Command('e'), Mods::CMD));
    assert!(!bare(Key::Left, Mods::ALT));
    assert!(!bare(Key::Function(5), Mods::NONE), "no field has a use for it");
}

#[test]
fn a_chord_named_by_what_shift_types_is_the_one_named_by_its_key() {
    let chord = |written: &str| written.parse::<Chord>().unwrap();
    assert!(same_press(&chord("mod++"), &chord("mod+shift+=")));
    assert!(!same_press(&chord("mod++"), &chord("mod+=")));
    assert!(same_press(&chord("mod+shift+r"), &chord("mod+shift+r")));
    assert!(!same_press(&chord("mod+r"), &chord("mod+shift+r")));
}
