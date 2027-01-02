use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_core::AccountId;

use super::{CalendarChanges, CalendarList, CalendarStore, EventPage, Listing, SavedCalendars};
use crate::calendar::{AccessRole, Calendar, CalendarId, Palette, Settings, Swatch};
use crate::change::EventChanges;
use crate::event::{Attendee, Event, EventId, Person, Response, Series, Status};
use crate::recurrence::Recurrence;
use crate::request::{Request, RequestId, Stage, Tries, Work};
use crate::rule::Rule;
use crate::time::{EventTime, InstanceStart, Window};

mod random;

const ACCOUNT: AccountId = AccountId(1);

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn listed(remote: &str, summary: &str, access: AccessRole) -> Calendar {
    Calendar { access, ..Calendar::new(CalendarId(0), ACCOUNT, remote, summary) }
}

fn whole_list(calendars: Vec<Calendar>) -> CalendarList {
    CalendarList { calendars, removed: Vec::new(), complete: true, token: Some("list-1".to_owned()) }
}

/// A store listing a primary calendar `work` (1) and a shared calendar `team` (2).
fn store() -> CalendarStore {
    let mut store = CalendarStore::new();
    let work = Calendar { primary: true, ..listed("work", "Work", AccessRole::Owner) };
    store.apply_calendar_list(ACCOUNT, whole_list(vec![work, listed("team", "Team", AccessRole::Writer)]));
    store
}

const WORK: CalendarId = CalendarId(1);

#[test]
fn a_pass_that_reads_the_account_as_it_was_changes_nothing() {
    let mut store = store();
    let swatch = Swatch { background: "#ac725e".to_owned(), foreground: "#1d1d1d".to_owned() };
    let palette = Palette { calendars: BTreeMap::from([("1".to_owned(), swatch)]), ..Palette::default() };
    let settings = Settings { default_event_minutes: 30, reminds_answered_only: false, adds_calls: true };
    store.set_palette(ACCOUNT, palette.clone());
    store.set_settings(ACCOUNT, settings);
    store.take_changes();
    let revision = store.revision();
    let work = Calendar { primary: true, ..listed("work", "Work", AccessRole::Owner) };
    store.apply_calendar_list(ACCOUNT, whole_list(vec![work, listed("team", "Team", AccessRole::Writer)]));
    store.set_palette(ACCOUNT, palette);
    store.set_settings(ACCOUNT, settings);
    assert_eq!(store.revision(), revision, "nothing to show anew");
    assert!(store.take_changes().is_empty(), "nothing to keep");
    let token = CalendarList { token: Some("list-2".to_owned()), ..CalendarList::default() };
    store.apply_calendar_list(ACCOUNT, token);
    assert_eq!(store.revision(), revision, "where the list is read from next doesn't show");
    assert_eq!(store.take_changes().accounts.len(), 1, "a new token is kept");
}

#[test]
fn only_a_change_to_the_calendars_shows_every_event_anew() {
    let mut store = store();
    let (shown, calendars) = (store.revision(), store.calendars_revision());
    store.apply_events(page(WORK, vec![meeting(WORK, "review", "2026-12-09T14:00:00Z", "2026-12-09T15:00:00Z")]));
    assert!(store.revision() > shown && store.calendars_revision() == calendars, "an event that came");

    let swatch = Swatch { background: "#ac725e".to_owned(), foreground: "#1d1d1d".to_owned() };
    store.set_palette(ACCOUNT, Palette { events: BTreeMap::from([("1".to_owned(), swatch)]), ..Palette::default() });
    let colored = store.calendars_revision();
    assert!(colored > calendars, "the colours its events take");
    let team = Calendar { summary: "Team plan".to_owned(), ..listed("team", "Team", AccessRole::Writer) };
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: vec![team], ..CalendarList::default() });
    assert!(store.calendars_revision() > colored, "a calendar renamed");
}

const TEAM: CalendarId = CalendarId(2);

fn meeting(calendar: CalendarId, remote: &str, start: &str, end: &str) -> Event {
    Event { title: remote.to_owned(), ..Event::new(calendar, remote, EventTime::timed(at(start), at(end), None)) }
}

