use rune::Mods;

use super::*;

#[test]
fn the_highlight_goes_round_and_only_to_what_there_is() {
    assert_eq!(Suggestions::<&str>::of(Vec::new()), None, "nothing to suggest");
    let mut suggestions = Suggestions::of(vec!["ann", "bo", "cy"]).unwrap();
    assert_eq!(suggestions.active(), &"ann");
    suggestions.step(false);
    assert_eq!(suggestions.active(), &"cy", "past the first, round to the last");
    suggestions.step(true);
    assert_eq!(suggestions.active(), &"ann");
    suggestions.highlight(1);
    suggestions.highlight(7);
    assert_eq!((suggestions.active(), suggestions.active_at()), (&"bo", 1), "no such row");
}

#[test]
fn the_list_takes_its_own_keys_and_leaves_the_field_the_rest() {
    let field = TextEdit::new("an");
    let shift = Mods { shift: true, ..Mods::default() };
    let on = |key: Key, mods: Mods| ListKey::of(&field, &KeyEvent { key, mods });
    let plain = |key: Key| on(key, Mods::default());
    assert_eq!(plain(Key::Down), Some(ListKey::Move { forward: true }));
    assert_eq!(plain(Key::Up), Some(ListKey::Move { forward: false }));
    assert_eq!(plain(Key::Enter), Some(ListKey::Choose));
    assert_eq!(plain(Key::Escape), Some(ListKey::Dismiss));
    assert_eq!(plain(Key::Tab), Some(ListKey::Tab { back: false }));
    assert_eq!(on(Key::Tab, shift), Some(ListKey::Tab { back: true }));
    assert_eq!(plain(Key::Text("n".to_owned())), None);
    assert_eq!(on(Key::Down, shift), None, "it selects");
    assert_eq!(on(Key::Enter, Mods { cmd: true, ..Mods::default() }), None, "it sends");
}
