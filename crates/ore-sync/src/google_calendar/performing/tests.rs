use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use jiff::Timestamp;
use ore_calendar::change::{CalendarListChange, GuestChanges};
use ore_calendar::event::{Conference, ConferenceStatus};
use ore_calendar::request::RequestId;
use ore_calendar::{Attendee, EventTime, Recurrence, Response, Status};
use ore_core::AccountId;
use ore_net::Method;
use serde_json::{Value, json};

use super::super::testing::{GoogleCalendar, session};
use super::*;
use crate::calendar::CalendarSession;
use crate::google::testing::{answer, refusing};

const PRIMARY: &str = "me@gmail.com";
const TEAM: &str = "team@group.calendar.google.com";
const MINE: CalendarId = CalendarId(1);
const SHARED: CalendarId = CalendarId(2);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn google() -> Arc<GoogleCalendar> {
    let google = GoogleCalendar::new();
    google.add_calendar(json!({ "id": TEAM, "summary": "Team", "accessRole": "writer" }));
    google
}

fn call(work: Work, rows: Vec<Event>, reached: bool) -> Call {
    Call {
        request: RequestId(1),
        account: AccountId(1),
        work,
        notify: false,
        reached,
        calendars: BTreeMap::from([(MINE, PRIMARY.to_owned()), (SHARED, TEAM.to_owned())]),
        rows: rows.into_iter().map(Arc::new).collect(),
    }
}

fn perform(google: &Arc<GoogleCalendar>, call: &Call) -> Result<Answer, CallError> {
    session(google).perform(call)
}

/// What Google Calendar has for `id` on `calendar`, in the calendar's terms.
fn kept(google: &GoogleCalendar, calendar: &str, id: &str) -> Event {
    let resource = serde_json::from_value(google.event(calendar, id).unwrap()).unwrap();
    let on = if calendar == PRIMARY { MINE } else { SHARED };
    match mapping::event(on, resource).unwrap() {
        Mapped::Event(event) => *event,
        Mapped::Removed(id) => panic!("{id:?} is gone"),
    }
}

fn sent(request: &ore_net::Request) -> Value {
    serde_json::from_slice(&request.body).unwrap()
}

fn review() -> Event {
    let mut event = Event::new(
        MINE,
        "0123456789abcdefghijklmnop",
        EventTime::timed(at("2026-12-07T02:00:00Z"), at("2026-12-07T03:00:00Z"), Some("Asia/Bangkok")),
    );
    event.title = "Design review".to_owned();
    event
}

fn standup(google: &GoogleCalendar) {
    google.put(
        PRIMARY,
        json!({
            "id": "standup", "status": "confirmed", "summary": "Standup", "recurrence": ["RRULE:FREQ=WEEKLY;BYDAY=MO"],
            "start": { "dateTime": "2026-12-07T09:30:00+07:00", "timeZone": "Asia/Bangkok" },
            "end": { "dateTime": "2026-12-07T09:45:00+07:00", "timeZone": "Asia/Bangkok" },
        }),
    );
}

#[test]
fn an_event_is_made_under_ores_id_with_the_call_it_asks_for() {
    let google = google();
    let mut event = review();
    event.conference = Some(Conference::new_google_meet("req-1"));
    let answer = perform(&google, &call(Work::Create(event.clone()), Vec::new(), false)).unwrap();
    let made = &answer.events[0];
    assert_eq!((made.remote.as_str(), made.title.as_str()), (event.remote.as_str(), "Design review"));
    assert_eq!(made.time, event.time);
    assert!(made.etag.is_some() && made.is_organizer());
    let call = made.conference.as_ref().unwrap();
    assert_eq!(call.status, Some(ConferenceStatus::Made));
    assert_eq!(call.request_id.as_deref(), Some("req-1"));
}

