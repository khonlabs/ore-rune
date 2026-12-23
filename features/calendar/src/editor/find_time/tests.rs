use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::event::{Attendee, Event as CalendarEvent, EventId, Response};
use ore_calendar::store::EventPage;
use ore_calendar::time::EventTime;
use rune::{Key, Runtime};

use super::*;
use crate::editor::tests::{draft, press};
use crate::tests::{ACCOUNT, Host, OWN, at, click, host, invited, meeting, shown, shows, today, window};
use crate::{Kind, actions};

const PLOY: &str = "ploy@ore.example";
const ANAN: &str = "anan@ore.example";

/// Planning, on the account's own calendar on Wednesday from 15:00 to 16:00: the account, Ploy and
/// Anan, and a room.
fn planning() -> CalendarEvent {
    let guest = |email: &str, name: &str| Attendee { name: Some(name.to_owned()), ..Attendee::new(email) };
    let me =
        Attendee { is_self: true, organizer: true, response: Response::Accepted, ..Attendee::new("nok@ore.example") };
    let room = Attendee { resource: true, ..guest("room-4@resource.example", "Room 4") };
    let attendees = vec![me, guest(PLOY, "Ploy"), guest(ANAN, "Anan"), room];
    CalendarEvent { attendees, ..meeting(OWN, "Planning", "2026-12-09T15:00:00Z", "2026-12-09T16:00:00Z") }
}

fn planning_id() -> EventId {
    EventId { calendar: OWN, event: "Planning".to_owned(), instance: None }
}

/// The window, Planning on the calendar and open in the editor.
fn editing_planning() -> Runtime<Host> {
    editing(planning())
}

