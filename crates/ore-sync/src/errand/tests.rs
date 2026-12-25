//! Mail sent through Outlook, end to end: the outbox, the store and its disk on one side, Graph in
//! memory on the other, and between them the errands, run in turn as the account's worker would.
//! Whatever fails on the way, and wherever Ore ends, a message goes once.

mod smtp;

use std::sync::Arc;

use ore_core::{
    Account, Changes, Directory, Draft, DraftId, Flags, MailboxRole, OutgoingAttachment, Prefill, Provider, Scope,
    fixture,
};
use ore_net::FetchError;
use ore_store::Database;

use super::*;
use crate::graph::testing::{Copy, Failure, Graph, Pace, UPLOADS, account, message};
use crate::{Kept, Syncing, run};

const ACCOUNT: AccountId = AccountId(1);
/// The Message-ID of the message in the Inbox, which what is sent answers.
const ANSWERED: &str = "noon@example.com";

/// Two days on: whatever moves by the clock has long done so.
const LATER: Timestamp = Timestamp::constant(1_796_600_000 + 172_800, 0);

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_600_000 + second).unwrap()
}

/// Where Ore ends as an errand is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// Once the disk has the message as the errand is for, before the server is asked.
    Before,
    /// Once the server was asked, before what came of it is kept.
    After,
}

/// Ore, with an Outlook account.
struct Ore {
    graph: Arc<Graph>,
    store: MailStore,
    /// What was given to the disk to keep, in order.
    saved: Vec<Changes>,
    now: Timestamp,
    /// When Outlook sends what it took on and put off.
    delivers: Timestamp,
    /// How many errands were run.
    errands: usize,
    /// The errand Ore ends at, by its number, and where.
    ends: Option<(usize, End)>,
}

impl Ore {
    /// Ore opened at 0, in step with `graph`, which has a message in its Inbox.
    fn new(graph: Arc<Graph>) -> Self {
        graph.put(&message("Ploy <ploy@example.com>", "Noon?", ANSWERED), "f-inbox", at(-100));
        let mut store = MailStore::new();
        let provider = Provider::Microsoft(Directory::Organization);
        store.add_account(Account::new(ACCOUNT, provider, "me@outlook.com", "Me"), Vec::new()).unwrap();
        let mut ore = Self { graph, store, saved: Vec::new(), now: at(0), delivers: at(0), errands: 0, ends: None };
        ore.sync();
        ore
    }

    /// Reads all the account has, as it stands now.
    fn sync(&mut self) {
        let mut session = account(&self.graph).session();
        let mut syncing = Syncing::new(ACCOUNT, self.now);
        let mut job = syncing.wake(&mut self.store, self.now);
        while let Some(next) = job {
            job = syncing.finished(&mut self.store, run(&mut session, next), self.now).job;
        }
        self.save();
    }

    fn save(&mut self) {
        self.saved.push(self.store.take_changes());
    }

    /// Ore ends as it stands on its disk, and opens again.
    fn reopen(&mut self) {
        let mut disk = Database::in_memory().unwrap();
        self.saved.iter().for_each(|changes| disk.save(changes).unwrap());
        self.store = disk.load().unwrap();
    }

