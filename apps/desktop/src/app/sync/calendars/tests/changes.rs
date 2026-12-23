//! What becomes of a change the person made to their calendars: taken by its service, refused, taken
//! back, or kept for when Ore opens again.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use ore_calendar::change::EventChanges;
use ore_calendar::{CalendarIntent, Event, EventId, Scope};
use ore_core::ServerError;
use ore_sync::demo::DemoCalendar;
use rune::{Key, Runtime};

use super::{MINE, SYNCED, TEAM, calendars_of, end_hold, event_id, meeting, said, service};
use crate::app::App;
use crate::testing::{click, command, press, press_tab, settle};

#[test]
fn a_change_its_service_refused_is_told_and_undone() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");

    let delete = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::ThisEvent, notify: false };
    assert!(rt.state.change_calendars(delete));
    assert!(rt.state.calendars.event(&review).is_none(), "gone at once, here");
    service.fail_with(Some(ServerError::Refused("This calendar keeps its events.".to_owned())));
    end_hold(&mut rt, &woken);

    assert_eq!(
        said(&rt),
        ["Demo refused to delete an event, so it’s back. This calendar keeps its events."],
        "in place of “Event deleted”, which no longer holds"
    );
    assert_eq!(rt.state.history.latest(), None, "there is nothing to take back");
    assert!(rt.state.calendars.event(&review).is_some(), "back as its service has it");
    assert!(service.event(MINE, "review").is_some());
}

/// Whether the details open say their event isn't saved.
fn says_unsaved(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|element| element.key.as_deref() == Some("calendar-details-unsaved"))
}

/// The title of the event `review` changed to what its service refuses to keep.
fn refuse_a_change(rt: &mut Runtime<App>, woken: &Receiver<()>, service: &DemoCalendar) -> EventId {
    let review = event_id(rt, MINE, "review");
    let retitle = CalendarIntent::Update {
        occurrence: review.clone(),
        seen: None,
        scope: Scope::ThisEvent,
        changes: EventChanges { title: Some("Design review".to_owned()), ..EventChanges::default() },
        notify: false,
    };
    assert!(rt.state.change_calendars(retitle));
    service.fail_with(Some(ServerError::Refused("The title is too long.".to_owned())));
    end_hold(rt, woken);
    service.fail_with(None);
    review
}

#[test]
fn a_change_not_saved_waits_in_its_events_details_to_be_tried_again() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = refuse_a_change(&mut rt, &woken, &service);
    assert!(
        said(&rt).contains(
            &"Demo didn’t save your change to “Design review”. Open it to try again or discard it. The title is too long."
                .to_owned()
        ),
        "{:?}",
        said(&rt)
    );

    press_tab(&mut rt, &woken, "Calendar");
    rt.update(|app, _| ore_feature_calendar::reveal_event(app, review));
    settle(&mut rt, &woken);
    assert!(says_unsaved(&rt));
    click(&mut rt, &woken, "calendar-details-save-again");
    assert_eq!(service.event(MINE, "review").map(|event| event.title).as_deref(), Some("Design review"));
    assert!(!says_unsaved(&rt));
}

#[test]
fn a_change_not_saved_is_discarded_from_its_events_details_with_its_undo() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = refuse_a_change(&mut rt, &woken, &service);
    press_tab(&mut rt, &woken, "Calendar");
    let shown = review.clone();
    rt.update(|app, _| ore_feature_calendar::reveal_event(app, shown));
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "calendar-details-discard");
    assert_eq!(rt.state.calendars.event(&review).map(|event| event.title.as_str()), Some("review"));
    assert!(!says_unsaved(&rt) && !said(&rt).contains(&"Event changed".to_owned()));
    assert_eq!(rt.state.history.latest(), None, "there is nothing to take back");
}