fn weekly(calendar: CalendarId, remote: &str, start: &str) -> Event {
    let rule: Rule = "FREQ=WEEKLY".parse().unwrap();
    let start = at(start);
    let time = EventTime::timed(start, start + jiff::SignedDuration::from_hours(1), Some("UTC"));
    Event {
        title: remote.to_owned(),
        series: Series::Recurring(Recurrence::of(&rule)),
        ..Event::new(calendar, remote, time)
    }
}

fn page(calendar: CalendarId, events: Vec<Event>) -> EventPage {
    EventPage { calendar, events, removed: Vec::new(), listing: None }
}

fn id(calendar: CalendarId, event: &str, instance: Option<InstanceStart>) -> EventId {
    EventId { calendar, event: event.into(), instance }
}

fn weeks(first: i8, last: i8) -> Window {
    Window::days(date(2026, 12, first), date(2026, 12, last), &TimeZone::UTC)
}

/// What shows in `window`: each occurrence's title and start.
fn shown(store: &CalendarStore, window: Window) -> Vec<(String, Timestamp)> {
    store
        .occurrences(window, &TimeZone::UTC)
        .into_iter()
        .map(|occurrence| (occurrence.event.title.clone(), occurrence.time.window(&TimeZone::UTC).start))
        .collect()
}

#[test]
fn a_series_counts_in_the_zone_its_calendar_is_given() {
    let mut store = store();
    // Before the clocks go back in Berlin on 25 October.
    let time = EventTime::timed(at("2026-10-19T07:00:00Z"), at("2026-10-19T08:00:00Z"), None);
    store.apply_events(page(TEAM, vec![Event { time, ..weekly(TEAM, "standup", "2026-10-19T07:00:00Z") }]));
    assert_eq!(shown(&store, weeks(7, 13)), [("standup".to_owned(), at("2026-12-07T07:00:00Z"))], "in UTC");
    let berlin = Calendar { zone: Some("Europe/Berlin".to_owned()), ..listed("team", "Team", AccessRole::Writer) };
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: vec![berlin], ..CalendarList::default() });
    assert_eq!(shown(&store, weeks(7, 13)), [("standup".to_owned(), at("2026-12-07T08:00:00Z"))], "9:00 there");
}

#[test]
fn listed_calendars_keep_their_ids_show_in_order_and_leave_with_their_events() {
    let mut store = store();
    let birthdays = listed("birthdays", "Birthdays", AccessRole::Reader);
    let alpha = listed("alpha", "Alpha squad", AccessRole::Reader);
    let list = CalendarList { calendars: vec![birthdays, alpha], ..CalendarList::default() };
    store.apply_calendar_list(ACCOUNT, list);
    let titles: Vec<(&str, CalendarId)> = store.calendars().into_iter().map(|c| (c.title(), c.id)).collect();
    assert_eq!(titles, [("Work", WORK), ("Alpha squad", CalendarId(4)), ("Birthdays", CalendarId(3)), ("Team", TEAM)]);
    assert_eq!(
        store.account(ACCOUNT).and_then(|account| account.list_token.as_deref()),
        None,
        "the last read said none"
    );
    let renamed = CalendarList {
        calendars: vec![listed("team", "Team (shared)", AccessRole::Writer)],
        ..CalendarList::default()
    };
    store.apply_calendar_list(ACCOUNT, renamed);
    assert_eq!(
        store.calendar(TEAM).map(Calendar::title),
        Some("Team (shared)"),
        "the same calendar, under the same id"
    );
    store.apply_events(page(TEAM, vec![meeting(TEAM, "standup", "2026-12-08T02:00:00Z", "2026-12-08T02:15:00Z")]));
    assert_eq!(shown(&store, weeks(7, 13)).len(), 1);
    store.take_changes();
    let removed = CalendarList { removed: vec!["team".to_owned(), "alpha".to_owned()], ..CalendarList::default() };
    store.apply_calendar_list(ACCOUNT, removed);
    assert!(store.calendar(TEAM).is_none() && shown(&store, weeks(7, 13)).is_empty());
    let changes = store.take_changes();
    assert!(changes.calendars.contains(&(TEAM, None)) && changes.calendars.contains(&(CalendarId(4), None)));
    store.apply_calendar_list(ACCOUNT, whole_list(vec![listed("work", "Work", AccessRole::Owner)]));
    assert_eq!(store.calendars().len(), 1, "a whole list leaves out what it doesn't name");
    assert_eq!(store.account(ACCOUNT).and_then(|account| account.list_token.as_deref()), Some("list-1"));
}