#[test]
fn an_event_whose_answer_was_lost_is_made_once() {
    let google = google();
    let event = review();
    google.lose_answer_to(Method::Post);
    let lost = perform(&google, &call(Work::Create(event.clone()), Vec::new(), false));
    assert!(matches!(lost, Err(CallError::Server(ServerError::Unavailable(_)))), "{lost:?}");

    let answer = perform(&google, &call(Work::Create(event.clone()), Vec::new(), true)).unwrap();
    assert_eq!(answer.events[0].remote, event.remote);
    assert_eq!(google.ids(PRIMARY), std::slice::from_ref(&event.remote));
    let posts = google.asked().iter().filter(|request| request.method == Method::Post).count();
    assert_eq!(posts, 1, "looked for before it was made again");

    // Asked again without knowing it got there, the id taken says it did.
    let answer = perform(&google, &call(Work::Create(event.clone()), Vec::new(), false)).unwrap();
    assert_eq!(answer.events[0].remote, event.remote);
    assert_eq!(google.ids(PRIMARY).len(), 1);

    // Made, and deleted elsewhere since.
    google.put(PRIMARY, json!({ "id": event.remote, "status": "cancelled" }));
    assert_eq!(perform(&google, &call(Work::Create(event), Vec::new(), true)), Err(CallError::Gone));
}

#[test]
fn an_edit_writes_only_what_it_changes() {
    let google = google();
    google.put(
        PRIMARY,
        json!({ "id": "review", "summary": "Review", "location": "Room 4", "start": { "date": "2026-12-07" } }),
    );
    let edited = EventChanges { title: Some("Design review".to_owned()), ..EventChanges::default() };
    let target = EventId { calendar: MINE, event: "review".to_owned(), instance: None };
    // Someone moves it to another room meanwhile.
    google.put(
        PRIMARY,
        json!({ "id": "review", "summary": "Review", "location": "Room 7", "start": { "date": "2026-12-07" } }),
    );
    let answer = perform(&google, &call(Work::Update { target, changes: edited }, Vec::new(), false)).unwrap();
    assert_eq!((answer.events[0].title.as_str(), answer.events[0].location.as_str()), ("Design review", "Room 7"));
    assert_eq!(sent(google.asked().last().unwrap()), json!({ "summary": "Design review" }));
}

#[test]
fn guests_change_over_the_latest_list_written_only_if_nobody_changed_it_since() {
    let google = google();
    let party = |guests: &[&str]| {
        let attendees: Vec<Value> =
            guests.iter().map(|email| json!({ "email": email, "responseStatus": "accepted" })).collect();
        json!({ "id": "party", "summary": "Party", "start": { "date": "2026-12-24" }, "attendees": attendees })
    };
    google.put(PRIMARY, party(&["ploy@example.com"]));
    // Someone adds a guest elsewhere.
    google.put(PRIMARY, party(&["ploy@example.com", "som@example.com"]));
    let added = GuestChanges {
        added: vec![Attendee::new("anan@example.com")],
        removed: BTreeSet::new(),
        optional: BTreeMap::new(),
    };
    let edit = EventChanges { guests: Some(added), ..EventChanges::default() };
    let target = EventId { calendar: MINE, event: "party".to_owned(), instance: None };
    let update = call(Work::Update { target, changes: edit }, Vec::new(), false);
    google.answer_next(Method::Patch, refusing(412, "conditionNotMet", "Precondition Failed"));
    let answer = perform(&google, &update).unwrap();
    let emails: Vec<&str> = answer.events[0].attendees.iter().map(|guest| guest.email.as_str()).collect();
    assert_eq!(emails, ["ploy@example.com", "som@example.com", "anan@example.com"]);
    let patch = google.asked().into_iter().rfind(|request| request.method == Method::Patch).unwrap();
    assert!(patch.headers.iter().any(|(name, _)| *name == "If-Match"));

    for _ in 0..MOST_RACES {
        google.answer_next(Method::Patch, refusing(412, "conditionNotMet", "Precondition Failed"));
    }
    assert!(matches!(perform(&google, &update), Err(CallError::Trouble(_))));

    google.put(PRIMARY, party(&["ploy@example.com"]).merged(json!({ "attendeesOmitted": true })));
    assert!(matches!(perform(&google, &update), Err(CallError::Server(ServerError::Refused(_)))));
}

