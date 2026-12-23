use super::*;
use crate::calendar::{CalendarId, Settings};
use crate::draft::tests::{HOME, ME, OFFICE, PLOY, TEAM, WORK, at, bangkok, invitation, review, store_with};
use crate::event::{Attendee, Availability};
use crate::invitation::Method;
use crate::recurrence::Recurrence;
use crate::time::{EventTime, InstanceStart};

const OFFSITE: &str = "offsite@mika.example";

/// Tuesday 8 December 2026 in Bangkok, from `from` to `to` o'clock.
fn tuesday(from: i8, to: i8) -> EventTime {
    let at = |hour: i8| crate::time::instant(jiff::civil::date(2026, 12, 8).at(hour, 0, 0, 0), &bangkok());
    EventTime::timed(at(from), at(to), Some("Asia/Bangkok"))
}

/// Mika's invitation to the offsite, Tuesday 10–11, as it comes by mail.
fn mailed() -> Invitation {
    Invitation {
        method: Method::Request,
        uid: OFFSITE.to_owned(),
        instance: None,
        sequence: 0,
        title: "Offsite".to_owned(),
        location: String::new(),
        details: String::new(),
        time: tuesday(10, 11),
        organizer: Some(crate::event::Person {
            email: Some("Mika@Ore.Example".to_owned()),
            name: None,
            is_self: false,
        }),
        attendees: Vec::new(),
        recurrence: None,
        cancelled: false,
        zone: bangkok(),
        others: 0,
    }
}

/// Ploy's copy of the offsite on `calendar`, as `remote`, answered `response`.
fn offsite_on(calendar: CalendarId, remote: &str, response: Response) -> Event {
    let mut copy = Event { uid: Some(OFFSITE.to_owned()), remote: remote.to_owned(), calendar, ..invitation() };
    copy.attendees[1].response = response;
    copy
}

/// An event of Ploy's own on `calendar` at `time`.
fn busy(calendar: CalendarId, remote: &str, time: EventTime) -> Event {
    Event { title: remote.to_owned(), ..Event::new(calendar, remote, time) }
}

fn id(calendar: CalendarId, event: &str, instance: Option<InstanceStart>) -> EventId {
    EventId { calendar, event: event.to_owned(), instance }
}

fn standing(events: Vec<Event>, invitation: &Invitation, account: AccountId) -> Standing {
    invitation.standing(&store_with(Settings::default(), &[], events), account, &bangkok())
}

fn titles(clashes: &[Occurrence]) -> Vec<&str> {
    clashes.iter().map(|clash| clash.event.title.as_str()).collect()
}

#[test]
fn an_invitation_on_the_persons_calendar_is_answered_there_with_their_answer_so_far() {
    let standing = standing(vec![offsite_on(PLOY, "offsite", Response::Tentative)], &mailed(), HOME);
    let answering = OnCalendar::Answerable { answer: Response::Tentative, target: id(PLOY, "offsite", None) };
    assert_eq!(standing.event, answering);
    assert!(standing.clashes.is_empty(), "its own copy doesn't clash with it");
}

#[test]
fn the_copy_on_the_account_it_came_to_comes_first_then_another_of_the_persons_own() {
    let home = offsite_on(PLOY, "offsite", Response::Accepted);
    let work = offsite_on(OFFICE, "offsite-at-work", Response::NeedsAction);
    let at_work = OnCalendar::Answerable { answer: Response::NeedsAction, target: id(OFFICE, "offsite-at-work", None) };
    assert_eq!(standing(vec![home.clone(), work.clone()], &mailed(), WORK).event, at_work);
    let at_home = OnCalendar::Answerable { answer: Response::Accepted, target: id(PLOY, "offsite", None) };
    assert_eq!(standing(vec![home, work.clone()], &mailed(), HOME).event, at_home);
    assert_eq!(standing(vec![work], &mailed(), HOME).event, at_work, "came to home, but only work has it");
}

#[test]
fn an_invitation_from_another_organizer_under_the_same_uid_is_not_answered_through_the_copy() {
    let copy = offsite_on(PLOY, "offsite", Response::NeedsAction);
    let mallory = crate::event::Person { email: Some("mallory@evil.example".to_owned()), name: None, is_self: false };
    let forged = Invitation { title: "Lunch?".to_owned(), organizer: Some(mallory), ..mailed() };
    assert_eq!(standing(vec![copy.clone()], &forged, HOME).event, OnCalendar::Missing);
    let unsigned = Invitation { organizer: None, ..mailed() };
    assert_eq!(standing(vec![copy.clone()], &unsigned, HOME).event, OnCalendar::Missing, "naming no one");
    let own = Event { organizer: None, ..copy };
    assert_eq!(
        standing(vec![own], &forged, HOME).event,
        OnCalendar::Held(id(PLOY, "offsite", None)),
        "the person's own"
    );
}

