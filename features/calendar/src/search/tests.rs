use jiff::civil::date;
use ore_calendar::calendar::CalendarId;
use ore_calendar::event::EventId;
use ore_calendar::store::EventPage;
use ore_ui::{Contrast, PaneStyle};
use rune::{Cx, Env, Mods, Runtime};

use super::*;
use crate::tests::{Host, OWN, TEAM, click, element, host, meeting, settle, shown, shows, texts};
use crate::{Kind, navigation};

fn event(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

fn found(id: &EventId) -> String {
    format!("calendar-found-{}", when::event_key(id))
}

/// The arrows over the calendar's page, beside a sidebar the search field heads, as the window has them.
pub(super) fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(host.dark, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    let side = col().w(30.0 * space::GRID).h_full().padding(space::SM).child(field(host, scheme, &mut layer));
    let navigation = navigation(host, scheme, 0.0, &mut layer);
    let page = crate::view(host, scheme, &mut layer);
    let main = col().grow(1.0).min_w(0.0).h_full().child(navigation).child(page);
    rune_kit::root(row().w_full().h_full().child(side).child(main), layer)
}

pub(super) fn window(host: Host) -> Runtime<Host> {
    let mut rt = Runtime::new(host, view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    settle(&mut rt);
    rt
}

/// Types `words` into the search field, as the person would.
fn type_in(rt: &mut Runtime<Host>, words: &str) {
    rt.update(|host, _| host.half.focus_search());
    rt.frame(1.0 / 60.0);
    press(rt, Key::Text(words.to_owned()));
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

#[test]
fn typing_shows_the_events_found_in_place_of_the_page() {
    let mut rt = window(host(Kind::Week));
    assert!(shown(&rt, "time-grid"), "the page, before a search");
    type_in(&mut rt, "call standup");
    assert!(!shown(&rt, "time-grid"));
    // Two words: an event must hold both, so neither is found.
    assert!(shows(&rt, "No Events Match “call standup”"), "{:?}", texts(&rt));

    rt.update(|host, _| host.half.search_for("call OR standup"));
    settle(&mut rt);
    assert!(shows(&rt, "Coming Up") && shows(&rt, "Past"), "{:?}", texts(&rt));
    let (late, standup) = (event(OWN, "Late call"), event(OWN, "Standup"));
    assert!(shown(&rt, &found(&late)) && shown(&rt, &found(&standup)));
    assert!(shows(&rt, "Fri 11 Dec") && shows(&rt, "Tue 8 Dec"), "each under its day: {:?}", texts(&rt));
    let (coming, past) = (element(&rt, "calendar-search-coming"), element(&rt, "calendar-search-past"));
    assert!(coming.rect[1] < past.rect[1], "coming up first");
}

#[test]
fn a_past_day_of_another_year_says_its_year() {
    let mut old = host(Kind::Week);
    let retro = meeting(TEAM, "Retro 2025", "2025-06-04T09:00:00Z", "2025-06-04T10:00:00Z");
    old.store.apply_events(EventPage { calendar: TEAM, events: vec![retro], removed: Vec::new(), listing: None });
    let mut rt = window(old);
    rt.update(|host, _| host.half.search_for("retro"));
    settle(&mut rt);
    assert!(shows(&rt, "Wed 4 Jun 2025"), "{:?}", texts(&rt));
    assert!(!shows(&rt, "Coming Up"), "a section with nothing in it isn't headed");
}

#[test]
fn a_press_shows_the_event_on_its_day_and_ends_the_search() {
    let mut rt = window(host(Kind::Month));
    rt.update(|host, _| host.half.search_for("late"));
    settle(&mut rt);
    let late = event(OWN, "Late call");
    click(&mut rt, &found(&late));
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.kind(), browsing.anchor(), browsing.picked()), (Kind::Day, date(2026, 12, 11), Some(&late)));
    assert!(!rt.state.half.is_searching());
    assert_eq!(rt.state.kept, [Kind::Day], "the month gave way to the day, kept");
}

#[test]
fn moving_the_page_ends_the_search() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| host.half.search_for("standup"));
    settle(&mut rt);
    click(&mut rt, "calendar-next");
    assert!(!rt.state.half.is_searching());
    assert_eq!(rt.state.half.browsing().anchor(), date(2026, 12, 16));
}

#[test]
fn escape_empties_the_field_then_leaves_it() {
    let mut rt = window(host(Kind::Week));
    type_in(&mut rt, "offsite");
    assert!(rt.state.half.is_searching());
    assert!(shown(&rt, &found(&event(TEAM, "Offsite"))));

    press(&mut rt, Key::Escape);
    assert!(!rt.state.half.is_searching());
    assert!(rt.state.half.search.field.focused, "still in the field");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.half.search.field.focused, "empty, Escape leaves it");
}

