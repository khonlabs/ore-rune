use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::{EventId, Response};
use ore_calendar::store::EventPage;
use rune::Runtime;

use crate::tests::{HOLIDAYS, Host, OWN, click, host, settle, shown, window};
use crate::{Kind, when};

fn id(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

/// Secondary-presses the event drawn as `id` on `day`.
fn right_click(rt: &mut Runtime<Host>, id: &EventId, day: i8) {
    let (x, y) = rt.find(&when::event_key_on(id, date(2026, 12, day))).expect("the event is drawn");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

fn items(rt: &Runtime<Host>) -> Vec<&'static str> {
    let names = ["open", "edit", "duplicate", "join", "email", "accept", "maybe", "decline", "delete"];
    names.into_iter().filter(|name| shown(rt, &format!("calendar-event-menu-{name}"))).collect()
}

#[test]
fn an_invitations_menu_answers_it_and_picks_it() {
    let mut rt = window(host(Kind::Week));
    let review = id(OWN, "Design review");
    right_click(&mut rt, &review, 9);
    assert_eq!(rt.state.half.browsing().picked(), Some(&review), "picked as its menu opens");
    assert_eq!(rt.state.half.browsing().details(), None);
    assert!(rt.state.half.is_asking(), "nothing behind it moves by key");
    assert_eq!(items(&rt), ["open", "edit", "duplicate", "accept", "maybe", "decline", "delete"]);

    click(&mut rt, "calendar-event-menu-accept");
    assert_eq!(rt.state.half.event_menu, None, "the menu closes");
    assert_eq!(rt.state.store.event(&review).unwrap().my_response(), Some(Response::Accepted));
}

#[test]
fn an_event_of_ones_own_opens_or_goes_from_its_menu() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    right_click(&mut rt, &standup, 8);
    assert_eq!(items(&rt), ["open", "edit", "duplicate", "delete"], "no invitation to answer, no guests to write to");
    click(&mut rt, "calendar-event-menu-open");
    assert_eq!(rt.state.half.browsing().details(), Some(&standup));

    right_click(&mut rt, &standup, 8);
    assert_eq!(rt.state.half.browsing().details(), None, "its details close for the menu");
    click(&mut rt, "calendar-event-menu-delete");
    assert!(rt.state.store.occurrence(&standup).is_none());
}

#[test]
fn a_calendar_that_can_only_be_read_offers_only_to_open_its_events_or_copy_them() {
    let mut rt = window(host(Kind::Week));
    let page = date(2027, 1, 1);
    rt.update(|host, _| host.half.browsing_mut().go_to(page));
    settle(&mut rt);
    let holiday = id(HOLIDAYS, "New Year’s Day");
    let (x, y) = rt.find(&when::event_key_on(&holiday, page)).expect("the holiday's bar is drawn");
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert_eq!(items(&rt), ["open", "duplicate"]);

    click(&mut rt, "calendar-event-menu-duplicate");
    let copy = rt.state.half.editor.editor().expect("the copy opens in the editor");
    assert_eq!(copy.draft().event().calendar, OWN, "on the person's own calendar");
}

#[test]
fn edit_opens_the_event_in_the_editor() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    right_click(&mut rt, &standup, 8);
    click(&mut rt, "calendar-event-menu-edit");
    assert_eq!(rt.state.half.event_menu, None, "the menu closes");
    assert!(rt.state.half.editor.edits(&standup));
    assert!(shown(&rt, "calendar-editor"));
}

#[test]
fn the_menu_and_the_pick_go_once_the_event_is_deleted_elsewhere_and_the_keys_work_again() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    right_click(&mut rt, &standup, 8);
    assert!(rt.state.half.is_asking());
    rt.update(|host, _| {
        let page = EventPage { calendar: OWN, events: Vec::new(), removed: vec![standup.clone()], listing: None };
        host.store.apply_events(page);
        crate::follow(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.half.event_menu, None);
    assert!(!rt.state.half.is_asking(), "nothing waits on a menu that can't show");
    assert_eq!(rt.state.half.browsing().picked(), None);
}