#[test]
fn an_account_removed_leaves_nothing_of_it_kept() {
    let mut store = store();
    store.apply_events(page(WORK, vec![meeting(WORK, "review", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z")]));
    assert_eq!(store.accounts(), BTreeSet::from([ACCOUNT]));
    store.take_changes();

    store.remove_account(ACCOUNT);
    assert!(store.accounts().is_empty());
    assert!(store.calendars().is_empty());
    let changes = store.take_changes();
    assert_eq!(changes.accounts, [(ACCOUNT, None)]);
    assert_eq!(changes.calendars, [(WORK, None), (TEAM, None)]);
    assert_eq!(changes.events.len(), 1);
}

#[test]
fn only_the_calendars_shown_show_their_events() {
    let mut store = store();
    store.apply_events(page(WORK, vec![meeting(WORK, "review", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z")]));
    store.apply_events(page(TEAM, vec![meeting(TEAM, "standup", "2026-12-08T02:00:00Z", "2026-12-08T02:15:00Z")]));
    let hidden = CalendarList {
        calendars: vec![Calendar { selected: false, ..listed("team", "Team", AccessRole::Writer) }],
        ..CalendarList::default()
    };
    store.apply_calendar_list(ACCOUNT, hidden);
    assert_eq!(shown(&store, weeks(7, 13)), [("review".to_owned(), at("2026-12-07T09:00:00Z"))]);
    assert!(store.event(&id(TEAM, "standup", None)).is_some(), "kept, only not shown");
    let mut events = page(WORK, vec![meeting(WORK, "ghost", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z")]);
    events.calendar = CalendarId(9);
    store.apply_events(events);
    assert!(store.event(&id(WORK, "ghost", None)).is_none(), "a page for a calendar not listed is passed over");
}

#[test]
fn the_persons_own_events_are_on_their_primary_calendar_whether_it_shows_or_not() {
    let mut store = store();
    store.apply_events(page(WORK, vec![meeting(WORK, "review", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z")]));
    store.apply_events(page(TEAM, vec![meeting(TEAM, "standup", "2026-12-08T02:00:00Z", "2026-12-08T02:15:00Z")]));
    let own = |store: &CalendarStore| -> Vec<String> {
        let found = store.own_occurrences(weeks(7, 13), &TimeZone::UTC);
        found.iter().map(|occurrence| occurrence.event.title.clone()).collect()
    };
    assert_eq!(own(&store), ["review"], "a calendar shared with the person isn't theirs");
    let unpicked = Calendar { primary: true, selected: false, ..listed("work", "Work", AccessRole::Owner) };
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: vec![unpicked], ..CalendarList::default() });
    assert!(shown(&store, weeks(7, 13)).iter().all(|(title, _)| title != "review"), "the calendar shows no more");
    assert_eq!(own(&store), ["review"], "and still takes the person's time");
}

#[test]
fn an_older_copy_never_takes_the_place_of_a_newer_one_and_the_same_copy_changes_nothing() {
    let mut store = store();
    let newer = Event {
        etag: Some("2".into()),
        updated: Some(at("2026-12-06T10:00:00Z")),
        title: "Review (moved)".to_owned(),
        ..meeting(WORK, "review", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z")
    };
    store.apply_events(page(WORK, vec![newer.clone()]));
    store.take_changes();
    let older = Event {
        etag: Some("1".into()),
        updated: Some(at("2026-12-05T10:00:00Z")),
        title: "Review".to_owned(),
        ..newer.clone()
    };
    let revision = store.revision();
    store.apply_events(page(WORK, vec![older, newer.clone()]));
    assert_eq!(store.event(&id(WORK, "review", None)).map(|row| row.title.as_str()), Some("Review (moved)"));
    assert!(store.take_changes().is_empty(), "nothing new to keep");
    assert!(store.revision() >= revision);
}

#[test]
fn a_series_deleted_elsewhere_takes_its_instances_and_a_deleted_instance_keeps_its_series_from_making_it() {
    let mut store = store();
    let series = weekly(WORK, "standup", "2026-12-07T09:00:00Z");
    let skipped = InstanceStart::At(at("2026-12-14T09:00:00Z"));
    let cancelled = Event { status: Status::Cancelled, ..series.instance_row(skipped, &TimeZone::UTC) };
    let moved_start = InstanceStart::At(at("2026-12-21T09:00:00Z"));
    let moved = Event {
        remote: "standup_20261221".into(),
        time: EventTime::timed(at("2026-12-22T09:00:00Z"), at("2026-12-22T10:00:00Z"), Some("UTC")),
        ..series.instance_row(moved_start, &TimeZone::UTC)
    };
    store.apply_events(page(WORK, vec![cancelled, moved, series.clone()]));
    let starts: Vec<Timestamp> = shown(&store, weeks(7, 28)).into_iter().map(|(_, start)| start).collect();
    assert_eq!(starts, [at("2026-12-07T09:00:00Z"), at("2026-12-22T09:00:00Z"), at("2026-12-28T09:00:00Z")]);
    store.apply_events(page(WORK, vec![Event { status: Status::Cancelled, ..series }]));
    assert!(shown(&store, weeks(7, 28)).is_empty());
    assert!(store.event(&id(WORK, "standup", Some(moved_start))).is_none(), "its instances went with it");
}

#[test]
fn a_deleted_instance_whose_series_isnt_here_goes_when_the_listing_ends() {
    let mut store = store();
    let lonely_series = weekly(WORK, "elsewhere", "2026-12-07T09:00:00Z");
    let start = InstanceStart::At(at("2026-12-14T09:00:00Z"));
    let deleted = Event { status: Status::Cancelled, ..lonely_series.instance_row(start, &TimeZone::UTC) };
    let invited_once = InstanceStart::At(at("2026-12-07T09:00:00Z"));
    let one_instance =
        Event { remote: "elsewhere_1".into(), ..lonely_series.instance_row(invited_once, &TimeZone::UTC) };
    store.apply_events(page(WORK, vec![deleted.clone()]));
    assert!(store.server.get(&id(WORK, "elsewhere", Some(start))).is_some(), "kept while the listing goes on");
    let ending = EventPage { listing: Some(Listing::Read { token: "e-1".to_owned() }), ..page(WORK, Vec::new()) };
    store.apply_events(ending.clone());
    assert!(store.server.get(&id(WORK, "elsewhere", Some(start))).is_none());
    store.apply_events(EventPage { events: vec![one_instance, deleted], ..ending });
    assert_eq!(
        shown(&store, weeks(7, 13)),
        [("elsewhere".to_owned(), at("2026-12-07T09:00:00Z"))],
        "one instance shared"
    );
    assert_eq!(store.listing(WORK), Some(&Listing::Read { token: "e-1".to_owned() }));
}

#[test]
fn reading_again_whole_takes_out_what_isnt_listed_again_but_what_was_over_before() {
    let mut store = store();
    let kept = meeting(WORK, "kept", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let gone = meeting(WORK, "gone", "2026-12-08T09:00:00Z", "2026-12-08T10:00:00Z");
    let old = meeting(WORK, "old", "2025-01-07T09:00:00Z", "2025-01-07T10:00:00Z");
    let ended: Rule = "FREQ=WEEKLY;COUNT=2".parse().unwrap();
    let old_series = Event {
        series: Series::Recurring(Recurrence::of(&ended)),
        ..weekly(WORK, "old-series", "2025-01-06T09:00:00Z")
    };
    let forever = weekly(WORK, "forever", "2025-01-06T09:00:00Z");
    store.apply_events(page(WORK, vec![kept.clone(), gone, old, old_series, forever]));
    let since = at("2025-12-07T00:00:00Z");
    store.begin_rereading(WORK, since);
    assert_eq!(store.listing(WORK), Some(&Listing::Rereading { since }));
    let ending = EventPage { listing: Some(Listing::Read { token: "e-2".to_owned() }), ..page(WORK, vec![kept]) };
    store.apply_events(ending);
    let mut left: Vec<&str> = store.rows.rows().map(|row| &*row.remote).collect();
    left.sort();
    assert_eq!(left, ["kept", "old", "old-series"]);
}

#[test]
fn a_guest_no_event_has_any_more_is_forgotten_as_the_calendar_was_read_through() {
    let mut store = store();
    let guest: Arc<str> = "ploy@ore.example".into();
    let review = meeting(WORK, "review", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let held = Arc::downgrade(&guest);
    let invited = Event { attendees: vec![Attendee::new(guest)], ..review.clone() };
    store.apply_events(page(WORK, vec![invited]));
    assert!(held.strong_count() > 0);
    let listing = Some(Listing::Read { token: "next".into() });
    store.apply_events(EventPage { listing, ..page(WORK, vec![review]) });
    assert_eq!(held.strong_count(), 0, "the store holds on to it");
}

#[test]
fn copies_of_one_event_are_found_by_its_uid_across_calendars() {
    let mut store = store();
    let invite = |calendar| Event {
        uid: Some("u-1@example.com".into()),
        ..meeting(calendar, "invite", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z")
    };
    store.apply_events(page(WORK, vec![invite(WORK)]));
    store.apply_events(page(TEAM, vec![invite(TEAM)]));
    let mut calendars: Vec<CalendarId> = store.copies("u-1@example.com").map(|copy| copy.calendar).collect();
    calendars.sort();
    assert_eq!(calendars, [WORK, TEAM]);
    assert_eq!(store.occurrences(weeks(7, 13), &TimeZone::UTC).len(), 1, "shown once");
    store.apply_events(EventPage { removed: vec![id(TEAM, "invite", None)], ..page(TEAM, Vec::new()) });
    assert_eq!(store.copies("u-1@example.com").count(), 1);
    assert_eq!(store.copies("nobody").count(), 0);
}

#[test]
fn an_instance_is_found_by_its_id_whether_its_series_makes_it_or_it_has_its_own_row() {
    let mut store = store();
    let series = weekly(WORK, "standup", "2026-12-07T09:00:00Z");
    let changed_start = InstanceStart::At(at("2026-12-21T09:00:00Z"));
    let changed = Event { title: "Standup (long)".to_owned(), ..series.instance_row(changed_start, &TimeZone::UTC) };
    store.apply_events(page(WORK, vec![series, changed]));
    let made = InstanceStart::At(at("2026-12-14T09:00:00Z"));
    let occurrence = store.occurrence(&id(WORK, "standup", Some(made))).unwrap();
    assert_eq!(
        (occurrence.event.title.as_str(), occurrence.time.window(&TimeZone::UTC).start),
        ("standup", at("2026-12-14T09:00:00Z"))
    );
    assert_eq!(occurrence.id(), id(WORK, "standup", Some(made)));
    let own = store.occurrence(&id(WORK, "standup", Some(changed_start))).unwrap();
    assert_eq!(own.event.title, "Standup (long)");
    assert!(store.occurrence(&id(WORK, "nothing", Some(made))).is_none());
}

#[test]
fn an_instance_its_series_doesnt_make_isnt_found() {
    let mut store = store();
    let rule: Rule = "FREQ=WEEKLY;COUNT=2".parse().unwrap();
    let series =
        Event { series: Series::Recurring(Recurrence::of(&rule)), ..weekly(WORK, "standup", "2026-12-07T09:00:00Z") };
    store.apply_events(page(WORK, vec![series]));
    let second = InstanceStart::At(at("2026-12-14T09:00:00Z"));
    assert!(store.occurrence(&id(WORK, "standup", Some(second))).is_some());
    for missing in ["2026-12-21T09:00:00Z", "2026-12-15T09:00:00Z", "2026-12-14T10:00:00Z"] {
        let instance = Some(InstanceStart::At(at(missing)));
        assert!(store.occurrence(&id(WORK, "standup", instance)).is_none(), "{missing}: past its end, or off its days");
    }
}

#[test]
fn changes_name_each_record_once_as_it_now_stands() {
    let mut store = store();
    let first = store.take_changes();
    assert_eq!(first.accounts.len(), 1);
    assert_eq!(
        first.calendars.iter().map(|(id, listed)| (*id, listed.is_some())).collect::<Vec<_>>(),
        [(WORK, true), (TEAM, true)]
    );
    let review = meeting(WORK, "review", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    store.apply_events(page(WORK, vec![review.clone(), Event { title: "Review!".to_owned(), ..review.clone() }]));
    let changes = store.take_changes();
    assert_eq!(changes.events.len(), 1);
    assert_eq!(changes.events[0].1.as_ref().map(|row| row.title.as_str()), Some("Review!"));
    store.apply_events(EventPage { removed: vec![review.id()], ..page(WORK, Vec::new()) });
    assert_eq!(store.take_changes().events, [(review.id(), None)]);
    assert!(store.take_changes().is_empty());
}

#[test]
fn changes_merged_are_those_taken_once_after_both() {
    let review = meeting(WORK, "review", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let lunch = meeting(WORK, "lunch", "2026-12-08T05:00:00Z", "2026-12-08T06:00:00Z");
    let first = |store: &mut CalendarStore| store.apply_events(page(WORK, vec![review.clone(), lunch.clone()]));
    let then = |store: &mut CalendarStore| {
        store.apply_events(page(WORK, vec![Event { title: "Review!".to_owned(), ..review.clone() }]));
        store.apply_events(EventPage { removed: vec![lunch.id()], ..page(WORK, Vec::new()) });
    };
    let mut store = store();
    first(&mut store);
    let mut missed = store.take_changes();
    then(&mut store);
    missed.merge(store.take_changes());

    let mut once = self::store();
    first(&mut once);
    then(&mut once);
    assert_eq!(missed, once.take_changes());
    let events: Vec<(EventId, Option<&str>)> =
        missed.events.iter().map(|(id, row)| (id.clone(), row.as_ref().map(|row| row.title.as_str()))).collect();
    assert_eq!(events, [(lunch.id(), None), (review.id(), Some("Review!"))]);
}

/// What `changes` leave kept, as a saved store.
fn saved(changes: CalendarChanges) -> SavedCalendars {
    SavedCalendars {
        accounts: changes.accounts.into_iter().filter_map(|(id, account)| Some((id, account?))).collect(),
        calendars: changes.calendars.into_iter().filter_map(|(_, listed)| listed).collect(),
        events: changes.events.into_iter().filter_map(|(_, row)| row.map(|row| (*row).clone())).collect(),
        requests: changes.requests.into_iter().filter_map(|(_, request)| request).collect(),
    }
}

#[test]
fn a_kept_store_reads_back_with_its_changes_on_their_way_shown_over_the_services_copies() {
    let mut store = store();
    let me = Attendee { is_self: true, ..Attendee::new("me@example.com") };
    let organizer = Some(Person { email: Some("ploy@example.com".into()), ..Person::default() });
    let standup = Event { attendees: vec![me], organizer, ..weekly(TEAM, "standup", "2026-12-07T09:00:00Z") };
    let review = meeting(WORK, "review", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let lunch = meeting(WORK, "lunch", "2026-12-08T05:00:00Z", "2026-12-08T06:00:00Z");
    let retro = weekly(WORK, "retro", "2026-12-11T09:00:00Z");
    store.apply_events(page(WORK, vec![review.clone(), lunch.clone(), retro.clone()]));
    store.apply_events(page(TEAM, vec![standup.clone()]));
    let mut kept = saved(store.take_changes());
    let now = at("2026-12-07T08:00:00Z");
    let second = InstanceStart::At(at("2026-12-14T09:00:00Z"));
    let request = |id: u64, work: Work| Request::new(RequestId(id), work, false, now);
    let new = meeting(WORK, "new-1", "2026-12-09T09:00:00Z", "2026-12-09T09:30:00Z");
    let retitled = EventChanges { title: Some("Design review".to_owned()), ..EventChanges::default() };
    kept.requests = vec![
        request(1, Work::Update { target: review.id(), changes: retitled }),
        request(2, Work::Move { event: lunch.id(), to: TEAM }),
        request(3, Work::Delete { target: retro.id() }),
        request(
            4,
            Work::Respond { target: id(TEAM, "standup", Some(second)), response: Response::Accepted, comment: None },
        ),
        Request {
            stage: Stage::Asked { since: now, tries: Tries { asked: 1, troubles: 0 } },
            reached: true,
            ..request(5, Work::Create(new))
        },
    ];
    let mut loaded = CalendarStore::load(kept);
    let mut titles: Vec<String> = shown(&loaded, weeks(7, 13)).into_iter().map(|(title, _)| title).collect();
    titles.sort();
    assert_eq!(titles, ["Design review", "lunch", "new-1", "standup"], "the retro series is deleted");
    assert_eq!(loaded.event(&id(TEAM, "lunch", None)).map(|row| row.calendar), Some(TEAM));
    assert!(loaded.event(&id(WORK, "lunch", None)).is_none());
    let answered = loaded.event(&id(TEAM, "standup", Some(second))).unwrap();
    assert_eq!(answered.my_response(), Some(Response::Accepted), "the instance answered got a row of its own");
    assert_eq!(loaded.event(&id(TEAM, "standup", None)).unwrap().my_response(), Some(Response::NeedsAction));
    assert_eq!(loaded.requests[&RequestId(5)].stage, Stage::Due { at: now, tries: Tries { asked: 1, troubles: 0 } });
    assert!(loaded.take_changes().is_empty(), "reading back changes nothing kept");
    assert_eq!(loaded.event(&review.id()).map(|row| Arc::strong_count(row) >= 1), Some(true));
}

#[test]
fn a_full_pass_reads_the_calendars_shown_first_and_leaves_unseen_ones_never_read() {
    let mut store = store();
    let hidden = Calendar { hidden: true, ..listed("holidays", "Holidays", AccessRole::Reader) };
    let unpicked = Calendar { selected: false, ..listed("birthdays", "Birthdays", AccessRole::Reader) };
    let other = Calendar::new(CalendarId(0), AccountId(2), "elsewhere", "Elsewhere");
    store.apply_calendar_list(ACCOUNT, CalendarList { calendars: vec![hidden, unpicked], ..CalendarList::default() });
    store.apply_calendar_list(AccountId(2), whole_list(vec![other]));
    assert_eq!(store.to_read(ACCOUNT), [WORK, TEAM]);

    // Read once, an unseen calendar is kept in step, after those shown.
    let birthdays = store.calendar_named(ACCOUNT, "birthdays").unwrap().id;
    store.apply_events(EventPage { listing: Some(Listing::Glimpsed), ..page(birthdays, Vec::new()) });
    assert_eq!(store.to_read(ACCOUNT), [WORK, TEAM, birthdays]);
}

#[test]
fn reading_again_whole_after_ore_reopened_takes_out_only_what_the_new_try_didnt_list() {
    let mut store = store();
    let kept = meeting(WORK, "kept", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    let gone = meeting(WORK, "gone", "2026-12-08T09:00:00Z", "2026-12-08T10:00:00Z");
    store.apply_events(page(WORK, vec![kept.clone(), gone]));
    let since = at("2025-12-07T00:00:00Z");
    store.begin_rereading(WORK, since);
    let mut reopened = CalendarStore::load(saved(store.take_changes()));
    assert_eq!(reopened.listing(WORK), Some(&Listing::Rereading { since }));
    let ending =
        || EventPage { listing: Some(Listing::Read { token: "e-2".to_owned() }), ..page(WORK, vec![kept.clone()]) };

    // Ended with no note of what the reading listed, nothing is taken out.
    let mut unnoted = reopened.clone();
    unnoted.apply_events(ending());
    assert_eq!(unnoted.rows.rows().count(), 2);

    reopened.begin_rereading(WORK, since);
    reopened.apply_events(ending());
    let left: Vec<&str> = reopened.rows.rows().map(|row| &*row.remote).collect();
    assert_eq!(left, ["kept"]);
}

#[test]
fn a_search_finds_events_on_the_calendars_shown_alone() {
    let mut store = store();
    store.apply_events(page(WORK, vec![meeting(WORK, "kickoff", "2026-12-08T09:00:00Z", "2026-12-08T10:00:00Z")]));
    store.apply_events(page(TEAM, vec![meeting(TEAM, "kickoff-team", "2026-12-09T09:00:00Z", "2026-12-09T10:00:00Z")]));
    let query = ore_core::search::SearchQuery::parse("kickoff");
    let now = at("2026-12-07T12:00:00Z");
    let found = |store: &CalendarStore| -> Vec<String> {
        store
            .search_index()
            .search(&query, now, &TimeZone::UTC, true)
            .coming
            .iter()
            .map(|o| o.event.title.clone())
            .collect()
    };
    assert_eq!(found(&store), ["kickoff", "kickoff-team"]);

    let team = Calendar { hidden: true, ..listed("team", "Team", AccessRole::Writer) };
    let work = Calendar { primary: true, ..listed("work", "Work", AccessRole::Owner) };
    store.apply_calendar_list(ACCOUNT, whole_list(vec![work, team]));
    assert_eq!(found(&store), ["kickoff"]);
}

#[test]
fn the_people_met_on_events_are_their_organizers_and_guests_never_the_person_nor_rooms() {
    let mut store = store();
    let guest = |name: &str, email: &str| Attendee { name: Some(name.into()), ..Attendee::new(email) };
    let planning = Event {
        organizer: Some(Person { email: Some("ploy@example.com".into()), name: Some("Ploy".into()), is_self: false }),
        attendees: vec![
            Attendee { is_self: true, ..guest("Me", "me@example.com") },
            guest("Anan", "anan@example.com"),
            Attendee { resource: true, ..guest("Annex Room", "annex@resource.example") },
        ],
        ..meeting(WORK, "planning", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z")
    };
    let review = Event {
        organizer: Some(Person { email: Some("me@example.com".into()), name: None, is_self: true }),
        attendees: vec![guest("Anan Wong", "anan@example.com")],
        ..meeting(TEAM, "review", "2026-12-08T09:00:00Z", "2026-12-08T10:00:00Z")
    };
    let cancelled = Event {
        status: Status::Cancelled,
        attendees: vec![guest("Annie", "annie@example.com")],
        ..meeting(WORK, "cancelled", "2026-12-09T09:00:00Z", "2026-12-09T10:00:00Z")
    };
    store.apply_events(page(WORK, vec![planning, cancelled]));
    store.apply_events(page(TEAM, vec![review]));

    let mut people = ore_core::people::People::default();
    store.meet_guests(&mut people);
    let found =
        |typed: &str| people.matching(typed, 8).into_iter().map(|person| person.to_string()).collect::<Vec<_>>();
    assert_eq!(
        found("an"),
        ["Anan Wong <anan@example.com>"],
        "one guest under the fuller name, across calendars; neither the room nor a cancelled event's guest"
    );
    assert_eq!(found("ploy"), ["Ploy <ploy@example.com>"]);
    assert!(found("me").is_empty());
}

#[test]
fn a_series_lasting_to_the_end_of_time_is_kept_and_looked_up_without_running_off_the_clock() {
    let mut store = store();
    let rule: Rule = "FREQ=YEARLY;UNTIL=99991231".parse().unwrap();
    let birthday = Event {
        title: "birthday".to_owned(),
        series: Series::Recurring(Recurrence::of(&rule)),
        ..Event::new(WORK, "birthday", EventTime::day(date(2026, 12, 8)))
    };
    let kept = meeting(WORK, "kept", "2026-12-07T09:00:00Z", "2026-12-07T10:00:00Z");
    store.apply_events(page(WORK, vec![kept.clone(), birthday.clone()]));
    let last_day = id(WORK, "birthday", Some(InstanceStart::Day(date(9999, 12, 31))));
    assert!(store.occurrence(&last_day).is_none(), "past the last moment there is");

    store.begin_rereading(WORK, at("2025-12-07T00:00:00Z"));
    let ending = EventPage { listing: Some(Listing::Read { token: "e-2".to_owned() }), ..page(WORK, vec![kept]) };
    store.apply_events(ending);
    let left: Vec<&str> = store.rows.rows().map(|row| &*row.remote).collect();
    assert_eq!(left, ["kept"], "not listed again and not over: taken out");
}
