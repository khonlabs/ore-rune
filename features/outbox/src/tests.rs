use std::sync::LazyLock;
use std::time::Duration;

use ore_core::outbox::{Failure, Look, Unclear};
use ore_core::{
    Account, Directory, Draft, DraftId, Left, MailboxRole, OutgoingAttachment, Prefill, Provider, Receipt,
    RemoteMailbox, RemoteMailboxId, RemoteRef, SaveOutcome, Stamp, Timestamp, Upload, fixture,
};
use ore_ui::{Contrast, PaneStyle, Theme, format};
use rune::{Cx, Env, Runtime, col};

use super::*;

/// When what a test does happens: as it runs, for what the window says of the time to come.
static NOW: LazyLock<Timestamp> = LazyLock::new(format::now);

struct Host {
    theme: Theme,
    store: MailStore,
    outbox: Outbox,
    /// The messages taken back to be changed.
    edited: Vec<OutboxId>,
    /// The accounts whose Sent was asked for.
    shown_sent: Vec<AccountId>,
    /// The drafts opened.
    opened: Vec<MessageId>,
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
        let now = format::now();
        self.store.send_now(id, now);
        self.store.ask_due(now);
    }

    fn edit_unsent(&mut self, id: OutboxId) {
        self.store.withdraw(id).expect("it was in the outbox");
        self.edited.push(id);
    }

    fn discard_unsent(&mut self, id: OutboxId) {
        self.store.withdraw(id).expect("it was in the outbox");
    }

    fn mark_sent(&mut self, id: OutboxId) {
        self.store.arrived(id).expect("filed in Sent");
    }

    fn show_sent(&mut self, account: AccountId) {
        self.shown_sent.push(account);
    }

    fn open_unsaved(&mut self, message: MessageId) {
        self.opened.push(message);
    }

    fn discard_unsaved(&mut self, message: MessageId) {
        let id = self.store.draft(message).expect("a draft").id.clone();
        self.store.discard_draft(&id, None, *NOW + Duration::from_secs(60));
    }
}

/// The sidebar's foot, as the window lays it, with the Outbox's layers over it.
fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(false, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    let foot = super::view(host, scheme, &mut layer);
    let sidebar = col().w(240.0).h_full().child(rune::el().grow(1.0)).children(foot);
    overlays(host, scheme, &mut layer);
    rune_kit::root(rune::row().w_full().h_full().child(sidebar), layer)
}

fn window(store: MailStore) -> Runtime<Host> {
    let host = Host {
        theme: Theme::ore(),
        store,
        outbox: Outbox::Closed,
        edited: Vec::new(),
        shown_sent: Vec::new(),
        opened: Vec::new(),
    };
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
    sent_with(store, subject, to, Vec::new(), failure)
}

/// The same, carrying `files`.
fn sent_with(
    store: &mut MailStore,
    subject: &str,
    to: &str,
    files: Vec<OutgoingAttachment>,
    failure: Option<Failure>,
) -> OutboxId {
    let account = store.account(fixture::WORK).expect("the work account").clone();
    let mut draft = Draft::start(DraftId::new(subject), &Prefill::default(), &account);
    draft.to = to.to_owned();
    draft.subject = subject.to_owned();
    draft.files = files;
    let stamp = Stamp { date: *NOW, unique: u128::from(store.outbox().count() as u64) };
    let Some(failure) = failure else {
        return store.queue(draft, stamp, *NOW + Duration::from_secs(5)).unwrap();
    };
    let id = store.queue(draft, stamp, *NOW).unwrap();
    assert_eq!(store.ask_due(*NOW), [id]);
    assert!(store.not_delivered(id, failure, *NOW));
    id
}

