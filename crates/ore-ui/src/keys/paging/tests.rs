use rune::{Key, KeyEvent, Mods};

use super::Paging;

#[test]
fn space_and_the_page_keys_move_by_a_page_and_home_and_end_to_either_end() {
    let goes = |key: Key, mods: Mods| Paging::of(&KeyEvent { key, mods });
    let space = || Key::Text(" ".to_owned());
    assert_eq!(goes(space(), Mods::NONE), Some(Paging::Down));
    assert_eq!(goes(space(), Mods::SHIFT), Some(Paging::Up));
    assert_eq!(goes(Key::PageDown, Mods::NONE), Some(Paging::Down));
    assert_eq!(goes(Key::PageUp, Mods::NONE), Some(Paging::Up));
    assert_eq!(goes(Key::Home, Mods::NONE), Some(Paging::Start));
    assert_eq!(goes(Key::End, Mods::NONE), Some(Paging::End));
    assert_eq!(goes(space(), Mods::CMD), None, "the system's");
    assert_eq!(goes(Key::PageDown, Mods::ALT), None);
    assert_eq!(goes(Key::Down, Mods::NONE), None, "the list's");
}
