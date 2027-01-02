//! What the demo account's calendars hold: a believable few weeks around today, made to show what a
//! calendar has to: series, with an instance moved and one cancelled; invitations answered each way
//! and one not yet; the kinds of events Google Calendar has besides the usual; events at the same
//! time, whole days and several, a yearly birthday, and the holidays of this year and the next. The
//! team's kickoff two years back is older than sync keeps: a search of the service finds it. The
//! calendars shared with the account have a few events of their own, for when it adds them; the
//! colleagues' fill the day of the review, for Find a Time to work around.
//! Everything is placed by the days of the week around today, read in the person's zone.

use std::sync::Arc;

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use ore_calendar::event::{
    AutoDecline, Availability, ChatStatus, Conference, Kind, KindDetails, Reminder, Reminders, WorkPlace,
};
use ore_calendar::grid::week_start;
use ore_calendar::time::{add_days, instant};
use ore_calendar::{
    Attendee, CalendarId, Event, EventTime, InstanceStart, Person, Recurrence, Response, Series, Status,
};
use ore_core::Account;

use super::{HOLIDAYS, LUNCH_CLUB, MIKA_CALENDAR, PLOY_CALENDAR, TEAM};
use crate::app::sync::demo::{SPRINT_REVIEW, SPRINT_REVIEW_AT};

/// The people the demo account works with, as its mail knows them.
const PLOY: Someone = Someone { email: PLOY_CALENDAR, name: "Ploy Srisuk" };
const MIKA: Someone = Someone { email: MIKA_CALENDAR, name: "Mika Lindqvist" };
const ANAN: Someone = Someone { email: "anan@example.org", name: "Anan Thongdee" };

/// Thailand's holidays on the same day each year, by month, day, how many days and name.
const HOLIDAY_DAYS: [(i8, i8, i32, &str); 13] = [
    (1, 1, 1, "New Year’s Day"),
    (4, 6, 1, "Chakri Memorial Day"),
    (4, 13, 3, "Songkran Festival"),
    (5, 1, 1, "National Labour Day"),
    (5, 4, 1, "Coronation Day"),
    (6, 3, 1, "Queen Suthida’s Birthday"),
    (7, 28, 1, "King’s Birthday"),
    (8, 12, 1, "Mother’s Day"),
    (10, 13, 1, "King Bhumibol Memorial Day"),
    (10, 23, 1, "Chulalongkorn Day"),
    (12, 5, 1, "Father’s Day"),
    (12, 10, 1, "Constitution Day"),
    (12, 31, 1, "New Year’s Eve"),
];

/// What the busy weeks around today are filled with, beside the events that show something.
const ROUTINE: [&str; 6] = ["Customer call", "Roadmap", "Interview", "Budget review", "Workshop", "Sprint planning"];

/// Someone named on the demo's events.
#[derive(Clone, Copy)]
struct Someone {
    email: &'static str,
    name: &'static str,
}

impl Someone {
    fn person(self) -> Person {
        Person { email: Some(self.email.into()), name: Some(self.name.into()), is_self: false }
    }

    fn guest(self, response: Response) -> Attendee {
        Attendee { name: Some(self.name.into()), response, ..Attendee::new(self.email) }
    }
}

/// The events around `now`, read in `zone`, of `owner`'s calendars and of those shared with it,
/// each with the calendar it is on.
pub(super) fn around(owner: &Account, now: Timestamp, zone: &TimeZone) -> Vec<(String, Event)> {
    let week = Week::around(owner, now, zone);
    let mut events = Vec::new();
    let mut on = |calendar: &str, made: Vec<Event>| events.extend(made.into_iter().map(|e| (calendar.to_owned(), e)));
    on(&owner.email, week.own());
    on(TEAM, week.team());
    on(HOLIDAYS, week.holidays());
    on(&owner.email, week.routine(|index| index % 3 != 0));
    on(TEAM, week.routine(|index| index % 3 == 0));
    on(PLOY_CALENDAR, week.ploys());
    on(MIKA_CALENDAR, week.mikas());
    on(LUNCH_CLUB, week.lunch_club());
    events
}

/// The week around today, and who the account is, that the events are placed by.
struct Week {
    me: Person,
    my_email: String,
    today: Date,
    monday: Date,
    zone: TimeZone,
    zone_name: Option<String>,
}

