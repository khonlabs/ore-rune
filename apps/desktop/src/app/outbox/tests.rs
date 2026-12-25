use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ore_core::outbox::COPY_WAIT;
use ore_core::request::HOLD;
use ore_core::sync::Status;
use ore_core::{
    Account, AccountEdit, AccountId, Answer, ChangeSet, Draft, DraftId, Header, Left, Mailbox, MailboxId, MailboxRole,
    MessageId, Phase, Prefill, Provider, Receipt, RemoteMailbox, RemoteMailboxId, RemoteRef, SaveOutcome, Scope,
    SenderAlias, ServerError, Stage, SyncScope, fixture,
};
use ore_feature_composer as composer;
use ore_mime::builder::Built;
use ore_sync::demo::DemoServer;
use ore_sync::{CalendarSession, Prepared, ReadyMessage, SendError, Session, Sought, Transport, Unfinished, Watch};
use ore_ui::format;
use rune::{Key, Mods, QuitReason, QuitResponse, Runtime};

use crate::app::fake_web::FakeWeb;
use crate::app::outside::Outside;
use crate::app::sync::{Providers, Revoker, Servers, demo};
use crate::app::{App, Half, stamp};
use crate::testing::{self, click, command, press, reading, said, settle, shift_command, shows, told, window};

mod by_draft;
pub(in crate::app) mod noted;

/// A server that takes every message, or gives the answers it was told to give, one per message, in the
/// steps its account's takes mail in. It sends the mail of every account, and syncs none.
#[derive(Clone, Default)]
pub(in crate::app) struct Server {
    script: Arc<Mutex<Script>>,
}

#[derive(Default)]
struct Script {
    answers: VecDeque<SendError>,
    /// What it took, as it took it.
    taken: Vec<String>,
    /// The name it says it keeps each copy under, when it says.
    kept_as: Option<RemoteRef>,
    filing_answers: VecDeque<ServerError>,
    /// The subject of a message Ore trips over as it hands it over.
    trips_on: Option<&'static str>,
    /// Each copy it was given to file in Sent: where, and the copy as it was given.
    filed: Vec<(RemoteMailboxId, String)>,
}

impl Server {
    /// Turns the next message away with `error`.
    pub(in crate::app) fn refuse_next(&self, error: SendError) {
        self.script().answers.push_back(error);
    }

    /// Turns the next copy to file in Sent away with `error`.
    fn refuse_next_copy(&self, error: ServerError) {
        self.script().filing_answers.push_back(error);
    }

    pub(in crate::app) fn taken(&self) -> Vec<String> {
        self.script().taken.clone()
    }

    fn filed(&self) -> Vec<(RemoteMailboxId, String)> {
        self.script().filed.clone()
    }

    fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes `message`, or answers as it was told to: the name it keeps its copy under.
    fn take(&self, message: &Built) -> Result<Option<RemoteRef>, SendError> {
        let mut script = self.script();
        if let Some(error) = script.answers.pop_front() {
            return Err(error);
        }
        let source = String::from_utf8_lossy(&message.bytes()).into_owned();
        assert!(!script.trips_on.is_some_and(|subject| source.contains(subject)), "a problem of Ore's");
        script.taken.push(source);
        Ok(script.kept_as.clone())
    }
}

/// What a server that names a message first calls each it has ready.
const PLACE: &str = "place-1";

impl Servers for Server {
    fn session(&mut self, _: &Account) -> Option<Box<dyn Session>> {
        None
    }

    fn transport(&mut self, _: &Account) -> Option<Box<dyn Transport>> {
        Some(Box::new(self.clone()))
    }

    fn watch(&mut self, _: &Account) -> Option<Box<dyn Watch>> {
        None
    }

    fn calendar(&mut self, _: &Account) -> Option<Box<dyn CalendarSession>> {
        None
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}

impl Transport for Server {
    fn find_sent(&mut self, _: &Sought) -> Result<Option<Receipt>, ServerError> {
        Ok(None)
    }

    fn send(&mut self, message: &Built) -> Result<Option<RemoteRef>, SendError> {
        self.take(message)
    }

    fn prepare(&mut self, _: &Built, _: &Left, _: &Sought) -> Result<Prepared, Unfinished> {
        Ok(Prepared::Ready(RemoteRef::new(PLACE)))
    }

    fn send_ready(&mut self, message: &ReadyMessage<'_>) -> Result<Receipt, Unfinished> {
        assert_eq!(message.name.as_str(), PLACE);
        let kept_as = self.take(&(message.build)())?;
        Ok(Receipt { message_id: message.message_id.to_owned(), kept_as })
    }

    fn file_sent(&mut self, message: &Built, sent: &RemoteMailboxId) -> Result<(), ServerError> {
        let mut script = self.script();
        if let Some(error) = script.filing_answers.pop_front() {
            return Err(error);
        }
        script.filed.push((sent.clone(), String::from_utf8_lossy(&message.bytes()).into()));
        Ok(())
    }
}

/// Servers that send no account's mail, and sync none.
struct Unsupported;

impl Servers for Unsupported {
    fn session(&mut self, _: &Account) -> Option<Box<dyn Session>> {
        None
    }

    fn transport(&mut self, _: &Account) -> Option<Box<dyn Transport>> {
        None
    }

    fn watch(&mut self, _: &Account) -> Option<Box<dyn Watch>> {
        None
    }

