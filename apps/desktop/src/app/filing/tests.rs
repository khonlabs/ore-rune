//! What is done to the list's rows, in Ore's own window: carried onto the sidebar's mailboxes, and
//! by the buttons of a row and of the message open.

use std::sync::mpsc::Receiver;

use ore_core::{Action, MailIntent, MailboxId, MessageId, Scope, fixture};
use ore_ui::format;
use rune::{Key, Runtime};

use crate::app::App;
use crate::testing::{click, command, demo, press, rows, settle, told, window_sized};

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
    let (over_x, over_y) = middle(rt, &format!("mailbox-{}", mailbox.0));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 24.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(over_x, over_y);
    settle(rt, woken);
    rt.pointer_up(over_x, over_y);
    settle(rt, woken);
}

/// A row of `scope` whose conversation the person answered, and their answer, in Sent alone.
fn answered(rt: &Runtime<App>) -> (MessageId, MessageId) {
    let store = &rt.state.store;
    let is_sent = |id: &MessageId| *store.message(*id).unwrap().mailboxes == [fixture::WORK_SENT];
    let answer = |row: &MessageId| store.conversation_at(*row).into_iter().find(is_sent);
    rows(&rt.state).iter().find_map(|row| Some((*row, answer(row)?))).expect("a conversation the person answered")
}

fn filed(rt: &Runtime<App>, message: MessageId) -> Vec<MailboxId> {
    rt.state.store.message(message).unwrap().mailboxes.to_vec()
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
    let (mut rt, woken) = browsing(Scope::Mailbox(fixture::PERSONAL_INBOX));
    let message = rows(&rt.state)[0];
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
    let (row, _) = answered(&rt);
    let conversation = rt.state.store.conversation_at(row);
    carry(&mut rt, &woken, row, fixture::WORK_TRASH);
    for id in conversation {
        assert!(filed(&rt, id).contains(&fixture::WORK_TRASH), "{id:?}");
    }
}

/// Moved by its answer in Sent, a conversation leaves the Inbox, as it does moved by its row there.
#[test]
fn a_conversation_carried_out_of_sent_to_a_label_leaves_the_inbox() {
    let (mut rt, woken) = browsing(Scope::Mailbox(fixture::WORK_INBOX));
    let (received, answer) = answered(&rt);
    rt.update(|app, _| app.open_scope(Scope::Mailbox(fixture::WORK_SENT)));
    settle(&mut rt, &woken);
    carry(&mut rt, &woken, answer, fixture::DESIGN);
    assert!(filed(&rt, answer).contains(&fixture::WORK_SENT), "sent mail stays in Sent");
    for id in [received, answer] {
        let filed = filed(&rt, id);
        assert!(filed.contains(&fixture::DESIGN) && !filed.contains(&fixture::WORK_INBOX), "{id:?}");
    }
}

/// The row's flag shows while any message of the conversation has one, so pressing it takes the flag
/// off that message, listed here or not: the person's own answer is in Sent alone.
#[test]
fn a_rows_flag_comes_off_the_message_that_has_it_wherever_that_is() {
    let (mut rt, woken) = browsing(Scope::Mailbox(fixture::WORK_INBOX));
    let (row, answer) = answered(&rt);
    let conversation = rt.state.store.conversation_at(row);
    rt.update(|app, _| {
        for (action, messages) in [(Action::Flag(false), conversation.clone()), (Action::Flag(true), vec![answer])] {
            app.store.apply(&MailIntent::new(action, messages), format::now()).unwrap();
        }
    });
    settle(&mut rt, &woken);
    let flagged = |rt: &Runtime<App>| -> Vec<MessageId> {
        conversation.iter().copied().filter(|id| rt.state.store.message(*id).unwrap().is_flagged()).collect()
    };

    let flag = format!("message-{}-flag", row.0);
    click(&mut rt, &woken, &flag);
    assert_eq!(flagged(&rt), [], "off, wherever it was");
    click(&mut rt, &woken, &flag);
    assert_eq!(flagged(&rt), [*conversation.last().unwrap()], "on, the newest");
}

/// The message open thrown away by its own menu leaves its conversation: the rest of it stays open.
#[test]
fn the_message_open_thrown_away_alone_leaves_the_rest_of_its_conversation_open() {
    let (mut rt, woken) = browsing(Scope::Mailbox(fixture::WORK_INBOX));
    let listed_more_than_once = |row: &MessageId| {
        let store = &rt.state.store;
        let inbox = |id: &MessageId| store.message(*id).unwrap().mailboxes.contains(&fixture::WORK_INBOX);
        store.conversation_at(*row).into_iter().filter(inbox).count() > 1
    };
    let row = rows(&rt.state).into_iter().find(listed_more_than_once).expect("a conversation of several");
    let conversation = rt.state.store.conversation_at(row);
    rt.update(|app, _| app.open_message(row));
    settle(&mut rt, &woken);
    rt.update(|app, _| app.perform(MailIntent::one(Action::Trash, row)));
    settle(&mut rt, &woken);

    let open = rt.state.selection.open().expect("the conversation");
    assert!(open != row && conversation.contains(&open), "{open:?}");
    assert!(rt.find(&format!("reader-message-{}", row.0)).is_none(), "not the message thrown away");
    press(&mut rt, Key::Text("z".to_owned()), command());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.conversation_at(row), conversation, "Undo puts it back");
}
