use jiff::civil::date;
use ore_calendar::calendar::{AccessRole, Calendar, CalendarId};
use ore_calendar::change::{EventChanges, RecurrenceChange};
use ore_calendar::draft::{Draft, Save};
use ore_calendar::event::{EventId, Response};
use ore_calendar::intent::{CalendarIntent, Scope};
use ore_calendar::recurrence::Recurrence;
use ore_calendar::store::{CalendarList, CalendarStore};
use ore_calendar::time::{EventTime, InstanceStart};
use ore_core::AccountId;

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

fn update(changes: EventChanges) -> Pending {
    Pending::Save(Save::Update { occurrence: standup(), changes: Box::new(changes) })
}

fn retitled() -> EventChanges {
    EventChanges { title: Some("Standup".to_owned()), ..EventChanges::default() }
}

#[test]
fn an_edit_to_one_of_a_series_asks_which_events_it_reaches_then_whether_to_tell_the_guests() {
    let mut asking = Asking::Nothing;
    step(&mut asking, start(update(retitled()), true, true));
    assert_eq!(asking, Asking::Scope { pending: update(retitled()), then_notify: true });
    step(&mut asking, Event::Scope(Scope::ThisEvent));
    let change = step(&mut asking, Event::Notify(true));
    let expected =
        CalendarIntent::Update { occurrence: standup(), scope: Scope::ThisEvent, changes: retitled(), notify: true };
    assert_eq!(change, Some(expected));
}

#[test]
fn a_change_to_how_a_series_repeats_reaches_this_event_and_those_after_it_or_all() {
    let daily = Recurrence { lines: vec!["RRULE:FREQ=DAILY".to_owned()] };
    let repeat = EventChanges { recurrence: Some(RecurrenceChange::Repeats(daily)), ..EventChanges::default() };
    let mut asking = Asking::Nothing;
    step(&mut asking, start(update(repeat.clone()), true, false));
    assert_eq!(step(&mut asking, Event::Scope(Scope::ThisEvent)), None, "not offered");
    let change = step(&mut asking, Event::Scope(Scope::ThisAndFollowing));
    let expected = CalendarIntent::Update {
        occurrence: standup(),
        scope: Scope::ThisAndFollowing,
        changes: repeat,
        notify: false,
    };
    assert_eq!(change, Some(expected));
}

#[test]
fn a_series_moves_whole_and_a_new_event_asks_only_about_its_invitations() {
    let to = CalendarId(2);
    let mut asking = Asking::Nothing;
    let moving = Pending::Save(Save::Move { occurrence: standup(), to, changes: Box::default() });
    let change = step(&mut asking, start(moving, true, false));
    let expected = CalendarIntent::Move { occurrence: standup(), to, changes: EventChanges::default(), notify: false };
    assert_eq!(change, Some(expected), "nothing asked");

    let event = Box::new(ore_calendar::Event::new(CalendarId(1), "lunch", EventTime::day(date(2026, 12, 9))));
    step(&mut asking, start(Pending::Save(Save::Create(event.clone())), false, true));
    assert!(
        matches!(&asking, Asking::Notify { pending, .. } if pending.notify_question() == Some("Send invitations to the guests?"))
    );
    assert_eq!(step(&mut asking, Event::Notify(false)), Some(CalendarIntent::Create { event, notify: false }));
}

#[test]
fn saving_a_draft_asks_what_its_edit_calls_for() {
    let mut calendar = Calendar::new(CalendarId(1), AccountId(1), "ploy@ore.example", "Ploy");
    calendar.access = AccessRole::Owner;
    calendar.primary = true;
    let mut store = CalendarStore::new();
    store.apply_calendar_list(
        AccountId(1),
        CalendarList { calendars: vec![calendar], complete: true, ..CalendarList::default() },
    );
    let time = EventTime::day(date(2026, 12, 9));
    let mut draft = Draft::new_at(&store, time, &mut || 7).unwrap();
    draft.invite("nok@ore.example", &store, &mut || 8).unwrap();
    let Event::Start { pending: Pending::Save(Save::Create(_)), repeats: false, guests: true } = Event::saving(draft)
    else {
        panic!("a new event with a guest asks about its invitation")
    };
}
