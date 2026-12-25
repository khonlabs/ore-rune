//! Mail sent through Outlook, Graph in memory.

use std::sync::Arc;

use ore_core::Directory;
use ore_net::{FetchError, Method};

use super::chance::{Chancy, Dice, PLAYS, by_chance};
use super::wire::{Wire, breaks_at_each_request};
use super::*;
use crate::graph::testing::{Copy, Failure, Graph, Pace, UPLOADS, account, account_over};
use crate::quota::testing::Stopwatch;

/// An account on Outlook.
struct Outlook {
    graph: Arc<Graph>,
    wire: Arc<Wire>,
    /// When it sends what it took on and put off.
    delivers: Timestamp,
    /// Whether it sends at once what it takes on, and under the Message-ID it was made ready with.
    tells: bool,
}

impl Outlook {
    fn new(graph: Arc<Graph>) -> Self {
        Self { wire: Wire::to(graph.clone()), graph, delivers: at(0), tells: true }
    }
}

impl World for Outlook {
    fn provider(&self) -> (Provider, &str) {
        (Provider::Microsoft(Directory::Organization), "me@outlook.com")
    }

    fn arrives(&mut self, source: &[u8], at: Timestamp) {
        self.graph.put(source, "f-inbox", at);
    }

    fn session(&self) -> Box<dyn Session> {
        Box::new(account(&self.graph).session())
    }

    fn transport(&self) -> Box<dyn Transport> {
        Box::new(account_over(self.wire.clone(), Stopwatch::new()).transport())
    }

    fn pass(&mut self, now: Timestamp) {
        if self.delivers <= now {
            self.graph.deliver();
        }
    }

    fn closed_ore(&mut self) -> bool {
        self.wire.closed_ore()
    }

    fn sent_once(&mut self, how: &str) {
        assert_eq!(self.graph.sent().len(), 1, "sent once: {how}");
        assert_eq!(self.graph.ids_in("f-drafts"), [""; 0], "{how}");
        assert_eq!(self.graph.ids_in("f-sentitems").len(), 1, "{how}");
    }
}

/// Ore, with an account on the Outlook that `graph` is.
fn on(graph: Arc<Graph>) -> Ore<Outlook> {
    Ore::new(Outlook::new(graph))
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
fn sending_as((pace, copy, by): (Pace, Copy, i64)) -> Ore<Outlook> {
    let graph = Graph::new();
    graph.send_at(pace);
    graph.file_copies(copy);
    graph.answer_sparingly();
    let tells = matches!((pace, copy), (Pace::AtOnce, Copy::Alike | Copy::Anew));
    Ore::new(Outlook { delivers: at(by), tells, ..Outlook::new(graph) })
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
                    ore.world.graph.send_twice();
                    ore.world.graph.fail(failure.clone().at(step).times(times));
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
                let mut ore = on(Graph::new());
                ore.world.graph.fail(failure.clone().at(step).times(times));
                ore.send(vec![large()]);
                ore.go_on();
                let files: Vec<usize> = ore.world.graph.sent().iter().map(|sent| sent.files.len()).collect();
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
            let opens = || {
                let ore = sending_as(way);
                if !answered {
                    let lost = Failure::cut_off(FetchError::Unanswered("reset".to_owned()));
                    ore.world.graph.fail(lost.at("/send").times(1).though_done());
                }
                ore
            };
            ends_at_each_errand(opens, |mut ore, how| {
                ore.went_once(&format!("{how}, answered {answered}, {way:?}"));
            });
        }
    }
}

#[test]
fn a_message_goes_once_though_the_person_renames_themselves_between_its_tries() {
    for way in ways() {
        for (what, failure) in failures() {
            let opens = || {
                let ore = sending_as(way);
                ore.world.graph.fail(failure.clone().at("/send").times(2));
                ore
            };
            renames_before_each_errand(opens, |mut ore, how| ore.went_once(&format!("{how}, {what}, {way:?}")));
        }
    }
}