#[test]
fn an_instance_with_no_id_here_is_found_where_its_series_puts_it() {
    let google = google();
    standup(&google);
    let series = kept(&google, PRIMARY, "standup");
    let start = InstanceStart::At(at("2026-12-14T02:30:00Z"));
    let row = series.instance_row(start, &jiff::tz::TimeZone::get("Asia/Bangkok").unwrap());
    let target = row.id();
    let edit = EventChanges { title: Some("Standup with Ploy".to_owned()), ..EventChanges::default() };
    let answer = perform(&google, &call(Work::Update { target, changes: edit }, vec![row], false)).unwrap();
    let changed = &answer.events[0];
    assert_eq!(changed.remote, "standup_20261214T023000Z");
    assert_eq!(changed.series, Series::Instance { series: "standup".to_owned(), start });
    assert_eq!(kept(&google, PRIMARY, "standup_20261214T023000Z").title, "Standup with Ploy");
}

#[test]
fn deleting_what_is_gone_says_so() {
    let google = google();
    google.put(PRIMARY, json!({ "id": "lunch", "start": { "date": "2026-12-08" } }));
    let lunch = EventId { calendar: MINE, event: "lunch".to_owned(), instance: None };
    assert_eq!(
        perform(&google, &call(Work::Delete { target: lunch.clone() }, Vec::new(), false)),
        Ok(Answer::default())
    );
    assert_eq!(google.event(PRIMARY, "lunch").unwrap()["status"], "cancelled");
    assert_eq!(perform(&google, &call(Work::Delete { target: lunch }, Vec::new(), false)), Err(CallError::Gone));

    standup(&google);
    let instance = EventId {
        calendar: MINE,
        event: "standup".to_owned(),
        instance: Some(InstanceStart::At(at("2026-12-21T02:30:00Z"))),
    };
    assert_eq!(perform(&google, &call(Work::Delete { target: instance }, Vec::new(), false)), Ok(Answer::default()));
    assert_eq!(google.event(PRIMARY, "standup_20261221T023000Z").unwrap()["status"], "cancelled");
    assert_eq!(google.event(PRIMARY, "standup").unwrap()["status"], "confirmed");
}

#[test]
fn an_answer_to_an_invitation_is_the_calendars_alone() {
    let google = google();
    google.put(
        PRIMARY,
        json!({
            "id": "party", "summary": "Party", "start": { "date": "2026-12-24" },
            "organizer": { "email": "ploy@example.com" },
            "attendees": [
                { "email": "ploy@example.com", "organizer": true, "responseStatus": "accepted" },
                { "email": PRIMARY, "self": true, "responseStatus": "needsAction" },
                { "email": "anan@example.com", "responseStatus": "needsAction" },
            ],
        }),
    );
    let row = kept(&google, PRIMARY, "party").responding(Response::Accepted, Some("See you".to_owned()));
    let target = row.id();
    let respond = Work::Respond { target, response: Response::Accepted, comment: Some("See you".to_owned()) };
    let answer = perform(&google, &call(respond.clone(), vec![row.clone()], false)).unwrap();
    let me = answer.events[0].self_attendee().unwrap();
    assert_eq!((me.response, me.comment.as_deref()), (Response::Accepted, Some("See you")));
    let anan = answer.events[0].attendees.iter().find(|guest| guest.is("anan@example.com")).unwrap();
    assert_eq!(anan.response, Response::NeedsAction);
    let asked = google.asked().pop().unwrap();
    assert_eq!(sent(&asked)["attendeesOmitted"], true);
    assert!(asked.url.contains("sendUpdates=externalOnly"), "an organizer elsewhere hears of it by email only");

    let mut stranger = row;
    stranger.attendees.retain(|guest| !guest.is_self);
    assert!(matches!(
        perform(&google, &call(respond.clone(), vec![stranger], false)),
        Err(CallError::Server(ServerError::Refused(_)))
    ));
    // Read since as deleted elsewhere: there is no invitation left to answer.
    assert_eq!(perform(&google, &call(respond, Vec::new(), false)), Err(CallError::Gone));
}

