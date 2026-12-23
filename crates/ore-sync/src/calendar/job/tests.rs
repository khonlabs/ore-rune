use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use jiff::Timestamp;
use ore_calendar::busy::{BusyQuery, BusyTimes, FreeBusy};
use ore_calendar::request::{Answer, Outcome, RequestId, Work};
use ore_calendar::store::{CalendarList, Call};
use ore_calendar::sync::EventRead;
use ore_calendar::{Calendar, CalendarId, Event, EventTime, Palette, Settings, Window};
use ore_core::{AccountId, ServerError};

use super::{AccountRead, Done, Job, Performed, run};
use crate::calendar::{CalendarSession, CallError, EventsRead, Next};

const WORK: CalendarId = CalendarId(1);

/// A calendar service that answers as it is told, noting what it was asked.
#[derive(Default)]
struct Scripted {
    palette: Option<Result<Palette, ServerError>>,
    settings: Option<Result<Settings, ServerError>>,
    answers: VecDeque<Result<Answer, CallError>>,
    asked: Vec<String>,
}

impl CalendarSession for Scripted {
    fn calendars(&mut self, token: Option<&str>) -> Result<CalendarList, ServerError> {
        self.asked.push(format!("calendars {token:?}"));
        Ok(CalendarList { token: Some("list-2".to_owned()), ..CalendarList::default() })
    }

    fn palette(&mut self) -> Result<Palette, ServerError> {
        self.asked.push("palette".to_owned());
        self.palette.take().unwrap_or_else(|| Ok(Palette::default()))
    }

    fn settings(&mut self) -> Result<Settings, ServerError> {
        self.asked.push("settings".to_owned());
        self.settings.take().unwrap_or_else(|| Ok(Settings::default()))
    }

    fn events(&mut self, calendar: &Calendar, read: &EventRead, page: Option<&str>) -> Result<EventsRead, ServerError> {
        self.asked.push(format!("events {} {read:?} {page:?}", calendar.remote));
        Ok(EventsRead::Page { events: Vec::new(), removed: Vec::new(), next: Next::End { token: None } })
    }

    fn perform(&mut self, call: &Call) -> Result<Answer, CallError> {
        self.asked.push(format!("perform {:?}", call.request));
        self.answers.pop_front().expect("an answer for each call")
    }

    fn subscribe(&mut self, remote: &str) -> Result<Calendar, ServerError> {
        self.asked.push(format!("subscribe {remote}"));
        Ok(Calendar::new(CalendarId::default(), AccountId::default(), remote, "Team"))
    }

    fn busy(&mut self, query: &BusyQuery) -> Result<BusyTimes, ServerError> {
        self.asked.push(format!("busy {}", query.people.join(" ")));
        Ok(query.people.iter().map(|person| (person.clone(), FreeBusy::Unknown)).collect())
    }
}

fn call(request: u64) -> Call {
    let event = Event::new(WORK, format!("event{request}"), EventTime::day("2026-12-07".parse().unwrap()));
    Call {
        request: RequestId(request),
        account: AccountId(1),
        work: Work::Create(event),
        notify: false,
        reached: false,
        calendars: BTreeMap::from([(WORK, "work".to_owned())]),
        rows: Vec::<Arc<Event>>::new(),
    }
}

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

