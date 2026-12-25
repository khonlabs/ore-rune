use std::sync::Arc;

use ore_core::{
    AccountEdit, Answer, Doubt, DraftId, Enclosed, LeftOut, MessageId, Missing, OutgoingAttachment, SenderAlias,
    fixture,
};
use rune::{Key, Runtime};

use super::switch;
use crate::dock::{ComposerId, Opened};
use crate::start::Original;
use crate::tests::{
    Host, can_send, click, command, focused, message, only, quoting, read_original, settle, type_text, window,
};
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
    Original { files, ..quoting(text) }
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
fn the_person_writes_on_in_the_message_after_switching_how_it_answers() {
    let (mut rt, ..) = answering(Answer::ReplyAll, read_as("Lunch?", Vec::new()));
    type_text(&mut rt, "Friday");
    switch_to(&mut rt, "reply");
    type_text(&mut rt, " works");
    // A forward goes to no one yet: To comes first, and the message again once it answers.
    switch_to(&mut rt, "forward");
    assert_eq!(focused(only(&rt)), Some(Field::To));
    switch_to(&mut rt, "reply-all");
    type_text(&mut rt, ".");
    assert!(only(&rt).draft.text.starts_with("Friday works."), "{:?}", only(&rt).draft.text);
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
    assert_eq!(
        rt.state.reads.last(),
        Some(&(composer, lunch, crate::Reads::Forwarded)),
        "it asks for the message's files"
    );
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
    assert!(rt.state.sent.is_empty() && !rt.state.dock.is_empty(), "it would go without them");
    assert!(!can_send(&rt));

    let menu = file("menu.txt");
    rt.update(|host, _| read(host, composer, read_as("Lunch? Khao soi!", vec![menu.clone()])));
    settle(&mut rt);
    let [sent] = &rt.state.sent[..] else { panic!("one message sent: {:?}", rt.state.sent) };
    assert_eq!(sent.files, [menu]);
}

