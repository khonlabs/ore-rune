use std::collections::HashSet;
use std::sync::mpsc;

use ore_core::{MailboxId, MessageId, Scope, fixture};
use ore_feature_settings::{Choice, Page};
use ore_ui::keys::Shortcut;
use rune::{Chord, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use rune_kit::shell;

use super::shortcuts;
use crate::app::App;
use crate::testing::{click, command, press, reading, rows, settle, shift_command, texts, type_key, typing, window};

/// Ore with the first message of the personal Inbox open.
fn reading_inbox() -> (Runtime<App>, mpsc::Receiver<()>, MessageId) {
    let (app, open) = reading(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken, open)
}

fn filed_in(rt: &Runtime<App>, message: MessageId, mailbox: MailboxId) -> bool {
    rt.state.store.message(message).is_some_and(|m| m.is_filed_in(mailbox))
}

/// Presses the key at `code` on a layout where it types `typed`, and `base` with no modifiers.
fn press_on_layout(rt: &mut Runtime<App>, code: PhysicalKeyCode, typed: &str, base: char, shift: bool) {
    let mods = Mods { shift, ..Mods::default() };
    let physical = PhysicalInput::Key {
        key: code,
        mods,
        pressed: true,
        repeat: false,
        text: Some(typed.to_owned()),
        consumed_mods: Mods { shift, ..Mods::default() },
    };
    rt.physical_key_input(physical, KeyEvent { key: Key::Text(typed.to_owned()), mods }, Some(base));
    rt.frame(1.0 / 60.0);
}

#[test]
fn single_keys_file_and_mark_the_open_message_and_command_z_takes_it_back() {
    let (mut rt, _woken, open) = reading_inbox();
    let message = |rt: &Runtime<App>| rt.state.store.message(open).unwrap().clone();
    type_key(&mut rt, 's');
    assert!(message(&rt).is_flagged());
    type_key(&mut rt, 'U');
    assert!(!message(&rt).is_read());
    type_key(&mut rt, 'I');
    assert!(message(&rt).is_read());

    type_key(&mut rt, 'e');
    assert!(filed_in(&rt, open, fixture::PERSONAL_ARCHIVE));
    assert_ne!(rt.state.selection.open(), Some(open), "the next message opens");
    press(&mut rt, Key::Command('z'), command());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.selection.open(), Some(open), "and it opens again where it was");
}

#[test]
fn with_single_keys_turned_off_letters_do_nothing_and_the_list_keys_still_work() {
    let (mut rt, _woken, open) = reading_inbox();
    rt.update(|app, _| app.make_choice(Choice::SingleKeys(false)));
    type_key(&mut rt, 'e');
    type_key(&mut rt, 's');
    type_key(&mut rt, 'j');
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert!(!rt.state.store.message(open).unwrap().is_flagged());
    assert_eq!(rt.state.selection.open(), Some(open), "j moves nothing");

    press(&mut rt, Key::Down, Mods::default());
    assert_ne!(rt.state.selection.open(), Some(open), "↓ still does");
    press(&mut rt, Key::Up, Mods::default());
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH), "so does ⌫");
    press(&mut rt, Key::Command('z'), command());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX), "and ⌘Z");
}

#[test]
fn command_comma_opens_settings_and_nothing_behind_it_moves_while_it_is_open() {
    let (mut rt, _woken, open) = reading_inbox();
    press(&mut rt, Key::Command(','), command());
    assert!(rt.state.settings.is_open());
    assert!(rt.find("settings-appearance").is_some());
    type_key(&mut rt, 'e');
    press(&mut rt, Key::Down, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.selection.open(), Some(open));

    press(&mut rt, Key::Escape, Mods::default());
    assert!(!rt.state.settings.is_open());
    type_key(&mut rt, 'e');
    assert!(filed_in(&rt, open, fixture::PERSONAL_ARCHIVE), "closed, the keys are the list's again");
}

#[test]
fn on_a_thai_keyboard_the_keys_are_where_a_us_one_has_them() {
    let (mut rt, _woken, open) = reading_inbox();
    // Shift-1 types "+" there, and is still the key of "!".
    press_on_layout(&mut rt, PhysicalKeyCode::Digit1, "+", 'ๅ', true);
    assert!(filed_in(&rt, open, fixture::PERSONAL_JUNK));
    rt.update(|app, _| app.open_scope(Scope::Mailbox(fixture::PERSONAL_JUNK)));
    rt.update(|app, _| app.open_message(open));
    // The E key types "ำ".
    press_on_layout(&mut rt, PhysicalKeyCode::KeyE, "ำ", 'ำ', false);
    assert!(filed_in(&rt, open, fixture::PERSONAL_ARCHIVE));
}