    fn calendar(&mut self, _: &Account) -> Option<Box<dyn CalendarSession>> {
        None
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}

/// The work inbox's newest message open, in a window sending to `server` after holding each message
/// sent for `hold`.
fn sending(server: &Server, hold: Duration) -> (Runtime<App>, Receiver<()>, MessageId) {
    sending_through(Box::new(server.clone()), hold)
}

/// [`sending`], through `servers`.
fn sending_through(servers: Box<dyn Servers>, hold: Duration) -> (Runtime<App>, Receiver<()>, MessageId) {
    let (mut app, open) = reading(Scope::Mailbox(fixture::WORK_INBOX));
    app = app.syncing_with(servers);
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
    app.store.messages_in(Scope::Mailbox(mailbox))
}

/// The one message in the outbox, and where it stands.
fn only_queued(app: &App) -> (ore_core::OutboxId, Phase) {
    let queued: Vec<_> = app.store.outbox().map(|queued| (queued.id, queued.phase.clone())).collect();
    let [only] = &queued[..] else { panic!("one message in the outbox: {queued:?}") };
    only.clone()
}

/// What says that the message about `subject` went.
fn sent(subject: &str) -> String {
    format!("Sent “{subject}”")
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
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    let drafts_before = in_mailbox(&rt.state, fixture::WORK_DRAFTS);
    reply_and_send(&mut rt, &woken);

    assert!(rt.find("composer-1-panel").is_none(), "its composer closed");
    assert!(matches!(only_queued(&rt.state).1, Phase::Held { .. }));
    assert_eq!(in_mailbox(&rt.state, fixture::WORK_DRAFTS), drafts_before, "kept in Drafts no longer");
    assert_eq!(told(&rt).iter().map(|(_, said)| said.as_str()).collect::<Vec<_>>(), [format!("Sending “{SUBJECT}”…")]);
    assert!(server.taken().is_empty(), "held");
}

#[test]
fn undo_takes_a_held_message_back_to_drafts_and_opens_it_again() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    reply_and_send(&mut rt, &woken);
    let (id, _) = told(&rt)[0].clone();
    click(&mut rt, &woken, &format!("notice-{id}-undo"));

    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(told(&rt).is_empty(), "the notice closed");
    assert!(writing(&rt, SUBJECT), "open again");
    assert!(rt.find("composer-1-inline").is_some(), "under what it answers, where it was written");
    let back = in_mailbox(&rt.state, fixture::WORK_DRAFTS);
    assert!(back.iter().any(|m| rt.state.store.message(*m).is_some_and(|m| m.subject == SUBJECT)), "in Drafts");
    assert!(server.taken().is_empty());
}

/// Ore holding what it sends for a while, beside an account whose server lists no Drafts.
fn sending_without_drafts() -> (Runtime<App>, Receiver<()>) {
    let mut app = testing::served(&testing::inbox_server());
    app.choices.undo_send = Duration::from_secs(5);
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(rt.state.store.mailbox_with_role(testing::SERVED, MailboxRole::Drafts).is_none());
    (rt, woken)
}

#[test]
fn undo_opens_a_message_again_with_no_drafts_to_put_it_back_in() {
    let (mut rt, woken) = sending_without_drafts();
    rt.update(|app, _| {
        let draft = note_from(app, testing::SERVED, "Plans for Friday");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    let (id, _) = told(&rt)[0].clone();
    click(&mut rt, &woken, &format!("notice-{id}-undo"));
    assert!(writing(&rt, "Plans for Friday"), "nothing else holds it any more: {:?}", told(&rt));
    assert!(told(&rt).is_empty(), "nor does Ore say it was lost: {:?}", told(&rt));

    click(&mut rt, &woken, "composer-1-close");
    assert!(rt.find("composer-1-close-dialog").is_some(), "closing it would lose it, so Ore asks");
}

#[test]
fn a_message_that_cant_be_sent_after_all_opens_again() {
    let (mut rt, woken) = sending_without_drafts();
    rt.update(|app, _| {
        let draft = Draft { to: "nobody".to_owned(), ..note_from(app, testing::SERVED, "Plans for Friday") };
        app.send(draft);
    });
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(writing(&rt, "Plans for Friday"));
    assert!(told(&rt)[0].1.starts_with("Couldn’t send your message:"), "{:?}", told(&rt));
}

#[test]
fn command_z_takes_back_the_message_just_sent() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    reply_and_send(&mut rt, &woken);
    press(&mut rt, Key::Command('z'), command());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(writing(&rt, SUBJECT));
}

#[test]
fn a_message_goes_once_its_hold_ends_and_is_filed_in_sent_in_its_conversation() {
    let server = Server::default();
    let (mut rt, woken, open) = sending(&server, Duration::from_millis(20));
    reply_and_send(&mut rt, &woken);

    std::thread::sleep(Duration::from_millis(30));
    rt.frame(1.0);
    settle(&mut rt, &woken);
    assert_eq!(said(&rt), [sent(SUBJECT)]);
    let taken = server.taken();
    assert_eq!(taken.len(), 1);
    assert!(taken[0].contains("To: Ploy Srisuk <ploy@ore.example>"), "{}", taken[0]);
    assert_eq!(rt.state.store.outbox().count(), 0);

    let copy = in_mailbox(&rt.state, fixture::WORK_SENT)[0];
    assert_eq!(rt.state.store.message(copy).map(|m| m.subject.as_str()), Some(SUBJECT));
    assert!(rt.state.store.conversation(open).contains(&copy), "beside the message it answers");
}

#[test]
fn the_copy_filed_as_a_message_goes_has_the_name_its_server_keeps_it_under() {
    let server = Server::default();
    let name = RemoteRef::new("1a27ea731816a8ea");
    server.script().kept_as = Some(name.clone());
    let (mut rt, woken, open) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);

    let filed =
        rt.state.store.message_named(fixture::WORK, &name).expect("known by it, so the server's takes its place");
    assert!(in_mailbox(&rt.state, fixture::WORK_SENT).contains(&filed));
    assert!(rt.state.store.conversation(open).contains(&filed));
}

#[test]
fn a_message_sent_without_a_hold_goes_at_once() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);
    assert_eq!(said(&rt), [sent(SUBJECT)], "nothing to take back");
    assert_eq!(server.taken().len(), 1);
}

#[test]
fn a_try_that_fails_for_now_is_told_of_once_and_so_is_its_going() {
    let server = Server::default();
    server.refuse_next(SendError::TurnedBack(ServerError::Unavailable("No connection.".to_owned())));
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);

    let (_, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Retrying { tries: 1, .. }), "{phase:?}");
    let late = format!("“{SUBJECT}” hasn’t been sent yet. No connection. Ore keeps trying while it’s open.");
    assert_eq!(said(&rt), [late]);
    assert!(shows(&rt, "1 Message Waiting to Send"), "the Outbox shows it waiting");
    let (notice, _) = told(&rt)[0].clone();
    rt.update(|app, tx| app.dismiss_notice(notice, tx.clock()));

    server.refuse_next(SendError::TurnedBack(ServerError::Unavailable("No connection.".to_owned())));
    rt.update(|app, _| app.store.hurry_outbox(fixture::WORK, format::now()));
    settle(&mut rt, &woken);
    assert!(matches!(only_queued(&rt.state).1, Phase::Retrying { tries: 2, .. }));
    assert_eq!(said(&rt), [""; 0], "as the person knows");

    rt.update(|app, _| app.store.hurry_outbox(fixture::WORK, format::now()));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 0, "it went");
    assert_eq!(server.taken().len(), 1);
    assert_eq!(said(&rt), [sent(SUBJECT)]);
}