/// Sends a message about `subject` to `to` from the work account, whose server never said whether it took
/// it, and has nothing of it as Ore looks.
fn lost(store: &mut MailStore, subject: &str, to: &str) -> OutboxId {
    let id = sent(store, subject, to, None);
    let mut at = *NOW + Duration::from_secs(5);
    assert_eq!(store.ask_due(at), [id]);
    assert!(store.prepared(id, RemoteRef::new("P1"), at));
    assert!(store.not_delivered(id, Failure::Uncertain("The connection dropped.".to_owned()), at));
    while let Phase::Settling { stage, .. } = store.queued(id).unwrap().phase {
        at = stage.due().expect("the next look");
        assert_eq!(store.ask_due(at), [id]);
        assert!(store.not_settled(id, Look::Unclear(Unclear::Nothing), at));
    }
    id
}

/// Sends a message about `subject` from an Outlook account, whose server never said whether it took it:
/// Ore is to ask.
fn unsettled(store: &mut MailStore, subject: &str) -> OutboxId {
    let outlook = Account::new(AccountId(9), Provider::Microsoft(Directory::Personal), "nok@outlook.example", "Nok");
    let mut draft = Draft::start(DraftId::new(subject), &Prefill::default(), &outlook);
    draft.to = "ploy@ore.example".to_owned();
    draft.subject = subject.to_owned();
    store.add_account(outlook, Vec::new()).unwrap();
    let id = store.queue(draft, fixture::stamp(*NOW), *NOW).unwrap();
    assert_eq!(store.ask_due(*NOW), [id]);
    assert!(store.prepared(id, RemoteRef::new("D1"), *NOW));
    let lost = Failure::Uncertain("Outlook’s answer never came.".to_owned());
    assert!(store.not_delivered(id, lost, *NOW));
    id
}

/// Writes a draft about `subject` in the work account, `seconds` in, which its server refuses to
/// keep. The account keeps its drafts on its server from then on.
fn unsaved(store: &mut MailStore, subject: &str, seconds: u64) -> MessageId {
    let listing = [
        ("INBOX", MailboxRole::Inbox),
        ("[Gmail]/Drafts", MailboxRole::Drafts),
        ("[Gmail]/Sent Mail", MailboxRole::Sent),
    ]
    .map(|(name, role)| RemoteMailbox::new(RemoteMailboxId::new(name), role, name));
    store.replace_mailboxes(fixture::WORK, listing.into()).unwrap();
    let account = store.account(fixture::WORK).expect("the work account").clone();
    let mut draft = Draft::start(DraftId::new(subject), &Prefill::default(), &account);
    draft.to = "ploy@ore.example".to_owned();
    draft.subject = subject.to_owned();
    let at = *NOW + Duration::from_secs(seconds);
    let message = store.save_draft(draft, None, fixture::stamp(at)).unwrap();
    let save =
        store.claim_saves(fixture::WORK, at + Duration::from_secs(10)).into_iter().find(|save| save.message == message);
    let refusal = SaveOutcome::Refused("552 The message is too large to keep.".to_owned());
    store.answer_save(&save.expect("its upload is due"), refusal, at + Duration::from_secs(11));
    assert!(matches!(store.upload(message), Some(Upload::Refused { .. })));
    message
}

fn refused() -> Option<Failure> {
    Some(Failure::Refused("550 No such user: pim@ore.example".to_owned()))
}

fn later() -> Option<Failure> {
    Some(Failure::Later("The server didn’t answer.".to_owned()))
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
    let only_trying: Vec<Entry> = waiting(&store).into_iter().filter(|entry| entry.kind() == Kind::Trying).collect();
    assert_eq!(title(&only_trying), "3 Messages Waiting to Send");

    unsaved(&mut store, "Budget", 0);
    assert_eq!(title(&waiting(&store)), "2 Unsent Messages, 1 Draft Not Saved, 3 Messages Waiting to Send");
    unsaved(&mut store, "Agenda", 1);
    assert_eq!(title(&waiting(&store)), "2 Unsent Messages, 2 Drafts Not Saved, 3 Messages Waiting to Send");
}