#[test]
fn an_event_moves_to_another_calendar_once() {
    let google = google();
    google.put(PRIMARY, json!({ "id": "lunch", "summary": "Lunch", "start": { "date": "2026-12-08" } }));
    let lunch = EventId { calendar: MINE, event: "lunch".to_owned(), instance: None };
    let answer = perform(&google, &call(Work::Move { event: lunch.clone(), to: SHARED }, Vec::new(), false)).unwrap();
    assert_eq!((answer.events[0].calendar, answer.events[0].remote.as_str()), (SHARED, "lunch"));
    assert_eq!(answer.removed, [lunch]);
    assert_eq!(kept(&google, TEAM, "lunch").title, "Lunch");
    assert_eq!(google.event(PRIMARY, "lunch").unwrap()["status"], "cancelled");

    google.put(PRIMARY, json!({ "id": "dinner", "summary": "Dinner", "start": { "date": "2026-12-08" } }));
    let dinner = EventId { calendar: MINE, event: "dinner".to_owned(), instance: None };
    google.lose_answer_to(Method::Post);
    let moving = Work::Move { event: dinner, to: SHARED };
    assert!(perform(&google, &call(moving.clone(), Vec::new(), false)).is_err());
    let answer = perform(&google, &call(moving, Vec::new(), true)).unwrap();
    assert_eq!(answer.events[0].calendar, SHARED);
    assert_eq!(kept(&google, TEAM, "dinner").title, "Dinner");
}

#[test]
fn an_event_moves_back_to_a_calendar_it_left() {
    let google = google();
    google.put(PRIMARY, json!({ "id": "lunch", "summary": "Lunch", "start": { "date": "2026-12-08" } }));
    let on = |calendar| EventId { calendar, event: "lunch".to_owned(), instance: None };
    perform(&google, &call(Work::Move { event: on(MINE), to: SHARED }, Vec::new(), false)).unwrap();
    // What it left behind is cancelled there: it says nothing of the move back.
    let back = perform(&google, &call(Work::Move { event: on(SHARED), to: MINE }, Vec::new(), true)).unwrap();
    assert_eq!((back.events[0].calendar, back.events[0].status), (MINE, Status::Confirmed));
    assert_eq!(google.event(PRIMARY, "lunch").unwrap()["status"], "confirmed");
    assert_eq!(google.event(TEAM, "lunch").unwrap()["status"], "cancelled");
}

#[test]
fn a_copy_an_invitation_put_on_a_calendar_isnt_an_event_moved_there() {
    let google = google();
    let party = json!({ "id": "party", "summary": "Party", "start": { "date": "2026-12-24" } });
    google.put(PRIMARY, party.clone());
    google.put(TEAM, party.merged(json!({ "organizer": { "email": PRIMARY } })));
    let party = EventId { calendar: MINE, event: "party".to_owned(), instance: None };
    let moving = Work::Move { event: party, to: SHARED };
    google.answer_next(Method::Post, refusing(403, "forbidden", "Forbidden"));
    let refused = perform(&google, &call(moving, Vec::new(), true));
    assert_eq!(refused, Err(CallError::Server(ServerError::Refused("Forbidden".to_owned()))));
}

#[test]
fn an_event_stays_when_the_calendar_it_was_to_go_to_is_gone() {
    let google = google();
    google.put(PRIMARY, json!({ "id": "lunch", "summary": "Lunch", "start": { "date": "2026-12-08" } }));
    let lunch = EventId { calendar: MINE, event: "lunch".to_owned(), instance: None };
    let mut moving = call(Work::Move { event: lunch.clone(), to: SHARED }, Vec::new(), false);
    moving.calendars.insert(SHARED, "gone@group.calendar.google.com".to_owned());
    let refused = Err(CallError::Server(ServerError::Refused(NO_CALENDAR.to_owned())));
    assert_eq!(perform(&google, &moving), refused, "the event isn't gone: only where it was to go");
    // Gone from the account's list already.
    moving.calendars.remove(&SHARED);
    assert_eq!(perform(&google, &moving), refused);
    assert_eq!(google.event(PRIMARY, "lunch").unwrap()["status"], "confirmed");

    google.put(PRIMARY, json!({ "id": "lunch", "status": "cancelled" }));
    let moving = call(Work::Move { event: lunch, to: SHARED }, Vec::new(), false);
    assert_eq!(perform(&google, &moving), Err(CallError::Gone), "deleted elsewhere since");
}