#[test]
fn a_message_sent_again_from_the_outbox_is_followed_as_one_sent_anew() {
    let server = Server::default();
    server.refuse_next(SendError::TurnedBack(ServerError::Unavailable("No connection.".to_owned())));
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);
    let (id, _) = only_queued(&rt.state);

    click(&mut rt, &woken, "outbox-button");
    click(&mut rt, &woken, &format!("outbox-{}-send", id.0));
    assert_eq!(rt.state.store.outbox().count(), 0, "it went");
    assert_eq!(said(&rt), [sent(SUBJECT)]);
}

#[test]
fn the_notice_of_a_message_that_went_opens_its_copy_in_sent() {
    let server = Server::default();
    let (mut rt, woken) = sending_from_personal(&server);
    send_from_personal(&mut rt, &woken, "Lunch");
    let (notice, what) = told(&rt)[0].clone();
    assert_eq!(what, sent("Lunch"));
    rt.update(|app, _| app.show_half(Half::Calendar));
    click(&mut rt, &woken, &format!("notice-{notice}-view"));

    let open = rt.state.selection.open().and_then(|open| rt.state.store.message(open)).unwrap();
    assert_eq!(open.subject, "Lunch");
    let sent = rt.state.store.mailbox_with_role(fixture::PERSONAL, MailboxRole::Sent).unwrap().id;
    assert_eq!(rt.state.scope, Scope::Mailbox(sent));
    assert_eq!(said(&rt), [""; 0], "seen");
}

#[test]
fn a_message_that_cant_go_stays_told_of_until_it_is_dealt_with_and_leads_to_the_outbox() {
    let server = Server::default();
    server.refuse_next(SendError::TurnedBack(ServerError::Refused("Recipient unknown.".to_owned())));
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);
    let (id, _) = only_queued(&rt.state);
    rt.frame(60.0);
    assert_eq!(said(&rt), [format!("Couldn’t send “{SUBJECT}”. Recipient unknown.")]);

    // Wherever the person is by then, and with the sidebar put away.
    rt.update(|app, _| {
        app.sidebar.set_open(false);
        app.show_half(Half::Calendar);
    });
    settle(&mut rt, &woken);
    let (notice, _) = told(&rt)[0].clone();
    click(&mut rt, &woken, &format!("notice-{notice}-outbox"));
    assert!(rt.state.outbox.is_open() && shows(&rt, "Recipient unknown."));
    click(&mut rt, &woken, &format!("outbox-{}-discard", id.0));
    click(&mut rt, &woken, "outbox-question-confirm");
    assert_eq!(said(&rt), [""; 0], "dealt with");
}

#[test]
fn what_couldnt_be_sent_as_ore_closed_is_told_of_as_it_opens() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let on_file = || window(App::on_file(path.clone(), Outside::memory(Arc::new(FakeWeb::default()), None)));
    let (mut rt, woken) = on_file();
    settle(&mut rt, &woken);
    rt.update(|app, tx| {
        let home = AccountId(1);
        let account = Account::new(home, Provider::Imap(fixture::servers()), "me@home.example", "Me");
        let drafts = Mailbox::new(MailboxId(1), home, MailboxRole::Drafts, "Drafts");
        app.store.add_account(account, vec![drafts]).unwrap();
        let (draft, now) = (note_from(app, home, "Lunch"), format::now());
        let id = app.store.queue(draft, stamp(now), now).unwrap();
        assert_eq!(app.store.ask_due(now), [id], "on its way as the power goes");
        app.close(tx);
    });

    let (mut rt, woken) = on_file();
    settle(&mut rt, &woken);
    let said = said(&rt);
    let [lost] = &said[..] else { panic!("one notice: {said:?}") };
    assert!(lost.starts_with("“Lunch” may not have been sent. "), "{lost}");
}

#[test]
fn what_waited_for_another_try_as_ore_closed_goes_as_it_opens_and_is_told_of() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let server = Server::default();
    let on_file = || noted::on_file(&path, &server);
    let (mut rt, woken) = on_file();
    let unreachable = |tries| {
        let error = SendError::TurnedBack(ServerError::Unavailable("No connection.".to_owned()));
        server.script().answers = vec![error; tries].into();
    };
    unreachable(9);
    rt.update(|app, _| {
        let draft = note_from(app, noted::HOME, "Contract");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    assert_eq!(rt.request_quit(QuitReason::SessionEnd), QuitResponse::Quit, "the system goes on without Ore");
    rt.update(|app, tx| app.close(tx));
    assert!(matches!(only_queued(&rt.state).1, Phase::Retrying { .. }));

    let (mut rt, _woken) = on_file();
    let late = "“Contract” hasn’t been sent yet. No connection. Ore keeps trying while it’s open.";
    assert_eq!(said(&rt), [late], "tried at once, and told of");
    rt.update(|app, tx| app.close(tx));
    assert!(server.taken().is_empty());

    unreachable(0);
    let (rt, _woken) = on_file();
    assert_eq!((server.taken().len(), rt.state.store.outbox().count()), (1, 0));
    let went = "“Contract” was sent. Its account has no Sent mailbox, so no copy of it was kept.";
    assert_eq!(said(&rt), [went], "and once it goes");
}

#[test]
fn what_may_have_gone_as_ore_closed_is_told_of_as_it_opens() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let server = Server::default();
    let mailboxes = [MailboxRole::Drafts, MailboxRole::Sent];
    let on_file = || noted::on_file_of(&path, Box::new(server.clone()), Provider::Gmail, &mailboxes);
    let (mut rt, woken) = on_file();
    server.refuse_next(SendError::Uncertain("The connection dropped.".to_owned()));
    rt.update(|app, _| {
        let draft = note_from(app, noted::HOME, "Contract");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    rt.update(|app, tx| app.close(tx));
    let phase = only_queued(&rt.state).1;
    assert!(matches!(phase, Phase::Settling { .. }), "{phase:?}");

    let (rt, _woken) = on_file();
    assert!(matches!(only_queued(&rt.state).1, Phase::Settling { .. }));
    let found_out = "“Contract” may not have been sent yet. The connection dropped. Ore finds out while it’s open.";
    assert_eq!(said(&rt), [found_out]);
}

#[test]
fn a_message_refused_waits_in_the_outbox_to_be_changed() {
    let server = Server::default();
    server.refuse_next(SendError::TurnedBack(ServerError::Refused("Recipient unknown.".to_owned())));
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    reply_and_send(&mut rt, &woken);

    let (id, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Unsent { maybe_sent: false, .. }), "{phase:?}");
    assert_eq!(said(&rt), [format!("Couldn’t send “{SUBJECT}”. Recipient unknown.")]);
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
    let server = Server::default();
    server.refuse_next(SendError::Uncertain("The connection dropped.".to_owned()));
    let (mut rt, woken) = sending_from_personal(&server);
    send_from_personal(&mut rt, &woken, "Lunch");

    let (id, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Unsent { maybe_sent: true, .. }), "{phase:?}");
    assert_eq!(said(&rt), ["“Lunch” may not have been sent. The connection dropped."]);

    click(&mut rt, &woken, "outbox-button");
    click(&mut rt, &woken, &format!("outbox-{}-discard", id.0));
    click(&mut rt, &woken, "outbox-question-confirm");
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(server.taken().is_empty());
}