    /// Answers the message in the Inbox, with `files`, not held to be taken back.
    fn send(&mut self, files: Vec<OutgoingAttachment>) -> OutboxId {
        let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), self.store.account(ACCOUNT).unwrap());
        draft.to = "ploy@example.com".to_owned();
        draft.subject = "Re: Noon?".to_owned();
        draft.text = "Noon it is.".to_owned();
        draft.in_reply_to = Some(ANSWERED.to_owned());
        draft.files = files;
        self.store.queue(draft, fixture::stamp(self.now), self.now).unwrap()
    }

    /// Runs what is due now, and what follows from it at once.
    fn work(&mut self) {
        let mut due = self.store.send_due(self.now);
        due.extend(self.store.clear_due(self.now));
        while !due.is_empty() {
            self.save();
            let mut next = Vec::new();
            for id in due {
                match self.ask(id) {
                    Some(Upshot::Goes) => next.push(id),
                    Some(_) => {}
                    None => return,
                }
            }
            due = next;
        }
        self.save();
    }

    /// Runs the errand of message `id`, and keeps what came of it: none when Ore ended there, and
    /// opened again.
    fn ask(&mut self, id: OutboxId) -> Option<Upshot> {
        let Some(errand) = Errand::of(&self.store, id) else { return Some(Upshot::Settled) };
        self.errands += 1;
        let ends = |end| self.ends == Some((self.errands, end));
        if ends(End::Before) {
            self.reopen();
            return None;
        }
        let report = errand.map_or_else(|report| report, |errand| errand.run(&mut account(&self.graph).transport()));
        if ends(End::After) {
            self.reopen();
            return None;
        }
        Some(report.keep(&mut self.store, self.now))
    }

    /// Lets time pass until something is due by the clock: whether anything is within two days.
    fn wait(&mut self) -> bool {
        let Some(due) = self.store.outbox_due().filter(|due| *due < LATER) else { return false };
        self.now = self.now.max(due);
        if self.delivers <= self.now {
            self.graph.deliver();
        }
        true
    }

    /// Does all that comes due, for as long as anything does.
    fn go_on(&mut self) {
        while self.wait() {
            self.work();
        }
    }

    fn phase(&self) -> Phase {
        self.store.outbox().next().expect("a message in the outbox").phase.clone()
    }

    fn shown_in(&self, role: MailboxRole) -> usize {
        let mailbox = self.store.mailbox_with_role(ACCOUNT, role).unwrap().id;
        self.store.messages_in(Scope::Mailbox(mailbox)).len()
    }

    /// The message answered is marked so, and what was sent went once: nothing of it is left to do,
    /// neither here nor on Outlook, and Sent has it once.
    fn went_once(&mut self, how: &str) {
        let answered = self.store.identified(ACCOUNT, ANSWERED).all(|message| message.flags.contains(Flags::ANSWERED));
        assert!(answered, "{how}");
        assert_eq!(self.store.outbox().count(), 0, "{how}: {:?}", self.store.outbox().next());
        assert_eq!(self.store.leftovers().count(), 0, "{how}");
        assert_eq!(self.shown_in(MailboxRole::Sent), 1, "as it went: {how}");
        self.graph.deliver();
        assert_eq!(self.graph.sent().len(), 1, "sent once: {how}");
        assert_eq!(self.graph.ids_in("f-drafts"), [""; 0], "{how}");
        assert_eq!(self.graph.ids_in("f-sentitems").len(), 1, "{how}");
        self.now = LATER;
        self.sync();
        self.sync();
        assert_eq!((self.shown_in(MailboxRole::Sent), self.shown_in(MailboxRole::Drafts)), (1, 0), "synced: {how}");
    }
}

/// A file no request carries.
fn large() -> OutgoingAttachment {
    let data = vec![b'a'; 3_200_000].into();
    OutgoingAttachment { name: "large.pdf".to_owned(), mime_type: "application/pdf".to_owned(), data }
}

/// Everything that keeps an answer from coming, or says it will do better later.
fn failures() -> Vec<(&'static str, Failure)> {
    let unanswered = || Failure::cut_off(FetchError::Unanswered("reset".to_owned()));
    vec![
        ("429", Failure::refusing(429, "ApplicationThrottled").retry_after(1)),
        ("503, saying when", Failure::refusing(503, "ServiceUnavailable").retry_after(1)),
        ("503", Failure::refusing(503, "ServiceUnavailable")),
        ("503, though done", Failure::refusing(503, "ServiceUnavailable").though_done()),
        ("500", Failure::refusing(500, "InternalServerError")),
        ("500, though done", Failure::refusing(500, "InternalServerError").though_done()),
        ("never reached", Failure::cut_off(FetchError::Unreachable("offline".to_owned()))),
        ("cut before", unanswered()),
        ("cut after", unanswered().though_done()),
        ("a page in its place", Failure::page(200)),
    ]
}

/// How Outlook may send what it took on: when it does, and what it files in Sent.
fn ways() -> Vec<(Pace, Copy, i64)> {
    let paces = [
        (Pace::AtOnce, 0),
        (Pace::Later { marked: false }, 30),
        (Pace::Later { marked: true }, 3_600),
        (Pace::OutOfSight, 300),
    ];
    let copies = [Copy::Alike, Copy::Renamed, Copy::Anew];
    paces.into_iter().flat_map(|(pace, by)| copies.map(|copy| (pace, copy, by))).collect()
}

