use ore_core::{Action, MailIntent, MessageId, Scope, fixture};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::recent_key;
use crate::tests::{Host, element, middle, press, press_at, settle, shown, window};
use crate::{Arrangement, Space};

/// The demo with the first message of each account's inbox read last, the work account's latest.
fn read_two() -> (Runtime<Host>, MessageId, MessageId) {
    let mut rt = window(fixture::demo(), Arrangement::default());
    let first = |rt: &Runtime<Host>, inbox| rt.state.store.messages_in(Scope::Mailbox(inbox))[0];
    let (work, personal) = (first(&rt, fixture::WORK_INBOX), first(&rt, fixture::PERSONAL_INBOX));
    rt.update(|host, _| host.recents = vec![work, personal]);
    settle(&mut rt);
    (rt, work, personal)
}

#[test]
fn there_is_no_recents_before_anything_is_read() {
    let rt = window(fixture::demo(), Arrangement::default());
    assert!(element(&rt, |e| e.label.as_deref() == Some("Recents")).is_none());
}

#[test]
fn the_conversation_read_last_leads_and_a_press_opens_it() {
    let (mut rt, work, personal) = read_two();
    let top = |rt: &Runtime<Host>, id| element(rt, |e| e.key.as_deref() == Some(&*recent_key(id))).unwrap().rect[1];
    assert!(top(&rt, work) < top(&rt, personal));
    press(&mut rt, &recent_key(personal));
    assert_eq!(rt.state.reading, Some(personal));
}

#[test]
fn an_accounts_space_has_only_its_own() {
    let (mut rt, work, personal) = read_two();
    rt.update(|host, _| host.arrangement.space = Space::Account(fixture::WORK));
    settle(&mut rt);
    assert!(shown(&rt, &recent_key(work)) && !shown(&rt, &recent_key(personal)));
}

#[test]
fn one_is_marked_open_only_with_no_list_to_mark_it_in() {
    let (mut rt, work, _) = read_two();
    let marked = |rt: &Runtime<Host>| {
        let row = element(rt, |e| e.key.as_deref() == Some(&*recent_key(work))).unwrap();
        row.effective_fill.is_some_and(|fill| fill.a > 0.0)
    };
    rt.update(|host, _| host.reading = Some(work));
    settle(&mut rt);
    assert!(!marked(&rt));
    rt.update(|host, _| host.lists = false);
    settle(&mut rt);
    assert!(marked(&rt));
}

#[test]
fn its_close_button_takes_it_from_the_list_and_opens_nothing() {
    let (mut rt, work, personal) = read_two();
    let row = element(&rt, |e| e.key.as_deref() == Some(&*recent_key(work))).unwrap();
    let (x, y) = middle(&row);
    rt.pointer_move(x, y);
    settle(&mut rt);
    let within = |e: &rune::ElementInfo| (e.rect[1] - row.rect[1]).abs() < row.rect[3] && e.rect[0] > x;
    let close = element(&rt, |e| within(e) && e.label.as_deref().is_some_and(|label| label.starts_with("Close")));
    press_at(&mut rt, &close.expect("a button under the pointer"));
    assert_eq!(rt.state.recents, [personal]);
    assert_eq!(rt.state.reading, None);
}

#[test]
fn one_more_has_come_to_says_how_much_of_it_is_unread() {
    let (mut rt, work, personal) = read_two();
    let read = |rt: &mut Runtime<Host>, message: MessageId, read: bool| {
        let conversation = rt.state.store.conversation(message);
        let intent = MailIntent::new(Action::MarkRead(read), conversation.iter().copied());
        rt.update(|host, _| drop(host.store.apply(&intent, fixture::DAY0).unwrap()));
        settle(rt);
        conversation.len()
    };
    let said =
        |rt: &Runtime<Host>, id| element(rt, |e| e.key.as_deref() == Some(&*recent_key(id))).unwrap().description;
    read(&mut rt, personal, true);
    assert_eq!(said(&rt, personal), None);
    let messages = read(&mut rt, work, false);
    assert_eq!(said(&rt, work), Some(format!("{messages} unread")));
}

#[test]
fn delete_takes_the_one_the_keyboard_is_on_from_the_list_and_so_does_a_screen_readers_action() {
    for key in [Key::Backspace, Key::Delete] {
        let (mut rt, work, personal) = read_two();
        rt.update(|_, tx| tx.focus(recent_key(work), true));
        settle(&mut rt);
        rt.key(KeyEvent { key, mods: Mods::default() });
        settle(&mut rt);
        assert_eq!((&*rt.state.recents, rt.state.reading), (&[personal][..], None));
    }
    let (mut rt, work, personal) = read_two();
    let tree = rt.accessibility_tree();
    let (_, row) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some(&*recent_key(work)))
        .expect("a screen reader's row");
    let action = row.custom_actions().iter().find(|action| &*action.description == "Remove from Recents").unwrap().id;
    let data = Some(rune::accesskit::ActionData::CustomAction(action));
    assert!(rt.accessibility_action(&recent_key(work), rune::accesskit::Action::CustomAction, data));
    settle(&mut rt);
    assert_eq!(rt.state.recents, [personal]);
}
