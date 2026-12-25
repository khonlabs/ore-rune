use ore_core::selection::{self, Event};
use ore_core::{Action, Answer, Document, MailIntent, MessageId, Scope, Selection, fixture};
use ore_ui::format;
use rune::{ElementInfo, Key, Mods, PointerPress, Runtime};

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
    let rows = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX));
    rt.update(|host, _| {
        let effect = selection::step(&mut host.selection, Event::ExtendTo(rows[1]), &rows.clone().into());
        assert_eq!(effect, selection::Effect::Left);
        host.reader.leave();
    });
    settle(rt);
    rows[0]
}

/// The element keyed `key`, as the window shows it.
fn shown(rt: &Runtime<Host>, key: &str) -> ElementInfo {
    let found = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("{key} shows"))
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "{key} shows");
    rt.click(key);
    settle(rt);
}

#[test]
fn the_bar_over_the_foot_of_the_conversation_answers_the_open_message() {
    let (mut rt, open, _) = design();
    assert!(rt.find("reader-edit-draft").is_none(), "it isn't a draft");
    click(&mut rt, "reader-reply");
    click(&mut rt, "reader-reply-all");
    click(&mut rt, "reader-forward");
    assert_eq!(rt.state.answers, [(open, Answer::Reply), (open, Answer::ReplyAll), (open, Answer::Forward)]);
    assert!(rt.state.store.message(open).is_some(), "answering changes no mail");
}

#[test]
fn the_bar_names_who_a_reply_goes_to_and_a_press_on_the_line_starts_one() {
    let (mut rt, open, _) = design();
    let sender = rt.state.store.message(open).unwrap().from.display_name().to_owned();
    let line = shown(&rt, "reader-reply-to");
    assert_eq!(line.role, "button");
    assert_eq!(line.label.as_deref(), Some(format!("Reply to {sender}…").as_str()));

    click(&mut rt, "reader-reply-to");
    assert_eq!(rt.state.answers, [(open, Answer::Reply)]);

    // The way the line starts is the last button, where a hand ends up; the rest come before it.
    let [reply, all, forward] = ["reader-reply", "reader-reply-all", "reader-forward"].map(|key| shown(&rt, key));
    assert!(forward.rect[0] < all.rect[0] && all.rect[0] < reply.rect[0]);
    let bar = shown(&rt, "reader-bar").rect;
    for inside in [line.rect, reply.rect, all.rect, forward.rect] {
        assert!(inside[0] >= bar[0] && inside[0] + inside[2] <= bar[0] + bar[2], "{inside:?} on the bar {bar:?}");
    }
}

#[test]
fn the_bar_names_whom_the_persons_own_message_went_to() {
    let store = fixture::demo();
    let sent = store.messages_in(Scope::Mailbox(fixture::WORK_SENT))[0];
    let to: Vec<String> = store.message(sent).unwrap().to.iter().map(|a| a.display_name().to_owned()).collect();
    let rt = reading(store, Scope::Mailbox(fixture::WORK_SENT), sent, Document::default());
    let label = shown(&rt, "reader-reply-to").label;
    let label = label.expect("it says");
    assert!(label.starts_with(&format!("Reply to {}", to.join(", "))), "on to them, not back to the person: {label}");
}

#[test]
fn the_bar_floats_over_the_foot_of_the_page_which_ends_clear_of_it() {
    let (mut rt, open, _) = design();
    let page = shown(&rt, &format!("reader-{}", open.0)).rect;
    let bar = shown(&rt, "reader-bar").rect;
    assert!(bar[1] + bar[3] <= page[1] + page[3], "over the page's foot: {bar:?} in {page:?}");
    assert!((bar[0] + bar[2] / 2.0 - (page[0] + page[2] / 2.0)).abs() < 0.5, "in the middle of it");

    // Scrolled to its end, the last of the conversation stands above the bar.
    rt.wheel(page[0] + page[2] / 2.0, page[1] + page[3] / 2.0, -100_000.0);
    settle(&mut rt);
    let last = shown(&rt, &format!("reader-message-{}", open.0)).rect;
    assert!(last[1] + last[3] <= bar[1], "{last:?} ends above {bar:?}");
}

#[test]
fn the_bar_stands_aside_while_a_message_is_being_written() {
    let (mut rt, open, _) = design();
    assert!(rt.find("reader-bar").is_some());
    rt.update(|host, _| host.covering = true);
    settle(&mut rt);
    assert!(rt.find("reader-bar").is_none(), "what is written is docked over the same foot");
    assert!(rt.find(&format!("reader-message-{}-reply", open.0)).is_some(), "the message keeps its own buttons");
    assert!(type_key(&mut rt, 'r'), "and the keys still answer");
}