#[test]
fn a_message_goes_once_whichever_request_fails_and_closes_ore() {
    for way in ways() {
        let opens = || sending_as(way);
        breaks_at_each_request(
            opens,
            |outlook| &outlook.wire,
            |mut ore, how| ore.went_once(&format!("{how}, {way:?}")),
        );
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
                ore.world.graph.fail(lost.at(step).times(1).though_done());
            }
            while ore.wait() {
                let mut due = ore.store.ask_due(ore.now);
                while let Some(id) = due.pop() {
                    if ore.ask(id) == Upshot::Goes {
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
    let mut ore = on(Graph::new());
    ore.world.graph.fail(Failure::cut_off(FetchError::Unanswered("reset".to_owned())).at("/send").times(1));
    ore.send(Vec::new());
    ore.work();
    let Some(Phase::Settling { name: Some(draft), .. }) = ore.phase() else { panic!("asked after: {:?}", ore.phase()) };
    ore.go_on();
    assert!(ore.now < at(120), "within two minutes: {}", ore.now);
    ore.went_once("lost on its way there");
    assert_eq!(ore.world.graph.ids_in("f-sentitems"), [draft.as_str()]);
}

#[test]
fn a_message_whose_draft_is_deleted_elsewhere_before_it_was_to_be_sent_goes_as_another() {
    let mut ore = on(Graph::new());
    let id = ore.send(Vec::new());
    ore.now = ore.store.outbox_due().unwrap();
    assert_eq!(ore.store.ask_due(ore.now), [id]);
    assert_eq!(ore.ask(id), Upshot::Goes);
    let draft = ore.phase().unwrap().name().unwrap().clone();
    ore.world.graph.purge(draft.as_str());

    ore.ask(id);
    assert!(matches!(ore.phase(), Some(Phase::Retrying { earlier: Earlier::Unsent, .. })), "{:?}", ore.phase());
    ore.go_on();
    assert!(ore.now < at(60), "within a minute: {}", ore.now);
    ore.went_once("deleted elsewhere");
}

/// A message Outlook took on out of sight, its answer lost, which is found nowhere for as long as it is
/// looked for: it waits for the person.
fn found_nowhere() -> (Ore<Outlook>, OutboxId) {
    let graph = Graph::new();
    graph.send_at(Pace::OutOfSight);
    graph.fail(Failure::cut_off(FetchError::Unanswered("reset".to_owned())).at("/send").times(1).though_done());
    let mut ore = Ore::new(Outlook { delivers: LATER, ..Outlook::new(graph) });
    let id = ore.send(Vec::new());
    ore.go_on();
    assert!(matches!(ore.phase(), Some(Phase::Unsent { maybe_sent: true, .. })), "{:?}", ore.phase());
    (ore, id)
}

#[test]
fn a_message_found_nowhere_waits_for_the_person_and_sending_it_again_looks_first() {
    let (mut ore, id) = found_nowhere();
    ore.world.graph.deliver();
    assert!(ore.store.send_now(id, ore.now));
    assert_eq!(ore.store.ask_due(ore.now), [id]);
    assert_eq!(ore.ask(id), Upshot::Settled, "it had gone");
    ore.went_once("sent again by the person");
}

/// What is being asked for a message sent again as a sync lists the copy that went at first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asking {
    /// Nothing yet: its server is to be, once the disk has the message so.
    ToHaveItReady,
    /// To have it ready, as another draft.
    ForAnotherDraft,
    /// To send that draft, which never gets there.
    ToSendThatDraft,
}

#[test]
fn a_message_found_to_have_gone_as_it_is_tried_again_leaves_no_draft() {
    for asking in [Asking::ToHaveItReady, Asking::ForAnotherDraft, Asking::ToSendThatDraft] {
        let (mut ore, id) = found_nowhere();
        assert!(ore.store.send_now(id, ore.now));
        assert_eq!(ore.store.ask_due(ore.now), [id]);
        if asking == Asking::ToSendThatDraft {
            assert_eq!(ore.ask(id), Upshot::Goes);
            let offline = Failure::cut_off(FetchError::Unreachable("offline".to_owned()));
            ore.world.graph.fail(offline.at("/send").times(1));
        }
        let asks = |ore: &Ore<Outlook>| {
            let errand = Errand::of(&ore.store, id).expect("its server’s answer is awaited");
            errand.unwrap_or_else(|report| panic!("{report:?}")).run(&mut *ore.world.transport())
        };
        let came = (asking != Asking::ToHaveItReady).then(|| asks(&ore));

        ore.world.graph.deliver();
        ore.sync();
        assert_eq!(ore.phase(), None, "it had gone: {asking:?}");
        assert_eq!(ore.store.ask_due(ore.now), [], "one thing at a time: {asking:?}");
        let came = came.unwrap_or_else(|| Errand::of(&ore.store, id).unwrap().expect_err("nothing to ask any more"));
        assert_eq!(came.keep(&mut ore.store, ore.now), Upshot::Settled);
        ore.save();
        ore.work();
        ore.went_once(&format!("{asking:?}"));
    }
}

#[test]
fn a_message_outlook_wont_send_says_why_leaves_no_draft_and_goes_once_it_may() {
    let mut ore = on(Graph::new());
    ore.world.graph.fail(Failure::refusing(400, "ErrorInvalidRecipients").at("/send").times(1));
    let id = ore.send(Vec::new());
    ore.go_on();
    let refused = Phase::Unsent { tries: 1, error: "detail.".to_owned(), maybe_sent: false, left: Left::Nothing };
    assert_eq!(ore.phase(), Some(refused));
    assert_eq!(ore.world.graph.ids_in("f-drafts"), [""; 0]);

    assert!(ore.store.send_now(id, ore.now));
    assert_eq!(ore.store.ask_due(ore.now), [id]);
    let Some(Ok(Errand { ask: Ask::Prepare { left, .. }, .. })) = Errand::of(&ore.store, id) else { panic!() };
    assert_eq!(left, Left::Unnamed, "looked for all the same, for it never to go twice");
    assert_eq!(ore.ask(id), Upshot::Goes);
    ore.ask(id);
    ore.went_once("sent again by the person");
}

#[test]
fn a_message_withdrawn_takes_its_draft_with_it() {
    let mut ore = on(Graph::new());
    ore.world.graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).at("/send"));
    let id = ore.send(Vec::new());
    ore.work();
    assert_eq!(ore.world.graph.ids_in("f-drafts").len(), 1, "ready to be tried again");

    ore.store.withdraw(id).expect("the person throws it away");
    ore.world.graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).times(2));
    ore.go_on();
    assert_eq!(ore.world.graph.ids_in("f-drafts"), [""; 0]);
    assert_eq!((ore.store.leftovers().count(), ore.world.graph.sent().len()), (0, 0));
}