#[test]
fn backspace_moves_to_trash_and_there_asks_before_deleting_for_good() {
    let (mut rt, woken, open) = reading_inbox();
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH));
    click(&mut rt, &woken, &format!("mailbox-{}", fixture::PERSONAL_TRASH.0));
    click(&mut rt, &woken, &format!("message-{}", open.0));

    press(&mut rt, Key::Backspace, Mods::default());
    assert!(rt.find("reader-delete-dialog").is_some());
    // Nothing behind the question moves while it waits.
    type_key(&mut rt, 'i');
    press(&mut rt, Key::Down, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH));
    assert_eq!(rt.state.selection.open(), Some(open));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("reader-delete-dialog").is_none());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH), "Escape keeps it");

    press(&mut rt, Key::Delete, Mods::default());
    click(&mut rt, &woken, "reader-delete-confirm");
    assert!(rt.state.store.message(open).is_none());
    assert_ne!(rt.state.selection.open(), Some(open));
}

#[test]
fn v_opens_move_to_and_nothing_behind_it_moves_while_it_is_open() {
    let (mut rt, woken, open) = reading_inbox();
    type_key(&mut rt, 'v');
    let receipts = format!("move-to-{}", fixture::RECEIPTS.0);
    assert!(rt.find(&receipts).is_some());
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Backspace, Mods::default());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.selection.open(), Some(open));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find(&receipts).is_none());

    type_key(&mut rt, 'v');
    click(&mut rt, &woken, &receipts);
    assert!(filed_in(&rt, open, fixture::RECEIPTS));
}

#[test]
fn slash_goes_to_search_where_keys_are_words() {
    let (mut rt, woken, open) = reading_inbox();
    type_key(&mut rt, '/');
    assert!(typing(&mut rt));
    press(&mut rt, Key::Text("e".to_owned()), Mods::default());
    settle(&mut rt, &woken);
    assert!(texts(&rt).iter().any(|t| t == "e"), "the slash isn't typed, the e is");
    press(&mut rt, Key::Backspace, Mods::default());
    settle(&mut rt, &woken);
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX), "neither archives nor trashes");
}

#[test]
fn a_clicked_button_leaves_the_keys_to_the_window_even_once_it_is_gone() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_SPAM));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert_eq!(rows(&rt.state), [open], "the only message there");
    click(&mut rt, &woken, "reader-trash");
    assert_eq!(rt.state.selection.open(), None);
    assert!(rt.find("reader-trash").is_none(), "the button went with the message");
    assert!(!typing(&mut rt), "the search field didn't take the keys");
    press(&mut rt, Key::Command('z'), command());
    assert!(filed_in(&rt, open, fixture::WORK_SPAM));
}

