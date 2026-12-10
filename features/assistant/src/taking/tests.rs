use ore_ai::Source;
use ore_core::{MessageId, Scope, Selection, fixture};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::HELD;
use crate::tests::{Host, ONE, SEVERAL, chips, design, settle, shows, window_beside_mail};
use crate::{AssistantHost, close, open};

/// The panel open on the work inbox's newest conversation, mail to carry beside it, and the
/// personal inbox's messages, which that mail is.
fn chatting() -> (Runtime<Host>, Vec<MessageId>) {
    let store = fixture::demo();
    let mut rt = window_beside_mail(Selection::One(design(&store)));
    rt.update(|host, _| assert!(open(host)));
    settle(&mut rt);
    (rt, store.messages_in(Scope::Mailbox(fixture::PERSONAL_INBOX)).into_owned())
}

/// The middle of the element keyed `key`.
fn middle(rt: &Runtime<Host>, key: &str) -> (f32, f32) {
    let element = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
    let [x, y, width, height] = element.unwrap_or_else(|| panic!("{key} is on screen")).rect;
    (x + width / 2.0, y + height / 2.0)
}

/// Presses the mail keyed `mail` and carries it to the middle of what `over` keys, without
/// letting go.
fn carry(rt: &mut Runtime<Host>, mail: &str, over: &str) {
    let (x, y) = middle(rt, mail);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 24.0, y);
    rt.frame(1.0 / 60.0);
    carry_on(rt, over);
}

/// Carries what the pointer holds on to the middle of what `over` keys.
fn carry_on(rt: &mut Runtime<Host>, over: &str) {
    let (x, y) = middle(rt, over);
    rt.pointer_move(x, y);
    settle(rt);
}

/// Lets go of what the pointer carries, over what `over` keys.
fn let_go(rt: &mut Runtime<Host>, over: &str) {
    let (x, y) = middle(rt, over);
    rt.pointer_up(x, y);
    settle(rt);
}

/// What the chat that shows reads.
fn read(rt: &Runtime<Host>) -> Vec<Source> {
    rt.state.panel().shown_chat().expect("a chat shows").sources()
}

#[test]
fn a_message_let_go_on_the_panel_brings_its_conversation_to_what_the_chat_reads() {
    let (mut rt, inbox) = chatting();
    assert_eq!(chips(&rt).len(), 1, "the conversation the chat is about");

    carry(&mut rt, ONE, "assistant");
    assert!(shows(&rt, HELD), "the panel says it takes the mail held over it");
    assert_eq!(read(&rt).len(), 1, "nothing joins before it is let go");

    let_go(&mut rt, "assistant");
    assert!(!shows(&rt, HELD));
    assert_eq!(read(&rt)[1], Source::Conversation(inbox[0]));
    assert_eq!(chips(&rt).len(), 2);
    assert!(shows(&rt, "assistant-source-1-remove"), "and comes out again as any mail added does");

    // Let go there again, the chat reads it already.
    carry(&mut rt, ONE, "assistant");
    let_go(&mut rt, "assistant");
    assert_eq!(read(&rt).len(), 2);
}

#[test]
fn several_messages_let_go_on_the_panel_come_as_they_are() {
    let (mut rt, inbox) = chatting();
    carry(&mut rt, SEVERAL, "assistant");
    let_go(&mut rt, "assistant");
    let Source::Messages { title, messages } = &read(&rt)[1] else { panic!("the messages carried") };
    assert_eq!(title, &format!("{} messages", inbox.len()));
    assert_eq!(*messages, inbox);
}

#[test]
fn mail_carried_off_the_panel_again_or_put_back_joins_nothing() {
    let (mut rt, _) = chatting();

    carry(&mut rt, ONE, "assistant");
    assert!(shows(&rt, HELD));
    carry_on(&mut rt, SEVERAL);
    assert!(!shows(&rt, HELD), "off the panel, it takes nothing");
    let_go(&mut rt, SEVERAL);

    carry(&mut rt, ONE, "assistant");
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    settle(&mut rt);
    assert!(!shows(&rt, HELD));
    let_go(&mut rt, "assistant");

    assert_eq!(read(&rt).len(), 1);
    assert!(rt.state.panel().is_open(), "Escape put the mail back, and left the panel open");
}

#[test]
fn a_closed_panel_takes_no_mail() {
    let (mut rt, _) = chatting();
    rt.update(|host, _| close(host));
    settle(&mut rt);
    assert!(!shows(&rt, "assistant"));
    carry(&mut rt, ONE, SEVERAL);
    let_go(&mut rt, SEVERAL);
    assert!(!rt.state.panel().is_open());
}