#[test]
fn the_list_says_once_what_its_messages_have_in_common() {
    let mut store = store();
    sent(&mut store, "Notes", "ploy@ore.example", later());
    sent(&mut store, "Plan", "pim@ore.example", refused());
    unsaved(&mut store, "Budget", 0);
    let all = waiting(&store);
    let of = |kind: Kind| all.iter().copied().filter(|entry| entry.kind() == kind).collect::<Vec<Entry>>();

    assert!(list::summary(&of(Kind::Unsent)).starts_with("These messages weren’t sent."));
    assert!(list::summary(&of(Kind::Trying)).starts_with("These messages haven’t gone yet."));
    assert!(list::summary(&of(Kind::Unsaved)).starts_with("These drafts couldn’t be saved on the server."));
    let messages: Vec<Entry> = all.iter().copied().filter(|entry| entry.kind() != Kind::Unsaved).collect();
    let both = list::summary(&messages);
    assert!(both.starts_with("Messages that weren’t sent wait here") && both.ends_with("trying to send the others."));
    let every = list::summary(&all);
    assert!(every.starts_with(&both) && every.ends_with("kept on this computer until you open or discard them."));
}

#[test]
fn a_message_that_may_have_gone_isnt_counted_among_those_that_didnt() {
    let mut store = store();
    lost(&mut store, "Lunch", "ploy@ore.example");
    assert_eq!(title(&waiting(&store)), "1 Message to Check");
    assert!(list::summary(&waiting(&store)).starts_with("Ore can’t find out whether these messages were sent. They"));
    sent(&mut store, "Plan", "pim@ore.example", refused());
    assert_eq!(title(&waiting(&store)), "1 Unsent Message, 1 Message to Check");
    let both = list::summary(&waiting(&store));
    assert!(both.starts_with("Messages that weren’t sent, or may not have been, wait here"), "{both}");
}

#[test]
fn the_list_shows_why_each_message_hasnt_gone_unsent_first() {
    let mut store = store();
    let notes = sent(&mut store, "Notes", "Ploy Srisuk <ploy@ore.example>", later());
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");

    assert_eq!(rt.state.outbox, Outbox::Open);
    let listed: Vec<Listed> = waiting(&rt.state.store).iter().map(Entry::listed).collect();
    assert_eq!(listed, [Listed::Message(plan), Listed::Message(notes)]);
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
fn a_message_ore_is_finding_out_about_says_so_with_nothing_to_press() {
    let mut store = store();
    let notes = sent(&mut store, "Notes", "ploy@ore.example", later());
    let lease = unsettled(&mut store, "Lease");
    assert_eq!(title(&waiting(&store)), "1 Message Being Checked, 1 Message Waiting to Send");
    let mut rt = window(store);
    click(&mut rt, "outbox-button");

    let listed: Vec<Listed> = waiting(&rt.state.store).iter().map(Entry::listed).collect();
    assert_eq!(listed, [Listed::Message(lease), Listed::Message(notes)]);
    assert!(shows(&rt, "sends it again only if it didn’t go."));
    assert!(shows(&rt, "Outlook’s answer never came."));
    assert!(shows(&rt, "Checking whether it was sent…"));
    assert!(!shows(&rt, "This message may already have been sent."), "nothing for the person to look into yet");
    for button in ["send", "edit", "discard", "show-sent"] {
        assert!(!shown(&rt, &format!("outbox-{}-{button}", lease.0)), "{button}");
    }
}

/// Unlike one that was just sent, it isn't on its way, and its server may never say: the person needn't wait.
#[test]
fn a_message_its_server_cant_say_went_before_is_checked_again_or_goes_as_the_person_says() {
    let mut store = store();
    let lease = sent(&mut store, "Lease", "ploy@ore.example", Some(Failure::Untold("Backend Error".to_owned())));
    assert_eq!(title(&waiting(&store)), "1 Message Being Checked");
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    assert!(shows(&rt, "This message may already have been sent. Check Sent before sending it again."));
    assert!(shows(&rt, "Backend Error"));
    let at = rt.state.store.queued(lease).unwrap().phase.due().unwrap();
    assert!(shows(&rt, &format!("Checking again at {}.", format::time_of_day(at))));

    click(&mut rt, &format!("outbox-{}-send", lease.0));
    assert!(shows(&rt, "Send “Lease” again?"));
    assert!(rt.state.store.queued(lease).unwrap().phase.is_unsettled(), "not before the yes");
    click(&mut rt, "outbox-question-confirm");
    let phase = &rt.state.store.queued(lease).unwrap().phase;
    assert!(matches!(phase, Phase::Preparing { earlier: Earlier::Risked, .. }), "{phase:?}");
}

#[test]
fn a_message_says_how_large_the_files_it_carries_are() {
    let file = |name: &str, size: usize| OutgoingAttachment {
        name: name.to_owned(),
        mime_type: "video/quicktime".to_owned(),
        data: vec![0; size].into(),
    };
    let mut store = store();
    let bare = sent(&mut store, "Quarterly plan", "pim@ore.example", refused());
    let one = sent_with(&mut store, "Site visit", "ploy@ore.example", vec![file("a.mov", 2_400_000)], refused());
    let two = vec![file("a.mov", 2_400_000), file("b.mov", 800_000)];
    let two = sent_with(&mut store, "Site visits", "ploy@ore.example", two, later());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");

    assert!(!shown(&rt, &format!("outbox-{}-files", bare.0)));
    for (id, count, size) in [(one, "1 file", "2.4 MB"), (two, "2 files", "3.2 MB")] {
        let row = format!("outbox-{}-files/", id.0);
        let says: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|element| element.path.contains(&row))
            .filter_map(|element| element.label.or(element.text))
            .collect();
        assert_eq!(says, [count, size]);
    }
}

