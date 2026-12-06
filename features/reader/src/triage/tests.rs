use ore_core::{Document, MailStore, Selection, fixture};
use rune::{Key, Mods, Runtime};

use super::*;
use crate::tests::{Host, press, reading, settle, texts, type_key};

/// The first message `scope` lists, open beside it.
fn open_first(scope: Scope) -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let first = store.messages_in(scope)[0];
    (reading(store, scope, first, Document::default()), first)
}

fn run_now(rt: &mut Runtime<Host>, command: Command) -> bool {
    let mut ran = false;
    rt.update(|host, tx| ran = run(host, command, tx));
    settle(rt);
    ran
}

fn mailboxes(rt: &Runtime<Host>, message: MessageId) -> Vec<MailboxId> {
    rt.state.store.message(message).map(|m| m.mailboxes.clone()).unwrap_or_default()
}

fn discarded(store: &MailStore, message: MessageId) -> Option<Discarded> {
    store.discarded(store.message(message).unwrap())
}

#[test]
fn single_keys_are_gmails_and_delete_moves_to_trash_too() {
    let single = |command| keys(command).single;
    assert_eq!(single(Command::Archive), Some('e'));
    assert_eq!(single(Command::Junk), Some('!'));
    assert_eq!(single(Command::Trash), Some('#'));
    assert_eq!(single(Command::MoveToInbox), Some('i'));
    assert_eq!(single(Command::MarkRead(true)), Some('I'), "shifted letters are keys of their own");
    assert_eq!(single(Command::MarkRead(false)), Some('U'));
    assert_eq!(single(Command::ToggleFlag), Some('s'));
    assert_eq!(single(Command::MoveTo), Some('v'));
    assert_eq!(keys(Command::DeleteForever), Keys::chords(&[]), "it is asked first");
    assert_eq!(keys(Command::Trash).hint(false).as_deref(), Some("backspace"), "⌫ works with single keys off");
    assert_eq!(keys(Command::Archive).hint(false), None);
}

#[test]
fn typed_keys_run_their_command_and_both_delete_keys_move_to_trash() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(type_key(&mut rt, 's'));
    assert!(rt.state.store.message(open).unwrap().is_flagged());
    assert!(!type_key(&mut rt, 'S'), "a capital is a key of its own");

    assert!(press(&mut rt, Key::Delete, Mods::default()));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_TRASH]);
    assert!(type_key(&mut rt, 'i'));
    assert!(press(&mut rt, Key::Backspace, Mods::default()));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_TRASH]);
}

#[test]
fn settings_lists_every_command_with_a_key_once() {
    let listed = shortcuts();
    assert_eq!(listed.len(), KEYS.len());
    assert_eq!(listed[0], Shortcut { does: "Archive", keys: Keys::single('e') });
    assert!(listed.iter().all(|shortcut| shortcut.does != Command::DeleteForever.title()));
}

#[test]
fn commands_file_and_mark_the_open_message() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(run_now(&mut rt, Command::ToggleFlag));
    assert!(rt.state.store.message(open).unwrap().is_flagged());
    assert!(run_now(&mut rt, Command::MarkRead(false)));
    assert!(!rt.state.store.message(open).unwrap().is_read());

    assert!(run_now(&mut rt, Command::Junk));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_JUNK]);
    assert!(run_now(&mut rt, Command::Junk), "in Junk, it is the way out");
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_INBOX]);
    assert!(run_now(&mut rt, Command::Archive));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_ARCHIVE]);
    assert!(run_now(&mut rt, Command::MoveToInbox));
    assert_eq!(mailboxes(&rt, open), [fixture::PERSONAL_INBOX]);

    rt.update(|host, _| host.selection = Selection::None);
    assert!(!run_now(&mut rt, Command::Archive), "nothing open, nothing to do");
}

#[test]
fn the_toolbar_offers_the_way_back_and_the_way_out_for_mail_thrown_away() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let offered = |rt: &Runtime<Host>| -> Vec<&str> {
        ["archive", "junk", "trash", "inbox", "delete", "move", "read", "flag"]
            .into_iter()
            .filter(|key| rt.find(&format!("reader-{key}")).is_some())
            .collect()
    };
    assert_eq!(offered(&rt), ["archive", "junk", "trash", "move", "read", "flag"]);
    run_now(&mut rt, Command::Junk);
    assert_eq!(offered(&rt), ["trash", "inbox", "delete", "move", "read", "flag"]);
    run_now(&mut rt, Command::Trash);
    assert_eq!(discarded(&rt.state.store, open), Some(Discarded::Trash));
    assert_eq!(offered(&rt), ["inbox", "delete", "move", "read", "flag"]);
}

#[test]
fn trash_again_asks_before_deleting_for_good_and_keeping_it_is_the_default() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    assert!(!run_now(&mut rt, Command::DeleteForever), "kept mail isn't deleted for good");
    assert!(rt.find("reader-delete-dialog").is_none());
    run_now(&mut rt, Command::Trash);
    assert_eq!(discarded(&rt.state.store, open), Some(Discarded::Trash));

    assert!(run_now(&mut rt, Command::Trash));
    assert!(rt.find("reader-delete-dialog").is_some());
    assert_eq!(rt.presented_focus_key(), Some("reader-delete-cancel"));
    let subject = rt.state.store.message(open).unwrap().display_subject().to_owned();
    assert!(texts(&rt).iter().any(|t| t.contains(&subject)), "it says which message");
    rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
    settle(&mut rt);
    assert!(rt.find("reader-delete-dialog").is_none());
    assert!(rt.state.store.message(open).is_some(), "Return keeps it");

    run_now(&mut rt, Command::DeleteForever);
    rt.click("reader-delete-confirm");
    settle(&mut rt);
    assert!(rt.state.store.message(open).is_none());
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn move_to_lists_where_the_message_can_go_and_moves_it_there() {
    let (mut rt, open) = open_first(Scope::Mailbox(fixture::PERSONAL_INBOX));
    rt.click("reader-move");
    settle(&mut rt);
    assert!(rt.state.reader.is_asking());
    let item = |mailbox: MailboxId| format!("move-to-{}", mailbox.0);
    assert!(rt.find(&item(fixture::PERSONAL_INBOX)).is_none(), "it is there already");
    assert!(rt.find(&item(fixture::TRAVEL_JAPAN)).is_some());
    assert!(rt.find(&item(fixture::WORK_INBOX)).is_none(), "another account's");
    assert!(rt.find(&item(fixture::PERSONAL_DRAFTS)).is_none(), "mail comes there by being written");

    rt.click(&item(fixture::RECEIPTS));
    settle(&mut rt);
    assert_eq!(mailboxes(&rt, open), [fixture::RECEIPTS]);
    assert!(!rt.state.reader.is_asking());
    assert!(rt.find(&item(fixture::TRAVEL_JAPAN)).is_none(), "the menu closed");
}

#[test]
fn moving_out_of_the_open_label_takes_that_label_off() {
    let store = fixture::demo();
    let design = store.messages_in(Scope::Mailbox(fixture::DESIGN))[0];
    assert!(store.message(design).unwrap().mailboxes.contains(&fixture::WORK_INBOX));
    let mut rt = reading(store, Scope::Mailbox(fixture::DESIGN), design, Document::default());
    run_now(&mut rt, Command::MoveTo);
    rt.click(&format!("move-to-{}", fixture::RELEASE.0));
    settle(&mut rt);
    assert_eq!(mailboxes(&rt, design), [fixture::RELEASE], "out of the Inbox and Design both");
}