impl Week {
    fn around(owner: &Account, now: Timestamp, zone: &TimeZone) -> Self {
        let today = zone.to_datetime(now).date();
        Self {
            me: Person {
                email: Some(owner.email.as_str().into()),
                name: Some(owner.display_name.as_str().into()),
                is_self: true,
            },
            my_email: owner.email.clone(),
            today,
            monday: week_start(today, Weekday::Monday),
            zone: zone.clone(),
            zone_name: zone.iana_name().map(str::to_owned),
        }
    }

    /// The day `offset` days from this week's Monday.
    fn day(&self, offset: i32) -> Date {
        add_days(self.monday, offset)
    }

    /// The moment `hour`:`minute` on the day `offset` days from this week's Monday.
    fn at(&self, offset: i32, hour: i8, minute: i8) -> Timestamp {
        instant(self.day(offset).at(hour, minute, 0, 0), &self.zone)
    }

    /// From `hour`:`minute` on the day `offset` days from this week's Monday, for `minutes`.
    fn timed(&self, offset: i32, (hour, minute): (i8, i8), minutes: i64) -> EventTime {
        let start = self.at(offset, hour, minute);
        EventTime::timed(start, start.saturating_add(minutes.minutes()).unwrap_or(start), self.zone_name.as_deref())
    }

    /// Whole days from the one `offset` days from this week's Monday, `days` of them.
    fn days(&self, offset: i32, days: i32) -> EventTime {
        EventTime::AllDay { start: self.day(offset), end: self.day(offset + days) }
    }

    /// The account itself among the guests.
    fn me_as(&self, response: Response, organizer: bool) -> Attendee {
        Attendee {
            name: self.me.name.clone(),
            response,
            is_self: true,
            organizer,
            ..Attendee::new(self.my_email.as_str())
        }
    }

    /// The account's own events: a review it called, invitations it answered each way and one it
    /// hasn't, the sprint review its mail invites it to, a weekly 1:1, a meeting at the same time
    /// as the review, focus time, an absence, where it works each day, and a birthday.
    fn own(&self) -> Vec<Event> {
        let review = Event {
            uid: Some("review@ore.example".into()),
            title: "Design review: Calendar".to_owned(),
            details: "<p>Agenda</p><ul><li>Week view</li><li>Drag to reschedule</li></ul>\
                      <p>Notes: <a href=\"https://ore.example/notes\">ore.example/notes</a></p>\
                      <p>Running late? Call the room on 02 123 4567.</p>"
                .to_owned(),
            location: "Room 4B".to_owned(),
            organizer: Some(self.me.clone()),
            attendees: vec![
                self.me_as(Response::Accepted, true),
                PLOY.guest(Response::Accepted),
                MIKA.guest(Response::Tentative),
                ANAN.guest(Response::NeedsAction),
            ],
            conference: Some(Box::new(Conference::new_google_meet("review"))),
            ..Event::new(CalendarId::default(), "review", self.timed(1, (14, 0), 60))
        };
        let invited = |remote: &str, time: EventTime, title: &str, answer: Response| Event {
            uid: Some(format!("{remote}@ore.example").into()),
            title: title.to_owned(),
            organizer: Some(PLOY.person()),
            attendees: vec![Attendee { organizer: true, ..PLOY.guest(Response::Accepted) }, self.me_as(answer, false)],
            ..Event::new(CalendarId::default(), remote, time)
        };
        let planning = Event {
            location: "https://zoom.example/j/123".to_owned(),
            ..invited("planning", self.timed(3, (11, 0), 45), "Quarterly planning", Response::NeedsAction)
        };
        let coffee = invited("coffee", self.timed(3, (16, 0), 30), "Coffee with Ploy", Response::Tentative);
        let demo = invited("vendor-demo", self.timed(2, (13, 0), 60), "Vendor demo", Response::Declined);
        // When its invitation in the mail says, whichever week it is.
        let review_ends = SPRINT_REVIEW_AT.saturating_add(1.hour()).unwrap_or(SPRINT_REVIEW_AT);
        let sprint_review = Event {
            uid: Some(SPRINT_REVIEW.into()),
            location: "Room 4B".to_owned(),
            ..invited(
                "sprint-review",
                EventTime::timed(SPRINT_REVIEW_AT, review_ends, Some("Asia/Bangkok")),
                "Sprint review",
                Response::NeedsAction,
            )
        };
        let one_on_one = Event {
            uid: Some("one-on-one@ore.example".into()),
            series: repeating("RRULE:FREQ=WEEKLY;BYDAY=TU"),
            title: "1:1 with Ploy".to_owned(),
            organizer: Some(self.me.clone()),
            attendees: vec![self.me_as(Response::Accepted, true), PLOY.guest(Response::Accepted)],
            conference: Some(Box::new(Conference::new_google_meet("one-on-one"))),
            ..Event::new(CalendarId::default(), "one-on-one", self.timed(-27, (10, 0), 30))
        };
        let focus = Event {
            title: "Focus time".to_owned(),
            kind: Kind::FocusTime(KindDetails {
                auto_decline: AutoDecline::NewOnly,
                decline_message: None,
                chat_status: Some(ChatStatus::DoNotDisturb),
            }),
            organizer: Some(self.me.clone()),
            ..Event::new(CalendarId::default(), "focus", self.timed(0, (13, 0), 120))
        };
        // At the same time as the review, and the team's release check.
        let hiring = Event {
            title: "Hiring sync".to_owned(),
            ..Event::new(CalendarId::default(), "hiring-sync", self.timed(1, (14, 30), 45))
        };
        // Tuesday and Wednesday next week.
        let away = Event {
            title: "Out of office".to_owned(),
            kind: Kind::OutOfOffice(KindDetails {
                auto_decline: AutoDecline::All,
                decline_message: Some("Away until Thursday".to_owned()),
                chat_status: None,
            }),
            organizer: Some(self.me.clone()),
            ..Event::new(CalendarId::default(), "away", self.days(8, 2))
        };
        let mut own =
            vec![review, planning, coffee, demo, sprint_review, one_on_one, hiring, focus, away, self.birthday()];
        own.extend(self.working_locations());
        own
    }