/// An Outlook that sends as one of the [`ways`].
fn sending_as((pace, copy, by): (Pace, Copy, i64)) -> Ore {
    let graph = Graph::new();
    graph.send_at(pace);
    graph.file_copies(copy);
    graph.answer_sparingly();
    Ore { delivers: at(by), ..Ore::new(graph) }
}

#[test]
fn a_message_goes_once_whatever_fails_at_whichever_step() {
    // The draft made or looked for, the draft sent, and the draft looked at, sent or deleted.
    for step in ["/me/mailFolders/drafts/messages", "/send", "/me/messages/"] {
        for (what, failure) in failures() {
            for times in [1, 9] {
                for way in ways() {
                    let how = format!("{what} at {step}, {times} times, {way:?}");
                    let mut ore = sending_as(way);
                    ore.graph.send_twice();
                    ore.graph.fail(failure.clone().at(step).times(times));
                    ore.send(Vec::new());
                    ore.go_on();
                    ore.went_once(&how);
                }
            }
        }
    }
}

#[test]
fn a_large_message_goes_once_whatever_fails_as_its_file_is_added() {
    for step in ["/attachments", UPLOADS] {
        for (what, failure) in failures() {
            for times in [1, 5] {
                let mut ore = Ore::new(Graph::new());
                ore.graph.fail(failure.clone().at(step).times(times));
                ore.send(vec![large()]);
                ore.go_on();
                let files: Vec<usize> = ore.graph.sent().iter().map(|sent| sent.files.len()).collect();
                assert_eq!(files, [1], "whole: {what} at {step}, {times} times");
                ore.went_once(&format!("{what} at {step}, {times} times"));
            }
        }
    }
}

#[test]
fn a_message_goes_once_wherever_ore_ends_and_opens_again() {
    for way in ways() {
        for answered in [true, false] {
            for errand in 1..=6 {
                for end in [End::Before, End::After] {
                    let how = format!("ended {end:?} errand {errand}, answered {answered}, {way:?}");
                    let mut ore = sending_as(way);
                    if !answered {
                        let lost = Failure::cut_off(FetchError::Unanswered("reset".to_owned()));
                        ore.graph.fail(lost.at("/send").times(1).though_done());
                    }
                    ore.ends = Some((errand, end));
                    ore.send(Vec::new());
                    ore.go_on();
                    ore.went_once(&how);
                }
            }
        }
    }
}

#[test]
fn a_message_goes_once_though_ore_syncs_at_every_moment_of_it() {
    for way in ways() {
        for lost in [None, Some("/send"), Some("/me/mailFolders/drafts/messages")] {
            let how = format!("lost at {lost:?}, {way:?}");
            let mut ore = sending_as(way);
            ore.send(Vec::new());
            if let Some(step) = lost {
                let lost = Failure::cut_off(FetchError::Unanswered("reset".to_owned()));
                ore.graph.fail(lost.at(step).times(1).though_done());
            }
            while ore.wait() {
                let mut due = ore.store.send_due(ore.now);
                while let Some(id) = due.pop() {
                    if ore.ask(id) == Some(Upshot::Goes) {
                        due.push(id);
                    }
                    ore.sync();
                    assert_eq!(ore.shown_in(MailboxRole::Drafts), 0, "never one of the person’s: {how}");
                    assert!(ore.shown_in(MailboxRole::Sent) <= 1, "{how}");
                }
                ore.work();
            }
            ore.went_once(&how);
        }
    }
}

#[test]
fn a_message_outlook_lost_goes_again_as_the_same_draft() {
    let mut ore = Ore::new(Graph::new());
    ore.graph.fail(Failure::cut_off(FetchError::Unanswered("reset".to_owned())).at("/send").times(1));
    ore.send(Vec::new());
    ore.work();
    let Phase::Settling { draft, .. } = ore.phase() else { panic!("asked after: {:?}", ore.phase()) };
    ore.go_on();
    assert!(ore.now < at(120), "within two minutes: {}", ore.now);
    ore.went_once("lost on its way there");
    assert_eq!(ore.graph.ids_in("f-sentitems"), [draft.as_str()]);
}