/// The window, `planning` on the calendar and open in the editor.
fn editing(planning: CalendarEvent) -> Runtime<Host> {
    let mut host = host(Kind::Week);
    host.store.apply_events(EventPage { calendar: OWN, events: vec![planning], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    rt.update(|host, _| assert!(actions::edit(host, &planning_id())));
    crate::tests::settle(&mut rt);
    rt
}

/// Asking when Ploy and Anan are busy on `day`, in UTC.
fn asked_on(day: Date) -> BusyQuery {
    BusyQuery { people: vec![PLOY.to_owned(), ANAN.to_owned()], window: Window::days(day, day, &TimeZone::UTC) }
}

/// From `from` to `to` on `day`, in UTC.
fn on(day: Date, from: i8, to: i8) -> Window {
    Window::new(at_hour(day, from, &TimeZone::UTC), at_hour(day, to, &TimeZone::UTC))
}

fn answer_with(rt: &mut Runtime<Host>, query: BusyQuery, result: Result<BusyTimes, ServerError>) {
    rt.update(|host, _| crate::busy_found(host, ACCOUNT, query, result));
    crate::tests::settle(rt);
}

/// Ploy busy from 11:00 to 12:00 and with Planning itself; Anan's calendar not shared.
fn ploy_busy_at_eleven(day: Date) -> BusyTimes {
    BusyTimes::from([
        (PLOY.to_owned(), FreeBusy::Busy(vec![on(day, 11, 12), on(day, 15, 16)])),
        (ANAN.to_owned(), FreeBusy::Unknown),
    ])
}

fn day_label(rt: &Runtime<Host>, who: &str) -> String {
    crate::tests::element(rt, &key(&format!("{who}-day"))).label.unwrap_or_default()
}

fn day_shown(rt: &Runtime<Host>) -> String {
    crate::tests::element(rt, &key("day")).text.unwrap_or_default()
}

fn slot_key(slot: Window) -> String {
    key(&format!("slot-{}", slot.start.as_second()))
}

#[test]
fn the_guests_days_are_asked_for_and_the_times_everyone_is_free_suggested() {
    let mut rt = editing_planning();
    click(&mut rt, &key("button"));
    assert!(shown(&rt, &key("dialog")), "Find a Time opens over the editor");
    assert_eq!(rt.state.asked_busy, [(ACCOUNT, asked_on(today()))], "the guests, not the account nor the room");
    assert_eq!(day_shown(&rt), "Wed 9 Dec", "the event's day");
    for row in ["you".to_owned(), format!("guest-{PLOY}"), format!("guest-{ANAN}")] {
        assert!(shown(&rt, &key(&row)), "{row}");
    }
    assert!(!shown(&rt, &key("guest-room-4@resource.example")), "a room has no day to find a time in");
    assert!(shown(&rt, &key("asking")), "the guests' days wait for their service");
    assert_eq!(day_label(&rt, "you"), "You: free all day", "the account's own day is here already");
    assert_eq!(day_label(&rt, &format!("guest-{PLOY}")), "Ploy: not known yet");

    answer_with(&mut rt, asked_on(today()), Ok(ploy_busy_at_eleven(today())));
    assert!(!shown(&rt, &key("asking")));
    assert_eq!(day_label(&rt, &format!("guest-{PLOY}")), "Ploy: busy 11:00 – 12:00", "Planning's own time is theirs");
    assert_eq!(day_label(&rt, &format!("guest-{ANAN}")), "Anan: not shared");
    assert!(shows(&rt, "Everyone whose calendar you can see is free"), "Anan may be busy at any of them");
    // From now, 10:30, an hour at a time, past Ploy's eleven o'clock; Planning's own time among them.
    let slots = [on(today(), 12, 13), on(today(), 13, 14), on(today(), 14, 15), on(today(), 15, 16)];
    for slot in slots {
        assert!(shown(&rt, &slot_key(slot)), "{slot:?}");
    }
    assert!(!shown(&rt, &slot_key(Window::new(at("2026-12-09T10:30:00Z"), at("2026-12-09T11:30:00Z")))));

    click(&mut rt, &slot_key(slots[0]));
    let moved = draft(&rt).unwrap();
    assert_eq!(
        moved.event().time,
        EventTime::timed(slots[0].start, slots[0].end, Some("UTC")),
        "the event moves there"
    );
    assert!(moved.has_changes());
    assert!(shown(&rt, &key("dialog")), "and the sheet stays, to try another");
    assert_eq!(rt.state.asked_busy.len(), 1, "the same day isn't asked for again");

    click(&mut rt, &key("done"));
    assert!(!shown(&rt, &key("dialog")));
    assert!(draft(&rt).unwrap().is_at(slots[0]), "Done keeps the time chosen");
}

#[test]
fn more_guests_than_fit_scroll_between_the_hours_and_the_times_suggested() {
    let mut event = planning();
    event.attendees.extend((0..30).map(|guest| Attendee::new(format!("guest-{guest}@ore.example"))));
    let mut rt = editing(event);
    rt.update(|host, _| assert!(open(host)));
    crate::tests::settle(&mut rt);
    let rect = |rt: &Runtime<Host>, part: &str| crate::tests::element(rt, &key(part)).rect;
    let (people, suggested, done) = (rect(&rt, "people"), rect(&rt, "suggestions"), rect(&rt, "done"));
    assert!(people[1] + people[3] <= suggested[1] && suggested[1] + suggested[3] <= done[1], "all in sight");
    let last = "guest-guest-29@ore.example";
    assert!(rect(&rt, last)[1] > people[1] + people[3], "more than fit");
    rt.wheel(people[0] + 20.0, people[1] + 20.0, -2000.0);
    crate::tests::settle(&mut rt);
    let shown = rect(&rt, last);
    assert!(shown[1] + shown[3] <= people[1] + people[3], "down to the last");
}

#[test]
fn another_day_is_asked_for_and_what_comes_for_the_day_left_is_let_go() {
    let mut rt = editing_planning();
    click(&mut rt, &key("button"));
    click(&mut rt, &key("next"));
    let thursday = date(2026, 12, 10);
    assert_eq!(day_shown(&rt), "Thu 10 Dec");
    assert_eq!(rt.state.asked_busy.last(), Some(&(ACCOUNT, asked_on(thursday))));

    answer_with(&mut rt, asked_on(today()), Ok(ploy_busy_at_eleven(today())));
    assert!(shown(&rt, &key("asking")), "Wednesday's answer is about a day no longer shown");
    rt.update(|host, _| crate::busy_found(host, AccountId(9), asked_on(thursday), Ok(BusyTimes::new())));
    crate::tests::settle(&mut rt);
    assert!(shown(&rt, &key("asking")), "nor is another account's");

    answer_with(&mut rt, asked_on(thursday), Ok(ploy_busy_at_eleven(thursday)));
    assert!(shown(&rt, &slot_key(on(thursday, 8, 9))), "another day than today: from the working day's start");
    assert!(!shown(&rt, &slot_key(on(thursday, 15, 16))), "only the first four");

    // Back past today, whose times are all gone by: nobody being free is not why there are none.
    click(&mut rt, &key("previous"));
    click(&mut rt, &key("previous"));
    let tuesday = date(2026, 12, 8);
    answer_with(&mut rt, asked_on(tuesday), Ok(ploy_busy_at_eleven(tuesday)));
    assert!(shows(&rt, "This day has passed."));

    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, &key("dialog")), "Escape closes the sheet");
    assert!(shown(&rt, super::KEY) && !draft(&rt).unwrap().has_changes(), "and leaves the editor as it was");
}

