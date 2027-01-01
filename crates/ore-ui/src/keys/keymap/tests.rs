use rune::{Chord, ChordKey, ChordMod};

use super::*;

const fn command(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Archive,
    Reply,
    GoToInbox,
    Refresh,
}

const ARCHIVE: Binding<Does> = Binding::new("archive", Does::Archive, Keys::single('e').or(&[command('e')]));
const REPLY: Binding<Does> = Binding::new("reply", Does::Reply, Keys::single('r').or(&[command('r')]));
const GO: Binding<Does> = Binding::new("go", Does::GoToInbox, Keys::then('g', 'i'));
const REFRESH: Binding<Does> = Binding::new("refresh", Does::Refresh, Keys::chords(&[command('r')]));

fn changed(changes: &[(&'static str, Keys)]) -> Keymap {
    let mut keymap = Keymap::default();
    for &(name, keys) in changes {
        keymap.change(Change { name, keys: Some(keys) });
    }
    keymap
}

/// The keys a settings file holds for a shortcut.
fn typed(keys: &[&str]) -> Value {
    Value::from(keys.to_vec())
}

/// `keymap` as a settings file reads back.
fn file(keymap: &Keymap) -> BTreeMap<String, Value> {
    keymap.written().into_iter().map(|(name, keys)| (name.to_owned(), keys)).collect()
}

#[test]
fn a_shortcut_has_the_persons_keys_until_they_give_it_back_its_own() {
    let mut keymap = changed(&[("archive", Keys::single('y'))]);
    assert_eq!(keymap.keys(&ARCHIVE), Keys::single('y'));
    assert_eq!(keymap.keys(&REPLY), REPLY.keys);
    assert!(keymap.shortcut(&ARCHIVE, "Archive", Reads::Mail).is_changed());

    keymap.change(Change { name: "archive", keys: None });
    assert_eq!(keymap.keys(&ARCHIVE), ARCHIVE.keys);
    assert_eq!(keymap, Keymap::default());
}

#[test]
fn a_change_to_the_keys_a_shortcut_comes_with_is_none() {
    let archive = changed(&[("archive", Keys::single('y'))]).shortcut(&ARCHIVE, "Archive", Reads::Mail);
    assert_eq!(Change::new(&archive, ARCHIVE.keys).keys, None);
    assert_eq!(Change::new(&archive, Keys::NONE).keys, Some(Keys::NONE), "no keys is a choice");
}

#[test]
fn what_the_person_changed_reads_back_as_it_was_written() {
    let plus = Keys::single('+').or(&[command('+'), command('=').with(ChordMod::Shift)]);
    let arrows = Keys::chords(&[Chord::new(ChordKey::Up), Chord::new(ChordKey::Function(5)).with(ChordMod::Alt)]);
    let keymap =
        changed(&[("archive", plus), ("reply", Keys::NONE), ("go", Keys::then('*', 'I')), ("refresh", arrows)]);
    let written = file(&keymap);
    assert_eq!(written["archive"], typed(&["+", "mod+plus", "mod+shift+="]));
    assert_eq!(written["go"], typed(&["* I"]));
    assert_eq!(written["reply"], typed(&[]));
    assert_eq!(Keymap::read(written), keymap);
}

#[test]
fn keys_that_dont_read_leave_the_shortcut_those_it_comes_with_and_stay_in_the_file() {
    let kept = BTreeMap::from([
        ("archive".to_owned(), typed(&["mod+nonsense"])),
        ("reply".to_owned(), typed(&["f1", "f2", "f3", "f4", "f5"])),
        ("refresh".to_owned(), Value::Bool(true)),
        ("go".to_owned(), typed(&["y"])),
    ]);
    let mut keymap = Keymap::read(kept.clone());
    assert_eq!(keymap.keys(&ARCHIVE), ARCHIVE.keys);
    assert_eq!(keymap.keys(&REPLY), REPLY.keys, "more chords than a shortcut has");
    assert_eq!(keymap.keys(&REFRESH), REFRESH.keys);
    assert_eq!(keymap.keys(&GO), Keys::single('y'), "one that doesn't read costs the others nothing");

    keymap.change(Change { name: "reply", keys: Some(Keys::single('h')) });
    let changed = BTreeMap::from([("reply".to_owned(), typed(&["h"]))]);
    assert_eq!(file(&keymap), BTreeMap::from_iter(kept.into_iter().chain(changed)), "the rest as it was");
}

/// `keymap` as its shortcuts have it, each read where it is in Ore, the reply's first.
fn settled(mut keymap: Keymap) -> Keymap {
    let shortcuts = [
        keymap.shortcut(&REPLY, "Reply", Reads::Mail),
        keymap.shortcut(&ARCHIVE, "Archive", Reads::Mail),
        keymap.shortcut(&GO, "Go to Inbox", Reads::Mail),
        keymap.shortcut(&REFRESH, "Refresh", Reads::Calendar),
    ];
    keymap.settle(&shortcuts);
    keymap
}

#[test]
fn a_key_the_person_put_on_a_shortcut_is_gone_from_the_one_that_came_with_it_and_from_no_other_key_of_its() {
    let own = Keys::single('y').or(&[command('r')]);
    let keymap = settled(changed(&[("archive", own)]));
    assert_eq!(keymap.keys(&ARCHIVE), own);
    assert_eq!(keymap.keys(&REPLY), Keys::single('r'), "its single key is still its own");
    assert_eq!(keymap.keys(&REFRESH), REFRESH.keys, "the mail's key is never read in the calendar");
    assert_eq!(settled(Keymap::default()), Keymap::default());
}

#[test]
fn what_a_shortcut_gave_up_is_no_change_of_the_persons_and_is_back_once_the_other_is() {
    let mut keymap = settled(changed(&[("archive", Keys::single('r'))]));
    assert!(keymap.keys(&REPLY).single.is_none());
    let reply = keymap.shortcut(&REPLY, "Reply", Reads::Mail);
    assert!(!reply.is_changed());
    assert_eq!(reply.own, REPLY.keys);
    assert_eq!(file(&keymap).into_keys().collect::<Vec<_>>(), ["archive"]);

    keymap.change(Change { name: "archive", keys: None });
    assert_eq!(settled(keymap), Keymap::default());
}

#[test]
fn a_key_the_person_put_on_two_shortcuts_is_the_firsts_alone() {
    let keymap = settled(changed(&[("archive", Keys::single('y')), ("reply", Keys::single('y'))]));
    assert_eq!(keymap.keys(&REPLY), Keys::single('y'));
    assert!(keymap.keys(&ARCHIVE).is_none());
}

#[test]
fn a_key_put_on_one_shortcut_that_leads_the_keys_of_another_is_its_alone() {
    let keymap = settled(changed(&[("archive", Keys::single('g'))]));
    assert!(keymap.keys(&GO).is_none(), "g never waits for an i");
    // Its own first key, on its own, is as new to it.
    let keymap = settled(changed(&[("go", Keys::single('g')), ("archive", Keys::then('g', 'e'))]));
    assert_eq!((keymap.keys(&ARCHIVE), keymap.keys(&GO)), (Keys::then('g', 'e'), Keys::NONE));
}

#[test]
fn a_lead_is_the_first_key_of_the_persons_own_pair_too() {
    let table = [ARCHIVE, GO];
    assert!(Keymap::default().leads(&table, 'g'));
    let keymap = changed(&[("go", Keys::single('h')), ("archive", Keys::then('*', 'e'))]);
    assert!(!keymap.leads(&table, 'g'));
    assert!(keymap.leads(&table, '*'));
}

#[test]
fn a_hint_names_the_persons_own_key() {
    let keymap = changed(&[("archive", Keys::single('y'))]);
    let hint = |single_keys| Keyboard { keymap: &keymap, single_keys }.hint(&ARCHIVE);
    assert_eq!((hint(true).as_deref(), hint(false)), (Some("Y"), None));
}
