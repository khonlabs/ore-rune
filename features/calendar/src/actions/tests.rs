use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::{Attendee, Event, EventId, Response, Series};
use ore_calendar::recurrence::Recurrence;
use ore_calendar::store::EventPage;
use ore_calendar::time::InstanceStart;
use rune::Runtime;

use super::*;
use crate::asking::{self, Asking};
use crate::tests::{HOLIDAYS, Host, OWN, at, click, host, invited, meeting, settle, shown, shows, texts, window};
use crate::{Kind, when};

fn id(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

/// Nok's daily sync, Monday 7 to Friday 11 December at 10:00, which Ploy and Mika are invited to.
fn daily() -> Event {
    let guest = |email: &str| Attendee { response: Response::Accepted, ..Attendee::new(email) };
    Event {
        series: Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=DAILY;COUNT=5".to_owned()] }),
        attendees: vec![guest("ploy@ore.example"), guest("mika@ore.example")],
        ..meeting(OWN, "Daily", "2026-12-07T10:00:00Z", "2026-12-07T10:15:00Z")
    }
}

/// The daily sync of `day`.
fn daily_on(day: i8) -> EventId {
    let start = at(&format!("2026-12-{day:02}T10:00:00Z"));
    EventId { instance: Some(InstanceStart::At(start)), ..id(OWN, "Daily") }
}

/// The calendar in `kind`, with `events` on the account's own calendar too.
fn with(kind: Kind, events: Vec<Event>) -> Runtime<Host> {
    let mut host = host(kind);
    host.store.apply_events(EventPage { calendar: OWN, events, removed: Vec::new(), listing: None });
    window(host)
}

/// Opens the details of the event drawn as `id` on `day`.
fn open_details(rt: &mut Runtime<Host>, id: &EventId, day: i8) {
    click(rt, &when::event_key_on(id, date(2026, 12, day)));
    assert_eq!(rt.state.half.browsing().details(), Some(id));
}

fn asking(rt: &Runtime<Host>) -> &Asking {
    &rt.state.half.asking
}

#[test]
fn what_may_be_done_follows_the_calendars_rules() {
    let rt = with(Kind::Week, vec![daily()]);
    let store = &rt.state.store;
    let own = Actions::of(store, &id(OWN, "Standup")).unwrap();
    assert_eq!((own.answer, own.email.is_some(), own.may_delete), (None, false, true), "no invitation, no guests");

    let review = Actions::of(store, &id(OWN, "Design review")).unwrap();
    assert_eq!(review.answer, Some(Response::Declined), "an invitation, answered");
    assert_eq!(review.email, None, "no one but the person is listed");

    let holiday = Actions::of(store, &id(HOLIDAYS, "New Year’s Day")).unwrap();
    assert!(!holiday.may_delete && holiday.answer.is_none(), "a calendar that can only be read");

    let daily = Actions::of(store, &daily_on(9)).unwrap();
    let to: Vec<&str> = daily.email.as_ref().unwrap().to.iter().map(|address| address.email.as_str()).collect();
    assert_eq!(to, ["ploy@ore.example", "mika@ore.example"]);
    assert_eq!(daily.email.as_ref().unwrap().subject, "Daily");
    assert_eq!(Actions::of(store, &id(OWN, "Gone")), None);
}

#[test]
fn an_event_of_ones_own_that_no_guest_hears_of_is_deleted_at_once_and_let_go() {
    let mut rt = with(Kind::Week, Vec::new());
    let standup = id(OWN, "Standup");
    open_details(&mut rt, &standup, 8);
    click(&mut rt, "calendar-details-delete");
    assert_eq!(asking(&rt), &Asking::Nothing, "nothing to ask");
    assert!(rt.state.store.occurrence(&standup).is_none());
    assert_eq!(rt.state.half.browsing().picked(), None);
    assert!(!shown(&rt, "calendar-details"));
}

#[test]
fn deleting_one_of_a_series_with_guests_asks_which_events_then_whether_to_email_them() {
    let mut rt = with(Kind::Week, vec![daily()]);
    open_details(&mut rt, &daily_on(9), 9);
    click(&mut rt, "calendar-details-delete");
    assert!(shown(&rt, "calendar-asking-scope-dialog"));
    for words in ["Delete this event only, or every event in the series?", "This is a repeating event."] {
        assert!(shows(&rt, words), "{words}: {:?}", texts(&rt));
    }
    assert!(rt.state.half.is_asking(), "nothing behind it moves by key");

    click(&mut rt, "calendar-asking-following");
    assert!(shown(&rt, "calendar-asking-notify-dialog"));
    assert!(shows(&rt, "Email the guests that the event is cancelled?"));

    click(&mut rt, "calendar-asking-dont-send");
    assert_eq!(asking(&rt), &Asking::Nothing);
    let store = &rt.state.store;
    assert!(store.occurrence(&daily_on(8)).is_some(), "the days before stay");
    assert!(store.occurrence(&daily_on(9)).is_none() && store.occurrence(&daily_on(11)).is_none());
    assert_eq!(rt.state.half.browsing().picked(), None);
}

#[test]
fn cancel_leaves_the_event_as_it_was_its_details_still_showing() {
    let mut rt = with(Kind::Week, vec![daily()]);
    open_details(&mut rt, &daily_on(9), 9);
    click(&mut rt, "calendar-details-delete");
    click(&mut rt, "calendar-asking-cancel");
    assert_eq!(asking(&rt), &Asking::Nothing);
    assert!(!shown(&rt, "calendar-asking-scope-dialog"));
    assert!(rt.state.store.occurrence(&daily_on(9)).is_some());
    assert!(shown(&rt, "calendar-details"));
}

#[test]
fn an_answer_to_one_of_a_series_goes_to_this_event_or_all_of_them() {
    let weekly = Event {
        series: Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY;COUNT=4".to_owned()] }),
        ..invited(meeting(OWN, "Sync", "2026-12-08T13:00:00Z", "2026-12-08T13:30:00Z"), Response::NeedsAction)
    };
    let mut rt = with(Kind::Week, vec![weekly]);
    let this = EventId { instance: Some(InstanceStart::At(at("2026-12-08T13:00:00Z"))), ..id(OWN, "Sync") };
    rt.update(|host, _| assert!(respond(host, &this, Response::Accepted)));
    settle(&mut rt);
    assert!(shows(&rt, "Answer for this event only, or for every event in the series?"));
    assert!(shown(&rt, "calendar-asking-this") && shown(&rt, "calendar-asking-all"));
    assert!(!shown(&rt, "calendar-asking-following"), "an answer goes to one event or every one");

    click(&mut rt, "calendar-asking-all");
    let series = rt.state.store.event(&id(OWN, "Sync")).unwrap();
    assert_eq!(series.my_response(), Some(Response::Accepted));
}

#[test]
fn an_answer_to_a_single_event_goes_at_once_and_one_to_ones_own_never() {
    let mut rt = with(Kind::Week, Vec::new());
    let review = id(OWN, "Design review");
    rt.update(|host, _| assert!(respond(host, &review, Response::Tentative)));
    settle(&mut rt);
    assert_eq!(asking(&rt), &Asking::Nothing);
    assert_eq!(rt.state.store.event(&review).unwrap().my_response(), Some(Response::Tentative));

    rt.update(|host, _| assert!(!respond(host, &id(OWN, "Standup"), Response::Accepted), "no invitation"));
    rt.update(|host, _| assert!(!delete(host, &id(HOLIDAYS, "New Year’s Day")), "read only"));
    assert_eq!(asking(&rt), &Asking::Nothing);
}

#[test]
fn a_question_goes_as_the_person_leaves_for_the_mail() {
    let mut rt = with(Kind::Week, vec![daily()]);
    rt.update(|host, _| asking::act(host, Actions::of(&host.store, &daily_on(9)).unwrap().deleting().unwrap()));
    settle(&mut rt);
    assert!(shown(&rt, "calendar-asking-scope-dialog"));
    rt.update(|host, _| host.half.dismiss());
    settle(&mut rt);
    assert_eq!(asking(&rt), &Asking::Nothing);
    assert!(rt.state.store.occurrence(&daily_on(9)).is_some());
}