#[test]
fn a_message_the_person_says_arrived_is_filed_in_sent_here_and_on_its_server() {
    let server = Server::default();
    server.refuse_next(SendError::Uncertain("The connection dropped.".to_owned()));
    let (mut rt, woken) = sending_from_personal(&server);
    send_from_personal(&mut rt, &woken, "It did arrive");
    let (id, phase) = only_queued(&rt.state);
    assert!(phase.maybe_sent(), "{phase:?}");

    click(&mut rt, &woken, "outbox-button");
    click(&mut rt, &woken, &format!("outbox-{}-mark-sent", id.0));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(server.taken().is_empty(), "it isn't sent again");
    file_copies(&mut rt, &woken);
    let filed = server.filed();
    let [(_, copy)] = &filed[..] else { panic!("one copy filed: {filed:?}") };
    let sent = rt.state.store.mailbox_with_role(fixture::PERSONAL, MailboxRole::Sent).unwrap().id;
    let newest = rt.state.store.message(in_mailbox(&rt.state, sent)[0]).unwrap();
    assert_eq!(newest.subject, "It did arrive");
    let message_id = newest.message_id.as_deref().expect("the one it went with");
    assert!(copy.contains(&format!("Message-ID: <{message_id}>")), "one message, here and there:\n{copy}");
}

#[test]
fn a_message_ore_trips_over_holds_back_none_after_it() {
    let server = Server::default();
    server.script().trips_on = Some("Trouble");
    let (mut rt, woken) = sending_from_personal(&server);
    send_from_personal(&mut rt, &woken, "Trouble");
    let (_, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Unsent { maybe_sent: true, .. }), "it waits for the person: {phase:?}");
    send_from_personal(&mut rt, &woken, "The next one");
    assert_eq!(server.taken().len(), 1);
}

/// A new message from the work account to Ploy, saying `words`.
fn note(app: &mut App, words: &str) -> Draft {
    note_from(app, fixture::WORK, words)
}

/// A new message from `account` to Ploy, saying `words`.
pub(in crate::app) fn note_from(app: &mut App, account: AccountId, words: &str) -> Draft {
    let account = app.store.account(account).expect("the account").clone();
    let mut draft = Draft::start(app.new_draft_id(), &Prefill::default(), &account);
    draft.to = "Ploy Srisuk <ploy@ore.example>".to_owned();
    draft.subject = words.to_owned();
    draft.text.insert_str(0, words);
    draft
}

