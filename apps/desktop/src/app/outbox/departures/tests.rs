use ore_core::outbox::Untold;
use ore_core::{Draft, DraftId, Earlier, Left, Prefill, Stage, fixture};

use super::*;

const DATE: Timestamp = fixture::DAY0;

const WORK: AccountId = fixture::WORK;

fn failed(how: Failing) -> Event {
    Event::Failed(Stands { how, maybe_sent: false, said: format!("{how:?}") })
}

/// One that may have gone all the same.
fn doubted(how: Failing) -> Event {
    Event::Failed(Stands { how, maybe_sent: true, said: format!("{how:?}") })
}

/// What the person is told as `events` happen to one message.
fn told_of(events: impl IntoIterator<Item = Event>) -> Vec<Tell> {
    let mut told = None;
    events.into_iter().map(|event| step(&mut told, event)).filter(|tell| *tell != Tell::Nothing).collect()
}

/// What says of the messages in trouble that they are.
fn trouble(departures: &Departures) -> Option<String> {
    departures.trouble().map(|trouble| trouble.said)
}

#[test]
fn a_message_sent_is_followed_until_it_has_gone() {
    assert_eq!(told_of([Event::Sent, Event::Went]), [Tell::Sending, Tell::Sent]);
    assert_eq!(told_of([Event::Went]), [], "one that waited for its time goes without a word");
}

#[test]
fn a_message_that_fails_is_told_of_anew_only_as_it_gets_worse() {
    use Failing::{Barred, Late, Overdue, Unsent};
    let late = || Tell::Late("Late".to_owned());
    let events = [Event::Sent, failed(Late), failed(Overdue), failed(Overdue), failed(Barred(WORK)), failed(Unsent)];
    assert_eq!(told_of(events), [Tell::Sending, late(), Tell::Trouble, Tell::Trouble, Tell::Trouble]);
    assert_eq!(told_of([failed(Barred(WORK)), failed(Late), failed(Overdue)]), [Tell::Trouble], "still so");
    assert_eq!(told_of([failed(Late), Event::Went]), [late(), Tell::Sent]);
    let again = [failed(Unsent), Event::Sent, failed(Unsent), Event::Went];
    assert_eq!(told_of(again), [Tell::Trouble, Tell::Sending, Tell::Trouble, Tell::Sent], "sent again");
}

#[test]
fn why_a_message_fails_is_kept_as_it_now_is() {
    let because = |how, why: &str| Event::Failed(Stands { how, maybe_sent: false, said: why.to_owned() });
    let late = [because(Failing::Late, "No connection."), because(Failing::Late, "Server busy.")];
    assert_eq!(told_of(late), [Tell::Late("No connection.".to_owned()), Tell::LateStill("Server busy.".to_owned())]);

    let mut departures = Departures::default();
    departures.step(OutboxId(1), because(Failing::Overdue, "No connection."));
    departures.step(OutboxId(1), because(Failing::Overdue, "Server busy."));
    assert_eq!(trouble(&departures).as_deref(), Some("Server busy."));
}

#[test]
fn messages_that_cant_go_are_told_of_together() {
    let mut departures = Departures::default();
    assert_eq!(departures.trouble(), None);
    departures.step(OutboxId(1), failed(Failing::Unsent));
    departures.step(OutboxId(2), failed(Failing::Late));
    departures.step(OutboxId(3), Event::Sent);
    assert_eq!(trouble(&departures).as_deref(), Some("Unsent"), "why, of one alone");
    departures.step(OutboxId(3), failed(Failing::Overdue));
    assert_eq!(trouble(&departures).as_deref(), Some("2 messages haven’t been sent."));
    departures.step(OutboxId(1), Event::Sent);
    assert_eq!(trouble(&departures).as_deref(), Some("Overdue"));
}

#[test]
fn messages_that_may_have_gone_arent_said_not_to_have() {
    let mut departures = Departures::default();
    for id in [1, 2] {
        departures.step(OutboxId(id), doubted(Failing::Unsent));
    }
    assert_eq!(trouble(&departures).as_deref(), Some("2 messages may not have been sent."));
    departures.step(OutboxId(3), failed(Failing::Overdue));
    let both = "1 message hasn’t been sent, and 2 may not have been.";
    assert_eq!(trouble(&departures).as_deref(), Some(both));

    let mut departures = Departures::default();
    departures.step(OutboxId(1), failed(Failing::Barred(WORK)));
    departures.step(OutboxId(2), doubted(Failing::Barred(WORK)));
    let said =
        "1 message hasn’t been sent, and 1 may not have been. Reconnect their account, and Ore goes on with them.";
    assert_eq!(trouble(&departures).as_deref(), Some(said));
}