#[test]
fn a_copy_on_a_calendar_not_the_persons_own_is_no_copy_of_theirs() {
    let shared = offsite_on(TEAM, "offsite", Response::NeedsAction);
    assert_eq!(standing(vec![shared], &mailed(), HOME).event, OnCalendar::Missing);
    assert_eq!(standing(Vec::new(), &mailed(), HOME).event, OnCalendar::Missing);
}

#[test]
fn among_the_persons_copies_one_they_are_a_guest_on_comes_before_one_they_are_not() {
    let mut not_a_guest = offsite_on(PLOY, "a-forwarded-copy", Response::NeedsAction);
    not_a_guest.attendees.retain(|attendee| !attendee.is_self);
    let guest = offsite_on(PLOY, "offsite", Response::Declined);
    let answering = OnCalendar::Answerable { answer: Response::Declined, target: id(PLOY, "offsite", None) };
    assert_eq!(standing(vec![not_a_guest.clone(), guest], &mailed(), HOME).event, answering);
    assert_eq!(
        standing(vec![not_a_guest], &mailed(), HOME).event,
        OnCalendar::Held(id(PLOY, "a-forwarded-copy", None)),
        "on their calendar, with nothing for them to answer"
    );
}

#[test]
fn the_organizers_own_copy_holds_the_event_with_nothing_to_answer() {
    let mine = Event { uid: Some(OFFSITE.to_owned()), ..review() };
    let me = crate::event::Person { email: Some(ME.to_owned()), name: None, is_self: false };
    let sent = Invitation { organizer: Some(me), ..mailed() };
    assert_eq!(standing(vec![mine], &sent, HOME).event, OnCalendar::Held(id(PLOY, "review", None)));
}

/// Ploy's weekly offsite from Tuesday 8 December, 10–11, answered `response`.
fn weekly(response: Response) -> Event {
    let mut series = offsite_on(PLOY, "weekly", response);
    series.series = Series::Recurring(every_week());
    series
}

fn every_week() -> Recurrence {
    Recurrence { lines: vec!["RRULE:FREQ=WEEKLY".to_owned()] }
}

fn the_fifteenth() -> InstanceStart {
    InstanceStart::At(at("2026-12-15T03:00:00Z"))
}

#[test]
fn an_invitation_to_a_whole_series_is_answered_for_all_of_it() {
    let series = Invitation { recurrence: Some(every_week()), ..mailed() };
    let answering = OnCalendar::Answerable { answer: Response::Accepted, target: id(PLOY, "weekly", None) };
    assert_eq!(standing(vec![weekly(Response::Accepted)], &series, HOME).event, answering);
}

#[test]
fn an_invitation_to_one_instance_is_answered_for_that_instance_as_its_series_or_its_own_row_has_it() {
    let one = Invitation { instance: Some(the_fifteenth()), time: tuesday(10, 11), ..mailed() };
    let made_by_the_series =
        OnCalendar::Answerable { answer: Response::NeedsAction, target: id(PLOY, "weekly", Some(the_fifteenth())) };
    assert_eq!(standing(vec![weekly(Response::NeedsAction)], &one, HOME).event, made_by_the_series);

    let mut changed = offsite_on(PLOY, "weekly_20261215", Response::Declined);
    changed.series = Series::Instance { series: "weekly".to_owned(), start: the_fifteenth() };
    let own_row =
        OnCalendar::Answerable { answer: Response::Declined, target: id(PLOY, "weekly", Some(the_fifteenth())) };
    assert_eq!(standing(vec![weekly(Response::NeedsAction), changed.clone()], &one, HOME).event, own_row);
    assert_eq!(standing(vec![changed], &one, HOME).event, own_row, "invited to that instance alone");
}

#[test]
fn an_instance_the_series_doesnt_make_isnt_on_the_calendar() {
    let wednesday = InstanceStart::At(at("2026-12-16T03:00:00Z"));
    let one = Invitation { instance: Some(wednesday), ..mailed() };
    assert_eq!(standing(vec![weekly(Response::NeedsAction)], &one, HOME).event, OnCalendar::Missing);
}

#[test]
fn an_instance_kept_as_an_event_of_its_own_is_the_copy_of_that_instance() {
    let one = Invitation { instance: Some(the_fifteenth()), ..mailed() };
    let alone = offsite_on(PLOY, "offsite", Response::Accepted);
    let answering = OnCalendar::Answerable { answer: Response::Accepted, target: id(PLOY, "offsite", None) };
    assert_eq!(standing(vec![alone], &one, HOME).event, answering);
}

