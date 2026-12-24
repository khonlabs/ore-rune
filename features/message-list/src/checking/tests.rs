use ore_core::{Address, Flags, MessageId, NewMessage, Scope, fixture};
use rune::{Mods, Runtime};

use super::*;
use crate::carrying::carried;
use crate::tests::{Host, click_row, right_click_row, window};

/// The Inbox of the account with labels, a row a conversation, in a window.
fn conversations() -> Runtime<Host> {
    let mut rt = window(Scope::Mailbox(fixture::WORK_INBOX));
    rt.update(|host, _| host.conversations = true);
    rt.frame(1.0 / 60.0);
    rt
}

/// A reply to `message` comes in its Inbox, read or not as `flags` say, and takes its row over.
fn answered(rt: &mut Runtime<Host>, message: MessageId, flags: Flags) -> MessageId {
    let mut reply = None;
    rt.update(|host, _| {
        let to = host.store.message(message).unwrap().clone();
        let answer = NewMessage {
            account: to.account,
            mailboxes: vec![fixture::WORK_INBOX],
            from: Address::new("Ploy", "ploy@example.com").into(),
            subject: format!("Re: {}", to.subject),
            received: ore_ui::format::now(),
            references: to.message_id.clone().into_iter().collect(),
            in_reply_to: to.message_id,
            flags,
            ..NewMessage::default()
        };
        reply = Some(host.store.ingest(answer).unwrap());
    });
    rt.frame(1.0 / 60.0);
    let reply = reply.unwrap();
    assert!(rows(&rt.state).contains(&reply) && !rows(&rt.state).contains(&message), "it took the row over");
    reply
}

fn check(rt: &mut Runtime<Host>, row: MessageId) {
    rt.click(&format!("message-{}-check", row.0));
    rt.frame(1.0 / 60.0);
}

fn chosen(rt: &Runtime<Host>) -> Vec<MessageId> {
    rt.state.selection().messages().collect()
}

#[test]
fn a_checked_conversation_is_its_row_to_the_pointer_after_a_reply_took_the_row_over() {
    let mut rt = conversations();
    let listed = rows(&rt.state).to_vec();
    check(&mut rt, listed[0]);
    check(&mut rt, listed[1]);
    let mut both_chosen = chosen(&rt);
    both_chosen.sort_unstable();
    let row = answered(&mut rt, listed[0], Flags::empty());

    let mut lifted = carried(&rt.state, row).0;
    lifted.sort_unstable();
    let mut both = crate::stood_for(&rt.state, [listed[0], listed[1]]);
    both.sort_unstable();
    assert_eq!(lifted, both, "a drag on it carries every checked row");
    right_click_row(&mut rt, row);
    let mut under = rt.state.menu_messages().to_vec();
    under.sort_unstable();
    assert_eq!(under, both_chosen, "and so does its menu");

    click_row(&mut rt, row, Mods { cmd: true, ..Mods::default() });
    assert_eq!(chosen(&rt), [listed[1]], "⌘-click takes it out");
    click_row(&mut rt, row, Mods { cmd: true, ..Mods::default() });
    check(&mut rt, row);
    assert_eq!(chosen(&rt), [listed[1]], "and a press on its face unchecks it");
}

#[test]
fn star_with_a_letter_checks_rows_by_what_they_show() {
    let mut rt = conversations();
    let first = rows(&rt.state)[0];
    rt.update(|host, _| {
        let mark = |host: &mut Host, action| {
            host.store.apply(&ore_core::MailIntent::one(action, first), fixture::DAY0).unwrap();
        };
        mark(host, ore_core::Action::MarkRead(false));
        mark(host, ore_core::Action::Flag(true));
    });
    let row = answered(&mut rt, first, Flags::SEEN);
    let mut picks = |kind| {
        rt.update(|host, _| {
            pick(host, kind);
        });
        chosen(&rt).contains(&first) || chosen(&rt).contains(&row)
    };
    assert!(picks(Pick::Unread), "it reads unread while any message of it is");
    assert!(!picks(Pick::Read));
    assert!(picks(Pick::Flagged), "and flagged");
    assert!(!picks(Pick::Unflagged));
}