#[test]
fn a_problem_of_ores_on_the_way_is_taken_for_what_it_may_have_come_to() {
    let mut ore = on(Graph::new());
    let id = ore.send(Vec::new());
    ore.store.ask_due(ore.now);
    let preparing = Errand::of(&ore.store, id).unwrap().unwrap();
    let mut store = ore.store.clone();
    assert_eq!(preparing.lost().keep(&mut store, ore.now), Upshot::Waits);
    let phase = store.queued(id).unwrap().phase.clone();
    assert!(matches!(phase, Phase::Unsent { maybe_sent: false, left: Left::Unnamed, .. }), "{phase:?}");

    assert_eq!(ore.ask(id), Upshot::Goes);
    let sending = Errand::of(&ore.store, id).unwrap().unwrap();
    assert_eq!(sending.lost().keep(&mut ore.store, ore.now), Upshot::Waits);
    assert!(matches!(ore.phase(), Some(Phase::Settling { .. })), "{:?}", ore.phase());
}

#[test]
fn only_what_a_sync_would_find_something_of_is_news() {
    let mut ore = on(Graph::new());
    let id = ore.send(Vec::new());
    ore.store.ask_due(ore.now);
    let preparing = Errand::of(&ore.store, id).unwrap().unwrap();
    assert!(preparing.failed(ServerError::NoCredentials).is_news(), "for the person to sign in");
    assert!(!preparing.failed(ServerError::Unavailable("offline".to_owned())).is_news());
    let ready = preparing.run(&mut account(&ore.world.graph).transport());
    assert!(!ready.is_news(), "it is yet to go");
    assert_eq!(ready.keep(&mut ore.store, ore.now), Upshot::Goes);
    let sending = Errand::of(&ore.store, id).unwrap().unwrap();
    assert!(sending.run(&mut account(&ore.world.graph).transport()).is_news(), "its copy is in Sent");
}