#[test]
fn the_keyboard_goes_from_the_field_through_what_it_finds_and_shows_one() {
    let focused = |rt: &Runtime<Host>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    let (offsite, standup) = (event(TEAM, "Offsite"), event(OWN, "Standup"));
    for into in [Key::Enter, Key::Down] {
        let mut rt = window(host(Kind::Week));
        type_in(&mut rt, "offsite OR standup");
        press(&mut rt, into.clone());
        assert_eq!(focused(&rt), Some(found(&offsite)), "{into:?}: the first, coming up");
        press(&mut rt, Key::Down);
        assert_eq!(focused(&rt), Some(found(&standup)), "then the last past");
        press(&mut rt, Key::Escape);
        assert!(rt.state.half.search.field.focused && rt.state.half.is_searching(), "back in the field, as it was");
        press(&mut rt, into.clone());
        press(&mut rt, Key::Enter);
        assert!(!rt.state.half.is_searching());
        assert_eq!(rt.state.half.browsing().details(), Some(&offsite));
        assert_eq!(focused(&rt), None, "the calendar's keys act on it, no control the focus fell back to");
    }

    let mut rt = window(host(Kind::Week));
    type_in(&mut rt, "nothing like it");
    press(&mut rt, Key::Enter);
    assert!(!rt.state.half.search.field.focused, "nowhere to go on to: Return leaves the field");
}

#[test]
fn the_clear_button_ends_the_search() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| host.half.search_for("offsite"));
    settle(&mut rt);
    let clear = rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Clear Search")).expect("a clear button");
    let [x, y, w, h] = clear.rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(&mut rt);
    assert!(!rt.state.half.is_searching());
}

#[test]
fn spaces_alone_search_for_nothing() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| host.half.search_for("   "));
    settle(&mut rt);
    assert!(!rt.state.half.is_searching());
    assert!(!shown(&rt, "calendar-search-empty") && !shown(&rt, "calendar-search-results"));
}

#[test]
fn declined_invitations_are_found_only_while_the_person_shows_them_and_let_go_once_hidden() {
    let review = event(OWN, "Design review");
    let mut rt = window(host(Kind::Week));
    type_in(&mut rt, "design");
    click(&mut rt, &found(&review));
    assert_eq!(rt.state.half.browsing().picked(), Some(&review));

    // As the app does once the person makes a choice.
    rt.update(|host, _| {
        host.choices.declined = false;
        crate::follow(host);
    });
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().picked(), None, "no key reaches an event out of sight");
    type_in(&mut rt, "design");
    assert!(!shown(&rt, &found(&review)), "hidden from the search as from the page");
}

#[test]
fn other_words_show_what_they_find_from_the_top() {
    let mut busy = host(Kind::Week);
    let on = |name: &str, day: i8| {
        let (start, end) = (format!("2026-12-{day}T09:00:00Z"), format!("2026-12-{day}T10:00:00Z"));
        meeting(TEAM, &format!("{name} {day}"), &start, &end)
    };
    let events = (10..=31).flat_map(|day| [on("Review", day), on("Retro", day)]).collect();
    busy.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    let mut rt = window(busy);
    type_in(&mut rt, "re");
    rt.update(|_, tx| tx.scroll_to_y(RESULTS, 600.0));
    settle(&mut rt);
    let results = element(&rt, RESULTS).rect;
    let first = |rt: &Runtime<Host>| element(rt, "calendar-search-coming-2026-12-09").rect[1];
    assert!(first(&rt) < results[1] - 500.0);
    press(&mut rt, Key::Text("v".to_owned()));
    assert!(shown(&rt, &found(&event(TEAM, "Review 10"))) && !shown(&rt, &found(&event(TEAM, "Retro 10"))));
    let heading = element(&rt, "calendar-search-coming").rect;
    assert_eq!(first(&rt), results[1] + heading[3], "nothing of what is found hidden above");
}

#[test]
fn the_keyboard_reaches_every_event_found_built_or_not() {
    let mut busy = host(Kind::Week);
    let on = |(day, hour): (i32, i32)| {
        let at = |minute: i32| format!("2026-12-{day}T{hour:02}:{minute:02}:00Z");
        meeting(TEAM, &format!("Talk {day} at {hour}"), &at(0), &at(30))
    };
    let events = (10..=17).flat_map(|day| (8..18).map(move |hour| (day, hour))).map(on).collect();
    busy.store.apply_events(EventPage { calendar: TEAM, events, removed: Vec::new(), listing: None });
    let mut rt = window(busy);
    let focused = |rt: &Runtime<Host>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    let (first, last) = (found(&event(TEAM, "Talk 10 at 8")), found(&event(TEAM, "Talk 17 at 17")));
    type_in(&mut rt, "talk");
    assert!(shown(&rt, &first) && !shown(&rt, &last), "only the lines near what shows are built");
    press(&mut rt, Key::Down);
    for _ in 1..80 {
        press(&mut rt, Key::Down);
    }
    assert_eq!(focused(&rt).as_ref(), Some(&last));
    assert!(!shown(&rt, &first));

    // From the field again, scrolled down as it is, the first comes back into view.
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Enter);
    assert_eq!(focused(&rt), Some(first));
}