#[test]
fn clashes_are_the_persons_own_timed_events_then_that_take_their_time() {
    let declined = {
        let mut event = busy(PLOY, "declined", tuesday(10, 11));
        event.organizer =
            Some(crate::event::Person { email: Some("nok@ore.example".to_owned()), ..Default::default() });
        event.attendees = vec![Attendee { is_self: true, response: Response::Declined, ..Attendee::new(ME) }];
        event
    };
    let events = vec![
        offsite_on(PLOY, "offsite", Response::NeedsAction),
        busy(PLOY, "standup", tuesday(9, 11)),
        busy(OFFICE, "client call", tuesday(10, 12)),
        busy(PLOY, "before", tuesday(9, 10)),
        busy(PLOY, "after", tuesday(11, 12)),
        busy(TEAM, "team lunch", tuesday(10, 11)),
        busy(PLOY, "holiday", EventTime::day(jiff::civil::date(2026, 12, 8))),
        Event { availability: Availability::Free, ..busy(PLOY, "focus", tuesday(10, 11)) },
        declined,
    ];
    let clashes = standing(events, &mailed(), HOME).clashes;
    assert_eq!(
        titles(&clashes),
        ["standup", "client call"],
        "not one only touching it, on a calendar not their own, all day, free or declined"
    );
}

#[test]
fn an_all_day_or_cancelled_invitation_clashes_with_nothing() {
    let events = || vec![busy(PLOY, "standup", tuesday(9, 11))];
    let all_day = Invitation { time: EventTime::day(jiff::civil::date(2026, 12, 8)), ..mailed() };
    assert!(standing(events(), &all_day, HOME).clashes.is_empty());
    let cancelled = Invitation { method: Method::Cancel, cancelled: true, ..mailed() };
    assert!(standing(events(), &cancelled, HOME).clashes.is_empty());
    assert_eq!(titles(&standing(events(), &mailed(), HOME).clashes), ["standup"]);
}

#[test]
fn an_event_the_calendar_has_at_another_time_says_so_and_clashes_there() {
    let moved_to = |time: EventTime| Event { time, ..offsite_on(PLOY, "offsite", Response::Accepted) };
    let clashing = vec![busy(PLOY, "standup", tuesday(10, 11)), busy(PLOY, "lunch", tuesday(12, 13))];
    let at_noon = standing([vec![moved_to(tuesday(12, 13))], clashing.clone()].concat(), &mailed(), HOME);
    assert_eq!(at_noon.moved, Some(tuesday(12, 13)));
    assert_eq!(titles(&at_noon.clashes), ["lunch"], "an answer is for noon now");

    let longer = standing(vec![moved_to(tuesday(10, 12))], &mailed(), HOME);
    assert_eq!(longer.moved, Some(tuesday(10, 12)));
    let as_sent = standing([vec![moved_to(tuesday(10, 11))], clashing].concat(), &mailed(), HOME);
    assert_eq!((as_sent.moved, titles(&as_sent.clashes)), (None, vec!["standup"]));
    let EventTime::Timed { start, .. } = tuesday(10, 11) else { panic!("a time of day") };
    let endless = Invitation { time: EventTime::timed(start, start, Some("Asia/Bangkok")), ..mailed() };
    assert_eq!(standing(vec![moved_to(tuesday(10, 11))], &endless, HOME).moved, None, "it said no end");
    let cancelled = Invitation { method: Method::Cancel, cancelled: true, ..mailed() };
    assert_eq!(standing(vec![moved_to(tuesday(12, 13))], &cancelled, HOME).moved, None, "called off at any time");
}

#[test]
fn an_instance_named_in_the_other_way_than_its_series_counts_is_found_too() {
    let by_its_day = InstanceStart::Day(jiff::civil::date(2026, 12, 15));
    let one = Invitation { instance: Some(by_its_day), ..mailed() };
    let answering =
        OnCalendar::Answerable { answer: Response::NeedsAction, target: id(PLOY, "weekly", Some(the_fifteenth())) };
    assert_eq!(standing(vec![weekly(Response::NeedsAction)], &one, HOME).event, answering);

    let all_day = Event { time: EventTime::day(jiff::civil::date(2026, 12, 8)), ..weekly(Response::NeedsAction) };
    let midnight = InstanceStart::At(at("2026-12-14T17:00:00Z"));
    let one = Invitation { instance: Some(midnight), ..mailed() };
    let answering =
        OnCalendar::Answerable { answer: Response::NeedsAction, target: id(PLOY, "weekly", Some(by_its_day)) };
    assert_eq!(standing(vec![all_day], &one, HOME).event, answering);
}

#[test]
fn a_timed_series_clashes_where_its_first_time_is() {
    let series = Invitation { recurrence: Some(every_week()), ..mailed() };
    let clashes = standing(vec![busy(PLOY, "standup", tuesday(10, 11))], &series, HOME).clashes;
    assert_eq!(titles(&clashes), ["standup"]);
}
