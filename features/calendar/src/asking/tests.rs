use jiff::civil::date;
use ore_calendar::calendar::{AccessRole, Calendar, CalendarId};
use ore_calendar::change::{EventChanges, RecurrenceChange};
use ore_calendar::draft::{Draft, Save};
use ore_calendar::event::{EventId, Response, Series};
use ore_calendar::intent::{CalendarIntent, Scope};
use ore_calendar::recurrence::Recurrence;
use ore_calendar::store::{CalendarList, CalendarStore, EventPage};
use ore_calendar::time::{EventTime, InstanceStart};
use ore_core::AccountId;

use super::{Asking, Event, Pending, step};
use crate::tests::{Host, OWN, TEAM, at, host, meeting, now, settle, shown, window};
use crate::{Kind, actions};

/// When the standup is, as the person changed it.
fn seen() -> EventTime {
    EventTime::day(date(2026, 12, 9))
}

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
    Pending::Save(Save::Update { occurrence: standup(), seen: seen(), changes: Box::new(changes) })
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
    let expected = CalendarIntent::Update {
        occurrence: standup(),
        seen: Some(seen()),
        scope: Scope::ThisEvent,
        changes: retitled(),
        notify: true,
    };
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
        seen: Some(seen()),
        scope: Scope::ThisAndFollowing,
        changes: repeat,
        notify: false,
    };
    assert_eq!(change, Some(expected));
}

#[test]
fn a_series_moves_whole_once_the_person_says_so_and_a_new_event_asks_only_about_its_invitations() {
    let to = CalendarId(2);
    let mut asking = Asking::Nothing;
    let moving = Pending::Save(Save::Move { occurrence: standup(), seen: seen(), to, changes: Box::default() });
    let moved = CalendarIntent::Move {
        occurrence: standup(),
        seen: Some(seen()),
        to,
        changes: EventChanges::default(),
        notify: false,
    };
    assert_eq!(step(&mut asking, start(moving.clone(), true, false)), None);
    assert_eq!(step(&mut asking, Event::Scope(Scope::ThisEvent)), None, "one of them alone stays with its series");
    assert_eq!(step(&mut asking, Event::Scope(Scope::AllEvents)), Some(moved.clone()));
    assert_eq!(step(&mut asking, start(moving, false, false)), Some(moved), "one event moves at once");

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

/// Every change `asking` can come to from where it is, with the questions answered on the way
/// there: which events it reaches, and whether the guests are emailed.
fn outcomes(asking: &Asking) -> Vec<(Option<Scope>, Option<bool>, CalendarIntent)> {
    let answers = [Scope::ThisEvent, Scope::ThisAndFollowing, Scope::AllEvents].map(Event::Scope);
    let mut found = Vec::new();
    for answer in answers.into_iter().chain([true, false].map(Event::Notify)) {
        let mut next = asking.clone();
        let settled = step(&mut next, answer.clone());
        let (reached, told) = match answer {
            Event::Scope(scope) => (Some(scope), None),
            Event::Notify(notify) => (None, Some(notify)),
            Event::Start { .. } | Event::Cancel => continue,
        };
        match settled {
            Some(intent) => {
                assert_eq!(next, Asking::Nothing, "settled once");
                found.push((reached, told, intent));
            }
            None if next != *asking => {
                found.extend(outcomes(&next).into_iter().map(|(_, told, intent)| (reached, told, intent)));
            }
            None => {}
        }
    }
    found
}

#[test]
fn every_way_through_the_questions_makes_the_one_change_they_were_answered_with() {
    use Scope::{AllEvents, ThisAndFollowing, ThisEvent};
    let daily = Recurrence { lines: vec!["RRULE:FREQ=DAILY".to_owned()] };
    let repeating = EventChanges { recurrence: Some(RecurrenceChange::Repeats(daily)), ..EventChanges::default() };
    let to = CalendarId(2);
    let lunch = Box::new(ore_calendar::Event::new(CalendarId(1), "lunch", EventTime::day(date(2026, 12, 9))));
    let cases: [(Pending, &[Scope], bool); 6] = [
        (Pending::Delete(standup()), &[ThisEvent, ThisAndFollowing, AllEvents], true),
        (Pending::Respond(standup(), Response::Declined), &[ThisEvent, AllEvents], false),
        (update(retitled()), &[ThisEvent, ThisAndFollowing, AllEvents], true),
        (update(repeating), &[ThisAndFollowing, AllEvents], true),
        (
            Pending::Save(Save::Move { occurrence: standup(), seen: seen(), to, changes: Box::default() }),
            &[AllEvents],
            true,
        ),
        (Pending::Save(Save::Create(lunch)), &[AllEvents], true),
    ];
    for (pending, scopes, may_tell) in cases {
        for (repeats, guests) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut asking = Asking::Nothing;
            let at_once = step(&mut asking, start(pending.clone(), repeats, guests));
            let made = match at_once {
                Some(intent) => vec![(None, None, intent)],
                None => outcomes(&asking),
            };
            let reached: Vec<Option<Scope>> =
                if repeats { scopes.iter().copied().map(Some).collect() } else { vec![None] };
            let told: &[Option<bool>] = if guests && may_tell { &[Some(true), Some(false)] } else { &[None] };
            let expected: Vec<_> = reached
                .iter()
                .flat_map(|&scope| told.iter().map(move |&notify| (scope, notify)))
                .map(|(scope, notify)| {
                    let reaches = scope.unwrap_or(AllEvents);
                    (scope, notify, pending.clone().intent(reaches, notify.unwrap_or(false)))
                })
                .collect();
            assert_eq!(made, expected, "{pending:?}, repeats {repeats}, guests {guests}");
        }
    }
}

