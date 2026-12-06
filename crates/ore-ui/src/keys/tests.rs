use rune::{Chord, ChordKey, ChordMod};

use super::{Keys, single_chord};

const REPLY: Chord = Chord::new(ChordKey::Char('r')).with(ChordMod::Primary);
const TRASH: [Chord; 2] = [Chord::new(ChordKey::Backspace), Chord::new(ChordKey::Delete)];

#[test]
fn a_capital_is_typed_with_shift_and_anything_else_on_its_own() {
    assert_eq!(single_chord('I'), Chord::new(ChordKey::Char('i')).with(ChordMod::Shift));
    assert_eq!(single_chord('e'), Chord::new(ChordKey::Char('e')));
    assert_eq!(single_chord('!'), Chord::new(ChordKey::Char('!')));
}

#[test]
fn a_tooltip_names_the_single_key_while_they_are_on_and_the_first_chord_otherwise() {
    let reply = Keys::single('r').or(&[REPLY]);
    assert_eq!(reply.hint(true).as_deref(), Some("r"));
    assert_eq!(reply.hint(false).as_deref(), Some("mod+r"));

    let mark_read = Keys::single('I');
    assert_eq!(mark_read.hint(true).as_deref(), Some("shift+i"));
    assert_eq!(mark_read.hint(false), None, "nothing else does it");

    let trash = Keys::single('#').or(&TRASH);
    assert_eq!(trash.hint(false).as_deref(), Some("backspace"), "the first chord");
    assert_eq!(Keys::chords(&TRASH).hint(true).as_deref(), Some("backspace"));
}