#[test]
fn an_event_isnt_made_on_a_calendar_that_is_gone() {
    let google = google();
    let mut making = call(Work::Create(review()), Vec::new(), false);
    making.calendars.insert(MINE, "gone@group.calendar.google.com".to_owned());
    let refused = Err(CallError::Server(ServerError::Refused(NO_CALENDAR.to_owned())));
    assert_eq!(perform(&google, &making), refused);
}

/// A weekly series on Google Calendar with an instance changed on its own, and what splits it at
/// that instance: the rows it goes by, how it ends, and the series it goes on as.
struct Splitting {
    work: Work,
    rows: Vec<Event>,
    ending: Recurrence,
    late: EventId,
    following: Event,
}

impl Splitting {
    /// The split asked for, `reached` when an earlier try may have got through.
    fn call(&self, reached: bool) -> Call {
        call(self.work.clone(), self.rows.clone(), reached)
    }
}

fn splitting(google: &GoogleCalendar) -> Splitting {
    standup(google);
    google.put(
        PRIMARY,
        json!({ "id": "standup_20261221T023000Z", "recurringEventId": "standup", "summary": "Standup (late)",
                "originalStartTime": { "dateTime": "2026-12-21T02:30:00Z" },
                "start": { "dateTime": "2026-12-21T03:00:00Z" }, "end": { "dateTime": "2026-12-21T03:15:00Z" } }),
    );
    let ending = Recurrence { lines: vec!["RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20261220T165959Z".to_owned()] };
    let mut master = kept(google, PRIMARY, "standup");
    master.series = Series::Recurring(ending.clone());
    let mut late = kept(google, PRIMARY, "standup_20261221T023000Z");
    late.status = Status::Cancelled;
    let at_split = InstanceStart::At(at("2026-12-21T02:30:00Z"));
    let mut following = Event::new(
        MINE,
        "fffffffffffffffffffffffff0",
        EventTime::timed(at("2026-12-21T03:00:00Z"), at("2026-12-21T03:15:00Z"), Some("Asia/Bangkok")),
    );
    following.series = Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY;BYDAY=MO".to_owned()] });
    let work = Work::Split { series: master.id(), at: at_split, following: Some(following.clone()) };
    Splitting { work, late: late.id(), rows: vec![master, late], ending, following }
}

#[test]
fn a_split_ends_the_series_and_starts_the_following_in_its_place() {
    let google = google();
    let split = splitting(&google);
    let answer = perform(&google, &split.call(false)).unwrap();
    assert_eq!(answer.events[0].series, Series::Recurring(split.ending));
    assert_eq!(answer.events[1].remote, split.following.remote);
    assert_eq!(answer.removed, [split.late]);
    assert_eq!(google.event(PRIMARY, "standup_20261221T023000Z").unwrap()["status"], "cancelled");
    assert_eq!(kept(&google, PRIMARY, &split.following.remote).time, split.following.time);
}

#[test]
fn a_split_of_a_series_with_nothing_left_before_it_deletes_the_series() {
    let google = google();
    let mut split = splitting(&google);
    // Moved elsewhere since, to begin no sooner than the split.
    split.rows[0].status = Status::Cancelled;
    google.answer_next(Method::Delete, refusing(403, "forbidden", "Forbidden"));
    let refused = perform(&google, &split.call(false)).unwrap_err();
    assert_eq!(refused, CallError::Server(ServerError::Refused("Forbidden".to_owned())));
    assert_eq!(google.event(PRIMARY, &split.following.remote).unwrap()["status"], "cancelled", "taken back");

    // The answer to its deletion lost, and asked again.
    google.lose_answer_to(Method::Delete);
    assert!(perform(&google, &split.call(true)).is_err());
    let answer = perform(&google, &split.call(true)).unwrap();
    assert_eq!(answer.removed, [split.rows[0].id()]);
    assert_eq!(google.event(PRIMARY, "standup").unwrap()["status"], "cancelled");
    assert_eq!(answer.events.len(), 1);
    assert_eq!(kept(&google, PRIMARY, &split.following.remote).status, Status::Confirmed);
}