    /// Where the account works each weekday this week: the office, and home on Wednesday.
    fn working_locations(&self) -> Vec<Event> {
        (0..5)
            .map(|offset| {
                let (title, place) = match offset {
                    2 => ("Home", WorkPlace::Home),
                    _ => ("Office", WorkPlace::Office { label: Some("Bangkok HQ".to_owned()) }),
                };
                Event {
                    title: title.to_owned(),
                    availability: Availability::Free,
                    kind: Kind::WorkingLocation(place),
                    organizer: Some(self.me.clone()),
                    ..Event::new(CalendarId::default(), format!("where-{offset}"), self.days(offset, 1))
                }
            })
            .collect()
    }

    /// Ploy's birthday, the day after tomorrow, kept yearly since three years ago.
    fn birthday(&self) -> Event {
        let day = add_days(self.today, 2);
        // A birthday on 29 February falls on the 28th in the years without one.
        let first = day.checked_sub(3.years()).unwrap_or(day);
        Event {
            series: repeating("RRULE:FREQ=YEARLY"),
            title: "Ploy’s birthday".to_owned(),
            availability: Availability::Free,
            kind: Kind::Birthday,
            ..Event::new(CalendarId::default(), "birthday", EventTime::day(first))
        }
    }

    /// The team's events: the daily standup, with this Wednesday's later and Friday's off for the
    /// offsite; lunch, a release check at the same time as the review, the offsite, and the kickoff
    /// of the project two years back.
    fn team(&self) -> Vec<Event> {
        let team = Person { email: Some(TEAM.into()), name: Some("Team".into()), is_self: true };
        let standup = Event {
            uid: Some("standup@ore.example".into()),
            series: repeating("RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"),
            title: "Daily standup".to_owned(),
            organizer: Some(team),
            reminders: Reminders::Own(vec![Reminder::popup(5)]),
            conference: Some(Box::new(Conference::new_google_meet("standup"))),
            ..Event::new(CalendarId::default(), "standup", self.timed(-14, (9, 30), 15))
        };
        let instance = |offset: i32| Series::Instance {
            series: standup.remote.clone(),
            start: InstanceStart::At(self.at(offset, 9, 30)),
        };
        let later = Event {
            series: instance(2),
            title: "Daily standup (later today)".to_owned(),
            time: self.timed(2, (10, 0), 15),
            remote: Arc::default(),
            ..standup.clone()
        };
        let off = Event { series: instance(4), status: Status::Cancelled, remote: Arc::default(), ..standup.clone() };
        let lunch = Event {
            title: "Team lunch".to_owned(),
            location: "Sukhumvit Soi 31".to_owned(),
            color: Some("5".into()),
            ..Event::new(CalendarId::default(), "lunch", self.timed(4, (12, 0), 90))
        };
        let release = Event {
            title: "Release check".to_owned(),
            ..Event::new(CalendarId::default(), "release-check", self.timed(1, (14, 45), 30))
        };
        let offsite = Event {
            title: "Company offsite".to_owned(),
            location: "Hua Hin".to_owned(),
            ..Event::new(CalendarId::default(), "offsite", self.days(3, 3))
        };
        let kickoff = Event {
            title: "Project kickoff".to_owned(),
            location: "Room 4B".to_owned(),
            details: "Why Ore, who does what, and the first milestones.".to_owned(),
            organizer: Some(PLOY.person()),
            attendees: vec![
                PLOY.guest(Response::Accepted),
                MIKA.guest(Response::Accepted),
                self.me_as(Response::Accepted, false),
            ],
            ..Event::new(CalendarId::default(), "kickoff", self.timed(-2 * 52 * 7, (10, 0), 120))
        };
        vec![standup, later, off, lunch, release, offsite, kickoff]
    }

