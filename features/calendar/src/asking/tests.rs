use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::{EventId, Response};
use ore_calendar::intent::{CalendarIntent, Scope};
use ore_calendar::time::InstanceStart;

use super::{Asking, Event, Pending, step};

/// The standup of Wednesday 9 December 2026, one of a weekly series.
fn standup() -> EventId {
    EventId { calendar: CalendarId(1), event: "standup".into(), instance: Some(InstanceStart::Day(date(2026, 12, 9))) }
}

fn start(pending: Pending, repeats: bool, guests: bool) -> Event {
    Event::Start { pending, repeats, guests }
}

fn delete(scope: Scope, notify: bool) -> CalendarIntent {
    CalendarIntent::Delete { occurrence: standup(), scope, notify }
}

#[test]
fn an_event_of_ones_own_that_no_guest_hears_of_is_deleted_at_once() {
    let mut asking = Asking::Nothing;
    let change = step(&mut asking, start(Pending::Delete(standup()), false, false));
    assert_eq!(change, Some(delete(Scope::AllEvents, false)));
    assert_eq!(asking, Asking::Nothing);
}

#[test]
fn deleting_one_of_a_series_asks_which_events_then_whether_to_email_the_guests() {
    let mut asking = Asking::Nothing;
    assert_eq!(step(&mut asking, start(Pending::Delete(standup()), true, true)), None);
    assert_eq!(asking, Asking::Scope { pending: Pending::Delete(standup()), then_notify: true });

    assert_eq!(step(&mut asking, Event::Scope(Scope::ThisAndFollowing)), None);
    assert_eq!(asking, Asking::Notify { pending: Pending::Delete(standup()), scope: Scope::ThisAndFollowing });

    assert_eq!(step(&mut asking, Event::Notify(false)), Some(delete(Scope::ThisAndFollowing, false)));
    assert_eq!(asking, Asking::Nothing);
}

#[test]
fn a_series_without_guests_asks_only_which_events() {
    let mut asking = Asking::Nothing;
    step(&mut asking, start(Pending::Delete(standup()), true, false));
    assert_eq!(step(&mut asking, Event::Scope(Scope::ThisEvent)), Some(delete(Scope::ThisEvent, false)));
    assert_eq!(asking, Asking::Nothing);
}

#[test]
fn a_single_event_with_guests_asks_only_whether_to_email_them() {
    let mut asking = Asking::Nothing;
    step(&mut asking, start(Pending::Delete(standup()), false, true));
    assert_eq!(asking, Asking::Notify { pending: Pending::Delete(standup()), scope: Scope::AllEvents });
    assert_eq!(step(&mut asking, Event::Notify(true)), Some(delete(Scope::AllEvents, true)));
}

#[test]
fn an_answer_goes_to_this_event_or_the_whole_series_and_never_asks_about_emailing() {
    let accept = || Pending::Respond(standup(), Response::Accepted);
    let mut asking = Asking::Nothing;
    step(&mut asking, start(accept(), true, true));
    assert_eq!(asking, Asking::Scope { pending: accept(), then_notify: false });
    assert_eq!(step(&mut asking, Event::Scope(Scope::ThisAndFollowing)), None, "not offered for an answer");
    assert_eq!(asking, Asking::Scope { pending: accept(), then_notify: false }, "the question stays");

    let change = step(&mut asking, Event::Scope(Scope::AllEvents));
    let whole = EventId { instance: None, ..standup() };
    assert_eq!(change, Some(CalendarIntent::Respond { target: whole, response: Response::Accepted, comment: None }));

    step(&mut asking, start(accept(), true, false));
    let change = step(&mut asking, Event::Scope(Scope::ThisEvent));
    assert_eq!(
        change,
        Some(CalendarIntent::Respond { target: standup(), response: Response::Accepted, comment: None }),
        "this instance alone"
    );
}

#[test]
fn cancel_lets_the_change_go_at_any_question() {
    let mut asking = Asking::Nothing;
    step(&mut asking, start(Pending::Delete(standup()), true, true));
    assert_eq!(step(&mut asking, Event::Cancel), None);
    assert_eq!(asking, Asking::Nothing);

    step(&mut asking, start(Pending::Delete(standup()), false, true));
    assert_eq!(step(&mut asking, Event::Cancel), None);
    assert_eq!(asking, Asking::Nothing);
}

#[test]
fn an_answer_to_a_question_not_asked_changes_nothing() {
    let mut asking = Asking::Nothing;
    assert_eq!(step(&mut asking, Event::Notify(true)), None);
    assert_eq!(step(&mut asking, Event::Scope(Scope::AllEvents)), None);
    assert_eq!(asking, Asking::Nothing);

    step(&mut asking, start(Pending::Delete(standup()), true, true));
    assert_eq!(step(&mut asking, Event::Notify(true)), None, "which events comes first");
    assert_eq!(asking, Asking::Scope { pending: Pending::Delete(standup()), then_notify: true });
}

#[test]
fn a_new_change_replaces_the_one_waiting() {
    let mut asking = Asking::Nothing;
    step(&mut asking, start(Pending::Delete(standup()), true, true));
    let decline = Pending::Respond(standup(), Response::Declined);
    step(&mut asking, start(decline.clone(), true, false));
    assert_eq!(asking, Asking::Scope { pending: decline, then_notify: false });
}