/// Whatever keeps Outlook from saying what became of an earlier try: for good, it is for the person to say.
#[test]
fn a_message_goes_or_is_left_to_the_person_though_outlook_wont_look_for_it() {
    let offline = || Failure::cut_off(FetchError::Unreachable("offline".to_owned()));
    for failure in [Failure::refusing(400, "ErrorInvalidRestriction"), Failure::refusing(403, "ErrorAccessDenied")] {
        for list in ["/me/mailFolders/sentitems/messages", "/me/mailFolders/drafts/messages"] {
            let mut ore = on(Graph::new());
            // Whether it left a draft isn't known.
            let making = offline().at("/me/mailFolders/drafts/messages").by(Method::Post).times(1);
            ore.world.graph.fail(making);
            ore.world.graph.fail(failure.clone().at(list).by(Method::Get));
            let id = ore.send(Vec::new());
            ore.go_on();
            assert!(matches!(ore.phase(), Some(Phase::Unsent { maybe_sent: true, .. })), "{list}: {:?}", ore.phase());
            assert!(ore.now < at(3_600), "within the hour: {}", ore.now);

            assert!(ore.store.send_now(id, ore.now));
            ore.go_on();
            assert_eq!((ore.phase(), ore.world.graph.sent().len()), (None, 1), "{list}");
        }
    }
}

/// Whatever keeps Outlook from saying, and for however long.
#[test]
fn a_message_that_may_have_gone_goes_again_as_the_person_says_though_outlook_wont_list_sent() {
    for (status, code) in [(400, "ErrorInvalidRestriction"), (403, "ErrorAccessDenied"), (500, "InternalServerError")] {
        let (mut ore, id) = found_nowhere();
        ore.world.graph.fail(Failure::refusing(status, code).at("/me/mailFolders/sentitems/messages").by(Method::Get));
        assert!(ore.store.send_now(id, ore.now));
        ore.work();
        assert!(matches!(ore.phase(), Some(Phase::Sending { .. }) | None), "{status}: {:?}", ore.phase());
        assert_eq!(ore.world.graph.asked_for().iter().filter(|url| url.contains("/send")).count(), 2, "{status}");
    }
}

impl Chancy for Outlook {
    fn leave_to_chance(&mut self, mut dice: Dice) {
        self.wire.leave_to_chance(dice.another(), dice.one_of([15, 30, 50, 80]), dice.below(120));
    }

    fn mishap(&mut self, _: &mut Dice) {}

    fn calm(&mut self) {
        self.wire.heal();
        self.graph.heal();
    }

    fn tells(&self) -> bool {
        self.tells
    }

    fn times_sent(&self) -> usize {
        self.graph.sent().len()
    }
}

#[test]
fn a_message_goes_whatever_happens_and_no_more_often_than_the_person_risked() {
    for (pace, copy, _) in ways() {
        by_chance(PLAYS / 8, |dice| {
            // Drafts it isn't seen to be sending go within a minute, as it is looked for no longer.
            let by = match pace {
                Pace::AtOnce => 0,
                Pace::Later { marked: false } => dice.one_of([1, 10, 30, 60]),
                Pace::Later { marked: true } | Pace::OutOfSight => dice.one_of([20, 500, 5_000, 2 * DAY]),
            };
            sending_as((pace, copy, by))
        });
    }
}