#[test]
fn the_list_is_read_from_its_token_and_with_colours_and_settings_only_when_whole() {
    let mut session = Scripted::default();
    let listed = run(&mut session, Job::List { since: Some("list-1".to_owned()) });
    let calendars = CalendarList { token: Some("list-2".to_owned()), ..CalendarList::default() };
    let bare = AccountRead { calendars: calendars.clone(), palette: None, settings: None };
    assert_eq!(listed, Done::Listed { whole: false, result: Ok(bare) });
    assert_eq!(session.asked, [r#"calendars Some("list-1")"#]);

    let mut session = Scripted::default();
    let listed = run(&mut session, Job::List { since: None });
    let whole = AccountRead { calendars, palette: Some(Palette::default()), settings: Some(Settings::default()) };
    assert_eq!(listed, Done::Listed { whole: true, result: Ok(whole) });
    assert_eq!(session.asked, ["calendars None", "palette", "settings"]);
}

#[test]
fn colours_or_settings_refused_leave_the_accounts_while_a_failure_that_stops_everything_fails_the_list() {
    let refused = ServerError::Refused("Not for this account.".to_owned());
    let mut session = Scripted { settings: Some(Err(refused)), ..Scripted::default() };
    let Done::Listed { result: Ok(read), .. } = run(&mut session, Job::List { since: None }) else { panic!("listed") };
    assert_eq!((read.palette, read.settings), (Some(Palette::default()), None));

    let mut session = Scripted { palette: Some(Err(offline())), ..Scripted::default() };
    let listed = run(&mut session, Job::List { since: None });
    assert_eq!(listed, Done::Listed { whole: true, result: Err(offline()) });
    assert_eq!(session.asked, ["calendars None", "palette"], "nothing more is asked");
}

#[test]
fn a_page_is_read_as_the_job_says_and_handed_back_with_its_read() {
    let mut session = Scripted::default();
    let calendar = Calendar::new(WORK, AccountId(1), "work", "Work");
    let read = EventRead::Since(Timestamp::from_second(1_765_000_000).unwrap());
    let done =
        run(&mut session, Job::Read { calendar: Box::new(calendar), read: read.clone(), page: Some("p-2".to_owned()) });
    let page = EventsRead::Page { events: Vec::new(), removed: Vec::new(), next: Next::End { token: None } };
    assert_eq!(done, Done::Read { calendar: WORK, read: read.clone(), result: Ok(page) });
    assert_eq!(session.asked, [format!(r#"events work {read:?} Some("p-2")"#)]);
}

#[test]
fn each_call_is_answered_in_its_services_terms() {
    let made = Answer::default();
    let mut session = Scripted {
        answers: VecDeque::from([
            Ok(made.clone()),
            Err(CallError::Gone),
            Err(CallError::Trouble("Someone kept changing it.".to_owned())),
            Err(CallError::Server(ServerError::Garbled("Unreadable.".to_owned()))),
            Err(CallError::Server(ServerError::Refused("Not yours to change.".to_owned()))),
        ]),
        ..Scripted::default()
    };
    let Done::Performed(Performed { answers, failure }) = run(&mut session, Job::Perform((1..=5).map(call).collect()))
    else {
        panic!("performed")
    };
    let outcomes: Vec<Outcome> = answers.into_iter().map(|(_, outcome)| outcome).collect();
    assert_eq!(
        outcomes,
        [
            Outcome::Done(made),
            Outcome::Gone,
            Outcome::Trouble("Someone kept changing it.".to_owned()),
            Outcome::Trouble("Unreadable.".to_owned()),
            Outcome::Refused("Not yours to change.".to_owned()),
        ]
    );
    assert_eq!(failure, None);
}

/// How the service answered each of four calls, the first three as `answers` says, with what stopped
/// the job, and how many it was asked.
fn performed(answers: [Result<Answer, ServerError>; 3]) -> (Vec<Outcome>, Option<ServerError>, usize) {
    let answers = answers.into_iter().map(|answer| answer.map_err(CallError::Server)).chain([Ok(Answer::default())]);
    let mut session = Scripted { answers: answers.collect(), ..Scripted::default() };
    let done = run(&mut session, Job::Perform((1..=4).map(call).collect()));
    let Done::Performed(Performed { answers, failure }) = done else { panic!("performed") };
    (answers.into_iter().map(|(_, outcome)| outcome).collect(), failure, session.asked.len())
}

#[test]
fn a_change_the_service_fails_at_alone_waits_while_the_others_go() {
    let done = || Outcome::Done(Answer::default());
    let fine = || Ok(Answer::default());
    let (outcomes, failure, _) = performed([Err(offline()), fine(), fine()]);
    assert_eq!(outcomes, [Outcome::Unreachable, done(), done(), done()]);
    assert_eq!(failure, None, "it answers for the rest");
    let (outcomes, failure, _) = performed([Err(offline()), fine(), Err(offline())]);
    assert_eq!(outcomes, [Outcome::Unreachable, done(), Outcome::Unreachable, done()]);
    assert_eq!(failure, None);
}

#[test]
fn a_service_that_is_gone_or_wants_no_more_leaves_the_rest_for_later_untried() {
    let (outcomes, failure, asked) = performed([Ok(Answer::default()), Err(offline()), Err(offline())]);
    let later = Outcome::Unreachable;
    assert_eq!(outcomes, [Outcome::Done(Answer::default()), later.clone(), later.clone(), later.clone()]);
    assert_eq!((failure, asked), (Some(offline()), 3), "the fourth wasn't asked");

    let slowed = ServerError::RateLimited("Slow down.".to_owned());
    let (outcomes, failure, asked) = performed([Err(slowed.clone()), Ok(Answer::default()), Ok(Answer::default())]);
    assert_eq!(outcomes, [later.clone(), later.clone(), later.clone(), later]);
    assert_eq!((failure, asked), (Some(slowed), 1));
}

#[test]
fn a_job_no_worker_could_do_fails_with_its_calls_asked_again_later() {
    let failed = Job::Perform(vec![call(1)]).failed(offline());
    let expected = Performed { answers: vec![(call(1), Outcome::Unreachable)], failure: Some(offline()) };
    assert_eq!(failed, Done::Performed(expected));
    assert_eq!(Job::List { since: None }.failed(offline()), Done::Listed { whole: true, result: Err(offline()) });
    assert_eq!(
        Job::Subscribe { remote: "team@example.com".to_owned() }.failed(offline()),
        Done::Subscribed { remote: "team@example.com".to_owned(), result: Err(offline()) }
    );
    let query = ploy_busy();
    assert_eq!(Job::Busy { query: query.clone() }.failed(offline()), Done::Busy { query, result: Err(offline()) });
}

/// Asking when Ploy is busy over the first hour.
fn ploy_busy() -> BusyQuery {
    let window = Window::new(Timestamp::UNIX_EPOCH, Timestamp::from_second(3_600).unwrap());
    BusyQuery { people: vec!["ploy@example.com".to_owned()], window }
}

#[test]
fn a_calendar_is_added_by_the_id_asked_and_handed_back_with_it() {
    let mut session = Scripted::default();
    let added = run(&mut session, Job::Subscribe { remote: "team@example.com".to_owned() });
    let team = Calendar::new(CalendarId::default(), AccountId::default(), "team@example.com", "Team");
    assert_eq!(added, Done::Subscribed { remote: "team@example.com".to_owned(), result: Ok(Box::new(team)) });
    assert_eq!(session.asked, ["subscribe team@example.com"]);
}

#[test]
fn when_people_are_busy_is_asked_and_handed_back_with_the_question() {
    let mut session = Scripted::default();
    let query = ploy_busy();
    let found = run(&mut session, Job::Busy { query: query.clone() });
    let unknown = BusyTimes::from([("ploy@example.com".to_owned(), FreeBusy::Unknown)]);
    assert_eq!(found, Done::Busy { query, result: Ok(unknown) });
    assert_eq!(session.asked, ["busy ploy@example.com"]);
}
