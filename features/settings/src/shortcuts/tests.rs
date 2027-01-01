use ore_ui::keys::{Change, Keymap, Keys, single_chord};
use rune::{Chord, ChordKey, ChordMod, Key, KeyEvent, KeyPlatform, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use crate::tests::{Host, REPLY, element, opened, pick, press, reach, settle, shown};
use crate::{Choice, Page, SettingsHost};

const RECORDER: &str = "settings-shortcut-recorder";

/// Settings open on its Shortcuts page.
fn on_shortcuts() -> Runtime<Host> {
    let mut rt = opened();
    pick(&mut rt, "Shortcuts");
    rt
}

/// The element key of the line of shortcut `name`.
fn line(name: &str) -> String {
    format!("settings-shortcut-{name}")
}

/// Presses the line of shortcut `name`, which waits for its new keys then.
fn record(rt: &mut Runtime<Host>, name: &str) {
    press(rt, &line(name));
    assert_eq!(rt.presented_focus_key(), Some(RECORDER), "the next keys are for {name}");
}

fn key(rt: &mut Runtime<Host>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn type_key(rt: &mut Runtime<Host>, typed: char) {
    key(rt, Key::Text(typed.to_string()), Mods { shift: typed.is_uppercase(), ..Mods::NONE });
}

fn single(rt: &Runtime<Host>, name: &str) -> Option<char> {
    let shortcuts = crate::SettingsHost::shortcuts(&rt.state).into_iter().flat_map(|group| group.shortcuts);
    shortcuts.into_iter().find(|shortcut| shortcut.name == name).and_then(|shortcut| shortcut.keys.single)
}

fn says(rt: &Runtime<Host>) -> String {
    let says = format!("{RECORDER}-says");
    element(rt, |element| element.key.as_deref() == Some(&says)).and_then(|element| element.text).unwrap_or_default()
}

/// The label of the keycaps keyed `key`: their keys, as this platform names them.
fn caps(rt: &Runtime<Host>, key: &str) -> Option<String> {
    element(rt, |element| element.key.as_deref() == Some(key)).and_then(|element| element.label)
}

#[test]
fn shortcuts_lists_each_key_beside_what_it_does_and_settings_opens_again_on_it() {
    let mut rt = on_shortcuts();
    assert_eq!(rt.state.settings.page(), Some(Page::Shortcuts));
    assert!(shown(&rt, "settings-page-shortcuts"), "a page of its own, which opens at its top");
    assert!(!shown(&rt, "settings-appearance"));

    let platform = KeyPlatform::current();
    assert_eq!(caps(&rt, "settings-shortcut-answer.reply-single").as_deref(), Some("R"));
    assert_eq!(caps(&rt, "settings-shortcut-answer.reply-chord"), Some(REPLY.keycaps_on(platform).join(" ")));
    assert_eq!(
        caps(&rt, "settings-shortcut-message.mark-read-single"),
        Some(single_chord('I').keycaps_on(platform).join(" "))
    );
    assert!(shown(&rt, "settings-shortcut-window.undo-chord"));
    assert!(!shown(&rt, "settings-shortcut-window.undo-single"), "it has no single key");

    key(&mut rt, Key::Escape, Mods::NONE);
    rt.click("settings-button");
    settle(&mut rt);
    assert_eq!(rt.state.settings.page(), Some(Page::Shortcuts), "where the person left it");
}

#[test]
fn turning_single_keys_off_dims_them_and_leaves_the_chords() {
    let mut rt = on_shortcuts();
    rt.click("settings-single-keys");
    settle(&mut rt);
    assert_eq!(rt.state.made, [Choice::SingleKeys(false)]);
    assert_eq!(caps(&rt, "settings-shortcut-answer.reply-single").as_deref(), Some("R, turned off"));
    assert_eq!(
        caps(&rt, "settings-shortcut-answer.reply-chord"),
        Some(REPLY.keycaps_on(KeyPlatform::current()).join(" "))
    );

    rt.click("settings-single-keys");
    settle(&mut rt);
    assert!(rt.state.choices.single_keys);
    assert_eq!(caps(&rt, "settings-shortcut-answer.reply-single").as_deref(), Some("R"));
}

#[test]
fn every_key_of_a_shortcut_shows_and_one_without_says_so() {
    let rt = on_shortcuts();
    assert!(shown(&rt, "settings-shortcut-window.get-mail-chord"));
    assert!(shown(&rt, "settings-shortcut-window.get-mail-chord-2"));
    let summarize = element(&rt, |element| element.key.as_deref() == Some("settings-shortcut-conversation.summarize"));
    assert_eq!(summarize.and_then(|line| line.label).as_deref(), Some("Summarize…, no keys"));
}

#[test]
fn a_line_pressed_takes_the_next_key_as_its_own() {
    let mut rt = on_shortcuts();
    record(&mut rt, "answer.reply");
    type_key(&mut rt, 'y');
    assert_eq!(single(&rt, "answer.reply"), Some('y'));
    assert_eq!(caps(&rt, "settings-shortcut-answer.reply-single").as_deref(), Some("Y"));
    assert!(shown(&rt, "settings-shortcut-answer.reply-was"), "it says what it came with");
    assert!(!shown(&rt, RECORDER));
    assert_eq!(rt.presented_focus_key(), Some(&*line("answer.reply")), "the keyboard is back on its line");

    record(&mut rt, "answer.reply");
    press(&mut rt, "settings-shortcut-recorder-restore");
    assert_eq!(rt.state.keymap, Keymap::default());
}

#[test]
fn space_presses_a_line_and_is_none_of_its_new_keys_while_still_held() {
    let mut rt = on_shortcuts();
    rt.update(|_, tx| tx.focus(line("answer.reply"), true));
    settle(&mut rt);
    let press_space = |rt: &mut Runtime<Host>, repeat| {
        let (key, mods) = (PhysicalKeyCode::Space, Mods::NONE);
        let text = Some(" ".to_owned());
        let physical = PhysicalInput::Key { key, mods, pressed: true, repeat, text, consumed_mods: mods };
        rt.physical_key_input(physical, KeyEvent { key: Key::Text(" ".to_owned()), mods }, Some(' '));
        settle(rt);
    };
    let advised = |rt: &Runtime<Host>| says(rt).ends_with("Escape cancels.");
    press_space(&mut rt, false);
    assert_eq!(rt.presented_focus_key(), Some(RECORDER));
    press_space(&mut rt, true);
    assert!(advised(&rt), "nothing is said of it: {}", says(&rt));
    assert_eq!(rt.state.keymap, Keymap::default());
}

#[test]
fn escape_leaves_the_shortcut_as_it_was_and_settings_open() {
    let mut rt = on_shortcuts();
    record(&mut rt, "answer.reply");
    key(&mut rt, Key::Escape, Mods::NONE);
    assert!(!shown(&rt, RECORDER));
    assert!(rt.state.settings.is_open(), "only the field closed");
    assert_eq!(rt.state.keymap, Keymap::default());
    key(&mut rt, Key::Escape, Mods::NONE);
    assert!(!rt.state.settings.is_open());
}

#[test]
fn tab_reaches_the_buttons_under_the_field_and_going_elsewhere_ends_it() {
    let mut rt = on_shortcuts();
    record(&mut rt, "answer.reply");
    key(&mut rt, Key::Tab, Mods::NONE);
    assert_eq!(rt.presented_focus_key(), Some("settings-shortcut-recorder-remove"));
    assert!(shown(&rt, RECORDER));
    type_key(&mut rt, ' ');
    assert_eq!(rt.state.keymap.keys(&crate::tests::MESSAGES[0]), Keys::NONE);

    record(&mut rt, "message.mark-read");
    press(&mut rt, "settings-single-keys");
    assert!(!shown(&rt, RECORDER), "the person went on to something else");
}

#[test]
fn a_line_under_the_one_that_waits_is_pressed_where_it_was_when_the_button_went_down() {
    let mut rt = on_shortcuts();
    record(&mut rt, "answer.reply");
    let [x, y, w, h] = reach(&mut rt, "the line", |e| e.key.as_deref() == Some(&line("message.mark-read")));
    let (x, y) = (x + w / 2.0, y + h - 4.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    // A hand holds the button down for some frames, in which whatever closes has closed.
    settle(&mut rt);
    rt.pointer_move(x + 1.0, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.settings.changing().name(), Some("message.mark-read"));
    assert_eq!(rt.presented_focus_key(), Some(RECORDER));
}

#[test]
fn a_key_another_shortcut_has_is_asked_for_first() {
    let mut rt = on_shortcuts();
    record(&mut rt, "message.mark-read");
    type_key(&mut rt, 'r');
    assert!(shown(&rt, "settings-take-shortcut-go"));
    assert!(rt.elements().iter().any(|element| element.text.as_deref() == Some("Use R for Mark as Read?")));
    key(&mut rt, Key::Escape, Mods::NONE);
    assert!(!shown(&rt, "settings-take-shortcut-go"));
    assert!(rt.state.settings.is_open());
    assert_eq!(rt.state.keymap, Keymap::default());

    record(&mut rt, "message.mark-read");
    type_key(&mut rt, 'r');
    press(&mut rt, "settings-take-shortcut-go");
    assert_eq!((single(&rt, "message.mark-read"), single(&rt, "answer.reply")), (Some('r'), None));
    let was = element(&rt, |element| element.key.as_deref() == Some("settings-shortcut-answer.reply-was"));
    assert_eq!(was.and_then(|was| was.text).as_deref(), Some("R went to another shortcut"));

    // It asks for it back from there.
    record(&mut rt, "answer.reply");
    press(&mut rt, "settings-shortcut-recorder-restore");
    press(&mut rt, "settings-take-shortcut-go");
    assert_eq!(rt.state.keymap.keys(&crate::tests::MESSAGES[0]), crate::tests::MESSAGES[0].keys);
}

#[test]
fn a_press_another_shortcut_has_by_another_name_is_asked_for_all_the_same() {
    let mut rt = on_shortcuts();
    let minus = Chord::new(ChordKey::Char('-')).with(ChordMod::Primary);
    rt.state.change_shortcuts(vec![Change { name: "window.undo", keys: Some(Keys::chords(&[minus])) }]);
    settle(&mut rt);
    record(&mut rt, "answer.reply");
    // A French keyboard has - where others have 6, and the press answers to both.
    let (key, mods) = (PhysicalKeyCode::Digit6, Mods::CMD);
    let physical =
        PhysicalInput::Key { key, mods, pressed: true, repeat: false, text: None, consumed_mods: Mods::NONE };
    rt.physical_key_input(physical, KeyEvent { key: Key::Command('-'), mods }, Some('-'));
    settle(&mut rt);
    let asks = format!("Use {} for Reply?", minus.label());
    assert!(rt.elements().iter().any(|element| element.text.as_deref() == Some(&*asks)), "{asks}");
}

#[test]
fn keys_that_cant_be_had_say_why() {
    let mut rt = on_shortcuts();
    record(&mut rt, "answer.reply");
    let advised = says(&rt);
    key(&mut rt, Key::Command('c'), Mods::CMD);
    let copy = Chord::new(ChordKey::Char('c')).with(ChordMod::Primary);
    assert!(says(&rt).starts_with(&copy.label()), "{}", says(&rt));
    type_key(&mut rt, 'g');
    assert_eq!(says(&rt), "G waits for the key after it.");
    assert_ne!(says(&rt), advised);
}

#[test]
fn every_change_is_given_back_at_once_from_the_top_of_the_page() {
    let mut rt = on_shortcuts();
    let restore = |rt: &Runtime<Host>| {
        element(rt, |element| element.key.as_deref() == Some("settings-restore-shortcuts")).unwrap().disabled
    };
    assert!(restore(&rt), "there is nothing to give back");
    record(&mut rt, "answer.reply");
    type_key(&mut rt, 'y');
    assert!(!restore(&rt));
    press(&mut rt, "settings-restore-shortcuts");
    press(&mut rt, "settings-restore-all-go");
    assert_eq!(rt.state.keymap, Keymap::default());
}

#[test]
fn leaving_the_page_or_settings_ends_what_was_under_way() {
    let mut rt = on_shortcuts();
    record(&mut rt, "answer.reply");
    pick(&mut rt, "General");
    pick(&mut rt, "Shortcuts");
    assert!(!shown(&rt, RECORDER));
}
