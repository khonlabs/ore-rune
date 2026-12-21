use std::sync::Arc;

use ore_core::{Answer, DraftId, Enclosed, MessageId, OutgoingAttachment};
use rune::{Key, Runtime};

use crate::dock::{ComposerId, Opened};
use crate::start::Original;
use crate::tests::{Host, can_send, click, command, focused, message, only, read_original, settle, type_text, window};
use crate::writing::Field;
use crate::{Request, follow_reader, open, read};

/// A window whose reader shows the lunch conversation, `answer` to its message written under it
/// and started from `original`.
fn answering(answer: Answer, original: Original) -> (Runtime<Host>, MessageId, ComposerId) {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, answer))));
    settle(&mut rt);
    let composer = rt.state.reads[0].0;
    rt.update(|host, _| read(host, composer, original));
    settle(&mut rt);
    (rt, lunch, composer)
}

/// What the host reads of a message that says `text`, and carries `files`.
fn read_as(text: &str, files: Vec<OutgoingAttachment>) -> Original {
    Original { text: Some(text.to_owned()), files, ..Original::default() }
}

fn file(name: &str) -> OutgoingAttachment {
    OutgoingAttachment { name: name.to_owned(), mime_type: "text/plain".to_owned(), data: Arc::from(name.as_bytes()) }
}

fn switch_to(rt: &mut Runtime<Host>, way: &str) {
    click(rt, "composer-1-kind");
    click(rt, &format!("composer-1-answer-{way}"));
}

fn opened_for(rt: &Runtime<Host>) -> Opened {
    rt.state.dock.composers()[0].opened_for
}

#[test]
fn a_reply_switched_to_reply_all_keeps_what_was_written() {
    let (mut rt, lunch, _) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    type_text(&mut rt, "Friday works.");
    switch_to(&mut rt, "reply-all");
    assert_eq!(opened_for(&rt), Opened::Answer(lunch, Answer::ReplyAll));
    let kind = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer-1-kind")).expect("kind");
    assert_eq!(kind.label.as_deref(), Some("Type of Response: Reply All"));
    let writing = only(&rt);
    assert!(writing.draft.text.starts_with("Friday works."), "what the person wrote stays");
    assert_eq!(writing.draft.to, "Anan Thongdee <anan@example.org>");
    assert_eq!(writing.draft.subject, "Re: Lunch on Friday?");
    assert!(rt.find("composer-1-ways").is_none(), "the menu closes as it switches");
}

