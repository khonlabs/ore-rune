use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::EventId;
use rune::Runtime;
use rune::rune_a11y::{Action, ActionData};

use crate::tests::{HOLIDAYS, Host, OWN, TEAM, host, settle, window};
use crate::{Kind, when};

fn id(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

/// What a screen reader offers on the event drawn as `key`: each action's name and id.
fn offered(rt: &Runtime<Host>, key: &str) -> Vec<(String, i32)> {
    let tree = rt.accessibility_tree();
    let (_, node) =
        tree.nodes.iter().find(|(_, node)| node.author_id() == Some(key)).unwrap_or_else(|| panic!("{key} is drawn"));
    node.custom_actions().iter().map(|action| (action.description.to_string(), action.id)).collect()
}

fn names(rt: &Runtime<Host>, key: &str) -> Vec<String> {
    offered(rt, key).into_iter().map(|(name, _)| name).collect()
}

/// Does what a screen reader offers as `name` on the event drawn as `key`.
fn perform(rt: &mut Runtime<Host>, key: &str, name: &str) {
    let (_, action) = offered(rt, key).into_iter().find(|(offered, _)| offered == name).expect("it is offered");
    assert!(rt.accessibility_action(key, Action::CustomAction, Some(ActionData::CustomAction(action))));
    settle(rt);
}

fn starts(rt: &Runtime<Host>, id: &EventId) -> Timestamp {
    rt.state.store.occurrence(id).expect("the event is there").time.window(&TimeZone::UTC).start
}

#[test]
fn an_event_of_ones_own_offers_editing_moving_and_deleting_it() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let key = when::event_key_on(&standup, date(2026, 12, 8));
    let all = [
        "Edit",
        "Move 15 Minutes Earlier",
        "Move 15 Minutes Later",
        "Move to the Day Before",
        "Move to the Day After",
        "Delete",
    ];
    assert_eq!(names(&rt, &key), all);

    perform(&mut rt, &key, "Move 15 Minutes Later");
    assert_eq!(rt.state.half.browsing().picked(), Some(&standup), "picked, as Option and an arrow move it");
    assert_eq!(starts(&rt, &standup), "2026-12-08T09:15:00Z".parse().unwrap());

    perform(&mut rt, &key, "Move to the Day Before");
    assert_eq!(starts(&rt, &standup), "2026-12-07T09:15:00Z".parse().unwrap());
}

#[test]
fn edit_opens_the_event_in_the_editor_and_delete_takes_it_away() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    let key = when::event_key_on(&standup, date(2026, 12, 8));
    perform(&mut rt, &key, "Edit");
    let editing = rt.state.half.editor.editor().expect("the editor opens");
    assert_eq!(editing.draft().event().title, "Standup");

    let mut rt = window(host(Kind::Week));
    perform(&mut rt, &key, "Delete");
    assert!(rt.state.store.occurrence(&standup).is_none());
}

#[test]
fn an_event_of_whole_days_moves_by_days_alone() {
    let mut rt = window(host(Kind::Week));
    let offsite = id(TEAM, "Offsite");
    let key = when::event_key_on(&offsite, date(2026, 12, 10));
    assert_eq!(names(&rt, &key), ["Edit", "Move to the Day Before", "Move to the Day After", "Delete"]);

    perform(&mut rt, &key, "Move to the Day After");
    assert_eq!(starts(&rt, &offsite), "2026-12-11T00:00:00Z".parse().unwrap());
}

#[test]
fn an_event_on_a_calendar_that_can_only_be_read_offers_nothing_more_than_opening_it() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| host.half.browsing_mut().go_to(date(2027, 1, 1)));
    settle(&mut rt);
    let holiday = id(HOLIDAYS, "New Year’s Day");
    assert!(names(&rt, &when::event_key_on(&holiday, date(2027, 1, 1))).is_empty());
}

#[test]
fn a_screen_reader_hears_an_event_once_not_its_edges_too() {
    let rt = window(host(Kind::Week));
    let key = when::event_key_on(&id(OWN, "Standup"), date(2026, 12, 8));
    let edge = format!("{key}-end");
    assert!(rt.elements().iter().any(|element| element.key.as_deref() == Some(&edge)), "there for the pointer");
    let tree = rt.accessibility_tree();
    let spoken = |key: &str| tree.nodes.iter().any(|(_, node)| node.author_id() == Some(key));
    assert!(spoken(&key) && !spoken(&edge));
}
