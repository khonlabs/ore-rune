//! Mail sent through Gmail's API, Gmail in memory.

use std::collections::HashSet;
use std::sync::Arc;

use jiff::SignedDuration;

use super::wire::{Wire, breaks_at_each_request};
use super::*;
use crate::gmail::testing::{Break, Gmail, account, account_over};

/// An account on Gmail.
struct Google {
    gmail: Arc<Gmail>,
    wire: Arc<Wire>,
    /// Whether it lets go of the uploads it has whenever time passes, as it does of each after a week.
    forgets: bool,
    /// How many seconds its clock is behind the computer's.
    behind: i64,
    now: Timestamp,
}

impl Google {
    fn new(gmail: Arc<Gmail>) -> Self {
        Self { wire: Wire::to(gmail.clone()), gmail, forgets: false, behind: 0, now: at(0) }
    }

    /// What it has in Sent.
    fn sent(&self) -> Vec<String> {
        let is_sent = |id: &String| self.gmail.labels_of(id).is_some_and(|labels| labels == ["SENT"]);
        self.gmail.ids().into_iter().filter(is_sent).collect()
    }
}

impl World for Google {
    fn provider(&self) -> (Provider, &str) {
        (Provider::Gmail, "me@gmail.com")
    }

    fn arrives(&mut self, source: &[u8], at: Timestamp) {
        self.gmail.put(source, &["INBOX"], at);
    }

    fn session(&self) -> Box<dyn Session> {
        Box::new(account(&self.gmail).session())
    }

    fn transport(&self) -> Box<dyn Transport> {
        Box::new(account_over(self.wire.clone()).transport())
    }

    fn pass(&mut self, now: Timestamp) {
        if self.forgets && now > self.now {
            self.gmail.forget_uploads();
        }
        self.now = now;
        self.gmail.is_at(now - SignedDuration::from_secs(self.behind));
    }

    fn closed_ore(&mut self) -> bool {
        self.wire.closed_ore()
    }

    fn sent_once(&mut self, how: &str) {
        let sent = self.sent();
        assert_eq!(sent.len(), 1, "sent once: {how}");
        assert_eq!(self.gmail.ids().len(), 2, "and nothing more: {how}");
        let threads = self.gmail.ids().iter().map(|id| self.gmail.thread_of(id)).collect::<HashSet<_>>();
        assert_eq!(threads.len(), 1, "in the conversation it answers: {how}");
    }
}

fn opens(forgets: bool) -> Ore<Google> {
    Ore::new(Google { forgets, ..Google::new(Gmail::new()) })
}

#[test]
fn a_message_goes_once_whichever_request_fails_and_closes_ore() {
    breaks_at_each_request(|| opens(false), |google| &google.wire, |mut ore, how| ore.went_once(how));
    // Once the place it was handed over at is gone, only Sent says that it went, and nothing that it didn't.
    breaks_at_each_request(
        || opens(true),
        |google| &google.wire,
        |mut ore, how| match ore.phase() {
            Some(Phase::Unsent { maybe_sent: true, .. }) if ore.world.sent().is_empty() => {}
            _ => ore.went_once(&format!("{how}, uploads forgotten")),
        },
    );
}

#[test]
fn a_message_goes_once_wherever_ore_ends_and_opens_again() {
    for forgets in [false, true] {
        ends_at_each_errand(
            || opens(forgets),
            |mut ore, how| ore.went_once(&format!("{how}, uploads forgotten: {forgets}")),
        );
    }
}

#[test]
fn a_message_that_went_unkept_is_found_as_ore_opens_again_however_late_that_is() {
    for forgets in [false, true] {
        for (days, scheduled) in [(0, false), (3, false), (0, true), (3, true)] {
            let mut ore = opens(forgets);
            let id = if scheduled { ore.schedule(at(3_600)) } else { ore.send(Vec::new()) };
            let saved = ore.saved.len();
            ore.go_on();
            ore.work();
            assert_eq!(ore.store.queued(id), None, "it went");
            ore.reopen_as_of(saved, at(3_600 + days * DAY));
            assert!(ore.store.queued(id).is_some(), "as far as the disk knows it is yet to go");
            ore.work();
            ore.went_once(&format!("opened {days} days later, scheduled: {scheduled}, uploads forgotten: {forgets}"));
        }
    }
}

/// Set by hand to another zone's time, a clock is up to a day ahead.
#[test]
fn a_message_sent_from_a_computer_whose_clock_is_ahead_is_found_in_sent() {
    for closes in [false, true] {
        let mut ore = Ore::new(Google { forgets: true, behind: DAY, ..Google::new(Gmail::new()) });
        ore.world.gmail.break_uploads([Break::Spared, Break::After(usize::MAX)]);
        ore.world.gmail.break_uploads(std::iter::repeat_n(Break::Unreachable, 5));
        ore.ends = closes.then_some((2, End::After));
        ore.send(Vec::new());
        ore.go_on();
        ore.went_once(&format!("closed: {closes}"));
    }
}