#[test]
fn a_service_that_cant_say_says_why_and_nothing_is_suggested() {
    let mut rt = editing_planning();
    click(&mut rt, &key("button"));
    answer_with(&mut rt, asked_on(today()), Err(ServerError::Unavailable("No connection".to_owned())));
    assert!(shown(&rt, &key("failed")));
    assert!(!shown(&rt, &slot_key(on(today(), 12, 13))));
    assert_eq!(day_label(&rt, &format!("guest-{PLOY}")), "Ploy: not known yet");
}

#[test]
fn the_times_suggested_say_whose_days_they_were_found_in() {
    let person = |busy| Person { key: String::new(), name: String::new(), busy: Some(busy) };
    let (seen, unseen) = (|| person(FreeBusy::Busy(Vec::new())), || person(FreeBusy::Unknown));
    assert_eq!(who_is_free(&[seen(), seen()]), "Everyone is free");
    assert_eq!(who_is_free(&[seen(), seen(), unseen()]), "Everyone whose calendar you can see is free");
    assert_eq!(who_is_free(&[seen(), unseen()]), "You are free");
}

#[test]
fn find_a_time_is_offered_for_an_event_with_guests_whose_time_the_person_may_change() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| assert!(actions::new_event(host)));
    crate::tests::settle(&mut rt);
    assert!(!shown(&rt, &key("button")), "no guests: nobody's day to find a time in");
    rt.update(|host, _| assert!(!crate::find_time(host)));

    let mut invitation = host(Kind::Week);
    let offsite = invited(meeting(OWN, "Offsite", "2026-12-09T15:00:00Z", "2026-12-09T16:00:00Z"), Response::Accepted);
    invitation.store.apply_events(EventPage {
        calendar: OWN,
        events: vec![offsite],
        removed: Vec::new(),
        listing: None,
    });
    let mut rt = window(invitation);
    let id = EventId { calendar: OWN, event: "Offsite".to_owned(), instance: None };
    rt.update(|host, _| {
        actions::edit(host, &id);
    });
    crate::tests::settle(&mut rt);
    assert!(!shown(&rt, &key("button")), "Ploy's event: only Ploy moves it");
    rt.update(|host, _| assert!(!crate::find_time(host)));
    assert!(rt.state.asked_busy.is_empty());
}

#[test]
fn only_the_question_asked_is_answered_and_nobody_to_ask_waits_for_nothing() {
    let (day, other) = (date(2026, 12, 9), date(2026, 12, 10));
    let query = |people: &[&str], day| BusyQuery {
        people: people.iter().map(|person| (*person).to_owned()).collect(),
        window: Window::days(day, day, &TimeZone::UTC),
    };
    let (mut finding, effect) = FindingTime::showing(ACCOUNT, day, query(&[PLOY], day));
    assert_eq!(effect, Effect::Ask { account: ACCOUNT, query: query(&[PLOY], day) });

    let effect = step(&mut finding, Event::Show { day: other, query: query(&[PLOY], other) });
    assert_eq!(effect, Effect::Ask { account: ACCOUNT, query: query(&[PLOY], other) });
    step(&mut finding, Event::Answered { query: query(&[PLOY], day), result: Ok(BusyTimes::new()) });
    assert_eq!(finding.guests, Guests::Asking(query(&[PLOY], other)), "the day left's answer is let go");
    step(&mut finding, Event::Answered { query: query(&[PLOY], other), result: Ok(BusyTimes::new()) });
    assert_eq!(finding.guests, Guests::Known(BusyTimes::new()));
    assert_eq!(finding.busy(PLOY, None), Some(FreeBusy::Unknown), "someone the service didn't answer for");

    let (rooms_only, effect) = FindingTime::showing(ACCOUNT, day, query(&[], day));
    assert_eq!((rooms_only.guests, effect), (Guests::Known(BusyTimes::new()), Effect::None));
}
