use ore_core::selection::{self, Event};
use ore_core::{Answer, Document, MessageId, Scope, Selection, fixture};
use rune::{Key, Mods, PointerPress, Runtime};

use crate::open_menu;
use crate::tests::{Host, command, press, reading, settle, type_key};

/// The design conversation, its newest message open: Ploy's second answer, after her first message
/// and Nok's reply.
fn design() -> (Runtime<Host>, MessageId, [MessageId; 2]) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    let earlier = [conversation[0], conversation[1]];
    (reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default()), open, earlier)
}

/// A draft of the personal account's, open in the reader beside its Drafts.
fn draft() -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let draft = store.messages_in(Scope::Mailbox(fixture::PERSONAL_DRAFTS))[0];
    assert!(store.is_draft(draft));
    (reading(store, Scope::Mailbox(fixture::PERSONAL_DRAFTS), draft, Document::default()), draft)
}

/// Chooses the Inbox's newest two messages, the open one and the next, as ⇧-clicking the second
/// does; the newest, chosen first.
fn choose_two(rt: &mut Runtime<Host>) -> MessageId {
    let rows = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX)).into_owned();
    rt.update(|host, _| {
        let effect = selection::step(&mut host.selection, Event::ExtendTo(rows[1]), &rows);
        assert_eq!(effect, selection::Effect::Left);
        host.reader.leave();
    });
    settle(rt);
    rows[0]
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "{key} shows");
    rt.click(key);
    settle(rt);
}

#[test]
fn the_toolbar_answers_the_open_message() {
    let (mut rt, open, _) = design();
    assert!(rt.find("reader-edit-draft").is_none(), "it isn't a draft");
    click(&mut rt, "reader-reply");
    click(&mut rt, "reader-reply-all");
    click(&mut rt, "reader-forward");
    assert_eq!(rt.state.answers, [(open, Answer::Reply), (open, Answer::ReplyAll), (open, Answer::Forward)]);
    assert!(rt.state.store.message(open).is_some(), "answering changes no mail");
}

#[test]
fn r_a_and_f_answer_the_open_message() {
    let (mut rt, open, _) = design();
    assert!(type_key(&mut rt, 'r'));
    assert!(type_key(&mut rt, 'a'));
    assert!(type_key(&mut rt, 'f'));
    assert_eq!(rt.state.answers, [(open, Answer::Reply), (open, Answer::ReplyAll), (open, Answer::Forward)]);
}

#[test]
fn apple_mails_chords_answer_the_open_message_too() {
    let (mut rt, open, _) = design();
    let shift_command = Mods { shift: true, ..command() };
    assert!(press(&mut rt, Key::Command('r'), command()));
    assert!(press(&mut rt, Key::Command('r'), shift_command));
    assert!(press(&mut rt, Key::Command('f'), shift_command));
    assert!(!press(&mut rt, Key::Command('f'), command()), "⌘F is the window's: search");
    assert_eq!(rt.state.answers, [(open, Answer::Reply), (open, Answer::ReplyAll), (open, Answer::Forward)]);
}

#[test]
fn each_message_shown_in_full_answers_itself() {
    let (mut rt, open, [first, _]) = design();
    let reply_all = |message: MessageId| format!("reader-message-{}-reply-all", message.0);
    assert!(rt.find(&reply_all(first)).is_none(), "a message closed to a line has none");

    click(&mut rt, &format!("reader-message-{}-turn", first.0));
    click(&mut rt, &reply_all(first));
    click(&mut rt, &format!("reader-message-{}-forward", open.0));
    assert_eq!(rt.state.answers, [(first, Answer::ReplyAll), (open, Answer::Forward)]);
    assert_eq!(rt.state.selection, Selection::One(open), "answering an earlier message opens nothing else");
}

#[test]
fn a_draft_is_gone_on_with_rather_than_answered() {
    let (mut rt, draft) = draft();
    assert!(rt.find("reader-reply").is_none());
    assert!(rt.find(&format!("reader-message-{}-reply", draft.0)).is_none());
    click(&mut rt, "reader-edit-draft");
    click(&mut rt, &format!("reader-message-{}-edit-draft", draft.0));
    assert_eq!(rt.state.edited, [draft, draft]);

    assert!(!type_key(&mut rt, 'r'), "a draft isn't answered");
    assert!(rt.state.answers.is_empty());
}

#[test]
fn several_chosen_have_nothing_to_answer() {
    let (mut rt, _, _) = design();
    choose_two(&mut rt);
    assert!(rt.find("reader-actions").is_some(), "they are filed and marked together");
    assert!(rt.find("reader-reply").is_none());
    assert!(!type_key(&mut rt, 'r'));
    assert!(rt.state.answers.is_empty());
}

#[test]
fn the_menu_on_one_message_answers_it_and_on_a_draft_goes_on_with_it() {
    let (mut rt, open, [first, _]) = design();
    rt.update(|host, _| open_menu(host, first, PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    click(&mut rt, "reader-menu-forward");
    assert_eq!(rt.state.answers, [(first, Answer::Forward)], "the message the menu is on, not the open one");
    assert!(!rt.state.reader.is_asking(), "picking an item closes the menu");

    let newest = choose_two(&mut rt);
    assert_eq!(newest, open);
    rt.update(|host, _| open_menu(host, open, PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    assert!(rt.find("reader-menu-archive").is_some());
    assert!(rt.find("reader-menu-reply").is_none(), "several messages have nothing to answer together");

    let (mut rt, draft) = draft();
    rt.update(|host, _| open_menu(host, draft, PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    assert!(rt.find("reader-menu-reply").is_none());
    click(&mut rt, "reader-menu-edit-draft");
    assert_eq!(rt.state.edited, [draft]);
}
