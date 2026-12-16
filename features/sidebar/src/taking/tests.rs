use ore_core::{Carried, MailboxId, MessageId, Scope, fixture};
use rune::{DragPayload, Key, KeyEvent, Mods, Runtime};

use crate::tests::{HEIGHT, Host, MAIL, element, middle, settle, shown, window, window_beside_mail};
use crate::{Arrangement, row_key};

fn mailbox(id: MailboxId) -> String {
    row_key(Scope::Mailbox(id))
}

/// The first message of the personal Inbox.
fn message(rt: &Runtime<Host>) -> MessageId {
    rt.state.store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX))[0]
}

/// Carries the mail beside the sidebar to the middle of the row `over` keys, without letting go.
fn carry(rt: &mut Runtime<Host>, over: &str) {
    let at = |rt: &Runtime<Host>, key: &str| middle(&element(rt, |e| e.key.as_deref() == Some(key)).expect("shown"));
    let (from, to) = (at(rt, MAIL), at(rt, over));
    assert!(to.1 < HEIGHT, "{over} is within the window");
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.pointer_move(from.0 - 12.0, from.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to.0, to.1);
    settle(rt);
}

fn let_go(rt: &mut Runtime<Host>, over: &str) {
    let (x, y) = middle(&element(rt, |e| e.key.as_deref() == Some(over)).expect("shown"));
    rt.pointer_up(x, y);
    settle(rt);
}

/// Whether the row of `id` says it takes the mail held over it.
fn held(rt: &Runtime<Host>, id: MailboxId) -> bool {
    rt.state.arrangement.is_held_over(id)
}

#[test]
fn mail_let_go_on_a_folder_is_filed_there_and_its_row_says_so_while_it_is_held() {
    let mut rt = window_beside_mail();
    let carried = message(&rt);
    let plain = element(&rt, |e| e.key.as_deref() == Some(&mailbox(fixture::RECEIPTS))).unwrap().fill;

    carry(&mut rt, &mailbox(fixture::RECEIPTS));
    assert!(rt.is_app_dragging());
    assert!(held(&rt, fixture::RECEIPTS));
    let lit = element(&rt, |e| e.key.as_deref() == Some(&mailbox(fixture::RECEIPTS))).unwrap().fill;
    assert_ne!(lit, plain, "the row shows it takes it");
    assert!(rt.state.filed.is_empty(), "not until it is let go");

    let_go(&mut rt, &mailbox(fixture::RECEIPTS));
    assert_eq!(rt.state.filed, [(Carried(vec![carried]), fixture::RECEIPTS)]);
    assert!(!held(&rt, fixture::RECEIPTS));
    assert_eq!(rt.state.scope, Scope::AllInboxes, "letting mail go on a row doesn’t open it");
}

#[test]
fn rows_that_file_nothing_anew_take_nothing_and_dont_say_they_do() {
    let mut rt = window_beside_mail();
    for over in [
        mailbox(fixture::PERSONAL_INBOX), // where it is
        mailbox(fixture::PERSONAL_SENT),
        mailbox(fixture::DESIGN), // another account's
        row_key(Scope::Flagged),
        row_key(Scope::AllMail),
    ] {
        carry(&mut rt, &over);
        assert_eq!(rt.state.arrangement.held_over(), None, "{over}");
        let_go(&mut rt, &over);
    }
    assert!(rt.state.filed.is_empty());
    assert_eq!(rt.state.arrangement.order(), ["all-inboxes", "flagged", "snoozed", "all-sent", "all-mail"]);
}

#[test]
fn carried_on_to_another_row_only_that_one_says_it_takes_it() {
    let mut rt = window_beside_mail();
    carry(&mut rt, &mailbox(fixture::RECEIPTS));
    let next = mailbox(fixture::TRAVEL);
    let (x, y) = middle(&element(&rt, |e| e.key.as_deref() == Some(&next)).unwrap());
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert!(held(&rt, fixture::TRAVEL) && !held(&rt, fixture::RECEIPTS));

    let (x, y) = middle(&element(&rt, |e| e.key.as_deref() == Some(MAIL)).unwrap());
    rt.pointer_move(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.arrangement.held_over(), None, "carried off the sidebar");
}

#[test]
fn escape_puts_the_mail_back_and_files_nothing() {
    let mut rt = window_beside_mail();
    carry(&mut rt, &mailbox(fixture::RECEIPTS));
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.arrangement.held_over(), None);
    let_go(&mut rt, &mailbox(fixture::RECEIPTS));
    assert!(rt.state.filed.is_empty());
}

#[test]
fn what_isnt_mail_is_not_taken() {
    let mut rt = window_beside_mail();
    rt.state.payload = Some(DragPayload::new("a word".to_owned()));
    rt.frame(1.0);
    carry(&mut rt, &mailbox(fixture::RECEIPTS));
    assert_eq!(rt.state.arrangement.held_over(), None);
    let_go(&mut rt, &mailbox(fixture::RECEIPTS));
    assert!(rt.state.filed.is_empty());
}

#[test]
fn a_closed_account_opens_for_mail_one_of_its_mailboxes_takes_and_closes_after_it() {
    let mut rt = window(fixture::demo(), Arrangement::default());
    let (receipts, design) = (mailbox(fixture::RECEIPTS), mailbox(fixture::DESIGN));
    assert!(!shown(&rt, &receipts));
    let carried = Carried(vec![message(&rt)]);
    rt.update(|host, _| host.carried = Some(carried));
    settle(&mut rt);
    assert!(shown(&rt, &receipts), "the account whose mail it is");
    assert!(!shown(&rt, &design), "another's takes none of it");
    rt.update(|host, _| host.carried = None);
    settle(&mut rt);
    assert!(!shown(&rt, &receipts));
    assert_eq!(rt.state.kept, 0, "the person turned nothing");
}