#[test]
fn a_question_goes_with_its_event_but_for_one_about_what_was_written() {
    let daily = ore_calendar::Event {
        series: Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=DAILY".to_owned()] }),
        ..meeting(OWN, "daily", "2026-12-07T09:00:00Z", "2026-12-07T09:30:00Z")
    };
    let wednesday = InstanceStart::At(at("2026-12-09T09:00:00Z"));
    let id = EventId { calendar: OWN, event: "daily".to_owned(), instance: Some(wednesday) };
    for writes in [false, true] {
        let mut host = host(Kind::Week);
        let page = |events, removed| EventPage { calendar: OWN, events, removed, listing: None };
        host.store.apply_events(page(vec![daily.clone()], Vec::new()));
        let mut rt = window(host);
        rt.update(|host, _| {
            let asked = if writes { actions::nudge(host, &id, 0, 15) } else { actions::delete(host, &id) };
            assert!(asked);
        });
        rt.update(|host, _| crate::follow(host));
        settle(&mut rt);
        assert!(shown(&rt, "calendar-asking-all"), "while its event is there");
        rt.update(|host, _| {
            host.store.apply_events(page(Vec::new(), vec![daily.id()]));
            crate::follow(host);
        });
        settle(&mut rt);
        assert_eq!(shown(&rt, "calendar-asking-all"), writes);
    }
}

/// A change to one event leaves it in hand, its details as they were, and so does taking that back:
/// though its series moving, splitting or going to another calendar gives it another id, and though
/// the one it had is another event's since.
#[test]
fn an_event_changed_with_its_series_or_moved_to_another_calendar_stays_in_hand() {
    let on = |day, hour| {
        let (start, end) = (format!("2026-12-{day}T{hour}:00:00Z"), format!("2026-12-{day}T{hour}:30:00Z"));
        EventTime::timed(at(&start), at(&end), Some("UTC"))
    };
    let daily = ore_calendar::Event {
        series: Series::Recurring(Recurrence { lines: vec!["RRULE:FREQ=DAILY".to_owned()] }),
        ..meeting(OWN, "Daily", "2026-12-07T09:00:00Z", "2026-12-07T09:30:00Z")
    };
    let id = EventId { instance: Some(on("09", "09").instance_start()), ..daily.id() };
    let to = |time, scope| CalendarIntent::Update {
        occurrence: id.clone(),
        seen: None,
        scope,
        changes: EventChanges { time: Some(time), ..EventChanges::default() },
        notify: false,
    };
    let to_team = CalendarIntent::Move {
        occurrence: id.clone(),
        seen: None,
        to: TEAM,
        changes: EventChanges::default(),
        notify: false,
    };
    let cases = [
        (to(on("09", "10"), Scope::ThisEvent), OWN, on("09", "10")),
        (to(on("09", "10"), Scope::ThisAndFollowing), OWN, on("09", "10")),
        (to(on("09", "10"), Scope::AllEvents), OWN, on("09", "10")),
        (to(on("10", "09"), Scope::AllEvents), OWN, on("10", "09")),
        (to_team, TEAM, on("09", "09")),
    ];
    for (intent, calendar, time) in cases {
        for details in [false, true] {
            let mut host = host(Kind::Week);
            let events = vec![daily.clone()];
            host.store.apply_events(EventPage { calendar: OWN, events, removed: Vec::new(), listing: None });
            let browsing = host.half.browsing_mut();
            if details {
                browsing.open(id.clone());
            } else {
                browsing.pick(Some(id.clone()));
            }
            let in_hand = |host: &Host| {
                let browsing = host.half.browsing();
                let picked = browsing.picked().and_then(|id| host.store.occurrence(id));
                let picked = picked.map(|occurrence| (occurrence.event.calendar, occurrence.time));
                (picked, browsing.details().is_some())
            };

            let change = host.store.apply(intent.clone(), now(), || 1).unwrap();
            crate::follow_change(&mut host, &change);
            assert_eq!(in_hand(&host), (Some((calendar, time.clone())), details), "{intent:?}");

            host.store.undo(&change, now()).unwrap();
            crate::follow_undo(&mut host, &change);
            assert_eq!(in_hand(&host), (Some((OWN, on("09", "09"))), details), "{intent:?} taken back");
        }
    }
}
