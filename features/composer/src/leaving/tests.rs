use std::path::PathBuf;

use jiff::SignedDuration;
use ore_core::{Answer, Doubt, DraftId, MailboxRole, Missing, NewMessage, Timestamp};
use rune::{Key, Runtime};

use super::*;
use crate::dock::Seat;
use crate::files::{self, Place};
use crate::tests::{
    Host, asked, can_send, click, command, compose, file, focused, message, only, quoting, read_original, says, settle,
    type_text, window, writing_new,
};
use crate::{Original, Request, Unattached, attach, go_on, open};

/// A window with a message to Ploy about lunch, the keyboard in what it says.
fn about_lunch() -> Runtime<Host> {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    command(&mut rt, Key::Command('4'), false, true);
    type_text(&mut rt, "Lunch");
    rt.update(|host, _| host.dock.writing_mut(only_id(host)).unwrap().focus(Field::Body));
    settle(&mut rt);
    rt
}

/// The one composer open.
fn only_id(host: &Host) -> ComposerId {
    let [composer] = host.dock.composers() else { panic!("one composer") };
    composer.id
}

/// The person attached the file at `path`, which the host is yet to read.
fn attach_from(rt: &mut Runtime<Host>, path: &str) {
    rt.update(|host, _| files::expect(host, only_id(host), vec![PathBuf::from(path)], Place::Files));
    settle(rt);
}

/// What the host read of the last file attached came.
fn came(rt: &mut Runtime<Host>, read: Result<ore_core::OutgoingAttachment, Unattached>) {
    rt.update(|host, _| {
        let batch = host.file_reads.last().unwrap().0;
        attach(host, batch, 0, read, 1.0);
    });
    settle(rt);
}

fn hours_from_now(hours: i64) -> Timestamp {
    format::now() + SignedDuration::from_hours(hours)
}

#[test]
fn send_with_no_one_to_send_to_says_so_and_puts_the_caret_in_to() {
    let mut rt = writing_new();
    command(&mut rt, Key::Command('4'), false, true);
    command(&mut rt, Key::Enter, false, false);
    assert!(says(&rt, "Add at least one recipient."));
    click(&mut rt, "composer-1-alert-ok");
    assert_eq!(focused(only(&rt)), Some(Field::To));
}

#[test]
fn whom_a_message_goes_to_counts_before_it_is_a_chip() {
    // As an input method composes it, or typed and not finished: Send is there, and takes it.
    for composes in [true, false] {
        let mut rt = writing_new();
        command(&mut rt, Key::Command('4'), false, true);
        type_text(&mut rt, "Lunch");
        command(&mut rt, Key::Command('1'), false, true);
        if composes {
            compose(&mut rt, "ploy@ore.example")
        } else {
            type_text(&mut rt, "ploy@ore.example")
        }
        assert!(can_send(&rt));
        // Return alone would finish the word.
        command(&mut rt, Key::Command('d'), true, false);
        let [sent] = &rt.state.sent[..] else { panic!("sent, composing: {composes}") };
        assert_eq!(sent.to, "ploy@ore.example");
    }
}

#[test]
fn sent_while_a_file_is_on_its_way_a_message_goes_once_it_has_come() {
    let mut rt = about_lunch();
    attach_from(&mut rt, "/tmp/menu.txt");
    command(&mut rt, Key::Enter, false, false);
    assert!(rt.state.sent.is_empty() && says(&rt, "Your message goes once they’re attached."));

    came(&mut rt, Ok(file("menu.txt", "text/plain")));
    let [sent] = &rt.state.sent[..] else { panic!("it went by itself") };
    assert_eq!(sent.files.len(), 1);
    assert!(rt.state.dock.is_empty());
}

#[test]
fn a_message_waiting_for_its_files_can_be_called_off_and_stays_where_one_couldnt_be_attached() {
    let mut rt = about_lunch();
    attach_from(&mut rt, "/tmp/menu.txt");
    click(&mut rt, "composer-1-send");
    click(&mut rt, "composer-1-once-ready-cancel");
    came(&mut rt, Ok(file("menu.txt", "text/plain")));
    assert!(rt.state.sent.is_empty() && !asked(&rt), "the person goes on writing");

    attach_from(&mut rt, "/tmp/plan.txt");
    click(&mut rt, "composer-1-send");
    came(&mut rt, Err(Unattached::Unreadable("plan.txt".to_owned())));
    assert!(rt.state.sent.is_empty(), "it would go without a file the person means it to have");
    assert!(says(&rt, "Couldn’t read “plan.txt”, so it isn’t attached."));
}