#[test]
fn a_reply_made_a_forward_goes_to_whom_the_person_picks_and_carries_the_files_of_its_message() {
    let (mut rt, lunch, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    type_text(&mut rt, "Friday works.");
    switch_to(&mut rt, "forward");
    let writing = only(&rt);
    assert_eq!((writing.draft.to.as_str(), writing.draft.subject.as_str()), ("", "Fwd: Lunch on Friday?"));
    assert_eq!(writing.draft.in_reply_to, None);
    assert_eq!(writing.draft.enclosure.as_ref().map(|enclosure| enclosure.kind), Some(Enclosed::Forward));
    assert!(writing.draft.text.starts_with("Friday works."));
    assert_eq!(focused(writing), Some(Field::To), "the keyboard goes to whom it goes to");
    assert_eq!(rt.state.reads.last(), Some(&(composer, lunch, true)), "it asks for the message's files");
    assert!(!rt.state.dock.is_settled(), "and waits for them");

    let menu = file("menu.txt");
    rt.update(|host, _| read(host, composer, read_as("Lunch? Khao soi!", vec![menu.clone()])));
    settle(&mut rt);
    let writing = only(&rt);
    assert_eq!(writing.draft.files, vec![menu]);
    let said = writing.draft.enclosure.as_ref().map(|enclosure| enclosure.said.as_str());
    assert_eq!(said, Some("Lunch? Khao soi!"), "all it says, once read in full");
    assert!(rt.state.dock.is_settled());
    assert!(rt.state.saves > 0, "what it carries is kept at once");
}

#[test]
fn a_forward_goes_only_once_the_files_of_its_message_have_come() {
    let (mut rt, _, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    switch_to(&mut rt, "forward");
    type_text(&mut rt, "nok@ore.example");
    command(&mut rt, Key::Enter, false, false);
    click(&mut rt, "composer-1-send");
    assert!(rt.state.sent.is_empty() && !rt.state.dock.is_empty(), "it would go without them");
    assert!(!can_send(&rt), "nor does the menu bar offer to send it");

    let menu = file("menu.txt");
    rt.update(|host, _| read(host, composer, read_as("Lunch? Khao soi!", vec![menu.clone()])));
    settle(&mut rt);
    assert!(can_send(&rt));
    command(&mut rt, Key::Enter, false, false);
    let [sent] = &rt.state.sent[..] else { panic!("one message sent: {:?}", rt.state.sent) };
    assert_eq!(sent.files, [menu]);
}

#[test]
fn closing_before_the_files_have_come_asks_and_closes_with_them_if_they_come_meanwhile() {
    let forwarding = || {
        let (mut rt, _, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
        switch_to(&mut rt, "forward");
        rt.update(|host, _| host.dock.pop_out(composer));
        settle(&mut rt);
        click(&mut rt, "composer-1-close");
        assert!(rt.find("composer-1-close-without-files-dialog").is_some(), "its draft would be without them");
        (rt, composer)
    };
    let kept = |rt: &Runtime<Host>| {
        let store = &rt.state.store;
        let filed = store.draft_message(&DraftId::new("D-1")).expect("kept in Drafts");
        store.draft(filed).expect("a draft of Ore's").files.clone()
    };
    let (mut rt, _) = forwarding();
    click(&mut rt, "composer-1-close-without-files-confirm");
    assert!(rt.state.dock.is_empty() && kept(&rt).is_empty());

    let (mut rt, composer) = forwarding();
    let menu = file("menu.txt");
    rt.update(|host, _| read(host, composer, read_as("Lunch?", vec![menu.clone()])));
    settle(&mut rt);
    assert!(rt.state.dock.is_empty(), "nothing is left to ask about");
    assert_eq!(kept(&rt), [menu]);
}

#[test]
fn a_forward_made_a_reply_leaves_the_files_it_carried_and_keeps_the_persons_own() {
    let (mut rt, _, composer) = answering(Answer::Forward, read_as("Lunch?", vec![file("menu.txt")]));
    let own = file("notes.txt");
    rt.update(|host, tx| host.dock.writing_mut(composer).expect("writing").attach(vec![own.clone()], tx.clock()));
    settle(&mut rt);
    assert_eq!(only(&rt).draft.files.len(), 2);

    switch_to(&mut rt, "reply");
    let writing = only(&rt);
    assert_eq!(writing.draft.files, vec![own], "only the file the person attached stays");
    assert_eq!(writing.draft.subject, "Re: Lunch on Friday?");
    assert_eq!(writing.draft.enclosure.as_ref().map(|enclosure| enclosure.kind), Some(Enclosed::Quote));
}

#[test]
fn a_forward_left_with_nothing_but_what_it_carries_goes() {
    let (mut rt, lunch, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    switch_to(&mut rt, "forward");
    rt.update(|host, _| read(host, composer, read_as("Lunch?", vec![file("menu.txt")])));
    settle(&mut rt);
    rt.update(|host, _| host.reading.clear());
    rt.update(|host, _| assert!(follow_reader(host)));
    assert!(rt.state.dock.is_empty(), "the files are the message's, not the person's");
    assert_eq!(rt.state.dock.opened_for(Opened::Answer(lunch, Answer::Forward)), None);
}

#[test]
fn a_way_another_composer_answers_the_message_already_is_offered_but_not_taken() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    // Reply All in the corner, as the reader doesn't show the conversation yet.
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::ReplyAll))));
    settle(&mut rt);
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    rt.update(|host, _| assert!(open(host, Request::Answer(lunch, Answer::Reply))));
    settle(&mut rt);
    let reply = rt.state.reads.last().expect("read").0;
    rt.update(|host, _| read_original(host, reply, "Lunch?".to_owned()));
    settle(&mut rt);
    click(&mut rt, &reply.key("kind"));
    click(&mut rt, &reply.key("answer-reply-all"));
    assert_eq!(
        rt.state.dock.composer(reply).map(|composer| composer.opened_for),
        Some(Opened::Answer(lunch, Answer::Reply))
    );
}

#[test]
fn edit_subject_pops_the_answer_out_with_the_keyboard_in_its_subject() {
    let (mut rt, _, _) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    click(&mut rt, "composer-1-kind");
    click(&mut rt, "composer-1-edit-subject");
    assert!(rt.find("composer-1-inline").is_none() && rt.find("composer-1-subject").is_some());
    assert_eq!(focused(only(&rt)), Some(Field::Subject));
}
