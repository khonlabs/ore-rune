use rune::{Key, Mods, Runtime};

use crate::app::App;
use crate::testing::{demo, press, scene, settle, type_key, window_sized};

#[test]
fn space_and_page_down_move_the_message_being_read_and_the_list_while_none_is() {
    let far = |rt: &Runtime<App>, key: &str| rt.scroll_offset_f64(key).unwrap_or_else(|| panic!("{key} scrolls")).1;
    // A window too low for any of its panes to show what it has whole.
    let (mut rt, woken) = window_sized(scene("reading-designed"), (1200.0, 420.0));
    settle(&mut rt, &woken);
    let open = rt.state.selection.open().expect("a message is open");
    let page = format!("reader-{}", open.0);

    type_key(&mut rt, ' ');
    let down = far(&rt, &page);
    assert!(down > 100.0, "a page further: {down}");
    press(&mut rt, Key::Text(" ".to_owned()), Mods::SHIFT);
    assert_eq!(far(&rt, &page), 0.0, "and back");
    press(&mut rt, Key::PageDown, Mods::NONE);
    assert_eq!(far(&rt, &page), down, "as Space does");
    press(&mut rt, Key::End, Mods::NONE);
    assert!(far(&rt, &page) > down, "to where it ends");
    press(&mut rt, Key::Home, Mods::NONE);
    assert_eq!(far(&rt, &page), 0.0);
    assert_eq!(rt.state.selection.open(), Some(open), "it stays open");
    assert_eq!(far(&rt, "sidebar-scroll"), 0.0, "the sidebar stands still");

    let (mut rt, woken) = window_sized(demo(), (1200.0, 420.0));
    settle(&mut rt, &woken);
    press(&mut rt, Key::PageDown, Mods::NONE);
    assert!(far(&rt, "message-scroll-all-inboxes") > 100.0, "the list, while nothing is open");
    assert!(rt.state.selection.is_empty(), "choosing nothing");
    assert_eq!(far(&rt, "sidebar-scroll"), 0.0);
}