#[test]
fn messages_due_together_go_in_the_order_they_were_sent() {
    let server = Server::default();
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

/// A server that keeps quiet until let go, then takes the message as `server` does: one that
/// never finishes answering, for as long as a test needs it to.
#[derive(Clone)]
struct Quiet {
    let_go: Arc<Mutex<Receiver<()>>>,
    server: Server,
}

impl Quiet {
    /// Until it is let go, or the test is over.
    fn keep_quiet(&self) {
        self.let_go.lock().unwrap_or_else(PoisonError::into_inner).recv().unwrap_or_default();
    }
}

impl Transport for Quiet {
    fn find_sent(&mut self, sought: &Sought) -> Result<Option<Receipt>, ServerError> {
        self.server.find_sent(sought)
    }

    fn send(&mut self, message: &Built) -> Result<Option<RemoteRef>, SendError> {
        self.keep_quiet();
        self.server.send(message)
    }

    fn prepare(&mut self, message: &Built, left: &Left, sought: &Sought) -> Result<Prepared, Unfinished> {
        self.server.prepare(message, left, sought)
    }

    fn send_ready(&mut self, message: &ReadyMessage<'_>) -> Result<Receipt, Unfinished> {
        self.keep_quiet();
        self.server.send_ready(message)
    }

    fn file_sent(&mut self, message: &Built, sent: &RemoteMailboxId) -> Result<(), ServerError> {
        self.server.file_sent(message, sent)
    }
}

/// Servers that send the mail of `account` through `quiet`, and every other account's through
/// `server`. They sync none.
pub(in crate::app) struct OneQuiet {
    account: AccountId,
    quiet: Quiet,
    server: Server,
}

impl OneQuiet {
    /// The work account's server keeps quiet until let go through what is returned, or until that is
    /// dropped; it takes mail as `server` does.
    pub(in crate::app) fn until_let_go(server: &Server) -> (Self, Sender<()>) {
        Self::of(fixture::WORK, server)
    }

    /// [`until_let_go`](Self::until_let_go), of the server of `account`.
    pub(in crate::app) fn of(account: AccountId, server: &Server) -> (Self, Sender<()>) {
        let (let_go, waiting) = mpsc::channel();
        let quiet = Quiet { let_go: Arc::new(Mutex::new(waiting)), server: server.clone() };
        (Self { account, quiet, server: server.clone() }, let_go)
    }
}

impl Servers for OneQuiet {
    fn session(&mut self, _: &Account) -> Option<Box<dyn Session>> {
        None
    }

    fn transport(&mut self, account: &Account) -> Option<Box<dyn Transport>> {
        if account.id == self.account {
            Some(Box::new(self.quiet.clone()))
        } else {
            Some(Box::new(self.server.clone()))
        }
    }

    fn watch(&mut self, _: &Account) -> Option<Box<dyn Watch>> {
        None
    }

    fn calendar(&mut self, _: &Account) -> Option<Box<dyn CalendarSession>> {
        None
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}

#[test]
fn a_server_that_keeps_quiet_holds_back_its_own_accounts_mail_alone() {
    let server = Server::default();
    let (servers, let_go) = OneQuiet::until_let_go(&server);
    let (mut rt, woken, _) = sending_through(Box::new(servers), Duration::ZERO);
    rt.update(|app, _| {
        let work = note_from(app, fixture::WORK, "From work, to a server that keeps quiet");
        app.send(work);
        let home = note_from(app, fixture::PERSONAL, "From home, sent after it");
        app.send(home);
    });

    // The work account's server keeps quiet; the message from home goes all the same, and leaves
    // the outbox.
    rt.frame(1.0 / 60.0);
    while rt.state.store.outbox().count() > 1 {
        woken.recv_timeout(Duration::from_secs(10)).expect("the message from home goes meanwhile");
        rt.frame(1.0 / 60.0);
    }
    let taken = server.taken();
    let [home] = &taken[..] else { panic!("only the message from home went: {taken:#?}") };
    assert!(home.contains("From home, sent after it"));

    // Once its server answers, the message from work goes too.
    let_go.send(()).unwrap();
    settle(&mut rt, &woken);
    let taken = server.taken();
    let [_, work] = &taken[..] else { panic!("both went: {taken:#?}") };
    assert!(work.contains("From work, to a server that keeps quiet"));
    assert_eq!(rt.state.store.outbox().count(), 0);
}

#[test]
fn closing_sends_what_is_held_and_keeps_what_came_of_it() {
    let server = Server::default();
    let (mut rt, woken, open) = sending(&server, Duration::from_secs(60));
    reply_and_send(&mut rt, &woken);
    assert!(server.taken().is_empty(), "held");

    // No one is left to take it back once Ore goes: it goes now, not when Ore opens again.
    rt.update(|app, tx| app.close(tx));
    let taken = server.taken();
    assert_eq!(taken.len(), 1, "it went before Ore closed");
    assert!(taken[0].contains("To: Ploy Srisuk <ploy@ore.example>"), "{}", taken[0]);
    assert_eq!(rt.state.store.outbox().count(), 0, "kept as gone");
    let copy = in_mailbox(&rt.state, fixture::WORK_SENT)[0];
    assert!(rt.state.store.conversation(open).contains(&copy), "filed in Sent");
}

#[test]
fn while_the_outbox_is_open_the_windows_keys_wait_and_escape_closes_it() {
    let server = Server::default();
    server.refuse_next(SendError::TurnedBack(ServerError::Refused("Recipient unknown.".to_owned())));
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

#[test]
fn a_message_from_an_account_ore_cant_send_from_yet_waits_in_the_outbox() {
    let (mut rt, woken, _) = sending_through(Box::new(Unsupported), Duration::ZERO);
    reply_and_send(&mut rt, &woken);

    let (_, phase) = only_queued(&rt.state);
    let Phase::Unsent { error, maybe_sent: false, .. } = phase else { panic!("waiting for the person: {phase:?}") };
    assert_eq!(error, "Ore can’t send from Gmail accounts yet.");
}

/// A window with the demo account kept in step with `server`, sending each message at once.
fn sending_from_demo(server: &DemoServer) -> (Runtime<App>, Receiver<()>) {
    let servers = Providers::default().serving(demo::ACCOUNT, server);
    let mut app = testing::demo().syncing_with(Box::new(servers));
    app.add_demo_account();
    app.choices.undo_send = Duration::ZERO;
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

/// Sends a note about `subject` from the demo account to Ploy, copied blind to `blind`.
fn send_from_demo(rt: &mut Runtime<App>, woken: &Receiver<()>, subject: &str, blind: &str) {
    rt.update(|app, _| {
        let account = app.store.account(demo::ACCOUNT).expect("the demo account").clone();
        let mut draft = Draft::start(app.new_draft_id(), &Prefill::default(), &account);
        draft.to = "Ploy Srisuk <ploy@ore.example>".to_owned();
        draft.bcc = blind.to_owned();
        draft.subject = subject.to_owned();
        draft.text.insert_str(0, "See you there.");
        app.send(draft);
    });
    settle(rt, woken);
}

/// The messages about `subject` in the demo account's mailbox with `role`.
fn about(app: &App, role: MailboxRole, subject: &str) -> Vec<MessageId> {
    let mailbox = app.store.mailbox_with_role(demo::ACCOUNT, role).expect("the demo account's mailbox").id;
    let filed = app.store.messages_in(Scope::Mailbox(mailbox));
    filed.iter().copied().filter(|&id| app.store.message(id).is_some_and(|m| m.subject == subject)).collect()
}

#[test]
fn mail_sent_from_the_demo_account_comes_back_from_its_server() {
    let server = demo::server(&demo::account());
    let (mut rt, woken) = sending_from_demo(&server);
    send_from_demo(&mut rt, &woken, "Back from the server", "nok@demo.example");

    assert_eq!(rt.state.store.outbox().count(), 0, "it went");
    let sent = about(&rt.state, MailboxRole::Sent, "Back from the server");
    let [copy] = sent[..] else { panic!("one copy in Sent: {sent:?}") };
    assert!(rt.state.store.server_copy(copy).is_some(), "the server's, in place of the one filed as it went");
    let inbox = about(&rt.state, MailboxRole::Inbox, "Back from the server");
    let [arrived] = inbox[..] else { panic!("sent to itself, it arrived: {inbox:?}") };
    assert!(!rt.state.store.message(arrived).is_some_and(|m| m.is_read()), "new");
}

/// To the person a message just sent is the same one once its server's copy takes its place, though
/// that comes as another: it stays open, and the answer they are writing to it stays under it.
#[test]
fn a_message_just_sent_goes_on_as_its_servers_copy_with_the_answer_being_written_to_it() {
    let server = demo::server(&demo::account());
    let (mut rt, woken) = sending_from_demo(&server);
    let name = RemoteRef::new("sent-now");
    let mut filed = None;
    rt.update(|app, _| {
        let draft = Draft { subject: "Lunch".to_owned(), ..note_from(app, demo::ACCOUNT, "Noon?") };
        let now = format::now();
        let id = app.store.queue(draft, stamp(now), now).unwrap();
        app.store.ask_due(now);
        let receipt = Receipt { message_id: "ours@ore.example".to_owned(), kept_as: Some(name.clone()) };
        filed = app.store.delivered(id, &receipt, now);
        app.open_scope(Scope::Mailbox(app.store.mailbox_with_role(demo::ACCOUNT, MailboxRole::Sent).unwrap().id));
        app.open_message(filed.unwrap());
    });
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "reader-reply");
    testing::type_text(&mut rt, "Or one?");
    assert!(rt.find("composer-1-inline").is_some());

    rt.update(|app, _| {
        let sent = app.store.mailbox_with_role(demo::ACCOUNT, MailboxRole::Sent).unwrap().remote.clone().unwrap();
        let copy = Header {
            reference: name.clone(),
            mailboxes: vec![sent],
            subject: "Lunch".to_owned(),
            ..testing::arriving("theirs")
        };
        let came = ChangeSet { upserts: vec![copy], ..ChangeSet::new(SyncScope::Account) };
        app.store.apply_changes(demo::ACCOUNT, came).unwrap();
        app.follow_successors();
    });
    settle(&mut rt, &woken);
    let copy = rt.state.store.message_named(demo::ACCOUNT, &name);
    assert_ne!(copy, filed, "another message to Ore");
    assert_eq!(rt.state.selection.open(), copy);
    assert!(rt.find("composer-1-inline").is_some(), "the answer is where it was");
    rt.update(|app, _| assert!(composer::open(app, composer::Request::Answer(copy.unwrap(), Answer::Reply))));
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-inline").is_none(), "asked for again, it is the same answer");
}

#[test]
fn a_message_turned_away_for_its_accounts_password_waits_for_the_person_to_sign_in_again() {
    let server = demo::server(&demo::account());
    let (mut rt, woken) = sending_from_demo(&server);
    let refused = ServerError::SignInRefused("The server turned down the password.".to_owned());
    server.fail_with(Some(refused.clone()));
    send_from_demo(&mut rt, &woken, "Turned away", "anan@example.org");

    let (id, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Retrying { tries: 1, .. }), "{phase:?}");
    let status = rt.state.account_status(demo::ACCOUNT);
    assert!(matches!(&status, Some(Status::Paused { why, .. }) if *why == refused), "its account checked: {status:?}");
    let why =
        "“Turned away” hasn’t been sent yet. The server turned down the password. Reconnect its account, and it goes.";
    assert_eq!(said(&rt), [why]);
    rt.frame(60.0);
    assert_eq!(said(&rt), [why], "until they do");

    let calls = server.calls();
    rt.update(|app, _| app.send_now(id));
    settle(&mut rt, &woken);
    assert_eq!(server.calls(), calls, "not tried while its account waits for the person");
    let (_, phase) = only_queued(&rt.state);
    let Phase::Retrying { tries: 2, error, .. } = phase else { panic!("tried again later: {phase:?}") };
    assert_eq!(error, "The server turned down the password.");

    server.fail_with(None);
    rt.update(|app, _| app.account_signed_in(demo::ACCOUNT));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 0, "it goes with no more asked");
    assert_eq!(said(&rt), [sent("Turned away")]);
}

#[test]
fn a_message_that_couldnt_go_goes_as_soon_as_its_server_is_reached_again() {
    let server = demo::server(&demo::account());
    let (mut rt, woken) = sending_from_demo(&server);
    server.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));
    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);
    send_from_demo(&mut rt, &woken, "Once online", "anan@example.org");
    let (_, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Retrying { tries: 1, .. }), "{phase:?}");

    server.fail_with(None);
    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.store.outbox().count(), 0, "it went, without waiting for its next try");
    assert_eq!(about(&rt.state, MailboxRole::Sent, "Once online").len(), 1);
}

