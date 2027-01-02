use ore_core::{MessageId, Scope, fixture};
use ore_feature_settings::{Choice, Page};
use ore_ui::keys::{Change, Keys};
use rune::{Chord, ChordKey, ChordMod, Env, InputSource, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use crate::app::{App, Half};
use crate::testing::{click, command, press, reading, scene, settle, shift_command, type_key, typing, window};

const fn held(key: char) -> Chord {
    Chord::new(ChordKey::Char(key)).with(ChordMod::Primary)
}

/// Ore with the first message of the personal Inbox open, the person having given each shortcut
/// named the keys beside it.
fn with_keys(changes: &[(&'static str, Keys)]) -> (Runtime<App>, std::sync::mpsc::Receiver<()>, MessageId) {
    let (mut app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    app.change_shortcuts(changes.iter().map(|&(name, keys)| Change { name, keys: Some(keys) }).collect());
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, open)
}

fn is_archived(rt: &Runtime<App>, message: MessageId) -> bool {
    rt.state.store.message(message).is_some_and(|m| m.is_filed_in(fixture::PERSONAL_ARCHIVE))
}

fn offered(rt: &Runtime<App>, title: &str) -> Keys {
    let listed = crate::shell::shortcuts(&rt.state).into_iter().flat_map(|group| group.shortcuts);
    listed.into_iter().find(|shortcut| shortcut.does == title).unwrap().keys
}

#[test]
fn a_shortcut_answers_to_the_persons_own_key_and_no_longer_to_the_one_it_came_with() {
    let (mut rt, _woken, open) = with_keys(&[("message.archive", Keys::single('y').or(&[held('k')]))]);
    type_key(&mut rt, 'e');
    assert!(!is_archived(&rt, open));
    type_key(&mut rt, 'y');
    assert!(is_archived(&rt, open));
    press(&mut rt, Key::Command('z'), command());
    assert!(!is_archived(&rt, open));
    press(&mut rt, Key::Command('k'), command());
    assert!(is_archived(&rt, open));
}

#[test]
fn a_key_that_leads_leads_the_persons_own_pairs_too() {
    // With nothing of the window's own after g, g waits still for the reader's.
    let gone = ["go.inbox", "go.flagged", "go.sent", "go.drafts", "go.all-mail"].map(|name| (name, Keys::NONE));
    let archive = ("message.archive", Keys::then('g', 'e'));
    let (mut rt, _woken, open) = with_keys(&[&gone[..], &[archive]].concat());
    type_key(&mut rt, 'e');
    assert!(!is_archived(&rt, open));
    type_key(&mut rt, 'g');
    type_key(&mut rt, 'e');
    assert!(is_archived(&rt, open));
}

#[test]
fn a_key_that_types_nothing_works_while_the_person_types_and_one_that_does_types() {
    let f5 = Keys::chords(&[Chord::new(ChordKey::Function(5))]);
    let enter = Keys::chords(&[Chord::new(ChordKey::Enter)]);
    let (mut rt, woken, _) = with_keys(&[("list.open", Keys::NONE), ("window.settings", f5), ("window.mail", enter)]);
    type_key(&mut rt, '/');
    assert!(typing(&mut rt));
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Function(5), Mods::NONE);
    settle(&mut rt, &woken);
    assert!(rt.state.settings.is_open());
}

#[test]
fn the_sidebars_own_key_works_over_what_asks_as_the_one_it_came_with_did() {
    let (mut rt, woken, _) = with_keys(&[("window.sidebar", Keys::chords(&[held('\\')]))]);
    rt.update(|app, _| app.settings.open());
    settle(&mut rt, &woken);
    let open = rt.state.sidebar.is_open();
    press(&mut rt, Key::Command('b'), shift_command());
    assert_eq!(rt.state.sidebar.is_open(), open, "its first key is nobody’s now");
    press(&mut rt, Key::Command('\\'), command());
    assert_ne!(rt.state.sidebar.is_open(), open);
}

#[test]
fn without_tabs_their_keys_are_free_and_tabs_turned_on_give_way_to_whom_they_went() {
    let (mut rt, _woken, open) = with_keys(&[]);
    rt.update(|app, _| {
        app.make_choice(Choice::WindowTabs(false));
        app.change_shortcuts(vec![Change { name: "message.archive", keys: Some(Keys::chords(&[held('t')])) }]);
    });
    press(&mut rt, Key::Command('t'), command());
    assert!(is_archived(&rt, open));

    rt.update(|app, _| app.make_choice(Choice::WindowTabs(true)));
    assert!(offered(&rt, "New Tab").is_none());
    press(&mut rt, Key::Command('t'), command());
    assert_eq!(rt.state.workspace.tabs().len(), 1, "the key is still theirs");
}

const TAKEN: Keys = Keys::chords(&[held('k')]);

/// Ore as [`with_keys`] starts it, the person having put ⌘K on New Tab, turned tabs off and then put it on
/// Archive, where nobody could ask them about the tabs'.
fn with_a_key_put_on_two() -> (Runtime<App>, MessageId) {
    let (mut rt, _woken, open) = with_keys(&[("tabs.new", TAKEN)]);
    rt.update(|app, _| {
        app.make_choice(Choice::WindowTabs(false));
        app.change_shortcuts(vec![Change { name: "message.archive", keys: Some(TAKEN) }]);
    });
    (rt, open)
}

#[test]
fn a_key_put_on_a_tabs_shortcut_and_while_there_were_no_tabs_on_another_is_the_others() {
    let (mut rt, open) = with_a_key_put_on_two();
    rt.update(|app, _| app.make_choice(Choice::WindowTabs(true)));
    assert!(offered(&rt, "New Tab").is_none());
    press(&mut rt, Key::Command('k'), command());
    assert!(is_archived(&rt, open));
    assert_eq!(rt.state.workspace.tabs().len(), 1);

    rt.update(|app, _| app.change_shortcuts(vec![Change { name: "message.archive", keys: None }]));
    assert_eq!(offered(&rt, "New Tab"), TAKEN, "theirs still, for when it is free");
}

#[test]
fn every_shortcut_given_back_its_keys_has_them_listed_or_not() {
    let (mut rt, _) = with_a_key_put_on_two();
    rt.update(|app, _| {
        app.restore_shortcuts();
        app.make_choice(Choice::WindowTabs(true));
    });
    assert_eq!(offered(&rt, "New Tab"), Keys::chords(&[held('t')]));
}

#[test]
fn what_gives_way_to_the_persons_keys_is_not_kept_as_theirs() {
    let (rt, _woken, _) = with_keys(&[("message.archive", Keys::single('r'))]);
    assert_eq!(offered(&rt, "Reply").single, None);
    assert_eq!(rt.state.keymap.written().into_keys().collect::<Vec<_>>(), ["message.archive"]);
}

#[test]
fn on_a_thai_keyboard_every_key_is_the_one_a_us_keyboard_has_there() {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let env = Env { system_dark: false, scale: 2.0 };
    let mut rt = crate::hearing(rune::App::new(crate::spec()).init(move || app)).headless_runtime(crate::SIZE, env);
    rt.frame(0.0);
    rt.set_input_source(InputSource::new().with_language("th").with_ascii_capable(false));
    let type_at = |rt: &mut Runtime<App>, key, mods, typed: &str, base| {
        let text = Some(typed.to_owned());
        let physical = PhysicalInput::Key { key, mods, pressed: true, repeat: false, text, consumed_mods: mods };
        rt.physical_key_input(physical, KeyEvent { key: Key::Text(typed.to_owned()), mods }, Some(base));
        rt.frame(1.0 / 60.0);
    };
    type_at(&mut rt, PhysicalKeyCode::Digit2, Mods::NONE, "/", '/');
    assert!(!typing(&mut rt), "the 2 key types / there, and opens no search");
    type_at(&mut rt, PhysicalKeyCode::Digit3, Mods::SHIFT, "๒", '-');
    let trashed = rt.state.store.message(open).is_some_and(|m| m.is_filed_in(fixture::PERSONAL_TRASH));
    assert!(trashed, "its # is where a US keyboard has it");
    type_at(&mut rt, PhysicalKeyCode::Slash, Mods::NONE, "ฝ", 'ฝ');
    assert!(typing(&mut rt));
    rt.set_input_source(InputSource::UNKNOWN);
}

#[test]
fn new_message_has_its_key_in_the_calendar_once_new_event_has_another() {
    let (mut rt, woken, _) = with_keys(&[("calendar.new-event", Keys::single('n'))]);
    rt.update(|app, _| app.show_half(Half::Calendar));
    settle(&mut rt, &woken);
    press(&mut rt, Key::Command('n'), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some());
}

#[test]
fn write_with_ai_and_the_assistant_part_ways_once_one_has_another_key() {
    let mut app = scene("assistant");
    app.change_shortcuts(vec![Change { name: "writing.assist", keys: Some(Keys::chords(&[held('.')])) }]);
    let (mut rt, woken) = window(app);
    rt.update(|app, _| {
        app.new_message();
    });
    settle(&mut rt, &woken);
    let bar = "composer-1-assist-bar";
    press(&mut rt, Key::Command('j'), command());
    settle(&mut rt, &woken);
    assert!(rt.find(bar).is_none() && rt.find("assistant").is_none(), "⌘J hides the one beside the mail");
    press(&mut rt, Key::Command('.'), command());
    settle(&mut rt, &woken);
    assert!(rt.find(bar).is_some());
}

#[test]
fn the_shortcuts_page_changes_a_key_and_the_page_behind_answers_to_it() {
    let (mut rt, woken, open) = with_keys(&[]);
    rt.update(|app, tx| {
        app.settings.open();
        app.settings.show(Page::Shortcuts);
        tx.focus("settings-shortcut-message.archive", true);
    });
    settle(&mut rt, &woken);
    type_key(&mut rt, ' ');
    settle(&mut rt, &woken);
    // Keys the window would act on are the shortcut's while it waits for them.
    press(&mut rt, Key::Command('k'), command());
    settle(&mut rt, &woken);
    assert!(rt.state.settings.is_open());
    // ⌘K is Insert Link’s, in a message being written.
    click(&mut rt, &woken, "settings-take-shortcut-go");
    assert_eq!(offered(&rt, "Archive").chords[0], held('k'));
    assert!(offered(&rt, "Insert Link…").is_none());

    rt.update(|app, _| app.close_settings());
    settle(&mut rt, &woken);
    press(&mut rt, Key::Command('k'), command());
    assert!(is_archived(&rt, open));
}
