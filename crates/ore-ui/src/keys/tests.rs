use rune::{Chord, ChordKey, ChordMod, KeyPlatform};

use super::{Keys, LEAD_WAIT, Lead, Led, Reads, Shortcut, mac_or, on_mac, single_chord};

const REPLY: Chord = Chord::new(ChordKey::Char('r')).with(ChordMod::Primary).with(ChordMod::Alt);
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
    assert_eq!(reply.hint(true), Some(single_chord('r').label()));
    assert_eq!(reply.hint(false), Some(REPLY.label()));

    let mark_read = Keys::single('I');
    assert_eq!(mark_read.hint(true), Some(single_chord('I').label()));
    assert_eq!(mark_read.hint(false), None, "nothing else does it");

    let trash = Keys::single('#').or(&TRASH);
    assert_eq!(trash.hint(false), Some(TRASH[0].label()), "the first chord");
    assert_eq!(Keys::chords(&TRASH).hint(true), Some(TRASH[0].label()));
}

#[test]
fn a_hint_reads_as_the_platform_writes_keys() {
    let mac = KeyPlatform::current() == KeyPlatform::Mac;
    let reads = |keys: Keys, single_keys| keys.hint(single_keys).unwrap_or_default();
    assert_eq!(reads(Keys::single('U'), true), if mac { "⇧U" } else { "Shift+U" }, "not shift+u");
    assert_eq!(reads(Keys::chords(&[REPLY]), false), if mac { "⌥⌘R" } else { "Ctrl+Alt+R" });
    assert_eq!(reads(Keys::single('r'), true), "R", "a key on its own reads as its keycap");
}

#[test]
fn a_menu_shows_the_first_chord_and_never_the_single_key() {
    let reply = Keys::single('r').or(&[REPLY]);
    assert_eq!(reply.menu_key(), "mod+alt+r".parse().ok());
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

#[test]
fn a_lead_waits_for_the_next_key_and_leads_it_then_lets_go() {
    let leads = |key| key == 'g';
    let mut lead = Lead::Idle;
    assert_eq!(lead.step(Some('g'), 10.0, leads), Led::Waits);
    assert_eq!(lead.waiting(10.5), Some('g'));
    assert_eq!(lead.step(Some('i'), 10.5, leads), Led::Key { lead: Some('g') });
    assert_eq!(lead, Lead::Idle);
    assert_eq!(lead.step(Some('i'), 11.0, leads), Led::Key { lead: None }, "i alone is i");
}

#[test]
fn a_lead_that_waited_too_long_or_met_another_key_leads_nothing() {
    let leads = |key| key == 'g';
    let mut lead = Lead::Idle;
    let _ = lead.step(Some('g'), 0.0, leads);
    assert_eq!(lead.waiting(LEAD_WAIT + 0.1), None);
    assert_eq!(lead.step(Some('i'), LEAD_WAIT + 0.1, leads), Led::Key { lead: None });

    let _ = lead.step(Some('g'), 5.0, leads);
    assert_eq!(lead.step(None, 5.1, leads), Led::Key { lead: Some('g') }, "an arrow ends the wait");
    assert_eq!(lead, Lead::Idle);
    let _ = lead.step(Some('g'), 6.0, leads);
    assert_eq!(lead.step(Some('g'), 6.1, leads), Led::Key { lead: Some('g') }, "g then g leads g");
}

#[test]
fn a_key_after_a_lead_reads_as_both() {
    let mac = KeyPlatform::current() == KeyPlatform::Mac;
    assert_eq!(Keys::then('g', 'i').hint(true).as_deref(), Some("G I"));
    assert_eq!(Keys::then('*', 'U').hint(true).as_deref(), Some(if mac { "* ⇧U" } else { "* Shift+U" }));
    assert_eq!(Keys::then('g', 'i').hint(false), None);
}

#[test]
fn keys_without_anothers_keep_the_rest_of_theirs() {
    let trash = Keys::single('#').or(&TRASH);
    assert_eq!(trash.without(&Keys::single('#')), Keys::chords(&TRASH));
    assert_eq!(trash.without(&Keys::chords(&TRASH[..1])), Keys::single('#').or(&TRASH[1..]));
    assert_eq!(trash.without(&Keys::single('e')), trash);
    assert!(trash.without(&trash).is_none());
    assert!(!Keys::NONE.shares(&Keys::NONE), "no keys are nobody's");
}

#[test]
fn a_key_that_leads_others_shares_with_them_as_they_wait_for_each_other() {
    let go = Keys::then('g', 'i');
    assert!(Keys::single('g').shares(&go));
    assert!(go.shares(&Keys::single('g')));
    assert!(!go.shares(&Keys::then('g', 's')));
    assert!(!go.shares(&Keys::single('i')), "i alone is i");
}

#[test]
fn shortcuts_clash_where_a_press_would_be_both_and_neither_gives_way() {
    let keys = Keys::single('c');
    let shortcut =
        |name, reads, over| Shortcut { name, does: name, keys, own: keys, built_in: Keys::NONE, reads, over };
    let clash = |one: Shortcut, other: Shortcut| {
        let both = (one.clashes(&one.keys, &other), other.clashes(&other.keys, &one));
        assert_eq!(both.0, both.1, "either way round");
        both.0
    };
    let archive = shortcut("archive", Reads::Mail, None);
    let new_message = shortcut("new-message", Reads::Window, None);
    let new_event = shortcut("new-event", Reads::Calendar, Some("new-message"));
    assert!(!clash(archive, archive), "it is its own");
    assert!(clash(archive, new_message));
    assert!(!clash(archive, new_event), "the mail or the calendar shows, never both");
    assert!(!clash(new_event, new_message), "the one gives way to the other");
    assert!(clash(shortcut("bold", Reads::Writing, None), new_event), "a composer floats over either");
}