#[test]
fn a_message_that_breaks_off_goes_on_from_where_gmail_has_it_once_ore_opens_again() {
    for closes in [false, true] {
        let mut ore = opens(false);
        // Nothing gets there after its first 3 MB, for as long as Ore waits for it to.
        ore.world.gmail.break_uploads([Break::Spared, Break::After(3_000_000)]);
        ore.world.gmail.break_uploads(std::iter::repeat_n(Break::Unreachable, 5));
        ore.ends = closes.then_some((2, End::After));
        ore.send(vec![large()]);
        ore.work();
        let before = ore.world.gmail.asked().len();
        ore.go_on();
        let handed: usize = ore.world.gmail.asked()[before..].iter().map(|request| request.body.len()).sum();
        assert!((1_000_000..2_000_000).contains(&handed), "the rest of it alone: {handed}");
        ore.went_once(&format!("closed: {closes}"));
    }
}

/// What Gmail sent, but for the Message-ID it gave it.
fn as_sent(google: &Google) -> String {
    let source = String::from_utf8(google.gmail.source_of(&google.sent()[0]).unwrap()).unwrap();
    source.split_inclusive('\n').filter(|line| !line.starts_with("Message-ID:")).collect()
}

#[test]
fn a_message_goes_once_and_whole_though_the_person_renames_themselves_between_its_tries() {
    let mut either_name = Vec::new();
    renames_before_each_errand(|| opens(false), |ore, _| either_name.push(as_sent(&ore.world)));
    let before_the_first = either_name.last().and_then(|sent: &String| sent.find("Me <")).unwrap();
    // None of it got there, up to the middle of the name, or all.
    for got_there in [0, before_the_first + 1, usize::MAX] {
        let opens = || {
            let ore = opens(false);
            ore.world.gmail.break_uploads([Break::Spared, Break::After(got_there)]);
            ore.world.gmail.break_uploads(std::iter::repeat_n(Break::Unreachable, 12));
            ore
        };
        renames_before_each_errand(opens, |mut ore, how| {
            let how = format!("{how}, {got_there} bytes of it there");
            ore.went_once(&how);
            let sent = as_sent(&ore.world);
            assert!(either_name.contains(&sent), "no mix of the two: {how}: {sent}");
        });
    }
}

#[test]
fn a_message_is_found_in_sent_while_the_place_it_was_handed_over_at_fails() {
    let mut ore = opens(false);
    ore.world.gmail.break_uploads([Break::Spared, Break::After(usize::MAX)]);
    ore.world.gmail.break_uploads(std::iter::repeat_n(Break::With(503), 500));
    ore.send(Vec::new());
    ore.go_on();
    assert!(ore.now < at(60), "at the first look: {}", ore.now);
    ore.went_once("found in Sent");
}

/// A search Gmail won't make says nothing of the message: threading is worth less than its going.
#[test]
fn a_reply_goes_though_gmail_wont_say_which_conversation_it_answers() {
    let mut ore = opens(false);
    ore.world.gmail.refuse_searches_by_message_id();
    ore.send(Vec::new());
    ore.go_on();
    assert_eq!((ore.phase(), ore.world.sent().len()), (None, 1));
}

#[test]
fn a_message_gmail_never_tells_of_nor_lists_waits_for_the_person_and_is_looked_for_as_it_goes_again() {
    let mut ore = opens(false);
    ore.world.gmail.break_uploads([Break::Spared, Break::After(usize::MAX), Break::Forgotten]);
    let id = ore.send(Vec::new());
    ore.work();
    let [sent] = &ore.world.sent()[..] else { panic!("it went") };
    ore.world.gmail.pass_over(sent);
    ore.go_on();
    assert!(matches!(ore.phase(), Some(Phase::Unsent { maybe_sent: true, .. })), "{:?}", ore.phase());

    ore.world.gmail.heal();
    assert!(ore.store.send_now(id, ore.now));
    ore.work();
    ore.went_once("found as it was to go again");
}

/// Gmail can't describe one of the messages in Sent, so it can't say whether that is this one, which Ore, closed
/// since it was sent, is to make sure of.
#[test]
fn a_message_gmail_cant_say_went_waits_for_the_person_and_goes_once_they_have_it_go_again() {
    let mut ore = opens(false);
    let other = crate::gmail::testing::message("Me <me@gmail.com>", "Other", "other@x");
    let other = ore.world.gmail.put(&other, &["SENT"], at(-60));
    ore.world.gmail.fail_on(&other);
    let id = ore.send(Vec::new());
    ore.reopen();
    ore.go_on();
    let Some(Phase::Unsent { error, maybe_sent: true, .. }) = ore.phase() else { panic!("{:?}", ore.phase()) };
    assert_eq!((error.as_str(), ore.world.sent().len()), ("Backend Error", 1), "it hasn't gone in doubt");
    assert!(ore.now > at(1_200) && ore.now < at(3_600), "nor kept the person waiting for long: {}", ore.now);

    assert!(ore.store.send_now(id, ore.now));
    ore.work();
    assert_eq!((ore.phase(), ore.world.sent().len()), (None, 2));
}
