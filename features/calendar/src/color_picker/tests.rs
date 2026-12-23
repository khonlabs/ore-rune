use rune::{Key, KeyEvent, Mods, Runtime};

use crate::tests::{Host, host, settle, window};
use crate::{Kind, actions};

/// The one of the editor's colours the keyboard is on, with the colour the event has.
fn on(rt: &Runtime<Host>) -> (Option<String>, Option<&str>) {
    let focused = rt.elements().into_iter().find(|element| element.focused && element.role == "radio");
    let event = rt.state.half.editor.editor().expect("open").draft().event();
    (focused.and_then(|dot| dot.key), event.color.as_deref())
}

#[test]
fn the_colors_are_one_stop_for_tab_and_the_arrows_pick_among_them() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| {
        actions::new_event(host);
    });
    settle(&mut rt);
    let press = |rt: &mut Runtime<Host>, key: Key| {
        rt.key(KeyEvent { key, mods: Mods::default() });
        settle(rt);
    };
    let stop = (0..30).find(|_| {
        press(&mut rt, Key::Tab);
        on(&rt).0.is_some()
    });
    assert!(stop.is_some(), "Tab gets there");
    assert_eq!(on(&rt), (Some("calendar-editor-color-own".to_owned()), None), "on the colour picked");
    press(&mut rt, Key::Right);
    assert_eq!(on(&rt), (Some("calendar-editor-color-11".to_owned()), Some("11")));
    press(&mut rt, Key::Tab);
    assert_eq!(on(&rt), (None, Some("11")), "past them all");
}