#[test]
fn a_split_google_calendar_wont_take_leaves_the_series_whole() {
    // Turned down for what goes on: the series isn't touched.
    let google = google();
    let split = splitting(&google);
    let whole = google.event(PRIMARY, "standup").unwrap();
    google.answer_next(Method::Post, refusing(400, "invalid", "Invalid attendee email."));
    let refused = perform(&google, &split.call(false)).unwrap_err();
    assert_eq!(refused, CallError::Server(ServerError::Refused("Invalid attendee email.".to_owned())));
    assert_eq!(google.event(PRIMARY, "standup").unwrap(), whole);

    // Turned down for how the series ends: what goes on is taken back.
    google.answer_next(Method::Patch, refusing(403, "forbidden", "Forbidden"));
    let refused = perform(&google, &split.call(false)).unwrap_err();
    assert_eq!(refused, CallError::Server(ServerError::Refused("Forbidden".to_owned())));
    assert_eq!(google.event(PRIMARY, "standup").unwrap(), whole);
    assert_eq!(google.event(PRIMARY, &split.following.remote).unwrap()["status"], "cancelled");

    // Asked again, both go through, what was taken back made anew.
    let answer = perform(&google, &split.call(true)).unwrap();
    assert_eq!(answer.events[0].series, Series::Recurring(split.ending.clone()));
    assert_eq!(kept(&google, PRIMARY, &split.following.remote).time, split.following.time);
    assert_eq!(kept(&google, PRIMARY, &split.following.remote).status, Status::Confirmed);
}

#[test]
fn a_split_whose_answers_are_lost_is_done_once() {
    // Of its three requests, the answer to each in turn never comes.
    for lost in [Method::Post, Method::Patch, Method::Delete] {
        let google = google();
        let split = splitting(&google);
        google.lose_answer_to(lost);
        let unanswered = perform(&google, &split.call(false));
        assert!(matches!(unanswered, Err(CallError::Server(ServerError::Unavailable(_)))), "{unanswered:?}");
        let gone_on = google.event(PRIMARY, &split.following.remote);
        assert!(gone_on.is_some(), "the series never ends with nothing going on in its place");

        let answer = perform(&google, &split.call(true)).unwrap();
        assert_eq!(answer.events[0].series, Series::Recurring(split.ending.clone()), "{lost:?}");
        assert_eq!(answer.events[1].remote, split.following.remote);
        assert_eq!(answer.removed, std::slice::from_ref(&split.late));
        assert_eq!(google.ids(PRIMARY).len(), 3, "the series, its instance, and one that goes on");
    }
}

#[test]
fn an_edit_of_an_event_deleted_meanwhile_finds_it_gone() {
    let google = google();
    google.put(PRIMARY, json!({ "id": "lunch", "summary": "Lunch", "start": { "date": "2026-12-08" } }));
    let target = EventId { calendar: MINE, event: "lunch".to_owned(), instance: None };
    let edit = EventChanges { title: Some("Late lunch".to_owned()), ..EventChanges::default() };
    let update = call(Work::Update { target, changes: edit }, Vec::new(), false);
    // Google Calendar may take an edit of what it keeps of an event deleted, and leave it so.
    let left = json!({ "id": "lunch", "status": "cancelled", "summary": "Late lunch" });
    google.answer_next(Method::Patch, answer(200, &left.to_string()));
    assert_eq!(perform(&google, &update), Err(CallError::Gone));
    google.put(PRIMARY, json!({ "id": "lunch", "status": "cancelled" }));
    assert_eq!(perform(&google, &update), Err(CallError::Gone));
}

