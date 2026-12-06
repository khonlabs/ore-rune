use rune::{Chord, ChordKey, ChordMod, KeyPlatform};

use super::{Keys, mac_or, on_mac, single_chord};

const REPLY: Chord = Chord::new(ChordKey::Char('r')).with(ChordMod::Primary);
const TRASH: [Chord; 2] = [Chord::new(ChordKey::Backspace), Chord::new(ChordKey::Delete)];
const ARCHIVE: Chord = Chord::new(ChordKey::Char('a')).with(ChordMod::Primary).with(ChordMod::Ctrl);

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

#[test]
fn a_menu_shows_the_first_chord_and_never_the_single_key() {
    let reply = Keys::single('r').or(&[REPLY]);
    assert_eq!(reply.menu_key(), "mod+r".parse().ok());
    assert_eq!(Keys::single('#').or(&TRASH).menu_key(), "backspace".parse().ok());
    assert_eq!(Keys::single('e').menu_key(), None, "a single key alone gives the menu none");
}

#[test]
fn every_kind_of_chord_is_a_menu_key() {
    static KINDS: [Chord; 6] = [
        Chord::new(ChordKey::Char(',')).with(ChordMod::Primary),
        Chord::new(ChordKey::Char('1')).with(ChordMod::Primary).with(ChordMod::Alt),
        Chord::new(ChordKey::Backspace).with(ChordMod::Primary).with(ChordMod::Shift),
        Chord::new(ChordKey::Right).with(ChordMod::Primary).with(ChordMod::Alt),
        ARCHIVE,
        Chord::new(ChordKey::Down),
    ];
    for chord in &KINDS {
        assert!(Keys::chords(std::slice::from_ref(chord)).menu_key().is_some(), "{chord}");
    }
}

#[test]
fn chords_for_a_mac_alone_are_none_elsewhere() {
    let archive = on_mac(&[ARCHIVE]);
    if KeyPlatform::current() == KeyPlatform::Mac {
        assert_eq!(archive, [ARCHIVE]);
    } else {
        assert!(archive.is_empty());
    }
}

#[test]
fn chords_that_differ_by_platform_are_the_mac_ones_on_a_mac_alone() {
    const ELSEWHERE: Chord = Chord::new(ChordKey::PageDown).with(ChordMod::Ctrl);
    let next = mac_or(&[ARCHIVE], &[ELSEWHERE]);
    if KeyPlatform::current() == KeyPlatform::Mac {
        assert_eq!(next, [ARCHIVE]);
    } else {
        assert_eq!(next, [ELSEWHERE]);
    }
}