#[test]
fn sending_again_puts_the_message_on_its_way_with_nothing_to_press() {
    let mut store = store();
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-{}-send", plan.0));

    assert_eq!(
        rt.state.store.queued(plan).unwrap().phase,
        Phase::Preparing { tries: 2, earlier: Earlier::Unsent, left: Left::Nothing }
    );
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
fn a_message_tried_again_while_the_person_is_asked_about_it_takes_the_question_with_it() {
    let mut store = store();
    let notes = sent(&mut store, "Notes", "Ploy Srisuk <ploy@ore.example>", later());
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-{}-discard", notes.0));
    assert!(shows(&rt, "Discard “Notes”?"));

    rt.update(|host, _| {
        assert_eq!(host.store.ask_due(*NOW + Duration::from_secs(60)), [notes], "its next try");
        assert!(refresh(host));
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.outbox, Outbox::Open, "a yes would discard nothing: it may be going already");
}

#[test]
fn a_message_that_may_have_arrived_says_so_and_asks_before_going_again() {
    let mut store = store();
    let lost = lost(&mut store, "Contract", "ploy@ore.example");
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    assert!(shows(&rt, "This message may already have been sent. Check Sent before sending it again."));
    assert!(shows(&rt, "Send Again…"));

    click(&mut rt, &format!("outbox-{}-send", lost.0));
    assert!(shows(&rt, "Send “Contract” again?"));
    assert!(matches!(rt.state.store.queued(lost).unwrap().phase, Phase::Unsent { .. }), "not before the yes");
    click(&mut rt, "outbox-question-confirm");
    assert!(matches!(
        rt.state.store.queued(lost).unwrap().phase,
        Phase::Preparing { tries: 2, earlier: Earlier::Risked, .. }
    ));
    assert_eq!(rt.state.outbox, Outbox::Open);
}

#[test]
fn a_message_whose_server_keeps_no_copy_can_be_marked_as_sent() {
    let mut store = store();
    let account = store.account(fixture::PERSONAL).expect("the personal account").clone();
    let mut draft = Draft::start(DraftId::new("Lease"), &Prefill::default(), &account);
    draft.to = "ploy@ore.example".to_owned();
    draft.subject = "Lease".to_owned();
    let lost = store.queue(draft, fixture::stamp(*NOW), *NOW).unwrap();
    store.ask_due(*NOW);
    store.not_delivered(lost, Failure::Uncertain("The connection dropped.".to_owned()), *NOW);
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    assert!(shows(&rt, "This message may already have been sent, and its server kept no copy to check."));
    assert!(!shown(&rt, &format!("outbox-{}-show-sent", lost.0)), "Sent would say nothing");
    click(&mut rt, &format!("outbox-{}-send", lost.0));
    assert!(shows(&rt, "its server kept no copy to check. Sending it again could deliver it twice."));
    click(&mut rt, "outbox-question-cancel");

    click(&mut rt, &format!("outbox-{}-mark-sent", lost.0));
    assert!(rt.state.store.queued(lost).is_none());
    assert_eq!(rt.state.outbox, Outbox::Closed, "nothing waits any more");
    let sent = rt.state.store.messages_in(ore_core::Scope::Mailbox(fixture::PERSONAL_SENT));
    assert!(sent.iter().any(|id| rt.state.store.message(*id).is_some_and(|message| message.subject == "Lease")));
}

#[test]
fn a_message_that_may_have_arrived_still_says_so_while_it_is_tried_again() {
    let mut store = store();
    let lost = lost(&mut store, "Contract", "ploy@ore.example");
    let now = *NOW + Duration::from_secs(3_600);
    assert!(store.send_now(lost, now));
    assert_eq!(store.ask_due(now), [lost]);
    store.not_delivered(lost, later().unwrap(), now);
    assert!(matches!(store.queued(lost).unwrap().phase, Phase::Retrying { earlier: Earlier::Risked, .. }));
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    assert!(shows(&rt, "This message may already have been sent. Check Sent before sending it again."));
    assert!(shown(&rt, &format!("outbox-{}-show-sent", lost.0)), "before Edit makes another of it");
    assert!(shows(&rt, "Trying again at"));
}

#[test]
fn show_sent_and_edit_take_the_person_elsewhere() {
    let mut store = store();
    let lost = lost(&mut store, "Contract", "ploy@ore.example");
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
    assert_eq!(rt.state.outbox, Outbox::Asking(Question::Discard(Listed::Message(notes))));

    // Its next try goes through while the person reads the question.
    let next = match rt.state.store.queued(notes).unwrap().phase {
        Phase::Retrying { at, .. } => at,
        ref phase => panic!("retrying: {phase:?}"),
    };
    rt.update(|host, _| {
        assert_eq!(host.store.ask_due(next), [notes]);
        let receipt = Receipt { message_id: "notes@ore.example".to_owned(), kept_as: None };
        host.store.delivered(notes, &receipt, next);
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

#[test]
fn a_draft_its_server_refused_waits_with_why_after_the_unsent_and_before_the_trying() {
    let mut store = store();
    let notes = sent(&mut store, "Notes", "ploy@ore.example", later());
    let budget = unsaved(&mut store, "Budget", 0);
    let agenda = unsaved(&mut store, "Agenda", 60);
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let listed: Vec<Listed> = waiting(&store).iter().map(Entry::listed).collect();
    let drafts = [Listed::Draft(agenda), Listed::Draft(budget)];
    assert_eq!(listed, [&[Listed::Message(plan)][..], &drafts, &[Listed::Message(notes)]].concat(), "newest first");

    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    assert!(shows(&rt, "552 The message is too large to keep."));
    assert!(shows(&rt, "Drafts that couldn’t be saved on the server are kept on this computer"));
    assert!(shown(&rt, &format!("outbox-draft-{}-open", budget.0)));
    assert!(shown(&rt, &format!("outbox-draft-{}-discard", budget.0)));
}

#[test]
fn a_draft_alone_warns_from_the_button() {
    let mut store = store();
    unsaved(&mut store, "Budget", 0);
    let rt = window(store);
    let button = rt.elements().into_iter().find(|element| element.key.as_deref() == Some("outbox-button"));
    assert_eq!(button.expect("the Outbox's button shows").label.as_deref(), Some("1 Draft Not Saved"));
    assert!(shows(&rt, "1 Draft Not Saved"));
}

#[test]
fn opening_a_draft_refused_closes_the_list_and_leaves_it_waiting_until_it_is_saved_again() {
    let mut store = store();
    let budget = unsaved(&mut store, "Budget", 0);
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-draft-{}-open", budget.0));

    assert_eq!(rt.state.opened, [budget]);
    assert_eq!(rt.state.outbox, Outbox::Closed);
    assert!(shown(&rt, "outbox-button"), "it waits until it is saved again");
}

#[test]
fn discarding_a_draft_refused_says_what_goes_and_lets_it_go() {
    let mut store = store();
    let budget = unsaved(&mut store, "Budget", 0);
    let mut rt = window(store);
    click(&mut rt, "outbox-button");
    click(&mut rt, &format!("outbox-draft-{}-discard", budget.0));
    assert_eq!(rt.state.outbox, Outbox::Asking(Question::Discard(Listed::Draft(budget))));
    assert!(shows(&rt, "Discard “Budget”?"));
    assert!(shows(&rt, "It isn’t on the server, and it can’t be recovered."));

    click(&mut rt, "outbox-question-confirm");
    assert_eq!(rt.state.store.draft(budget), None);
    assert_eq!(rt.state.outbox, Outbox::Closed);
    assert!(!shown(&rt, "outbox-button"));
}

/// Schedules a message about `subject` from the work account, to go `seconds` in.
fn scheduled(store: &mut MailStore, subject: &str, seconds: u64) -> OutboxId {
    let account = store.account(fixture::WORK).expect("the work account").clone();
    let mut draft = Draft::start(DraftId::new(subject), &Prefill::default(), &account);
    draft.to = "ploy@ore.example".to_owned();
    draft.subject = subject.to_owned();
    let stamp = Stamp { date: *NOW, unique: u128::from(store.outbox().count() as u64) };
    store.schedule(draft, stamp, *NOW + Duration::from_secs(seconds)).unwrap()
}

#[test]
fn scheduled_messages_are_listed_last_the_soonest_first() {
    let mut store = store();
    let later = scheduled(&mut store, "Later", 7200);
    let sooner = scheduled(&mut store, "Sooner", 3600);
    assert_eq!(title(&waiting(&store)), "2 Scheduled Messages");
    let plan = sent(&mut store, "Plan", "pim@ore.example", refused());
    let listed: Vec<Listed> = waiting(&store).iter().map(Entry::listed).collect();
    assert_eq!(listed, [Listed::Message(plan), Listed::Message(sooner), Listed::Message(later)]);
    assert_eq!(title(&waiting(&store)), "1 Unsent Message, 2 Scheduled Messages");
    assert!(list::summary(&waiting(&store)).ends_with("or as soon as it opens after."));
}

#[test]
fn a_scheduled_message_says_when_it_goes_and_can_go_now_or_be_changed() {
    let mut store = store();
    let soon = scheduled(&mut store, "Soon", 3600);
    let edited = scheduled(&mut store, "Edited", 7200);
    let mut rt = window(store);
    assert!(shows(&rt, "2 Scheduled Messages"));
    click(&mut rt, "outbox-button");
    let at = *NOW + Duration::from_secs(3600);
    assert!(shows(&rt, &format!("Sends {}.", format::coming(at, format::now()))));
    assert!(shows(&rt, "Send Now"));

    click(&mut rt, &format!("outbox-{}-send", soon.0));
    assert_eq!(
        rt.state.store.queued(soon).unwrap().phase,
        Phase::Preparing { tries: 1, earlier: Earlier::Unsent, left: Left::Nothing }
    );
    click(&mut rt, &format!("outbox-{}-edit", edited.0));
    assert_eq!(rt.state.edited, [edited]);
    assert!(!shown(&rt, "outbox-button"), "nothing waits for the person, or for a time");
}
