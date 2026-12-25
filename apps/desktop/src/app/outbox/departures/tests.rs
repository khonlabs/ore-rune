use ore_core::{Draft, DraftId, Left, Prefill, Stage, fixture};

use super::*;

const DATE: Timestamp = fixture::DAY0;

fn failed(how: Failing) -> Event {
    Event::Failed { how, said: format!("{how:?}") }
}

/// What the person is told as `events` happen to one message.
fn told_of(events: impl IntoIterator<Item = Event>) -> Vec<Tell> {
    let mut told = None;
    events.into_iter().map(|event| step(&mut told, event)).filter(|tell| *tell != Tell::Nothing).collect()
}

#[test]
fn a_message_sent_is_followed_until_it_has_gone() {
    assert_eq!(told_of([Event::Sent, Event::Went]), [Tell::Sending, Tell::Sent]);
    assert_eq!(told_of([Event::Went]), [], "one that waited for its time, or as Ore opened, goes without a word");
}

#[test]
fn a_try_that_fails_is_told_of_once_and_again_only_as_it_gets_worse() {
    use Failing::{Late, Overdue, Unsent};
    let events = [Event::Sent, failed(Late), failed(Late), failed(Overdue), failed(Overdue), failed(Unsent)];
    assert_eq!(told_of(events), [Tell::Sending, Tell::Late("Late".to_owned()), Tell::Trouble, Tell::Trouble]);
    assert_eq!(told_of([failed(Late), Event::Went]), [Tell::Late("Late".to_owned()), Tell::SentAtLast]);
    let again = [failed(Unsent), Event::Sent, failed(Unsent), Event::Went];
    assert_eq!(told_of(again), [Tell::Trouble, Tell::Sending, Tell::Trouble, Tell::SentAtLast], "sent again");
}

#[test]
fn messages_that_cant_go_are_told_of_together() {
    let mut departures = Departures::default();
    assert_eq!(departures.trouble(), None);
    departures.step(OutboxId(1), failed(Failing::Unsent));
    departures.step(OutboxId(2), failed(Failing::Late));
    departures.step(OutboxId(3), Event::Sent);
    assert_eq!(departures.trouble().as_deref(), Some("Unsent"), "why, of one alone");
    departures.step(OutboxId(3), failed(Failing::Overdue));
    assert_eq!(departures.trouble().as_deref(), Some("2 messages haven’t been sent."));
    departures.step(OutboxId(1), Event::Sent);
    assert_eq!(departures.trouble().as_deref(), Some("Overdue"));
}

#[test]
fn what_is_said_of_a_message_says_why_and_what_becomes_of_it() {
    let store = fixture::demo();
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(fixture::WORK).unwrap());
    draft.subject = "Lunch".to_owned();
    let queued = |phase| Queued { id: OutboxId(1), draft: draft.clone(), stamp: fixture::stamp(DATE), phase };
    let error = || "No connection.".to_owned();
    let retrying = |maybe_sent| Phase::Retrying { at: DATE, tries: 1, error: error(), maybe_sent, left: Left::Nothing };
    let stage = Stage::first(DATE);
    let settling = Phase::Settling { tries: 1, maybe_sent: false, name: None, error: error(), looks: 0, stage };
    let unsent = |maybe_sent| Phase::Unsent { tries: 1, error: error(), maybe_sent, left: Left::Nothing };
    let said = |phase, minutes| failing(&queued(phase), DATE + SignedDuration::from_mins(minutes));

    let late = "“Lunch” hasn’t been sent yet. No connection. Ore keeps trying while it’s open.";
    assert_eq!(said(retrying(false), 1), Some((Failing::Late, late.to_owned())));
    assert_eq!(said(retrying(false), 15), Some((Failing::Overdue, late.to_owned())));
    let doubted = "“Lunch” may not have been sent yet. No connection. Ore keeps trying while it’s open.";
    assert_eq!(said(retrying(true), 1).unwrap().1, doubted);
    let asked = "“Lunch” may not have been sent yet. No connection. Ore finds out while it’s open.";
    assert_eq!(said(settling, 1), Some((Failing::Late, asked.to_owned())));
    let refused = "Couldn’t send “Lunch”. No connection.";
    assert_eq!(said(unsent(false), 0), Some((Failing::Unsent, refused.to_owned())));
    let lost = "“Lunch” may not have been sent. No connection.";
    assert_eq!(said(unsent(true), 0), Some((Failing::Unsent, lost.to_owned())));
    assert_eq!(said(Phase::Held { until: DATE }, 99), None);
}
