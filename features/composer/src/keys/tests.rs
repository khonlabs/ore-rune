use ore_ui::keys::Change;
use rune::Key;

use super::*;
use crate::tests::writing_new;

#[test]
fn a_composer_answers_to_the_persons_own_keys_and_no_longer_to_those_it_came_with() {
    let mut rt = writing_new();
    let own = Keys::chords(&[command_shift(ChordKey::Char('y'))]);
    rt.update(|host, _| host.keymap.change(Change { name: DISCARD.name, keys: Some(own) }));
    assert_eq!(shortcuts(&rt.state.keymap)[2].keys, own);
    let offered = |host: &crate::tests::Host| offers(host).into_iter().find(|offer| offer.command == Command::Discard);
    assert_eq!(offered(&rt.state).map(|offer| offer.keys), Some(own));

    let shift_command = rune::Mods { shift: true, ..rune::Mods::CMD };
    rt.key(KeyEvent { key: Key::Backspace, mods: shift_command });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.dock.front().is_some(), "⇧⌘⌫ is the field’s");
    rt.key(KeyEvent { key: Key::Command('y'), mods: shift_command });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.dock.front().is_none(), "nothing was written to lose");
}