#[test]
fn messages_that_wait_for_one_sign_in_say_so_together() {
    let mut departures = Departures::default();
    for id in [1, 2] {
        departures.step(OutboxId(id), failed(Failing::Barred(WORK)));
    }
    let said = "2 messages haven’t been sent. Reconnect their account, and they go.".to_owned();
    assert_eq!(departures.trouble(), Some(Trouble { said, barred: Some(WORK) }));
    assert_eq!(departures.barred_from(WORK), [OutboxId(1), OutboxId(2)]);
    departures.step(OutboxId(3), failed(Failing::Unsent));
    let said = "3 messages haven’t been sent.".to_owned();
    assert_eq!(departures.trouble(), Some(Trouble { said, barred: None }), "that wouldn't be all it takes");
}

#[test]
fn what_is_said_of_a_message_says_why_and_what_becomes_of_it() {
    let store = fixture::demo();
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(fixture::WORK).unwrap());
    draft.subject = "Lunch".to_owned();
    let queued =
        |phase| Queued { id: OutboxId(1), draft: draft.clone(), stamp: fixture::stamp(DATE), given: DATE, phase };
    let error = || "No connection.".to_owned();
    let retrying = |earlier| Phase::Retrying { at: DATE, tries: 1, error: error(), earlier, left: Left::Nothing };
    let untold = Earlier::Untold(Untold { times: 1, since: DATE });
    let stage = Stage::first(DATE);
    let settling = Phase::Settling { tries: 1, maybe_sent: false, name: None, error: error(), looks: None, stage };
    let unsent = |maybe_sent| Phase::Unsent { tries: 1, error: error(), maybe_sent, left: Left::Nothing };
    let told = |stands: Option<Stands>| stands.map(|stands| (stands.how, stands.said));
    let said = |phase, minutes| told(failing(&queued(phase), DATE + SignedDuration::from_mins(minutes)));

    let late = "“Lunch” hasn’t been sent yet. No connection. Ore keeps trying while it’s open.";
    assert_eq!(said(retrying(Earlier::Unsent), 1), Some((Failing::Late, late.to_owned())));
    assert_eq!(said(retrying(Earlier::Unsent), 15), Some((Failing::Overdue, late.to_owned())));
    let doubted = "“Lunch” may not have been sent yet. No connection. Ore keeps trying while it’s open.";
    assert_eq!(said(retrying(Earlier::Risked), 1).unwrap().1, doubted);
    let asked = "“Lunch” may not have been sent yet. No connection. Ore finds out while it’s open.";
    for phase in [settling.clone(), retrying(untold)] {
        assert_eq!(said(phase, 1), Some((Failing::Late, asked.to_owned())));
    }
    let refused = "Couldn’t send “Lunch”. No connection.";
    assert_eq!(said(unsent(false), 0), Some((Failing::Unsent, refused.to_owned())));
    let lost = "“Lunch” may not have been sent. No connection.";
    assert_eq!(said(unsent(true), 0), Some((Failing::Unsent, lost.to_owned())));
    assert_eq!(said(Phase::Held { until: DATE }, 99), None);

    let barred = |phase| told(barred(&queued(phase)));
    let signed_out = "“Lunch” hasn’t been sent yet. No connection. Reconnect its account, and it goes.";
    assert_eq!(barred(retrying(Earlier::Unsent)), Some((Failing::Barred(WORK), signed_out.to_owned())));
    let doubted = "“Lunch” may not have been sent yet. No connection. Reconnect its account, and it goes.";
    assert_eq!(barred(retrying(Earlier::Risked)), Some((Failing::Barred(WORK), doubted.to_owned())));
    let asked = "“Lunch” may not have been sent yet. No connection. Reconnect its account, and Ore finds out.";
    assert_eq!(barred(settling), Some((Failing::Barred(WORK), asked.to_owned())));
    assert_eq!(barred(unsent(false)), None);
}