#[test]
fn a_message_scheduled_while_its_files_are_on_their_way_is_scheduled_once_they_have_come() {
    let mut rt = about_lunch();
    attach_from(&mut rt, "/tmp/menu.txt");
    let at = hours_from_now(1);
    rt.update(|host, _| schedule(host, only_id(host), at));
    settle(&mut rt);
    assert!(rt.state.scheduled.is_empty() && says(&rt, "Your message is scheduled once they’re attached."));
    came(&mut rt, Ok(file("menu.txt", "text/plain")));
    assert!(matches!(&rt.state.scheduled[..], [(draft, then)] if draft.files.len() == 1 && *then == at));
}

#[test]
fn a_time_that_passed_while_the_person_was_asked_sends_the_message_at_once() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    let going = Going::At(hours_from_now(-1));
    rt.update(|host, _| {
        ask(host, only_id(host), Asking::SendAnyway { doubt: Doubt::Empty, accepted: Vec::new(), going })
    });
    settle(&mut rt);
    assert!(says(&rt, "Send Anyway"), "it goes now, so it says so");
    click(&mut rt, "composer-1-send-anyway-confirm");
    assert!(rt.state.scheduled.is_empty() && rt.state.sent.len() == 1);
}

#[test]
fn a_message_taken_back_opens_where_it_was_written_with_the_caret_where_it_was() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| {
        host.reading = host.store.conversation(lunch).to_vec();
        assert!(open(host, Request::Answer(lunch, Answer::ReplyAll)));
        read_original(host, only_id(host), "Lunch?".to_owned());
    });
    settle(&mut rt);
    type_text(&mut rt, "Friday works");
    rt.update(|host, _| host.dock.writing_mut(only_id(host)).unwrap().edit_mut(Field::Body).set_caret(6));
    command(&mut rt, Key::Enter, false, false);
    let sent = rt.state.sent.pop().expect("sent");
    assert!(rt.state.dock.is_empty());

    rt.update(|host, _| go_on(host, sent.clone(), None));
    settle(&mut rt);
    let composer = &rt.state.dock.composers()[0];
    assert_eq!((composer.seat, composer.answers()), (Seat::Inline, Some(lunch)), "under what it answers, as it did");
    assert!(rt.find("composer-1-inline").is_some());
    let body = only(&rt).edit(Field::Body);
    assert_eq!((body.focused, body.range()), (true, (6, 6)));
    assert!(rt.state.store.draft_message(&sent.id).is_some(), "back in Drafts at once");
    command(&mut rt, Key::Command('z'), false, false);
    assert!(!only(&rt).draft.text.starts_with("Friday works"), "with what ⌘Z takes back");
}

#[test]
fn a_message_taken_back_away_from_its_conversation_opens_in_the_corner() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| {
        host.reading = host.store.conversation(lunch).to_vec();
        assert!(open(host, Request::Answer(lunch, Answer::Reply)));
        read_original(host, only_id(host), "Lunch?".to_owned());
    });
    settle(&mut rt);
    type_text(&mut rt, "Friday works");
    command(&mut rt, Key::Enter, false, false);
    let sent = rt.state.sent.pop().expect("sent");
    rt.update(|host, _| {
        host.reading.clear();
        go_on(host, sent, None);
    });
    settle(&mut rt);
    assert!(rt.find("composer-1-panel").is_some(), "where the person sees it");
}

#[test]
fn a_composer_whose_message_left_the_outbox_is_let_go() {
    let mut rt = about_lunch();
    command(&mut rt, Key::Enter, false, false);
    let sent = rt.state.sent.pop().expect("sent");
    let id = sent.id.clone();
    let stamp = ore_core::fixture::stamp(ore_core::fixture::DAY0);
    let queued = rt.state.store.schedule(sent, stamp, hours_from_now(1)).expect("in the outbox");
    crate::poll(&mut rt.state, 60.0);
    assert_eq!(rt.state.dock.sent().collect::<Vec<_>>(), [&id], "it may come back");
    rt.state.store.withdraw(queued).expect("thrown away from the Outbox");
    crate::poll(&mut rt.state, 60.0);
    assert_eq!(rt.state.dock.sent().count(), 0);
}

/// The one message kept in Drafts opens again, its composer having closed.
fn reopen(rt: &mut Runtime<Host>) {
    let kept = rt.state.store.draft_message(&DraftId::new("D-1")).expect("in Drafts");
    rt.update(|host, _| assert!(open(host, Request::Edit(kept))));
    settle(rt);
}