/// A window sending to `server` each message at once, the personal account (iCloud, whose server
/// keeps no copy of what it sends) listing its mailboxes as its server names them.
fn sending_from_personal(server: &Server) -> (Runtime<App>, Receiver<()>) {
    let mut app = testing::demo().syncing_with(Box::new(server.clone()));
    let listed = [
        ("INBOX", MailboxRole::Inbox),
        ("Drafts", MailboxRole::Drafts),
        ("Sent Messages", MailboxRole::Sent),
        ("Deleted Messages", MailboxRole::Trash),
    ];
    let listed = listed.map(|(name, role)| RemoteMailbox::new(RemoteMailboxId::new(name), role, name));
    app.store.replace_mailboxes(fixture::PERSONAL, listed.into()).expect("the personal account");
    app.choices.undo_send = Duration::ZERO;
    window(app)
}

/// Sends a note about `subject` from the personal account to Ploy, copied blind to Anan.
fn send_from_personal(rt: &mut Runtime<App>, woken: &Receiver<()>, subject: &str) {
    rt.update(|app, _| {
        let account = app.store.account(fixture::PERSONAL).expect("the personal account").clone();
        let mut draft = Draft::start(app.new_draft_id(), &Prefill::default(), &account);
        draft.to = "Ploy Srisuk <ploy@ore.example>".to_owned();
        draft.bcc = "anan@example.org".to_owned();
        draft.subject = subject.to_owned();
        draft.text.insert_str(0, "See you there.");
        app.send(draft);
    });
    settle(rt, woken);
}

/// Lets the time pass that a server has to file its own copy of what it sent, and Ore file its own.
fn file_copies(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    rt.update(|app, _| {
        let due = app.store.ask_due(format::now() + COPY_WAIT);
        app.start_on_their_way(due);
    });
    settle(rt, woken);
}

/// Where each copy yet to be filed in Sent on its server stands.
fn copies(app: &App) -> Vec<Stage> {
    app.store.sent_copies().map(|copy| copy.stage).collect()
}

#[test]
fn a_message_whose_server_keeps_no_copy_has_its_copy_filed_in_sent_there() {
    let server = Server::default();
    let (mut rt, woken) = sending_from_personal(&server);
    send_from_personal(&mut rt, &woken, "Kept in Sent");

    let taken = server.taken();
    let [went] = &taken[..] else { panic!("one message went: {taken:?}") };
    assert!(server.filed().is_empty(), "a server that files its own has the time to");
    assert!(rt.state.store.outbox_due().is_some(), "the window wakes for it");
    file_copies(&mut rt, &woken);
    let filed = server.filed();
    let [(mailbox, copy)] = &filed[..] else { panic!("one copy filed: {filed:?}") };
    assert_eq!(mailbox.as_str(), "Sent Messages", "in Sent, as the server names it");
    assert_eq!(copy, went, "the message that went, which the transport files with its Bcc");
    assert!(copies(&rt.state).is_empty(), "nothing left to do");
    assert_eq!(said(&rt), [sent("Kept in Sent")]);
    let sent_here = rt.state.store.mailbox_with_role(fixture::PERSONAL, MailboxRole::Sent).unwrap().id;
    let subjects = in_mailbox(&rt.state, sent_here).into_iter().filter_map(|m| rt.state.store.message(m));
    assert_eq!(subjects.filter(|m| m.subject == "Kept in Sent").count(), 1, "filed here as it went");
}

