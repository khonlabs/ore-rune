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
    let written: BTreeMap<String, Vec<String>> =
        keymap.written().into_iter().map(|(name, keys)| (name.to_owned(), keys)).collect();
    assert_eq!(written["archive"], ["+", "mod+plus", "mod+shift+="]);
    assert_eq!(written["go"], ["* I"]);
    assert!(written["reply"].is_empty());
    assert_eq!(Keymap::read(written), keymap);
}

#[test]
fn keys_that_dont_read_leave_the_shortcut_those_it_comes_with() {
    let kept = |name: &str, keys: &[&str]| (name.to_owned(), keys.iter().map(|&key| key.to_owned()).collect());
    let keymap = Keymap::read(BTreeMap::from([
        kept("archive", &["mod+nonsense"]),
        kept("reply", &["f1", "f2", "f3", "f4", "f5"]),
        kept("go", &["y"]),
    ]));
    assert_eq!(keymap.keys(&ARCHIVE), ARCHIVE.keys);
    assert_eq!(keymap.keys(&REPLY), REPLY.keys, "more chords than a shortcut has");
    assert_eq!(keymap.keys(&GO), Keys::single('y'));
}

#[test]
fn shortcuts_the_person_never_changed_give_up_only_the_keys_they_gave_to_others() {
    let mut keymap = changed(&[("archive", Keys::single('y').or(&[command('r')]))]);
    let listed = |keymap: &Keymap| {
        [
            keymap.shortcut(&ARCHIVE, "Archive", Reads::Mail),
            keymap.shortcut(&REPLY, "Reply", Reads::Mail),
            keymap.shortcut(&REFRESH, "Refresh", Reads::Calendar),
        ]
    };
    keymap.give_way(&listed(&keymap));
    assert_eq!(keymap.keys(&ARCHIVE), Keys::single('y').or(&[command('r')]), "theirs stay");
    assert_eq!(keymap.keys(&REPLY), Keys::single('r'), "its single key is still its own");
    assert_eq!(keymap.keys(&REFRESH), REFRESH.keys, "the mail's key is never read in the calendar");

    let mut untouched = Keymap::default();
    untouched.give_way(&listed(&untouched));
    assert_eq!(untouched, Keymap::default());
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