#[test]
fn a_message_found_nowhere_waits_for_the_person_and_sending_it_again_looks_first() {
    let graph = Graph::new();
    graph.send_at(Pace::OutOfSight);
    graph.fail(Failure::cut_off(FetchError::Unanswered("reset".to_owned())).at("/send").times(1).though_done());
    let mut ore = Ore { delivers: LATER, ..Ore::new(graph) };
    let id = ore.send(Vec::new());
    ore.go_on();
    assert!(matches!(ore.phase(), Phase::Unsent { maybe_sent: true, .. }), "{:?}", ore.phase());

    ore.graph.deliver();
    assert!(ore.store.send_now(id, ore.now));
    ore.save();
    assert_eq!(ore.ask(id), Some(Upshot::Settled), "it had gone");
    ore.went_once("sent again by the person");
}

#[test]
fn a_message_outlook_wont_send_says_why_leaves_no_draft_and_goes_once_it_may() {
    let mut ore = Ore::new(Graph::new());
    ore.graph.fail(Failure::refusing(400, "ErrorInvalidRecipients").at("/send").times(1));
    let id = ore.send(Vec::new());
    ore.go_on();
    let refused = Phase::Unsent { tries: 1, error: "detail".to_owned(), maybe_sent: false, left: Left::Nothing };
    assert_eq!(ore.phase(), refused);
    assert_eq!(ore.graph.ids_in("f-drafts"), [""; 0]);

    assert!(ore.store.send_now(id, ore.now));
    ore.save();
    let Some(Ok(Errand { ask: Ask::Prepare { left, .. }, .. })) = Errand::of(&ore.store, id) else { panic!() };
    assert_eq!(left, Left::Unnamed, "looked for all the same, for it never to go twice");
    assert_eq!(ore.ask(id), Some(Upshot::Goes));
    ore.ask(id);
    ore.went_once("sent again by the person");
}

#[test]
fn a_message_withdrawn_takes_its_draft_with_it() {
    let mut ore = Ore::new(Graph::new());
    ore.graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).at("/send"));
    let id = ore.send(Vec::new());
    ore.work();
    assert_eq!(ore.graph.ids_in("f-drafts").len(), 1, "ready to be tried again");

    ore.store.withdraw(id).expect("the person throws it away");
    ore.graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).times(2));
    ore.go_on();
    assert_eq!(ore.graph.ids_in("f-drafts"), [""; 0]);
    assert_eq!((ore.store.leftovers().count(), ore.graph.sent().len()), (0, 0));
}

#[test]
fn a_problem_of_ores_on_the_way_is_taken_for_what_it_may_have_come_to() {
    let mut ore = Ore::new(Graph::new());
    let id = ore.send(Vec::new());
    ore.store.send_due(ore.now);
    let preparing = Errand::of(&ore.store, id).unwrap().unwrap();
    let mut store = ore.store.clone();
    assert_eq!(preparing.lost().keep(&mut store, ore.now), Upshot::Waits);
    let phase = store.queued(id).unwrap().phase.clone();
    assert!(matches!(phase, Phase::Unsent { maybe_sent: false, left: Left::Unnamed, .. }), "{phase:?}");

    assert_eq!(ore.ask(id), Some(Upshot::Goes));
    let sending = Errand::of(&ore.store, id).unwrap().unwrap();
    assert_eq!(sending.lost().keep(&mut ore.store, ore.now), Upshot::Waits);
    assert!(matches!(ore.phase(), Phase::Settling { .. }), "{:?}", ore.phase());
}

#[test]
fn only_what_a_sync_would_find_something_of_is_news() {
    let mut ore = Ore::new(Graph::new());
    let id = ore.send(Vec::new());
    ore.store.send_due(ore.now);
    let preparing = Errand::of(&ore.store, id).unwrap().unwrap();
    assert!(preparing.failed(ServerError::NoCredentials).is_news(), "for the person to sign in");
    assert!(!preparing.failed(ServerError::Unavailable("offline".to_owned())).is_news());
    let ready = preparing.run(&mut account(&ore.graph).transport());
    assert!(!ready.is_news(), "it is yet to go");
    assert_eq!(ready.keep(&mut ore.store, ore.now), Upshot::Goes);
    let sending = Errand::of(&ore.store, id).unwrap().unwrap();
    assert!(sending.run(&mut account(&ore.graph).transport()).is_news(), "its copy is in Sent");
}