#[test]
fn closing_before_the_files_have_come_asks_and_closes_with_them_if_they_come_meanwhile() {
    let forwarding = || {
        let (mut rt, _, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
        switch_to(&mut rt, "forward");
        type_text(&mut rt, "nok@ore.example");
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
fn a_forward_closed_before_the_files_of_its_message_came_says_which_it_lacks() {
    let mut rt = window();
    let with_files = {
        let store = &rt.state.store;
        let inbox = store.messages_in(ore_core::Scope::Mailbox(fixture::WORK_INBOX));
        inbox.into_iter().find(|&id| store.message(id).unwrap().has_files()).expect("one with files")
    };
    rt.update(|host, _| {
        assert!(open(host, Request::Answer(with_files, Answer::Reply)));
        read_original(host, host.reads[0].0, "The plan.".to_owned());
    });
    settle(&mut rt);
    rt.update(|host, tx| switch(host, host.dock.composers()[0].id, Answer::Forward, tx.clock()));
    settle(&mut rt);
    type_text(&mut rt, "nok@ore.example");
    click(&mut rt, "composer-1-close");
    click(&mut rt, "composer-1-close-without-files-confirm");

    let store = &rt.state.store;
    let kept = store.draft(store.draft_message(&DraftId::new("D-1")).unwrap()).unwrap();
    let files = store.message(with_files).unwrap().attachments.listed().iter().filter(|file| !file.inline);
    let names = files.map(|file| file.name.clone()).collect();
    assert_eq!(kept.left_out, LeftOut { text: false, files: Missing::Named(names) });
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

/// Types `address` in `field` of the answer under its conversation.
fn type_in(rt: &mut Runtime<Host>, field: Field, address: &str) {
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        host.dock.writing_mut(id).unwrap().focus(field);
    });
    settle(rt);
    type_text(rt, address);
}

#[test]
fn whom_the_person_added_stays_as_the_answer_goes_to_everyone_or_back() {
    let (mut rt, _, _) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    type_in(&mut rt, Field::Cc, "Ploy ploy@ore.example, anan@example.org,");
    switch_to(&mut rt, "reply-all");
    let draft = &only(&rt).draft;
    assert_eq!(draft.to, "Anan Thongdee <anan@example.org>");
    assert_eq!(draft.cc, "Ploy <ploy@ore.example>", "each once: Anan gets it already");
    switch_to(&mut rt, "reply");
    assert_eq!(only(&rt).draft.cc, "Ploy <ploy@ore.example>");
}

#[test]
fn whom_a_message_was_to_be_forwarded_to_gets_no_reply_to_it() {
    let (mut rt, _, _) = answering(Answer::Forward, read_as("Lunch?", Vec::new()));
    type_text(&mut rt, "nok@ore.example,");
    type_in(&mut rt, Field::Bcc, "boss@ore.example,");
    switch_to(&mut rt, "reply");
    let draft = &only(&rt).draft;
    assert_eq!((draft.to.as_str(), draft.cc.as_str()), ("Anan Thongdee <anan@example.org>", ""));
    assert_eq!(draft.bcc, "", "unseen by those it goes to, least of all");
    assert_eq!(only(&rt).edit(Field::Bcc).text, "");
}

#[test]
fn whom_the_person_added_to_a_reply_stays_on_it_through_a_forward() {
    let (mut rt, _, _) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    type_in(&mut rt, Field::Cc, "ploy@ore.example, kai@ore.example,");
    type_in(&mut rt, Field::Bcc, "boss@ore.example,");
    switch_to(&mut rt, "forward");
    let draft = &only(&rt).draft;
    assert_eq!((draft.cc.as_str(), draft.bcc.as_str()), ("ploy@ore.example, kai@ore.example", "boss@ore.example"));
    // Kai is taken off, and Nok is whom it was to be forwarded to.
    type_in(&mut rt, Field::To, "nok@ore.example,");
    rt.update(|host, _| {
        let id = host.dock.composers()[0].id;
        host.dock.writing_mut(id).unwrap().focus(Field::Cc);
    });
    settle(&mut rt);
    rt.key(rune::KeyEvent { key: Key::Backspace, mods: Default::default() });
    rt.key(rune::KeyEvent { key: Key::Backspace, mods: Default::default() });
    settle(&mut rt);
    assert_eq!(only(&rt).draft.cc, "ploy@ore.example");
    switch_to(&mut rt, "reply");
    let draft = &only(&rt).draft;
    assert_eq!(draft.to, "Anan Thongdee <anan@example.org>");
    assert_eq!((draft.cc.as_str(), draft.bcc.as_str()), ("ploy@ore.example", "boss@ore.example"));
}

#[test]
fn a_reply_the_quote_was_taken_off_stays_without_one_through_a_forward() {
    let (mut rt, _, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    rt.update(|host, tx| host.dock.writing_mut(composer).expect("writing").unenclose(tx.clock()));
    settle(&mut rt);
    switch_to(&mut rt, "forward");
    assert!(only(&rt).draft.enclosure.is_some(), "a forward carries its message");
    switch_to(&mut rt, "reply");
    assert!(only(&rt).draft.enclosure.is_none());
}

/// The reader goes on to another conversation.
fn leave(rt: &mut Runtime<Host>) {
    rt.update(|host, _| {
        host.reading.clear();
        follow_reader(host);
    });
    settle(rt);
}

#[test]
fn a_forward_addressed_waits_for_its_conversation_to_show_again() {
    let (mut rt, lunch, _) = answering(Answer::Forward, read_as("Lunch?", Vec::new()));
    type_text(&mut rt, "nok@ore.example");
    leave(&mut rt);
    rt.update(|host, _| host.reading = host.store.conversation(lunch).to_vec());
    settle(&mut rt);
    assert_eq!(only(&rt).draft.to, "nok@ore.example", "whom the person typed is theirs");
}

#[test]
fn an_answer_whose_files_are_on_their_way_waits_for_its_conversation_too() {
    let (mut rt, _, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    rt.update(|host, _| {
        let writing = host.dock.writing_mut(composer).expect("writing");
        writing.expect(vec!["menu.txt".to_owned()], crate::files::Place::Files);
    });
    leave(&mut rt);
    assert_eq!(rt.state.dock.composers().len(), 1);
}

#[test]
fn an_answer_emptied_again_is_not_kept_as_it_closes() {
    let (mut rt, _, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    type_text(&mut rt, "Hm");
    rt.update(|host, _| crate::leave_all(host));
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_some());
    for _ in 0..2 {
        rt.key(rune::KeyEvent { key: Key::Backspace, mods: rune::Mods::default() });
        settle(&mut rt);
    }
    rt.update(|host, _| crate::leaving::close(host, composer));
    assert!(rt.state.dock.is_empty());
    assert!(rt.state.store.draft_message(&DraftId::new("D-1")).is_none(), "it says nothing of the person's");
}

#[test]
fn switching_leaves_it_going_from_the_address_its_message_came_to_unless_the_person_chose_another() {
    let (mut rt, _, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    // Mail to them comes to hello@, and new mail goes from sales@.
    let aliases = ["sales@example.com", "hello@example.com"].map(SenderAlias::new);
    rt.update(|host, _| {
        let own = SenderAlias::new("nok@example.com");
        let listed = [&aliases[..], &[own]].concat();
        host.store.edit_account(fixture::PERSONAL, AccountEdit::Aliases(listed)).unwrap();
    });
    let from = |rt: &Runtime<Host>| only(rt).draft.from.clone();
    let came_to = from(&rt);
    assert_eq!(came_to, "nok@example.com");
    for way in ["forward", "reply"] {
        switch_to(&mut rt, way);
        assert_eq!(from(&rt), came_to, "every answer goes from the address the message came to: {way}");
    }

    rt.update(|host, tx| {
        let account = host.store.account(fixture::PERSONAL).unwrap().clone();
        host.dock.writing_mut(composer).unwrap().send_from(&account, "sales@example.com", tx.clock());
    });
    switch_to(&mut rt, "forward");
    switch_to(&mut rt, "reply-all");
    assert_eq!(from(&rt), "sales@example.com", "the one the person chose");
}

#[test]
fn switching_keeps_a_subject_the_person_wrote() {
    let (mut rt, _, composer) = answering(Answer::Reply, read_as("Lunch?", Vec::new()));
    rt.update(|host, tx| {
        let writing = host.dock.writing_mut(composer).unwrap();
        writing.edit_mut(Field::Subject).replace_text("Khao soi on Friday".to_owned());
        writing.typed(Field::Subject, tx.clock());
    });
    for way in ["forward", "reply-all", "reply"] {
        switch_to(&mut rt, way);
        assert_eq!(only(&rt).draft.subject, "Khao soi on Friday", "{way}");
        assert_eq!(only(&rt).edit(Field::Subject).text, "Khao soi on Friday", "{way}");
    }
}

/// What the draft written is asked about before it goes.
fn lacks_text(rt: &Runtime<Host>) -> bool {
    let draft = &only(rt).draft;
    let account = rt.state.store.account(draft.account).unwrap();
    draft.doubts(account).any(|doubt| matches!(doubt, Doubt::Incomplete(LeftOut { text: true, .. })))
}

#[test]
fn a_reply_that_quotes_a_preview_made_a_forward_lacks_the_rest_until_that_is_read() {
    let forwarded = |then: Original| {
        let (mut rt, _, composer) = answering(Answer::Reply, Original::default());
        click(&mut rt, "composer-1-alert-ok");
        assert!(!lacks_text(&rt), "whoever a reply goes to has the message");
        switch_to(&mut rt, "forward");
        assert!(lacks_text(&rt), "whoever a forward goes to has not");
        rt.update(|host, _| read(host, composer, then));
        settle(&mut rt);
        rt
    };
    assert!(!lacks_text(&forwarded(read_as("Lunch? Khao soi!", Vec::new()))));
    let mut rt = forwarded(Original::default());
    assert!(lacks_text(&rt));
    click(&mut rt, "composer-1-alert-ok");
    switch_to(&mut rt, "reply");
    assert!(!lacks_text(&rt), "a reply again");
    switch_to(&mut rt, "forward");
    assert!(lacks_text(&rt), "it still has but the preview");
}
