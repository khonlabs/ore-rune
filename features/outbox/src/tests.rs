use std::time::Duration;

use ore_core::outbox::Failure;
use ore_core::{Draft, DraftId, Prefill, Stamp, fixture};
use ore_ui::{Contrast, Theme, format};
use rune::{Cx, Env, Runtime, col};

use super::*;

struct Host {
    theme: Theme,
    store: MailStore,
    outbox: Outbox,
    /// The messages taken back to be changed.
    edited: Vec<OutboxId>,
    /// The accounts whose Sent was asked for.
    shown_sent: Vec<AccountId>,
}

impl OutboxHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn outbox(&self) -> &Outbox {
        &self.outbox
    }

    fn outbox_mut(&mut self) -> &mut Outbox {
        &mut self.outbox
    }

    fn send_now(&mut self, id: OutboxId) {
        self.store.send_now(id);
    }

    fn edit_unsent(&mut self, id: OutboxId) {
        self.store.withdraw(id).expect("it was in the outbox");
        self.edited.push(id);
    }

    fn discard_unsent(&mut self, id: OutboxId) {
        self.store.withdraw(id).expect("it was in the outbox");
    }

    fn show_sent(&mut self, account: AccountId) {
        self.shown_sent.push(account);
    }
}

/// The sidebar's foot, as the window lays it, with the Outbox's layers over it.
fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(false, Contrast::Standard);
    let mut layer = Vec::new();
    let foot = super::view(host, scheme, &mut layer);
    let sidebar = col().w(240.0).h_full().child(rune::el().grow(1.0)).children(foot);
    overlays(host, scheme, &mut layer);
    rune_kit::root(rune::row().w_full().h_full().child(sidebar), layer)
}