#[test]
fn an_answer_written_under_the_conversation_stands_under_its_last_message_in_place_of_the_bar() {
    let (mut rt, open, _) = design();
    rt.update(|host, _| host.answering = true);
    settle(&mut rt);
    assert!(rt.find("reader-bar").is_none(), "the answer is where the bar would start one");
    let page = shown(&rt, &format!("reader-{}", open.0)).rect;
    rt.wheel(page[0] + page[2] / 2.0, page[1] + page[3] / 2.0, -100_000.0);
    settle(&mut rt);
    let last = shown(&rt, &format!("reader-message-{}", open.0)).rect;
    let answer = shown(&rt, "answer-here").rect;
    assert!(answer[1] >= last[1] + last[3], "{answer:?} under {last:?}");
    assert!(answer[1] + answer[3] <= page[1] + page[3], "scrolled to, it ends inside the page");
    assert!((answer[0] - last[0]).abs() < 0.5 && (answer[2] - last[2]).abs() < 0.5, "as wide as the cards");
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
fn chords_answer_the_open_message_too() {
    let (mut rt, open, _) = design();
    let shift_command = Mods { shift: true, ..command() };
    assert!(press(&mut rt, Key::Command('r'), Mods { alt: true, ..command() }));
    assert!(press(&mut rt, Key::Command('r'), shift_command));
    assert!(press(&mut rt, Key::Command('f'), shift_command));
    assert!(!press(&mut rt, Key::Command('r'), command()), "⌘R is the window's: get new mail");
    assert!(!press(&mut rt, Key::Command('f'), command()), "⌘F is the window's: search");
    assert_eq!(rt.state.answers, [(open, Answer::Reply), (open, Answer::ReplyAll), (open, Answer::Forward)]);
}

#[test]
fn each_message_shown_in_full_answers_itself() {
    let (mut rt, open, [first, _]) = design();
    let reply = |message: MessageId| format!("reader-message-{}-reply", message.0);
    assert!(rt.find(&reply(first)).is_none(), "a message closed to a line has none");

    click(&mut rt, &format!("reader-message-{}-turn", first.0));
    click(&mut rt, &reply(first));
    // Its other ways are under its More button, as Gmail's are.
    assert!(rt.find(&format!("reader-message-{}-reply-all", open.0)).is_none(), "one way on the card");
    click(&mut rt, &format!("reader-message-{}-more", open.0));
    click(&mut rt, "reader-menu-forward");
    assert_eq!(rt.state.answers, [(first, Answer::Reply), (open, Answer::Forward)]);
    assert_eq!(rt.state.selection, Selection::One(open), "answering an earlier message opens nothing else");
}

#[test]
fn a_draft_is_gone_on_with_rather_than_answered() {
    let (mut rt, draft) = draft();
    assert!(rt.find("reader-reply").is_none());
    assert!(rt.find(&format!("reader-message-{}-reply", draft.0)).is_none());
    assert_eq!(shown(&rt, "reader-reply-to").label.as_deref(), Some("Go on with this draft…"));
    click(&mut rt, "reader-edit-draft");
    click(&mut rt, &format!("reader-message-{}-edit-draft", draft.0));
    click(&mut rt, "reader-reply-to");
    assert_eq!(rt.state.edited, [draft, draft, draft]);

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

/// A window listing the work Inbox by conversation when `conversations`, with the design conversation's
/// first message open in it, though Nok and Ploy wrote again since.
fn earlier_open(conversations: bool) -> (Runtime<Host>, [MessageId; 3]) {
    let store = fixture::demo();
    let newest = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let [first, sent, last] = store.conversation(newest)[..] else { panic!("three messages") };
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), first, Document::default());
    rt.update(|host, _| host.conversations = conversations);
    settle(&mut rt);
    (rt, [first, sent, last])
}

#[test]
fn a_conversation_is_answered_at_its_last_message_whichever_of_it_was_opened() {
    let (mut rt, [first, _, last]) = earlier_open(true);
    assert!(type_key(&mut rt, 'r'));
    click(&mut rt, "reader-reply-all");
    click(&mut rt, &format!("reader-message-{}-reply", first.0));
    assert_eq!(
        rt.state.answers,
        [(last, Answer::Reply), (last, Answer::ReplyAll), (first, Answer::Reply)],
        "an earlier one by its own button"
    );
    rt.update(|host, _| open_menu(host, first, PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    click(&mut rt, "reader-menu-forward");
    assert_eq!(rt.state.answers.last(), Some(&(last, Answer::Forward)), "the row's menu, as the keys do");
}

#[test]
fn a_conversation_the_person_wrote_last_in_is_answered_to_whom_they_wrote() {
    let (mut rt, [_, sent, last]) = earlier_open(true);
    rt.update(|host, _| {
        let trash = MailIntent::one(Action::Trash, last);
        host.store.apply(&trash, fixture::DAY0).unwrap();
    });
    settle(&mut rt);
    let label = shown(&rt, "reader-reply-to").label;
    let to = rt.state.store.message(sent).unwrap().to[0].display_name().to_owned();
    assert_eq!(label, Some(format!("Reply to {to}…")), "not to the person, whom the message is from");
    assert!(type_key(&mut rt, 'r'));
    assert_eq!(rt.state.answers, [(sent, Answer::Reply)]);
}

#[test]
fn listed_message_by_message_the_one_chosen_is_answered_and_the_bar_says_which_it_is() {
    let (mut rt, [first, _, _]) = earlier_open(false);
    let message = rt.state.store.message(first).unwrap();
    let (sender, date) = (message.from.display_name(), format::short_date(message.received, format::now()));
    assert_eq!(shown(&rt, "reader-reply-to").label, Some(format!("Reply to {sender} ({date})…")));
    assert!(type_key(&mut rt, 'r'));
    assert_eq!(rt.state.answers, [(first, Answer::Reply)]);
}
