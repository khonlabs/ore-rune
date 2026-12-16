//! Mail carried from the list onto the sidebar's mailboxes, in Ore's own window.

use std::sync::mpsc::Receiver;

use ore_core::{MailboxId, MessageId, Scope, fixture};
use ore_feature_sidebar::{Arrangement, Mailboxes, Space};
use rune::{Key, Runtime};

use crate::app::App;
use crate::testing::{command, demo, press, rows, settle, told, window_sized};

/// A window tall enough to show every mailbox of both accounts.
const SIZE: (f32, f32) = (1280.0, 1200.0);

/// `scope` open in a window, nothing chosen.
fn browsing(scope: Scope) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo();
    app.open_scope(scope);
    let (mut rt, woken) = window_sized(app, SIZE);
    settle(&mut rt, &woken);
    (rt, woken)
}

/// Carries `message`'s row from the list onto the row of `mailbox` in the sidebar, and lets go.
fn carry(rt: &mut Runtime<App>, woken: &Receiver<()>, message: MessageId, mailbox: MailboxId) {
    let middle = |rt: &Runtime<App>, key: &str| {
        let ([x, y, width, height], _) = rt.presented(key).unwrap_or_else(|| panic!("{key} is on screen"));
        assert!(y + height <= SIZE.1, "{key} is within the window");
        (x + width / 2.0, y + height / 2.0)
    };
    let (x, y) = middle(rt, &format!("message-{}", message.0));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 24.0, y);
    // The account it is in opens for it.
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let (over_x, over_y) = middle(rt, &format!("mailbox-{}", mailbox.0));
    rt.pointer_move(over_x, over_y);
    settle(rt, woken);
    rt.pointer_up(over_x, over_y);
    settle(rt, woken);
}

fn filed(rt: &Runtime<App>, message: MessageId) -> Vec<MailboxId> {
    rt.state.store.message(message).unwrap().mailboxes.clone()
}

#[test]
fn a_row_let_go_on_a_folder_is_filed_there_and_undo_brings_it_back() {
    let (mut rt, woken) = browsing(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let message = rows(&rt.state)[0];
    carry(&mut rt, &woken, message, fixture::RECEIPTS);
    assert_eq!(filed(&rt, message), [fixture::RECEIPTS]);
    assert!(!rows(&rt.state).contains(&message));
    assert_eq!(rt.state.scope, Scope::Mailbox(fixture::PERSONAL_INBOX), "the Inbox stays open");
    let [(_, said)] = told(&rt).try_into().expect("one notice");
    assert_eq!(said, "Moved to Receipts");

    press(&mut rt, Key::Text("z".to_owned()), command());
    settle(&mut rt, &woken);
    assert_eq!(filed(&rt, message), [fixture::PERSONAL_INBOX]);
    assert!(rows(&rt.state).contains(&message));
}

#[test]
fn a_mailbox_that_doesnt_take_the_row_changes_nothing() {
    let (mut rt, woken) = browsing(Scope::AllInboxes);
    // Another account takes none of it, and so opens for it only where the person opened it.
    rt.update(|app, _| app.arrangement = Arrangement::restore(&[], [(fixture::WORK, Mailboxes::Open)], Space::All));
    settle(&mut rt, &woken);
    let personal = |id: &MessageId| rt.state.store.message(*id).unwrap().account == fixture::PERSONAL;
    let message = rows(&rt.state).into_iter().find(personal).expect("mail of the account");
    let revision = rt.state.store.revision();
    for refused in [fixture::PERSONAL_INBOX, fixture::PERSONAL_SENT, fixture::DESIGN] {
        carry(&mut rt, &woken, message, refused);
    }
    assert_eq!(rt.state.store.revision(), revision);
    assert!(told(&rt).is_empty());
}

#[test]
fn a_conversation_let_go_on_trash_takes_the_persons_replies_with_it() {
    let (mut rt, woken) = browsing(Scope::Mailbox(fixture::WORK_INBOX));
    let store = &rt.state.store;
    let replied = |id: &MessageId| {
        store.conversation_at(*id).iter().any(|id| store.message(*id).unwrap().mailboxes.contains(&fixture::WORK_SENT))
    };
    let row = rows(&rt.state).into_iter().find(replied).expect("a conversation the person answered");
    let conversation = store.conversation_at(row);
    carry(&mut rt, &woken, row, fixture::WORK_TRASH);
    for id in conversation {
        assert!(filed(&rt, id).contains(&fixture::WORK_TRASH), "{id:?}");
    }
}
