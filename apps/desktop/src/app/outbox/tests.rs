use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ore_core::outbox::Failure;
use ore_core::{Account, Draft, MailboxId, MessageId, Phase, Prefill, Scope, fixture};
use ore_mime::builder::Built;
use rune::{Key, Mods, Runtime};

use super::Transport;
use crate::app::App;
use crate::testing::{click, command, press, reading, settle, shift_command, shows, told, window};

/// A server that takes every message, or gives the answers it was told to give, one per message.
#[derive(Default)]
struct Server {
    answers: Mutex<VecDeque<Failure>>,
    /// What it took, as it took it.
    taken: Mutex<Vec<String>>,
}

impl Server {
    /// Turns the next message away with `failure`.
    fn refuse_next(&self, failure: Failure) {
        self.answers.lock().unwrap_or_else(PoisonError::into_inner).push_back(failure);
    }

    fn taken(&self) -> Vec<String> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Transport for Server {
    fn send(&self, _: &Account, message: &Built) -> Result<(), Failure> {
        if let Some(failure) = self.answers.lock().unwrap_or_else(PoisonError::into_inner).pop_front() {
            return Err(failure);
        }
        self.taken.lock().unwrap_or_else(PoisonError::into_inner).push(String::from_utf8_lossy(&message.bytes).into());
        Ok(())
    }
}

/// The work inbox's newest message open, in a window sending to `server` after holding each message
/// sent for `hold`.
fn sending(server: &Arc<Server>, hold: Duration) -> (Runtime<App>, Receiver<()>, MessageId) {
    let (mut app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    app = app.sending_through(server.clone());
    app.choices.undo_send = hold;
    let (rt, woken) = window(app);
    (rt, woken, open)
}

/// Replies to the open message and sends the reply with ⇧⌘D.
fn reply_and_send(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    click(rt, woken, "reader-reply");
    press(rt, Key::Text("d".to_owned()), shift_command());
    settle(rt, woken);
}

fn in_mailbox(app: &App, mailbox: MailboxId) -> Vec<MessageId> {
    app.store.messages_in(Scope::Mailbox(mailbox)).into_owned()
}

/// The one message in the outbox, and where it stands.
fn only_queued(app: &App) -> (ore_core::OutboxId, Phase) {
    let queued: Vec<_> = app.store.outbox().map(|queued| (queued.id, queued.phase.clone())).collect();
    let [only] = &queued[..] else { panic!("one message in the outbox: {queued:?}") };
    only.clone()
}

const SUBJECT: &str = "Re: ร่างดีไซน์หน้า Reader รอบสอง";

/// Whether one composer is open, expanded, and the window shows `subject`.
fn writing(rt: &Runtime<App>, subject: &str) -> bool {
    let is_page = |key: &str| key.starts_with("composer-") && key.ends_with("-page");
    let pages =
        rt.elements().into_iter().filter(|element| !element.exiting && element.key.as_deref().is_some_and(is_page));
    pages.count() == 1 && shows(rt, subject)
}

#[test]
fn a_message_sent_is_held_with_undo_and_leaves_drafts() {
    let server = Arc::new(Server::default());
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    let drafts_before = in_mailbox(&rt.state, fixture::WORK_DRAFTS);
    reply_and_send(&mut rt, &woken);

    assert!(rt.find("composer-1-panel").is_none(), "its composer closed");
    assert!(matches!(only_queued(&rt.state).1, Phase::Held { .. }));
    assert_eq!(in_mailbox(&rt.state, fixture::WORK_DRAFTS), drafts_before, "kept in Drafts no longer");
    assert_eq!(told(&rt).iter().map(|(_, said)| said.as_str()).collect::<Vec<_>>(), ["Sending…"]);
    assert!(server.taken().is_empty(), "held");
}

#[test]
fn undo_takes_a_held_message_back_to_drafts_and_opens_it_again() {
    let server = Arc::new(Server::default());
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    reply_and_send(&mut rt, &woken);
    let (id, _) = told(&rt)[0].clone();
    click(&mut rt, &woken, &format!("notice-{id}-undo"));

    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(told(&rt).is_empty(), "the notice closed");
    assert!(writing(&rt, SUBJECT), "open again");
    assert!(shows(&rt, SUBJECT));
    let back = in_mailbox(&rt.state, fixture::WORK_DRAFTS);
    assert!(back.iter().any(|m| rt.state.store.message(*m).is_some_and(|m| m.subject == SUBJECT)), "in Drafts");
    assert!(server.taken().is_empty());
}

#[test]
fn command_z_takes_back_the_message_just_sent() {
    let server = Arc::new(Server::default());
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    reply_and_send(&mut rt, &woken);
    press(&mut rt, Key::Command('z'), command());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(writing(&rt, SUBJECT));
}

#[test]
fn a_message_goes_once_its_hold_ends_and_is_filed_in_sent_in_its_conversation() {
    let server = Arc::new(Server::default());
    let (mut rt, woken, open) = sending(&server, Duration::from_millis(20));
    reply_and_send(&mut rt, &woken);

    std::thread::sleep(Duration::from_millis(30));
    rt.frame(1.0);
    settle(&mut rt, &woken);
    assert!(told(&rt).is_empty(), "on its way, it can't be taken back");
    let taken = server.taken();
    assert_eq!(taken.len(), 1);
    assert!(taken[0].contains("To: Ploy Srisuk <ploy@ore.example>"), "{}", taken[0]);
    assert_eq!(rt.state.store.outbox().count(), 0);

    let copy = in_mailbox(&rt.state, fixture::WORK_SENT)[0];
    assert_eq!(rt.state.store.message(copy).map(|m| m.subject.as_str()), Some(SUBJECT));
    assert!(rt.state.store.conversation(open).contains(&copy), "beside the message it answers");
}

#[test]
fn a_message_sent_without_a_hold_goes_at_once() {
    let server = Arc::new(Server::default());
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);
    assert!(told(&rt).is_empty(), "nothing to take back");
    assert_eq!(server.taken().len(), 1);
}

#[test]
fn a_try_that_fails_for_now_waits_quietly_until_tried_again() {
    let server = Arc::new(Server::default());
    server.refuse_next(Failure::Later("No connection.".to_owned()));
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);