fn window(store: MailStore) -> Runtime<Host> {
    let host = Host { theme: Theme::ore(), store, outbox: Outbox::Closed, edited: Vec::new(), shown_sent: Vec::new() };
    let mut rt = Runtime::new(host, view, (900.0, 700.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt
}

fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn texts(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

fn shows(rt: &Runtime<Host>, part: &str) -> bool {
    texts(rt).iter().any(|text| text.contains(part))
}

fn shown(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

/// The demo's mail, its outbox empty.
fn store() -> MailStore {
    let mut store = fixture::demo();
    store.take_changes();
    store
}

/// Sends a message about `subject` to `to` from the work account; its first try fails with
/// `failure`, or it stays held when there is none.
fn sent(store: &mut MailStore, subject: &str, to: &str, failure: Option<Failure>) -> OutboxId {
    let account = store.account(fixture::WORK).expect("the work account").clone();
    let mut draft = Draft::start(DraftId::new(subject), &Prefill::default(), &account);
    draft.to = to.to_owned();
    draft.subject = subject.to_owned();
    let stamp = Stamp { date: fixture::DAY0, unique: u128::from(store.outbox().count() as u64) };
    let Some(failure) = failure else {
        return store.queue(draft, stamp, fixture::DAY0 + Duration::from_secs(5)).unwrap();
    };
    let id = store.queue(draft, stamp, fixture::DAY0).unwrap();
    assert_eq!(store.send_due(fixture::DAY0), [id]);
    assert!(store.not_delivered(id, failure, fixture::DAY0));
    id
}

fn refused() -> Option<Failure> {
    Some(Failure::Refused("550 No such user: pim@ore.example".to_owned()))
}

fn later() -> Option<Failure> {
    Some(Failure::Later("The server didn’t answer.".to_owned()))
}

fn uncertain() -> Option<Failure> {
    Some(Failure::Uncertain("The connection dropped.".to_owned()))
}

#[test]
fn the_button_says_what_waits_and_shows_only_while_something_does() {
    let mut store = store();
    sent(&mut store, "Held a moment", "ploy@ore.example", None);
    let rt = window(store);
    assert!(!shown(&rt, "outbox-button"), "a message held is no news");

    let mut store = rt.state.store.clone();
    sent(&mut store, "Plan", "pim@ore.example", refused());
    sent(&mut store, "Notes", "ploy@ore.example", later());
    let rt = window(store);
    let button = rt.elements().into_iter().find(|element| element.key.as_deref() == Some("outbox-button"));
    let label = button.expect("the Outbox's button shows").label;
    assert_eq!(label.as_deref(), Some("1 Unsent Message, 1 Message Waiting to Send"), "its name says all");
    assert!(shows(&rt, "1 Unsent Message") && !shows(&rt, "1 Message Waiting to Send"), "it shows the most pressing");
}

#[test]
fn the_button_counts_each_kind() {
    let mut store = store();
    for subject in ["One", "Two"] {
        sent(&mut store, subject, "ploy@ore.example", refused());
    }
    for subject in ["Three", "Four", "Five"] {
        sent(&mut store, subject, "ploy@ore.example", later());
    }
    assert_eq!(title(&waiting(&store)), "2 Unsent Messages, 3 Messages Waiting to Send");
    let only_trying: Vec<&Queued> = waiting(&store).into_iter().filter(|queued| !is_unsent(queued)).collect();
    assert_eq!(title(&only_trying), "3 Messages Waiting to Send");
}

#[test]
fn the_list_says_once_what_its_messages_have_in_common() {
    let mut store = store();
    sent(&mut store, "Notes", "ploy@ore.example", later());
    sent(&mut store, "Plan", "pim@ore.example", refused());
    let all = waiting(&store);
    let (unsent, trying): (Vec<&Queued>, Vec<&Queued>) = all.iter().partition(|queued| is_unsent(queued));

    assert!(list::summary(&unsent).starts_with("These messages weren’t sent."));
    assert!(list::summary(&trying).starts_with("These messages haven’t gone yet."));
    let both = list::summary(&all);
    assert!(both.starts_with("Messages that weren’t sent wait here") && both.ends_with("trying to send the others."));
}

#[test]
fn the_list_shows_why_each_message_hasnt_gone_unsent_first() {
    let mut store = store();
    let notes = sent(&mut store, "Notes", "Ploy Srisuk <ploy@ore.example>", later());
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");

    assert_eq!(rt.state.outbox, Outbox::Open);
    assert_eq!(waiting(&rt.state.store).iter().map(|queued| queued.id).collect::<Vec<_>>(), [plan, notes]);
    assert!(shows(&rt, "Messages that weren’t sent wait here"));
    assert!(shows(&rt, "Ore keeps trying to send the others."));
    assert!(shows(&rt, "550 No such user: pim@ore.example"));
    assert!(shows(&rt, "To Ploy Srisuk · from"), "two accounts: it says which sends");
    let Phase::Retrying { at, .. } = rt.state.store.queued(notes).unwrap().phase else { panic!("retrying") };
    assert!(shows(&rt, &format!("Trying again at {}.", format::time_of_day(at))));
    assert!(shown(&rt, &format!("outbox-{}-send", plan.0)) && shows(&rt, "Send Again"));
    assert!(shows(&rt, "Try Now"));

    click(&mut rt, "outbox-button");
    assert_eq!(rt.state.outbox, Outbox::Closed);
    assert!(!shown(&rt, &format!("outbox-{}", plan.0)));
}

#[test]
fn sending_again_puts_the_message_on_its_way_with_nothing_to_press() {
    let mut store = store();
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-{}-send", plan.0));

    assert_eq!(rt.state.store.queued(plan).unwrap().phase, Phase::Sending { tries: 2 });
    assert!(shows(&rt, "Sending…"));
    assert!(!shown(&rt, &format!("outbox-{}-send", plan.0)));
    assert!(!shown(&rt, &format!("outbox-{}-discard", plan.0)));
}

#[test]
fn discarding_asks_first_and_the_outbox_closes_once_nothing_waits() {
    let mut store = store();
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-{}-discard", plan.0));
    assert!(shows(&rt, "Discard “Plan”?"));
    assert!(shows(&rt, "It hasn’t been sent, and it can’t be recovered."));

    click(&mut rt, "outbox-question-cancel");
    assert_eq!(rt.state.outbox, Outbox::Open);
    assert!(rt.state.store.queued(plan).is_some(), "kept");

    click(&mut rt, &format!("outbox-{}-discard", plan.0));
    click(&mut rt, "outbox-question-confirm");
    assert!(rt.state.store.queued(plan).is_none());
    assert_eq!(rt.state.outbox, Outbox::Closed);
    assert!(!shown(&rt, "outbox-button"));
}

#[test]
fn a_message_that_may_have_arrived_says_so_and_asks_before_going_again() {
    let mut store = store();
    let lost = sent(&mut store, "Contract", "ploy@ore.example", uncertain());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    assert!(shows(&rt, "This message may already have been sent. Check Sent before sending it again."));
    assert!(shows(&rt, "Send Again…"));

    click(&mut rt, &format!("outbox-{}-send", lost.0));
    assert!(shows(&rt, "Send “Contract” again?"));
    assert!(matches!(rt.state.store.queued(lost).unwrap().phase, Phase::Unsent { .. }), "not before the yes");
    click(&mut rt, "outbox-question-confirm");
    assert_eq!(rt.state.store.queued(lost).unwrap().phase, Phase::Sending { tries: 2 });
    assert_eq!(rt.state.outbox, Outbox::Open);
}

#[test]
fn show_sent_and_edit_take_the_person_elsewhere() {
    let mut store = store();
    let lost = sent(&mut store, "Contract", "ploy@ore.example", uncertain());
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-{}-show-sent", lost.0));
    assert_eq!(rt.state.shown_sent, [fixture::WORK]);
    assert_eq!(rt.state.outbox, Outbox::Closed);
    assert!(!shown(&rt, &format!("outbox-{}-show-sent", plan.0)), "only one that may have arrived offers Sent");

    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-{}-edit", plan.0));
    assert_eq!(rt.state.edited, [plan]);
    assert_eq!(rt.state.outbox, Outbox::Closed);
    assert!(rt.state.store.queued(plan).is_none());
}

#[test]
fn a_question_about_a_message_that_went_meanwhile_closes() {
    let mut store = store();
    let notes = sent(&mut store, "Notes", "ploy@ore.example", later());
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-{}-discard", notes.0));
    assert_eq!(rt.state.outbox, Outbox::Asking(Question::Discard(notes)));

    // Its next try goes through while the person reads the question.
    let next = match rt.state.store.queued(notes).unwrap().phase {
        Phase::Retrying { at, .. } => at,
        ref phase => panic!("retrying: {phase:?}"),
    };
    rt.update(|host, _| {
        assert_eq!(host.store.send_due(next), [notes]);
        host.store.delivered(notes, "<notes@ore.example>", next);
        refresh(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.outbox, Outbox::Open);
    assert!(!shown(&rt, "outbox-question-confirm"));
    assert!(shown(&rt, &format!("outbox-{}", plan.0)));
}

#[test]
fn escape_closes_the_question_first_then_the_list() {
    let mut store = store();
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-{}-discard", plan.0));
    let escape = || rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() };

    rt.key(escape());
    settle(&mut rt);
    assert_eq!(rt.state.outbox, Outbox::Open, "the question closed, the list stays");
    assert!(rt.state.store.queued(plan).is_some());

    rt.key(escape());
    settle(&mut rt);
    assert_eq!(rt.state.outbox, Outbox::Closed);
}
