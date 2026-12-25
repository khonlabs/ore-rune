//! Mail of an Outlook account, whose server sends the drafts it keeps: a step at a time, each once the
//! disk has the message as the step is for, and asked after when no answer comes.

use ore_core::{Directory, Earlier, Left};
use ore_sync::{Prepared, ReadyMessage, Settled, Unfinished};
use rune::{QuitReason, QuitResponse};

use super::*;
use crate::app::Quitting;

const OUTLOOK: AccountId = AccountId(90);

/// A server that sends the drafts it keeps, giving the answers it was told to give. It syncs nothing.
#[derive(Clone, Default)]
struct Outlook {
    said: Arc<Mutex<Said>>,
}

#[derive(Default)]
struct Said {
    /// Each step it was asked for, in order.
    asked: Vec<String>,
    /// What keeps it from sending the drafts it is asked to next.
    unsent: VecDeque<SendError>,
    /// What holds up the next message it is to put together, until let go.
    held: Option<Receiver<()>>,
}

impl Outlook {
    fn said(&self) -> MutexGuard<'_, Said> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn asked(&self) -> Vec<String> {
        self.said().asked.clone()
    }
}

impl Transport for Outlook {
    fn find_sent(&mut self, _: &Sought) -> Result<Option<Receipt>, ServerError> {
        Ok(None)
    }

    fn prepare(&mut self, _: &Built, _: &Left, _: &Sought) -> Result<Prepared, Unfinished> {
        self.said().asked.push("put it together".to_owned());
        let held = self.said().held.take();
        held.map(|held| held.recv());
        Ok(Prepared::Ready(RemoteRef::new("D1")))
    }

    fn send_ready(&mut self, message: &ReadyMessage<'_>) -> Result<Receipt, Unfinished> {
        let mut said = self.said();
        said.asked.push(format!("send {}", message.name));
        let went = Receipt { message_id: message.message_id.to_owned(), kept_as: Some(message.name.clone()) };
        said.unsent.pop_front().map_or(Ok(went), |error| Err(error.into()))
    }

    fn settle(&mut self, draft: &RemoteRef, sought: &Sought) -> Result<Settled, ServerError> {
        self.said().asked.push(format!("what became of {draft}"));
        Ok(Settled::Went(Receipt { message_id: sought.message_id.clone(), kept_as: Some(draft.clone()) }))
    }

    fn clear(&mut self, left: &Left, _: &str) -> Result<(), ServerError> {
        self.said().asked.push(format!("take away {}", left.name().expect("the draft it has ready")));
        Ok(())
    }
}