    /// The holidays of this year and the next.
    fn holidays(&self) -> Vec<Event> {
        let year = self.today.year();
        [year, year + 1]
            .into_iter()
            .flat_map(|year| HOLIDAY_DAYS.iter().map(move |holiday| (year, holiday)))
            .filter_map(|(year, &(month, day, days, title))| {
                let first = Date::new(year, month, day).ok()?;
                Some(Event {
                    title: title.to_owned(),
                    availability: Availability::Free,
                    ..Event::new(
                        CalendarId::default(),
                        format!("holiday-{}", first.strftime("%Y%m%d")),
                        EventTime::AllDay { start: first, end: add_days(first, days) },
                    )
                })
            })
            .collect()
    }

    /// Ploy's own events: a trip, and a morning out on the day of the review.
    fn ploys(&self) -> Vec<Event> {
        let trip = Event {
            title: "Chiang Mai trip".to_owned(),
            location: "Chiang Mai".to_owned(),
            ..Event::new(CalendarId::default(), "trip", self.days(8, 2))
        };
        let dentist = Event {
            title: "Dentist".to_owned(),
            ..Event::new(CalendarId::default(), "dentist", self.timed(1, (8, 30), 60))
        };
        vec![trip, dentist]
    }

    /// Mika's own events: on the day of the review, a customer's visit before lunch and a talk
    /// late in the afternoon.
    fn mikas(&self) -> Vec<Event> {
        let visit = Event {
            title: "Customer visit".to_owned(),
            location: "Sathorn".to_owned(),
            ..Event::new(CalendarId::default(), "visit", self.timed(1, (10, 30), 90))
        };
        let talk = Event {
            title: "Meetup talk".to_owned(),
            ..Event::new(CalendarId::default(), "talk", self.timed(1, (16, 0), 60))
        };
        vec![visit, talk]
    }

    /// The lunch club's weekly lunch, each Wednesday.
    fn lunch_club(&self) -> Vec<Event> {
        let lunch = Event {
            series: repeating("RRULE:FREQ=WEEKLY;BYDAY=WE"),
            title: "Lunch club".to_owned(),
            location: "Khao soi place, Soi Ari".to_owned(),
            ..Event::new(CalendarId::default(), "weekly", self.timed(-12, (12, 0), 60))
        };
        vec![lunch]
    }

    /// The routine meetings of the weekdays from two weeks back to two weeks on, those `keeps`
    /// takes by their place in that run.
    fn routine(&self, keeps: impl Fn(usize) -> bool) -> Vec<Event> {
        const MINUTES: [i64; 4] = [30, 45, 60, 90];
        (0..40)
            .filter(|index| keeps(*index))
            .map(|index| {
                let weekday = i32::try_from(index % 25).unwrap_or_default();
                let offset = -14 + weekday / 5 * 7 + weekday % 5;
                let hour = 8 + i8::try_from(index % 9).unwrap_or_default();
                let minute = if index % 2 == 0 { 0 } else { 30 };
                Event {
                    title: ROUTINE[index % ROUTINE.len()].to_owned(),
                    ..Event::new(
                        CalendarId::default(),
                        format!("routine-{index}"),
                        self.timed(offset, (hour, minute), MINUTES[index % MINUTES.len()]),
                    )
                }
            })
            .collect()
    }
}

/// A series repeating by `rule`.
fn repeating(rule: &str) -> Series {
    Series::Recurring(Recurrence { lines: vec![rule.to_owned()] })
}