#[test]
fn semicolon_opens_up_the_conversation_and_the_next_message_starts_as_its_own_does() {
    let (app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let earlier = rt.state.store.conversation(open)[0];
    let turn = format!("reader-message-{}-turn", earlier.0);
    let opened_up = |rt: &Runtime<App>| {
        rt.elements().into_iter().find(|element| element.key.as_deref() == Some(turn.as_str())).and_then(|e| e.expanded)
    };
    assert_eq!(opened_up(&rt), Some(false));
    type_key(&mut rt, ';');
    assert_eq!(opened_up(&rt), Some(true));

    // To the next message and back: the conversation shows again as it starts.
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(rt.state.selection.open(), Some(open));
    assert_eq!(opened_up(&rt), Some(false));
}

#[test]
fn shift_arrows_choose_several_and_single_keys_act_on_them_all() {
    let (mut rt, woken, open) = reading_inbox();
    let ids = rows(&rt.state);
    assert!(ids.len() > 2 && ids[0] == open);
    let shift = Mods { shift: true, ..Mods::default() };
    press(&mut rt, Key::Down, shift);
    assert_eq!(rt.state.selection.len(), 2);
    assert!(rt.find("reader-several").is_some(), "the reader shows them together");

    type_key(&mut rt, 'e');
    settle(&mut rt, &woken);
    assert!(ids[..2].iter().all(|id| filed_in(&rt, *id, fixture::PERSONAL_ARCHIVE)));
    assert_eq!(rt.state.selection.open(), Some(ids[2]), "the row below them opens");
    assert!(texts(&rt).iter().any(|text| text == "Archived 2 messages"), "{:?}", texts(&rt));

    press(&mut rt, Key::Up, Mods::default());
    assert_eq!(rt.state.selection.open(), rows(&rt.state).first().copied(), "a plain arrow chooses one");
}

#[test]
fn command_a_chooses_every_row_unless_typing_takes_it() {
    let (mut rt, woken, _) = reading_inbox();
    press(&mut rt, Key::Command('a'), command());
    assert_eq!(rt.state.selection.len(), rows(&rt.state).len());

    type_key(&mut rt, '/');
    press(&mut rt, Key::Text("lunch".to_owned()), Mods::default());
    settle(&mut rt, &woken);
    let chosen = rt.state.selection.clone();
    press(&mut rt, Key::Command('a'), command());
    assert_eq!(rt.state.selection, chosen, "in the search field it selects what was typed");
}

#[test]
fn c_writes_a_new_message_and_once_single_keys_are_off_only_command_n_does() {
    let (mut rt, woken, _) = reading_inbox();
    type_key(&mut rt, 'c');
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some());
    type_key(&mut rt, 'c');
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-page").is_none(), "in To, c is typed");

    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| app.make_choice(Choice::SingleKeys(false)));
    type_key(&mut rt, 'c');
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_none());
    press(&mut rt, Key::Command('n'), command());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some());
}

#[test]
fn command_plus_and_minus_set_what_messages_say_larger_and_smaller_and_command_zero_as_written() {
    let (mut rt, _woken, _) = reading_inbox();
    let percent = |rt: &Runtime<App>| rt.state.text_scale.percent();
    press(&mut rt, Key::Command('='), command());
    assert_eq!(percent(&rt), 110, "⌘= is ⌘+ without the Shift a US keyboard types + with");
    press(&mut rt, Key::Command('+'), shift_command());
    assert_eq!(percent(&rt), 125);
    for _ in 0..3 {
        press(&mut rt, Key::Command('-'), command());
    }
    assert_eq!(percent(&rt), 90);

    // From the search field too, as from the menu bar: what is typed there isn't set larger,
    // but the message beside it is.
    type_key(&mut rt, '/');
    assert!(typing(&mut rt));
    press(&mut rt, Key::Command('0'), command());
    assert_eq!(percent(&rt), 100);
    assert!(typing(&mut rt), "the search field keeps the keyboard");
}

#[test]
fn settings_lists_every_key_once_in_the_order_ore_reads_them() {
    let groups = shortcuts();
    let titles: Vec<&str> = groups.iter().map(|group| group.title).collect();
    assert_eq!(titles, ["Mail", "Message List", "Messages", "Answering", "Conversation", "View", "Writing"]);
    let listed: Vec<Shortcut> = groups.iter().flat_map(|group| group.shortcuts.iter().copied()).collect();

    let singles: Vec<char> = listed.iter().filter_map(|shortcut| shortcut.keys.single).collect();
    assert_eq!(singles.iter().collect::<HashSet<_>>().len(), singles.len(), "a single key does one thing: {singles:?}");
    let chords: Vec<Chord> = listed.iter().flat_map(|shortcut| shortcut.keys.chords.iter().copied()).collect();
    assert_eq!(chords.iter().collect::<HashSet<_>>().len(), chords.len(), "a chord does one thing");

    // The sidebar's key is read by rune-kit: the one listed is one it reads.
    let sidebar = listed.iter().find(|shortcut| shortcut.does == "Show or Hide Sidebar").unwrap();
    let toggle = KeyEvent { key: Key::Command('b'), mods: shift_command() };
    assert!(sidebar.keys.chords[0].matches(&toggle) && shell::is_sidebar_toggle(&toggle));
}

#[test]
fn the_shortcuts_page_lists_the_keys_of_the_window_the_reader_and_the_composer() {
    let (mut rt, woken, _) = reading_inbox();
    rt.update(|app, _| {
        app.settings.open();
        app.settings.show(Page::Shortcuts);
    });
    settle(&mut rt, &woken);
    for key in
        ["New Message-single", "Next Message-chord", "Archive-single", "Reply-chord", "Expand All-single", "Send-chord"]
    {
        assert!(rt.find(&format!("settings-shortcut-{key}")).is_some(), "{key} is listed");
    }
}