#[test]
fn a_change_past_taking_back_leaves_undo_to_the_one_before_it() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let lunch = Event { calendar: event_id(&rt, TEAM, "lunch").calendar, ..meeting("lunch", 3 * 60) };
    let cancel = CalendarIntent::Delete { occurrence: review, scope: Scope::ThisEvent, notify: true };
    assert!(rt.state.change_calendars(CalendarIntent::Create { event: Box::new(lunch), notify: false }));
    assert!(rt.state.change_calendars(cancel));
    rt.frame(1.0 / 60.0);
    assert_eq!(said(&rt), ["Event deleted"], "with Undo, while its guests don't know");

    end_hold(&mut rt, &woken);
    assert!(service.event(MINE, "review").is_none() && service.event(TEAM, "lunch").is_some());
    assert_eq!(said(&rt), Vec::<String>::new(), "its guests were told: there is no Undo to offer");
    press(&mut rt, Key::Text("z".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(service.event(TEAM, "lunch").is_none(), "⌘Z takes back what still can be");
    assert_eq!(said(&rt), Vec::<String>::new());
}

#[test]
fn undo_isnt_offered_for_a_change_to_an_event_deleted_since_for_good() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let retitle = CalendarIntent::Update {
        occurrence: review.clone(),
        seen: None,
        scope: Scope::ThisEvent,
        changes: EventChanges { title: Some("Design review".to_owned()), ..EventChanges::default() },
        notify: false,
    };
    assert!(rt.state.change_calendars(retitle));
    end_hold(&mut rt, &woken);
    assert!(rt.state.history.latest().is_some(), "taken back by changing it again");
    let delete = CalendarIntent::Delete { occurrence: review, scope: Scope::ThisEvent, notify: true };
    assert!(rt.state.change_calendars(delete));
    end_hold(&mut rt, &woken);
    assert!(service.event(MINE, "review").is_none());

    assert_eq!(rt.state.history.latest(), None, "its guests were told, and there is no event to change");
    press(&mut rt, Key::Text("z".to_owned()), command());
    settle(&mut rt, &woken);
    assert_eq!(said(&rt), Vec::<String>::new(), "⌘Z asks nothing of its service");
}

#[test]
fn closing_has_the_calendar_service_take_what_was_just_changed() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let lunch = Event { calendar: review.calendar, ..meeting("lunch", 3 * 60) };
    let intents = [
        CalendarIntent::Create { event: Box::new(lunch.clone()), notify: true },
        CalendarIntent::Update {
            occurrence: lunch.id(),
            seen: None,
            scope: Scope::ThisEvent,
            changes: EventChanges { title: Some("Khao soi".to_owned()), ..EventChanges::default() },
            notify: true,
        },
        CalendarIntent::Delete { occurrence: review, scope: Scope::ThisEvent, notify: true },
    ];
    for intent in intents {
        assert!(rt.state.change_calendars(intent));
    }
    rt.frame(1.0 / 60.0);
    assert!(service.event(MINE, "lunch").is_none(), "held for the person to take back");

    rt.update(|app, tx| app.close(tx));
    assert_eq!(
        service.event(MINE, "lunch").map(|event| event.title).as_deref(),
        Some("Khao soi"),
        "one after the other"
    );
    assert!(service.event(MINE, "review").is_none());
    assert_eq!(rt.state.calendars.requests_due(SYNCED), None, "and its answers are kept");
}

#[test]
fn a_change_the_calendar_service_couldnt_take_before_closing_is_kept_for_when_ore_opens_again() {
    let service = service();
    let (mut rt, woken) = calendars_of(&service);
    settle(&mut rt, &woken);
    let review = event_id(&rt, MINE, "review");
    let delete = CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::ThisEvent, notify: true };
    assert!(rt.state.change_calendars(delete));
    service.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));

    let started = rune::time::now();
    rt.update(|app, tx| app.close(tx));
    assert!(rune::time::now() - started < Duration::from_secs(2), "it isn't waited for once it can't be reached");
    assert!(service.event(MINE, "review").is_some());
    assert!(rt.state.calendars.event(&review).is_none() && rt.state.calendars.requests_due(SYNCED).is_some());
}
