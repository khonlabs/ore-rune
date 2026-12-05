use std::sync::mpsc;

use ore_core::{MailboxId, MessageId, Scope, fixture};
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use crate::app::App;
use crate::testing::{click, command, press, reading, rows, settle, texts, type_key, typing, window};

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
    assert_ne!(rt.state.selection.message, Some(open), "the next message opens");
    press(&mut rt, Key::Command('z'), command());
    assert!(filed_in(&rt, open, fixture::PERSONAL_INBOX));
    assert_eq!(rt.state.selection.message, Some(open), "and it opens again where it was");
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
    assert_eq!(rt.state.selection.message, Some(open));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(rt.find("reader-delete-dialog").is_none());
    assert!(filed_in(&rt, open, fixture::PERSONAL_TRASH), "Escape keeps it");

    press(&mut rt, Key::Delete, Mods::default());
    click(&mut rt, &woken, "reader-delete-confirm");
    assert!(rt.state.store.message(open).is_none());
    assert_ne!(rt.state.selection.message, Some(open));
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
    assert_eq!(rt.state.selection.message, Some(open));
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
    assert_eq!(rt.state.selection.message, None);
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
    assert_eq!(rt.state.selection.message, Some(open));
    assert_eq!(opened_up(&rt), Some(false));
}