    let (id, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Retrying { tries: 1, .. }), "{phase:?}");
    assert!(told(&rt).is_empty(), "nothing for the person to do");
    assert!(shows(&rt, "1 Message Waiting to Send"), "the Outbox shows it waiting");

    click(&mut rt, &woken, "outbox-button");
    click(&mut rt, &woken, &format!("outbox-{}-send", id.0));
    assert_eq!(rt.state.store.outbox().count(), 0, "it went");
    assert_eq!(server.taken().len(), 1);
}

#[test]
fn a_message_refused_waits_in_the_outbox_to_be_changed() {
    let server = Arc::new(Server::default());
    server.refuse_next(Failure::Refused("Recipient unknown.".to_owned()));
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);

    let (id, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Unsent { maybe_sent: false, .. }), "{phase:?}");
    assert!(shows(&rt, &format!("Couldn’t send “{SUBJECT}”. It waits in the Outbox.")));
    assert!(shows(&rt, "1 Unsent Message"));

    click(&mut rt, &woken, "outbox-button");
    assert!(shows(&rt, "Recipient unknown."));
    click(&mut rt, &woken, &format!("outbox-{}-edit", id.0));
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(rt.find("outbox-button").is_none(), "nothing waits");
    assert!(writing(&rt, SUBJECT), "open to change");
    assert!(
        in_mailbox(&rt.state, fixture::WORK_DRAFTS).iter().any(|m| rt
            .state
            .store
            .message(*m)
            .is_some_and(|m| m.subject == SUBJECT))
    );
}

#[test]
fn a_message_that_may_have_arrived_says_so_and_can_be_thrown_away() {
    let server = Arc::new(Server::default());
    server.refuse_next(Failure::Uncertain("The connection dropped.".to_owned()));
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);

    let (id, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Unsent { maybe_sent: true, .. }), "{phase:?}");
    assert!(shows(&rt, &format!("“{SUBJECT}” may not have been sent. It waits in the Outbox.")));

    click(&mut rt, &woken, "outbox-button");
    click(&mut rt, &woken, &format!("outbox-{}-discard", id.0));
    click(&mut rt, &woken, "outbox-question-confirm");
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(server.taken().is_empty());
}

/// A new message from the work account to Ploy, saying `words`.
fn note(app: &mut App, words: &str) -> Draft {
    let account = app.store.account(fixture::WORK).expect("the work account").clone();
    let mut draft = Draft::start(app.new_draft_id(), &Prefill::default(), &account);
    draft.to = "Ploy Srisuk <ploy@ore.example>".to_owned();
    draft.subject = words.to_owned();
    draft.text.insert_str(0, words);
    draft
}

#[test]
fn messages_due_together_go_in_the_order_they_were_sent() {
    let server = Arc::new(Server::default());
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    rt.update(|app, _| {
        for words in ["The first note", "The second note", "The third note"] {
            let draft = note(app, words);
            app.send(draft);
        }
    });
    settle(&mut rt, &woken);

    let taken = server.taken();
    let [first, second, third] = &taken[..] else { panic!("all went: {taken:#?}") };
    assert!(first.contains("The first note"));
    assert!(second.contains("The second note"));
    assert!(third.contains("The third note"));
}

#[test]
fn while_the_outbox_is_open_the_windows_keys_wait_and_escape_closes_it() {
    let server = Arc::new(Server::default());
    server.refuse_next(Failure::Refused("Recipient unknown.".to_owned()));
    let (mut rt, woken, open) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);
    click(&mut rt, &woken, "outbox-button");
    assert!(rt.state.outbox.is_open());

    press(&mut rt, Key::Text("e".to_owned()), Mods::default());
    assert!(in_mailbox(&rt.state, fixture::WORK_INBOX).contains(&open), "e archives nothing behind the list");

    press(&mut rt, Key::Escape, Mods::default());
    settle(&mut rt, &woken);
    assert!(!rt.state.outbox.is_open());
    assert!(rt.find("outbox-button").is_some(), "the message still waits");
}
