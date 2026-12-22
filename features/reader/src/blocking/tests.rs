use ore_core::{Document, MailboxRole, MessageId, Scope, fixture};
use rune::Runtime;

use crate::tests::{Host, answered, reading, settle, texts};

/// The personal Inbox, its first message open beside it, and that message.
fn inbox() -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let first = store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))[0];
    (reading(store, Scope::Mailbox(fixture::PERSONAL_INBOX), first, Document::default()), first)
}

fn more(rt: &mut Runtime<Host>, message: MessageId) {
    rt.click(&format!("reader-message-{}-more", message.0));
    settle(rt);
}

fn pick(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "{key} is shown");
    rt.click(key);
    settle(rt);
}

fn sender(rt: &Runtime<Host>, message: MessageId) -> (ore_core::AccountId, String, String) {
    let message = rt.state.store.message(message).unwrap();
    (message.account, message.from.name.clone(), message.from.email.clone())
}

#[test]
fn a_messages_menu_blocks_its_sender_and_the_message_says_so_until_unblocked() {
    let (mut rt, open) = inbox();
    let (account, name, email) = sender(&rt, open);
    assert!(rt.find(&format!("reader-blocked-{}", open.0)).is_none());

    more(&mut rt, open);
    assert!(texts(&rt).contains(&format!("Block “{name}”")));
    pick(&mut rt, "reader-menu-block");
    assert!(rt.state.store.account(account).unwrap().blocks(&email));
    assert!(rt.find(&format!("reader-blocked-{}", open.0)).is_some(), "the message says its sender is blocked");

    more(&mut rt, open);
    assert!(texts(&rt).contains(&format!("Unblock “{name}”")));
    pick(&mut rt, "reader-menu-block");
    assert!(!rt.state.store.account(account).unwrap().blocks(&email));
    assert!(rt.find(&format!("reader-blocked-{}", open.0)).is_none());
}

/// The message open, its sender blocked.
fn blocked() -> (Runtime<Host>, MessageId) {
    let (mut rt, open) = inbox();
    let (account, _, email) = sender(&rt, open);
    rt.update(move |host, _| crate::ReaderHost::block_sender(host, account, &email, true));
    settle(&mut rt);
    (rt, open)
}

#[test]
fn a_blocked_senders_message_unblocks_them_from_where_it_says_so() {
    let (mut rt, open) = blocked();
    let (account, _, _) = sender(&rt, open);
    pick(&mut rt, &format!("reader-unblock-{}", open.0));
    assert!(rt.state.store.account(account).unwrap().blocked.is_empty());
    assert!(rt.find(&format!("reader-blocked-{}", open.0)).is_none());
}

#[test]
fn a_blocked_senders_message_moves_to_junk_from_where_it_says_so() {
    let (mut rt, open) = blocked();
    pick(&mut rt, &format!("reader-blocked-junk-{}", open.0));
    let message = rt.state.store.message(open).unwrap();
    assert!(rt.state.store.lies_in(message, MailboxRole::Junk));
}

#[test]
fn a_messages_menu_starts_a_filter_like_it() {
    let (mut rt, open) = inbox();
    more(&mut rt, open);
    pick(&mut rt, "reader-menu-filter");
    assert_eq!(rt.state.filters_like, [open]);
}

#[test]
fn the_persons_own_mail_offers_no_block() {
    let store = fixture::demo();
    let sent = store.messages_in(Scope::Mailbox(fixture::PERSONAL_SENT))[0];
    let mut rt = reading(store, Scope::Mailbox(fixture::PERSONAL_SENT), sent, Document::default());
    more(&mut rt, sent);
    assert!(rt.find("reader-menu-print").is_some());
    assert!(rt.find("reader-menu-block").is_none() && rt.find("reader-menu-filter").is_none());
}

#[test]
fn a_blocked_senders_conversation_goes_to_junk_whole_but_for_what_the_person_wrote() {
    let (mut rt, received, reply) = answered(Scope::Mailbox(fixture::WORK_SENT));
    let (account, _, email) = sender(&rt, received);
    rt.update(move |host, _| crate::ReaderHost::block_sender(host, account, &email, true));
    settle(&mut rt);
    let others: Vec<MessageId> =
        rt.state.store.conversation_at(received).into_iter().filter(|id| *id != reply).collect();
    assert!(others.len() > 1, "more than the message whose sender is blocked");
    let banner = format!("reader-blocked-junk-{}", received.0);
    if rt.find(&banner).is_none() {
        rt.update(|host, _| {
            crate::expand_all(host, true);
        });
        settle(&mut rt);
    }
    pick(&mut rt, &banner);
    let store = &rt.state.store;
    assert!(others.iter().all(|id| store.is_junk(store.message(*id).unwrap())), "all they were written");
    assert!(!store.is_junk(store.message(reply).unwrap()), "what they wrote is no junk");
}