#[test]
fn a_forward_that_left_something_behind_is_asked_about_however_long_after() {
    let mut rt = window();
    let lunch = message(&rt.state.store, "lunch@example.org");
    rt.update(|host, _| {
        assert!(open(host, Request::Answer(lunch, Answer::Forward)));
        let missing = Missing::Named(vec!["contract.pdf".to_owned()]);
        crate::read(host, only_id(host), Original { missing, ..quoting("Lunch?") });
    });
    settle(&mut rt);
    click(&mut rt, "composer-1-alert-ok");
    type_text(&mut rt, "ploy@ore.example");
    click(&mut rt, "composer-1-close");

    reopen(&mut rt);
    command(&mut rt, Key::Enter, false, false);
    assert!(rt.state.sent.is_empty() && says(&rt, "Send an incomplete forward?"));
    assert!(says(&rt, "“contract.pdf” isn’t attached."));
    click(&mut rt, "composer-2-send-anyway-confirm");
    let sent = rt.state.sent.pop().expect("sent");

    rt.update(|host, _| go_on(host, sent, None));
    settle(&mut rt);
    command(&mut rt, Key::Enter, false, false);
    assert!(rt.state.sent.is_empty() && says(&rt, "Send an incomplete forward?"), "taken back, it is asked anew");
}

#[test]
fn a_message_closed_without_its_files_says_so_as_it_is_sent_until_they_are_attached() {
    let mut rt = about_lunch();
    attach_from(&mut rt, "/tmp/menu.txt");
    click(&mut rt, "composer-1-close");
    click(&mut rt, "composer-1-close-without-files-confirm");

    reopen(&mut rt);
    command(&mut rt, Key::Enter, false, false);
    assert!(says(&rt, "Send without all its files?") && says(&rt, "“menu.txt” isn’t attached."));
    click(&mut rt, "composer-2-send-anyway-cancel");
    attach_from(&mut rt, "/tmp/menu.txt");
    came(&mut rt, Ok(file("menu.txt", "text/plain")));
    command(&mut rt, Key::Enter, false, false);
    assert!(matches!(&rt.state.sent[..], [sent] if sent.files.len() == 1), "it lacks nothing any more");
}

/// A window with a message the person took out of the Outbox to change, which may have gone as `sent@x`.
fn maybe_sent() -> Runtime<Host> {
    let mut rt = about_lunch();
    command(&mut rt, Key::Enter, false, false);
    let mut draft = rt.state.sent.pop().expect("sent");
    draft.maybe_sent_as.push("sent@x".to_owned());
    rt.update(|host, _| go_on(host, draft, None));
    settle(&mut rt);
    rt
}

#[test]
fn a_message_that_may_have_gone_is_asked_about_each_time_it_is_sent() {
    let mut rt = maybe_sent();
    command(&mut rt, Key::Enter, false, false);
    assert!(rt.state.sent.is_empty() && says(&rt, "Send this message again?"));
    let may = "It may have been sent already, as it was before you edited it: its server never answered, and no copy \
               has turned up in Sent. Whoever it’s to could get both.";
    assert!(says(&rt, may));
    click(&mut rt, "composer-1-send-anyway-cancel");
    click(&mut rt, "composer-1-close");

    reopen(&mut rt);
    command(&mut rt, Key::Enter, false, false);
    assert!(says(&rt, may), "closed and opened again too");
    click(&mut rt, "composer-2-send-anyway-confirm");
    assert_eq!(rt.state.sent.len(), 1, "and once for each time they send it");
}

#[test]
fn a_message_that_went_after_all_is_said_to_have() {
    let mut rt = maybe_sent();
    command(&mut rt, Key::Enter, false, false);
    let account = only(&rt).draft.account;
    rt.update(|host, _| {
        let sent = host.store.mailbox_with_role(account, MailboxRole::Sent).unwrap().id;
        let of = host.store.message(message(&host.store, "lunch@example.org")).unwrap().clone();
        let copy = NewMessage { message_id: Some("sent@x".into()), mailboxes: vec![sent], ..NewMessage::from(of) };
        host.store.ingest(copy).unwrap();
    });
    settle(&mut rt);
    let went = "It was sent already, as it was before you edited it: that copy is in Sent. Whoever it’s to would get \
                both.";
    assert!(says(&rt, went), "even once it is being asked");
}

#[test]
fn all_there_is_to_doubt_of_a_message_is_asked_in_turn() {
    let mut rt = writing_new();
    type_text(&mut rt, "ploy@ore.example");
    rt.update(|host, _| {
        let draft = &mut host.dock.writing_mut(only_id(host)).unwrap().draft;
        draft.maybe_sent_as.push("sent@x".to_owned());
        draft.left_out.files = Missing::Named(vec!["menu.txt".to_owned()]);
    });
    command(&mut rt, Key::Enter, false, false);
    for title in ["Send this message again?", "Send without all its files?", "Send without a subject or text?"] {
        assert!(rt.state.sent.is_empty() && says(&rt, title), "{title}");
        click(&mut rt, "composer-1-send-anyway-confirm");
    }
    assert_eq!(rt.state.sent.len(), 1);
}