#[test]
fn closing_files_the_copy_of_what_it_sends_before_ore_goes() {
    let server = Server::default();
    let (mut rt, woken) = sending_from_personal(&server);
    rt.state.choices.undo_send = Duration::from_secs(60);
    send_from_personal(&mut rt, &woken, "Sent and quit");
    assert!(server.taken().is_empty(), "held");

    rt.update(|app, tx| app.close(tx));
    assert_eq!((server.taken().len(), server.filed().len()), (1, 1), "in Sent on their phone too, not days later");
    assert!(copies(&rt.state).is_empty(), "and its answer is kept");
}

#[test]
fn quitting_waits_for_the_copy_of_a_message_that_went_and_closing_waits_no_more() {
    let server = Server::default();
    let (mut rt, woken) = sending_from_personal(&server);
    send_from_personal(&mut rt, &woken, "Site photos");
    assert_eq!((server.taken().len(), server.filed().len()), (1, 0), "its server has the time to file one itself");

    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    let unfinished = rt.state.unfinished();
    assert_eq!((unfinished.sending.len(), &unfinished.filing[..]), (0, &["Site photos".to_owned()][..]), "it went");
    settle(&mut rt, &woken);
    assert_eq!((server.filed().len(), copies(&rt.state)), (1, vec![]));
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit);
}

#[test]
fn ore_told_twice_that_it_closes_closes_once() {
    let server = Server::default();
    let (mut rt, woken) = sending_from_personal(&server);
    rt.update(|app, tx| app.close(tx));
    assert!(rt.state.disk.is_closed());
    rt.update(|app, tx| {
        let draft = note_from(app, fixture::PERSONAL, "Too late");
        app.send(draft);
        app.close(tx);
    });
    assert!(server.taken().is_empty(), "nothing would know that it went");
    drop(woken);
}

#[test]
fn a_copy_that_cant_be_filed_for_now_is_filed_later_quietly() {
    let server = Server::default();
    server.refuse_next_copy(ServerError::Unavailable("No connection.".to_owned()));
    let (mut rt, woken) = sending_from_personal(&server);
    send_from_personal(&mut rt, &woken, "Filed later");
    file_copies(&mut rt, &woken);

    assert_eq!(server.taken().len(), 1, "it went");
    assert!(server.filed().is_empty());
    let stages = copies(&rt.state);
    assert!(matches!(stages[..], [Stage::Due { tries: 1, .. }]), "tried again later: {stages:?}");
    assert!(rt.state.store.outbox_due().is_some(), "the window wakes for it");
    assert_eq!(said(&rt), [sent("Filed later")], "nothing for the person to do");
    assert!(rt.find("outbox-button").is_none(), "nothing waits to send");
}

#[test]
fn a_copy_the_server_wont_take_is_given_up_after_a_few_tries_with_a_word() {
    let server = Server::default();
    for _ in 0..5 {
        server.refuse_next_copy(ServerError::Refused("Sent is full.".to_owned()));
    }
    let (mut rt, woken) = sending_from_personal(&server);
    send_from_personal(&mut rt, &woken, "Given up");
    file_copies(&mut rt, &woken);
    for tries in 1..5 {
        let stages = copies(&rt.state);
        assert!(matches!(stages[..], [Stage::Due { tries: tried, .. }] if tried == tries), "{tries}: {stages:?}");
        assert_eq!(said(&rt), [sent("Given up")], "what stops it may pass");
        rt.update(|app, _| app.store.hurry_outbox(fixture::PERSONAL, format::now()));
        settle(&mut rt, &woken);
    }

    assert!(server.filed().is_empty());
    assert!(copies(&rt.state).is_empty(), "not tried again");
    assert!(shows(&rt, "“Given up” was sent, but its copy couldn’t be kept in Sent on the server. Sent is full."));
}

#[test]
fn a_copy_filed_later_is_of_the_message_that_went_though_its_address_went_since() {
    let server = Server::default();
    let (mut rt, woken) = sending_from_personal(&server);
    let aliases = |emails: &[&str]| AccountEdit::Aliases(emails.iter().copied().map(SenderAlias::new).collect());
    rt.update(|app, _| {
        app.store.edit_account(fixture::PERSONAL, aliases(&["shop@ore.example"])).unwrap();
        let mut draft = note_from(app, fixture::PERSONAL, "From the shop");
        draft.from = "shop@ore.example".to_owned();
        app.send(draft);
    });
    settle(&mut rt, &woken);
    assert_eq!(copies(&rt.state).len(), 1, "its copy is to be filed");

    rt.update(|app, _| app.store.edit_account(fixture::PERSONAL, aliases(&[])).unwrap());
    file_copies(&mut rt, &woken);
    let filed = server.filed();
    let [(_, copy)] = &filed[..] else { panic!("one copy filed: {filed:?}, {:?}", told(&rt)) };
    let from = copy.lines().find(|line| line.starts_with("From:")).expect("a From");
    assert!(from.contains("shop@ore.example"), "from where it went: {from}");
    assert_eq!(said(&rt), [sent("From the shop")]);
}

/// Has the work account keep its drafts on its server, which refuses to keep the draft "Budget"
/// saved a hold ago: the message it is filed as, waiting in the Outbox.
fn refused_budget(app: &mut App) -> MessageId {
    let listing = [("INBOX", MailboxRole::Inbox), ("[Gmail]/Drafts", MailboxRole::Drafts)]
        .map(|(name, role)| RemoteMailbox::new(RemoteMailboxId::new(name), role, name));
    app.store.replace_mailboxes(fixture::WORK, listing.into()).unwrap();
    let mut draft =
        Draft::start(DraftId::new("budget"), &Prefill::default(), app.store.account(fixture::WORK).unwrap());
    draft.subject = "Budget".to_owned();
    let now = format::now();
    let message = app.store.save_draft(draft, None, stamp(now - HOLD)).unwrap();
    let saves = app.store.claim_saves(fixture::WORK, now);
    let [save] = &saves[..] else { panic!("its upload is due: {saves:?}") };
    app.store.answer_save(save, SaveOutcome::Refused("552 The message is too large to keep.".to_owned()), now);
    message
}