#[test]
fn an_event_deleted_is_put_back() {
    let google = google();
    let lunch = json!({ "id": "lunch", "summary": "Lunch", "start": { "date": "2026-12-08" } });
    for (status, was) in [("confirmed", Status::Confirmed), ("tentative", Status::Tentative)] {
        google.put(PRIMARY, lunch.clone().merged(json!({ "status": status })));
        let had = kept(&google, PRIMARY, "lunch");
        google.put(PRIMARY, lunch.clone().merged(json!({ "status": "cancelled" })));
        let answer = perform(&google, &call(Work::Restore(had), Vec::new(), false)).unwrap();
        assert_eq!(answer.events[0].status, was);
        assert_eq!(google.event(PRIMARY, "lunch").unwrap()["status"], status);
    }
}

#[test]
fn an_event_google_calendar_has_no_copy_of_is_put_back_by_making_it() {
    let google = google();
    let answer = perform(&google, &call(Work::Restore(review()), Vec::new(), false)).unwrap();
    assert_eq!(
        (answer.events[0].remote.as_str(), answer.events[0].time.clone()),
        (review().remote.as_str(), review().time)
    );
    assert_eq!(google.ids(PRIMARY), [review().remote]);
}

#[test]
fn an_instance_deleted_is_put_back_as_it_was() {
    let google = google();
    standup(&google);
    let moved = json!({ "id": "standup_20261214T023000Z", "summary": "Standup, late", "recurringEventId": "standup",
                        "originalStartTime": { "dateTime": "2026-12-14T02:30:00Z" },
                        "start": { "dateTime": "2026-12-14T04:00:00Z" }, "end": { "dateTime": "2026-12-14T04:30:00Z" } });
    google.put(PRIMARY, moved);
    let had = kept(&google, PRIMARY, "standup_20261214T023000Z");
    let deleting = Work::Delete { target: had.id() };
    perform(&google, &call(deleting, vec![had.clone()], false)).unwrap();
    assert!(google.event(PRIMARY, &had.remote).unwrap().get("summary").is_none(), "no more is kept of it than where");

    let answer = perform(&google, &call(Work::Restore(had.clone()), Vec::new(), false)).unwrap();
    let back = &answer.events[0];
    assert_eq!((back.id(), back.title.as_str(), &back.time), (had.id(), "Standup, late", &had.time));
}

#[test]
fn a_calendars_place_in_the_list_changes() {
    let google = google();
    let rename = Work::ChangeCalendar { calendar: SHARED, change: CalendarListChange::Name(Some("Us".to_owned())) };
    let answer = perform(&google, &call(rename, Vec::new(), false)).unwrap();
    assert_eq!(answer.calendar.unwrap().title(), "Us");
    let hide = Work::ChangeCalendar { calendar: SHARED, change: CalendarListChange::Hidden(true) };
    let hidden = perform(&google, &call(hide, Vec::new(), false)).unwrap().calendar.unwrap();
    assert!(hidden.hidden && !hidden.selected);
    assert_eq!(google.calendar(TEAM).unwrap()["summaryOverride"], "Us");
}

#[test]
fn a_calendar_comes_off_the_list_once_however_often_it_is_asked() {
    let google = google();
    let unsubscribe = call(Work::Unsubscribe { calendar: SHARED }, Vec::new(), false);
    assert_eq!(perform(&google, &unsubscribe), Ok(Answer::default()));
    let asked = google.asked();
    assert_eq!(
        (asked[0].method, asked[0].url.ends_with("/users/me/calendarList/team%40group.calendar.google.com")),
        (Method::Delete, true)
    );
    assert_eq!(google.calendar(TEAM).unwrap()["deleted"], true);
    assert_eq!(perform(&google, &unsubscribe), Err(CallError::Gone), "already off it");
}

#[test]
fn a_call_to_a_calendar_gone_from_the_list_is_gone() {
    let google = google();
    let mut lost = call(Work::Create(review()), Vec::new(), false);
    lost.calendars.clear();
    assert_eq!(perform(&google, &lost), Err(CallError::Gone));
    assert!(google.asked().is_empty());
}

/// A JSON object with another's fields over its own.
trait Merged {
    fn merged(self, other: Value) -> Value;
}

impl Merged for Value {
    fn merged(mut self, other: Value) -> Value {
        if let (Some(into), Value::Object(other)) = (self.as_object_mut(), other) {
            into.extend(other);
        }
        self
    }
}