impl Servers for Outlook {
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

/// A window with an Outlook account sending through `outlook`, holding each message for `hold`.
fn window_on(outlook: &Outlook, hold: Duration) -> (Runtime<App>, Receiver<()>) {
    let mut app = testing::demo().syncing_with(Box::new(outlook.clone()));
    let account = Account::new(OUTLOOK, Provider::Microsoft(Directory::Personal), "nok@outlook.example", "Nok");
    app.store.add_account(account, Vec::new()).expect("a new account");
    let listed = [("inbox", MailboxRole::Inbox), ("drafts", MailboxRole::Drafts), ("sent", MailboxRole::Sent)];
    let listed = listed.map(|(name, role)| RemoteMailbox::new(RemoteMailboxId::new(name), role, name));
    app.store.replace_mailboxes(OUTLOOK, listed.into()).expect("the account just added");
    app.choices.undo_send = hold;
    window(app)
}

fn send(rt: &mut Runtime<App>, subject: &str) {
    rt.update(|app, _| {
        let draft = note_from(app, OUTLOOK, subject);
        app.send(draft);
    });
}

/// Frames until `is_so`, each as something wakes the window.
fn wait_until(rt: &mut Runtime<App>, woken: &Receiver<()>, is_so: impl Fn(&App) -> bool) {
    rt.frame(1.0 / 60.0);
    while !is_so(&rt.state) {
        woken.recv_timeout(Duration::from_secs(10)).expect("something comes");
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn a_message_is_put_together_then_sent_once_the_disk_has_its_name() {
    let outlook = Outlook::default();
    let (let_go, held) = mpsc::channel();
    outlook.said().held = Some(held);
    let (mut rt, woken) = window_on(&outlook, Duration::ZERO);
    send(&mut rt, "Lunch");
    wait_until(&mut rt, &woken, |app| !app.disk.is_noting());
    assert_eq!(only_queued(&rt.state).1, Phase::Preparing { tries: 1, earlier: Earlier::Unsent, left: Left::Nothing });

    let mut busy = None;
    rt.update(|app, _| busy = Some(app.disk.hold_up()));
    let_go.send(()).unwrap();
    wait_until(&mut rt, &woken, |app| matches!(only_queued(app).1, Phase::Sending { .. }));
    let sending = Phase::Sending { tries: 1, maybe_sent: false, name: Some(RemoteRef::new("D1")) };
    assert_eq!(only_queued(&rt.state).1, sending);
    assert!(rt.state.mailer.is_idle(), "cut off here, its server would tell that it hadn't gone");

    rt.update(|app, _| app.disk.let_go(busy.take().expect("held up")));
    settle(&mut rt, &woken);
    assert_eq!(outlook.asked(), ["put it together", "send D1"]);
    assert_eq!(rt.state.store.outbox().count(), 0);
    let sent = rt.state.store.message_named(OUTLOOK, &RemoteRef::new("D1")).expect("filed by its name");
    assert_eq!(rt.state.store.message(sent).unwrap().subject, "Lunch");
}

#[test]
fn a_message_whose_answer_never_came_is_asked_after() {
    let outlook = Outlook::default();
    outlook.said().unsent.push_back(SendError::Uncertain("The connection dropped.".to_owned()));
    let (mut rt, woken) = window_on(&outlook, Duration::ZERO);
    send(&mut rt, "Lunch");
    settle(&mut rt, &woken);
    assert!(matches!(only_queued(&rt.state).1, Phase::Settling { .. }), "{:?}", only_queued(&rt.state).1);
    let asked = "“Lunch” may not have been sent yet. The connection dropped. Ore finds out while it’s open.";
    assert_eq!(said(&rt), [asked]);
    assert!(shows(&rt, "1 Message Being Checked"), "the Outbox shows it");
    assert!(rt.state.unfinished().sending.is_empty(), "nothing quitting would cut short");

    rt.update(|app, _| {
        let due = app.store.ask_due(format::now() + Duration::from_secs(10));
        app.hand_over(due);
    });
    settle(&mut rt, &woken);
    assert_eq!(outlook.asked(), ["put it together", "send D1", "what became of D1"]);
    assert_eq!(rt.state.store.outbox().count(), 0, "it went");
    assert_eq!(said(&rt), ["Sent “Lunch”"]);
}

#[test]
fn ore_asks_before_it_quits_over_a_message_that_may_not_have_gone() {
    let outlook = Outlook::default();
    outlook.said().unsent.push_back(SendError::Uncertain("The connection dropped.".to_owned()));
    let (let_go, held) = mpsc::channel();
    outlook.said().held = Some(held);
    let (mut rt, woken) = window_on(&outlook, Duration::ZERO);
    send(&mut rt, "Lunch");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    let_go.send(()).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(
        said(&rt),
        ["“Lunch” may not have been sent yet. The connection dropped. Ore finds out while it’s open."]
    );
    assert_eq!(rt.state.quitting, Quitting::Asking);
}

#[test]
fn closing_puts_a_message_held_together_and_sends_it() {
    let outlook = Outlook::default();
    let (mut rt, _woken) = window_on(&outlook, Duration::from_secs(60));
    send(&mut rt, "Lunch");
    assert!(outlook.asked().is_empty(), "held");

    rt.update(|app, tx| app.close(tx));
    assert_eq!(outlook.asked(), ["put it together", "send D1"]);
    assert_eq!(rt.state.store.outbox().count(), 0, "kept as gone");
}

#[test]
fn a_message_thrown_away_has_its_draft_taken_away() {
    let outlook = Outlook::default();
    outlook.said().unsent.push_back(SendError::TurnedBack(ServerError::Unavailable("No connection.".to_owned())));
    let (mut rt, woken) = window_on(&outlook, Duration::ZERO);
    send(&mut rt, "Lunch");
    settle(&mut rt, &woken);
    let (id, _) = only_queued(&rt.state);
    rt.update(|app, _| app.discard_unsent(id));
    settle(&mut rt, &woken);
    assert_eq!(outlook.asked(), ["put it together", "send D1", "take away D1"]);
    assert_eq!((rt.state.store.outbox().count(), rt.state.store.leftovers().count()), (0, 0));
}