#[test]
fn a_draft_its_server_refused_waits_in_the_outbox_to_be_opened_or_discarded() {
    let mut app = testing::demo().syncing_with(Box::new(Unsupported));
    let budget = refused_budget(&mut app);
    let (mut rt, woken) = window(app);
    assert!(shows(&rt, "1 Draft Not Saved"));

    click(&mut rt, &woken, "outbox-button");
    assert!(shows(&rt, "552 The message is too large to keep."));
    click(&mut rt, &woken, &format!("outbox-draft-{}-open", budget.0));
    assert!(writing(&rt, "Budget"), "open to be changed");
    assert!(rt.find("outbox-button").is_some(), "it waits until it is saved again");

    click(&mut rt, &woken, "outbox-button");
    click(&mut rt, &woken, &format!("outbox-draft-{}-discard", budget.0));
    assert!(shows(&rt, "It isn’t on the server, and it can’t be recovered."));
    click(&mut rt, &woken, "outbox-question-confirm");
    assert!(rt.state.dock.is_empty(), "its composer closed, so it can't keep it again");
    assert_eq!(rt.state.store.draft(budget), None);
    assert!(rt.find("outbox-button").is_none());
}

/// Replies to the open message and schedules the reply for tomorrow morning from Send's menu.
fn reply_and_schedule(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    click(rt, woken, "reader-reply");
    click(rt, woken, "composer-1-schedule");
    click(rt, woken, "composer-1-schedule-tomorrow-morning");
}

#[test]
fn a_message_scheduled_waits_in_the_outbox_until_the_person_sends_it_now() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    let drafts_before = in_mailbox(&rt.state, fixture::WORK_DRAFTS);
    reply_and_schedule(&mut rt, &woken);

    let (id, phase) = only_queued(&rt.state);
    let Phase::Scheduled { at } = phase else { panic!("scheduled: {phase:?}") };
    assert_eq!(said(&rt), [format!("Scheduled for {}", format::coming(at, format::now()))]);
    assert_eq!(in_mailbox(&rt.state, fixture::WORK_DRAFTS), drafts_before, "kept in Drafts no longer");
    assert!(shows(&rt, "1 Scheduled Message"));

    click(&mut rt, &woken, "outbox-button");
    assert!(shows(&rt, &format!("Sends {}.", format::coming(at, format::now()))));
    click(&mut rt, &woken, &format!("outbox-{}-send", id.0));
    assert_eq!(rt.state.store.outbox().count(), 0, "it went");
    assert_eq!(server.taken().len(), 1);
    assert_eq!(said(&rt), [sent(SUBJECT)], "past taking back, what said it was scheduled closed");
    press(&mut rt, Key::Command('z'), command());
    settle(&mut rt, &woken);
    assert!(!writing(&rt, SUBJECT), "⌘Z has nothing of it to take back");
}

#[test]
fn a_scheduled_message_changed_from_the_outbox_is_scheduled_for_its_time_again_in_one_press() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    reply_and_schedule(&mut rt, &woken);
    let (id, phase) = only_queued(&rt.state);
    click(&mut rt, &woken, "outbox-button");
    click(&mut rt, &woken, &format!("outbox-{}-edit", id.0));
    assert_eq!(rt.state.store.outbox().count(), 0, "it goes no more while it is changed");
    assert!(writing(&rt, SUBJECT));

    click(&mut rt, &woken, "composer-1-schedule-again");
    assert_eq!(only_queued(&rt.state).1, phase, "for the time it had");
}

#[test]
fn undo_takes_a_scheduled_message_back_to_drafts_and_opens_it_again() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    reply_and_schedule(&mut rt, &woken);
    let (id, _) = told(&rt)[0].clone();
    click(&mut rt, &woken, &format!("notice-{id}-undo"));

    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(rt.find("outbox-button").is_none(), "nothing waits");
    assert!(writing(&rt, SUBJECT), "open again");
    assert!(server.taken().is_empty());
}

#[test]
fn a_message_scheduled_from_an_address_gone_by_then_waits_for_the_person() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    let aliases = |emails: &[&str]| AccountEdit::Aliases(emails.iter().copied().map(SenderAlias::new).collect());
    rt.update(|app, _| {
        app.store.edit_account(fixture::WORK, aliases(&["team@ore.example"])).unwrap();
        let mut draft = note(app, "From the team");
        draft.from = "team@ore.example".to_owned();
        app.schedule(draft, format::now() + Duration::from_secs(3600));
        app.store.edit_account(fixture::WORK, aliases(&[])).unwrap();
        let id = app.store.outbox().next().expect("scheduled").id;
        app.send_now(id);
    });
    settle(&mut rt, &woken);
    assert!(server.taken().is_empty(), "never from another address, unsaid");
    let (id, phase) = only_queued(&rt.state);
    let Phase::Unsent { error, maybe_sent: false, .. } = phase else { panic!("waiting for the person: {phase:?}") };
    assert_eq!(error, "It can’t go as it is: this account no longer sends from team@ore.example.");

    click(&mut rt, &woken, "outbox-button");
    click(&mut rt, &woken, &format!("outbox-{}-edit", id.0));
    assert!(
        shows(&rt, "Not one of this account’s addresses. Choose another to send from."),
        "opened again, it still goes from there, and says nothing can"
    );
}

#[test]
fn a_message_sent_from_an_account_with_no_sent_says_no_copy_was_kept() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    let bare = AccountId(9);
    rt.update(|app, _| {
        let account = Account::new(bare, Provider::Imap(fixture::servers()), "me@bare.example", "Me");
        let inbox = Mailbox::new(MailboxId(900), bare, MailboxRole::Inbox, "Inbox");
        app.store.add_account(account, vec![inbox]).unwrap();
        let draft = note_from(app, bare, "Plans for Friday");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    assert_eq!(server.taken().len(), 1);
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert_eq!(said(&rt), ["“Plans for Friday” was sent. Its account has no Sent mailbox, so no copy of it was kept."]);
}

#[test]
fn a_message_scheduled_goes_at_its_time() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::from_secs(5));
    rt.update(|app, _| {
        let draft = note(app, "In a moment");
        app.schedule(draft, format::now() + Duration::from_millis(500));
    });
    settle(&mut rt, &woken);
    assert!(server.taken().is_empty(), "not yet");

    std::thread::sleep(Duration::from_millis(550));
    rt.frame(1.0);
    settle(&mut rt, &woken);
    assert_eq!(server.taken().len(), 1);
    assert!(told(&rt).is_empty(), "on its way, its notice closed");
}
