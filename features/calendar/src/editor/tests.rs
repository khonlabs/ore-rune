use jiff::civil::{date, time};
use jiff::tz::TimeZone;
use ore_calendar::calendar::CalendarId;
use ore_calendar::draft::Draft;
use ore_calendar::event::{Attendee, Event as CalendarEvent, EventId};
use ore_calendar::intent::IntentError;
use ore_calendar::store::EventPage;
use ore_calendar::time::{EventTime, Window};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{
    HOLIDAYS, Host, OWN, at, click, element, host, meeting, settle, shown, shows, texts, today, window,
};
use crate::{Kind, actions};

fn id(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.into(), instance: None }
}

pub(super) fn key(name: &str) -> String {
    format!("{KEY}-{name}")
}

pub(super) fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// Types `words` into the editor's field `name`, after what it holds.
pub(super) fn type_into(rt: &mut Runtime<Host>, name: &str, words: &str) {
    click(rt, &key(name));
    press(rt, Key::Text(words.to_owned()));
}

/// Does `does` to the calendar, as a button or a key would, and draws the window again.
pub(super) fn act(rt: &mut Runtime<Host>, does: impl FnOnce(&mut Host) -> bool) -> bool {
    let mut done = false;
    rt.update(|host, _| done = does(host));
    settle(rt);
    done
}

/// Saves the event in the editor, as ⌘S does.
pub(super) fn save(rt: &mut Runtime<Host>) -> bool {
    let mut saved = false;
    rt.update(|host, tx| saved = super::save(host, tx));
    settle(rt);
    saved
}

pub(super) fn draft(rt: &Runtime<Host>) -> Option<&Draft> {
    rt.state.half.editor.editor().map(Editor::draft)
}

/// The events on Wednesday 9 December, by title.
fn wednesday(rt: &Runtime<Host>) -> Vec<String> {
    let window = Window::days(today(), today(), &TimeZone::UTC);
    rt.state.store.occurrences(window, &TimeZone::UTC).iter().map(|occurrence| occurrence.event.title.clone()).collect()
}

fn event(rt: &Runtime<Host>, id: &EventId) -> CalendarEvent {
    (**rt.state.store.event(id).expect("the event is there")).clone()
}

#[test]
fn a_new_event_opens_on_the_day_shown_at_the_next_half_hour_and_add_saves_it() {
    let mut rt = window(host(Kind::Week));
    assert!(!shown(&rt, KEY));
    assert!(act(&mut rt, actions::new_event));
    assert!(shown(&rt, KEY));
    let new = draft(&rt).unwrap();
    assert!(new.is_new());
    assert_eq!(new.event().calendar, OWN, "the primary calendar");
    assert_eq!(new.starts(&TimeZone::UTC), today().at(11, 0, 0, 0), "10:30 now: the next half hour");
    assert!(shown(&rt, &key("save")) && !shown(&rt, &key("delete")), "nothing to delete yet");

    type_into(&mut rt, "title", "Lunch with Mika");
    assert_eq!(draft(&rt).unwrap().event().title, "Lunch with Mika");
    click(&mut rt, &key("save"));
    assert!(!shown(&rt, KEY), "saved: it closes");
    assert!(wednesday(&rt).contains(&"Lunch with Mika".to_owned()), "{:?}", wednesday(&rt));
}

#[test]
fn the_page_stays_where_it_was_scrolled_as_the_editor_opens_and_closes_beside_it() {
    let mut host = host(Kind::Schedule);
    // More on one day than the window shows at once.
    let events = (0..40)
        .map(|n| meeting(OWN, &format!("Meeting {n}"), "2026-12-10T09:00:00Z", "2026-12-10T10:00:00Z"))
        .collect();
    host.store.apply_events(EventPage { calendar: OWN, events, removed: Vec::new(), listing: None });
    let mut rt = window(host);
    let day = "schedule-day-2026-12-10";
    let [x, y, ..] = element(&rt, day).rect;
    rt.wheel(x + 20.0, y + 20.0, -400.0);
    settle(&mut rt);
    let scrolled = element(&rt, day).rect[1];
    assert!(scrolled < y);
    act(&mut rt, actions::new_event);
    assert!(shown(&rt, KEY));
    assert_eq!(element(&rt, day).rect[1], scrolled);
    click(&mut rt, &key("cancel"));
    assert!(!shown(&rt, KEY));
    assert_eq!(element(&rt, day).rect[1], scrolled);
}

#[test]
fn enter_in_the_title_saves_too() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    type_into(&mut rt, "title", "Coffee");
    press(&mut rt, Key::Enter);
    assert!(!shown(&rt, KEY));
    assert!(wednesday(&rt).contains(&"Coffee".to_owned()));
}

#[test]
fn the_title_takes_the_keyboard_as_the_editor_opens() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    press(&mut rt, Key::Text("today".to_owned()));
    assert_eq!(draft(&rt).unwrap().event().title, "today", "words, not the calendar's keys");
    press(&mut rt, Key::Enter);
    assert!(wednesday(&rt).contains(&"today".to_owned()));

    act(&mut rt, |host| actions::edit(host, &id(OWN, "Standup")));
    press(&mut rt, Key::Text("!".to_owned()));
    assert_eq!(draft(&rt).unwrap().event().title, "Standup!");
}

#[test]
fn closing_with_changes_asks_whether_to_let_them_go() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    click(&mut rt, &key("cancel"));
    assert!(!shown(&rt, KEY), "nothing changed: it closes at once");

    act(&mut rt, actions::new_event);
    type_into(&mut rt, "title", "Gym");
    click(&mut rt, &key("cancel"));
    assert!(shown(&rt, &key("keep")) && shown(&rt, &key("discard")), "asks: {:?}", texts(&rt));
    assert!(rt.state.half.is_asking(), "the question is over the window");
    click(&mut rt, &key("keep"));
    assert!(!shown(&rt, &key("keep")));
    assert_eq!(draft(&rt).unwrap().event().title, "Gym", "kept, as it was");

    click(&mut rt, &key("cancel"));
    click(&mut rt, &key("discard"));
    assert!(!shown(&rt, KEY));
    assert!(!wednesday(&rt).contains(&"Gym".to_owned()), "nothing was saved");
}

#[test]
fn escape_closes_it_wherever_the_keyboard_is() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, KEY));

    act(&mut rt, actions::new_event);
    type_into(&mut rt, "title", "Gym");
    press(&mut rt, Key::Escape);
    assert!(shown(&rt, &key("keep")), "a change made: it asks first");
    // A field that never hears the keyboard left it is drawn from an empty one: its hint over
    // what was typed.
    assert!(!rt.state.half.editor.editor().unwrap().fields.edit(Field::Title).focused);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Text("nastics".to_owned()));
    assert_eq!(draft(&rt).unwrap().event().title, "Gymnastics", "kept, and typed on");
}

#[test]
fn a_guest_that_isnt_an_address_is_said_so_and_keeps_it_from_saving() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    type_into(&mut rt, "title", "Planning");
    type_into(&mut rt, "guests-field", "mika@ore.example, someone");
    press(&mut rt, Key::Enter);
    assert!(shows(&rt, "“someone” isn’t an email address."), "{:?}", texts(&rt));
    assert!(draft(&rt).unwrap().event().attendees.is_empty(), "every one must be an address, or none is taken");

    click(&mut rt, &key("save"));
    assert!(shown(&rt, KEY), "not saved while one isn't an address");
    assert!(!wednesday(&rt).contains(&"Planning".to_owned()));

    // Typing again takes the warning away.
    click(&mut rt, &key("guests-field"));
    press(&mut rt, Key::Backspace);
    assert!(!shown(&rt, &key("guests-error")));
}

#[test]
fn saving_with_a_guest_that_isnt_an_address_out_of_sight_goes_to_the_field_that_says_so() {
    let me = Attendee { is_self: true, organizer: true, ..Attendee::new("nok@ore.example") };
    let guests = (1..=30).map(|n| Attendee::new(format!("guest-{n}@ore.example")));
    let planning = CalendarEvent {
        attendees: std::iter::once(me).chain(guests).collect(),
        ..meeting(OWN, "Planning", "2026-12-10T09:00:00Z", "2026-12-10T10:00:00Z")
    };
    let mut host = host(Kind::Week);
    host.store.apply_events(EventPage { calendar: OWN, events: vec![planning], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    act(&mut rt, |host| actions::edit(host, &id(OWN, "Planning")));
    rt.update(|_, tx| tx.scroll_into_view(key("guests-field")));
    settle(&mut rt);
    type_into(&mut rt, "guests-field", "someone");
    let [x, y, width, height] = element(&rt, &key("body")).rect;
    let in_sight = |rt: &Runtime<Host>, part: &str| {
        let [_, top, _, tall] = element(rt, &key(part)).rect;
        top >= y && top + tall <= y + height
    };
    rt.wheel(x + width / 2.0, y + height / 2.0, 100_000.0);
    settle(&mut rt);
    assert!(!in_sight(&rt, "guests-field"), "back at the top");
    assert!(!save(&mut rt));
    settle(&mut rt);
    assert!(in_sight(&rt, "guests-field") && in_sight(&rt, "guests-error"));
    press(&mut rt, Key::Text("@ore.example".to_owned()));
    save(&mut rt);
    assert!(shown(&rt, "calendar-asking-send"), "typed on where it was: {:?}", texts(&rt));
}

#[test]
fn a_field_half_under_the_footer_comes_whole_into_sight_as_it_is_pressed_typed_in_and_reached() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    let body = element(&rt, &key("body")).rect;
    let field = element(&rt, &key("guests-field")).rect;
    // The window made as low as has the footer cut the field across its middle.
    let (width, height) = rt.viewport();
    rt.set_viewport((width, height - (body[1] + body[3] - field[1] - field[3] / 2.0)), 1.0);
    settle(&mut rt);
    let whole = |rt: &Runtime<Host>, name: &str| {
        let [_, y, _, height] = element(rt, &key("body")).rect;
        let [_, top, _, tall] = element(rt, &key(name)).rect;
        top >= y && top + tall <= y + height
    };
    assert!(!whole(&rt, "guests-field"));
    let [x, top, ..] = element(&rt, &key("guests-field")).rect;
    rt.pointer_down(x + space::GRID, top + 2.0);
    rt.pointer_up(x + space::GRID, top + 2.0);
    settle(&mut rt);
    assert!(whole(&rt, "guests-field"), "pressed");
    // Each guest invited pushes the field down.
    for guest in ["ploy@ore.example", "mika@ore.example", "anan@ore.example"] {
        press(&mut rt, Key::Text(guest.to_owned()));
        press(&mut rt, Key::Enter);
        assert!(whole(&rt, "guests-field"), "{guest} invited");
    }
    press(&mut rt, Key::Text("someone".to_owned()));
    press(&mut rt, Key::Enter);
    assert!(whole(&rt, "guests-field") && whole(&rt, "guests-error"), "what is wrong with it too");
    rt.wheel(x, top, 100_000.0);
    settle(&mut rt);
    assert!(!whole(&rt, "guests-field"), "back at the top");
    // Off the field and back to it.
    let shift = Mods { shift: true, ..Mods::default() };
    rt.key(KeyEvent { key: Key::Tab, mods: shift });
    press(&mut rt, Key::Tab);
    assert!(whole(&rt, "guests-field"), "reached");
}

#[test]
fn a_word_still_being_composed_is_saved_as_the_person_saw_it() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    press(&mut rt, Key::Text("Lunch ".to_owned()));
    rt.ime(rune::Ime::Preedit("ขนมจีน".to_owned(), None, Vec::new()));
    settle(&mut rt);
    assert!(save(&mut rt));
    assert!(wednesday(&rt).contains(&"Lunch ขนมจีน".to_owned()), "{:?}", wednesday(&rt));
}

#[test]
fn guests_typed_and_not_yet_added_join_as_it_saves() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    type_into(&mut rt, "title", "Planning");
    type_into(&mut rt, "guests-field", "Mika <mika@ore.example>");
    assert!(draft(&rt).unwrap().event().attendees.is_empty());
    assert!(rt.state.half.editor.editor().unwrap().has_changes());

    click(&mut rt, &key("save"));
    // The guest hears of a new event only once the person says so.
    assert!(shown(&rt, "calendar-asking-send"), "asks whether to email them: {:?}", texts(&rt));
    click(&mut rt, "calendar-asking-send");
    assert!(!shown(&rt, KEY));
    let window = Window::days(today(), today(), &TimeZone::UTC);
    let planning = rt.state.store.occurrences(window, &TimeZone::UTC);
    let planning = planning.iter().find(|occurrence| occurrence.event.title == "Planning").unwrap();
    assert!(planning.event.attendees.iter().any(|guest| guest.email == "mika@ore.example".into()));
}

#[test]
fn lines_pasted_into_a_field_of_one_line_keep_their_words_apart() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    rt.paste("Quarterly review\r\nทีมผลิตภัณฑ์\n");
    click(&mut rt, &key("location"));
    rt.paste("Siam Paragon\nBangkok");
    click(&mut rt, &key("guests-field"));
    rt.paste("ann@ore.example\nBo Lee <bo@ore.example>\ncy@ore.example");
    press(&mut rt, Key::Enter);
    let event = draft(&rt).unwrap().event();
    assert_eq!((event.title.as_str(), event.location.as_str()), ("Quarterly review ทีมผลิตภัณฑ์", "Siam Paragon Bangkok"));
    let guests: Vec<&str> = event.guests().map(|guest| &*guest.email).collect();
    assert_eq!(guests, ["ann@ore.example", "bo@ore.example", "cy@ore.example"]);
}

#[test]
fn a_title_is_one_line_that_goes_on_under_itself_and_return_saves_it_however_long() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    let line = element(&rt, &key("title")).rect[3];
    rt.key(KeyEvent { key: Key::Enter, mods: Mods { shift: true, ..Mods::default() } });
    let title = "Quarterly planning review with everyone who works on the calendar".to_owned();
    press(&mut rt, Key::Text(title.clone()));
    assert!(!draft(&rt).unwrap().event().title.contains('\n'));
    let field = element(&rt, &key("title"));
    assert!(field.rect[3] >= 2.0 * line, "all of it shows: {line} {:?}", field.rect);
    press(&mut rt, Key::Enter);
    assert!(!shown(&rt, KEY) && wednesday(&rt).iter().any(|saved| saved.trim() == title));
}

#[test]
fn return_in_the_notes_starts_a_new_line_of_them() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, |host| actions::edit(host, &id(OWN, "Standup")));
    type_into(&mut rt, "notes", "Agenda");
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Text("Lunch".to_owned()));
    assert!(shown(&rt, KEY), "it saves nothing and closes nothing");
    assert_eq!(draft(&rt).unwrap().notes(), "Agenda\nLunch");
}

#[test]
fn a_guest_typed_alone_is_a_change_that_saves() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    act(&mut rt, |host| actions::edit(host, &standup));
    assert!(!rt.state.half.editor.can_save(), "nothing changed yet");
    type_into(&mut rt, "guests-field", "mika@ore.example");
    assert!(rt.state.half.editor.can_save(), "Save, and the menu's Save Event, wait on nothing");
    click(&mut rt, &key("save"));
    click(&mut rt, "calendar-asking-send");
    assert!(!shown(&rt, KEY));
    assert!(event(&rt, &standup).attendees.iter().any(|guest| guest.email == "mika@ore.example".into()));
}

#[test]
fn guest_permissions_are_ticked_in_the_editor_and_modify_holds_the_other_two() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    act(&mut rt, |host| actions::edit(host, &standup));
    assert!(shown(&rt, &key("guest-permissions")));
    let permissions = || ore_calendar::event::GuestPermissions::default();
    assert_eq!(draft(&rt).unwrap().event().guest_permissions, permissions());

    click(&mut rt, &key("guests-can-see"));
    assert!(!draft(&rt).unwrap().event().guest_permissions.can_see_other_guests);
    click(&mut rt, &key("guests-can-modify"));
    let allowed = draft(&rt).unwrap().event().guest_permissions;
    assert!(allowed.can_modify && allowed.can_invite_others && allowed.can_see_other_guests);
    click(&mut rt, &key("guests-can-invite"));
    assert!(draft(&rt).unwrap().event().guest_permissions.can_invite_others, "held while guests may modify it");

    click(&mut rt, &key("save"));
    if shown(&rt, "calendar-asking-send") {
        click(&mut rt, "calendar-asking-send");
    }
    assert!(!shown(&rt, KEY));
    assert!(event(&rt, &standup).guest_permissions.can_modify);
}

#[test]
fn an_event_deleted_elsewhere_while_edited_keeps_what_was_written_as_saving_is_refused() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    act(&mut rt, |host| actions::edit(host, &standup));
    type_into(&mut rt, "location", "Room 5");
    rt.update(|host, _| {
        let page = EventPage { calendar: OWN, events: Vec::new(), removed: vec![standup.clone()], listing: None };
        host.store.apply_events(page);
        crate::follow(host);
    });
    settle(&mut rt);
    click(&mut rt, &key("save"));
    assert_eq!(std::mem::take(&mut rt.state.refused), [IntentError::NotFound]);
    assert!(shown(&rt, KEY), "the editor stays open");
    assert_eq!(draft(&rt).unwrap().event().location, "Room 5", "with what was written in it");
}

#[test]
fn an_event_edited_is_changed_where_it_is() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    assert!(act(&mut rt, |host| actions::edit(host, &standup)));
    let editing = draft(&rt).unwrap();
    assert!(!editing.is_new());
    assert_eq!(editing.event().title, "Standup");
    assert!(shown(&rt, &key("delete")), "an event of one's own can be deleted from here");

    type_into(&mut rt, "location", "Room 5");
    click(&mut rt, &key("save"));
    assert!(!shown(&rt, KEY));
    assert_eq!(event(&rt, &standup).location, "Room 5");
    assert_eq!(event(&rt, &standup).title, "Standup");
}

#[test]
fn a_time_typed_counts_once_saved_even_before_its_field_is_left() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    act(&mut rt, |host| actions::edit(host, &standup));
    rt.update(|host, _| {
        let editor = match &mut host.half.editor.editing {
            Editing::Open(editor) => editor,
            _ => panic!("the editor is open"),
        };
        editor.fields.bound_mut(Bound::Start).time.set_value(values::time_value(time(10, 0, 0, 0)));
    });
    save(&mut rt);
    let moved = event(&rt, &standup);
    assert_eq!(moved.time, EventTime::timed(at("2026-12-08T10:00:00Z"), at("2026-12-08T10:15:00Z"), Some("UTC")));
}

#[test]
fn opening_another_event_with_changes_made_asks_first() {
    let mut rt = window(host(Kind::Week));
    let (standup, late) = (id(OWN, "Standup"), id(OWN, "Late call"));
    act(&mut rt, |host| actions::edit(host, &standup));
    type_into(&mut rt, "location", "Room 5");

    assert!(!act(&mut rt, |host| actions::edit(host, &standup)), "it is open already, changes and all");
    assert_eq!(draft(&rt).unwrap().event().location, "Room 5");

    act(&mut rt, |host| actions::edit(host, &late));
    assert!(shown(&rt, &key("discard")));
    assert_eq!(draft(&rt).unwrap().event().title, "Standup", "still the one changed, while it asks");
    click(&mut rt, &key("discard"));
    assert_eq!(draft(&rt).unwrap().event().title, "Late call");
    assert_eq!(event(&rt, &standup).location, "", "the change let go");
}

#[test]
fn a_copy_opens_to_add_beside_the_original() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    assert!(act(&mut rt, |host| actions::duplicate(host, &standup)));
    let copy = draft(&rt).unwrap();
    assert!(copy.is_new());
    assert_eq!((copy.event().title.as_str(), copy.event().calendar), ("Standup", OWN));
    assert_eq!(copy.event().time, event(&rt, &standup).time, "at the same time");
    assert_ne!(&*copy.event().remote, "Standup", "an event of its own");
}

#[test]
fn a_holiday_cant_be_edited_but_a_copy_goes_on_the_persons_own_calendar() {
    let mut rt = window(host(Kind::Week));
    let holiday = id(HOLIDAYS, "New Year’s Day");
    assert!(!act(&mut rt, |host| actions::edit(host, &holiday)), "nothing about it is the person's to change");
    assert!(!shown(&rt, KEY));
    assert!(act(&mut rt, |host| actions::duplicate(host, &holiday)));
    assert_eq!(draft(&rt).unwrap().event().calendar, OWN);
}

#[test]
fn an_invitation_opens_with_only_the_persons_own_settings_to_change() {
    let mut rt = window(host(Kind::Week));
    assert!(act(&mut rt, |host| actions::edit(host, &id(OWN, "Design review"))));
    assert!(shown(&rt, &key("read-only")), "{:?}", texts(&rt));
    type_into(&mut rt, "title", "Mine now");
    assert_eq!(draft(&rt).unwrap().event().title, "Design review", "its title is the organizer's");
    click(&mut rt, &key("color-11"));
    assert_eq!(draft(&rt).unwrap().event().color.as_deref(), Some("11"), "its colour is the person's own");
    click(&mut rt, &key("color-own"));
    assert_eq!(draft(&rt).unwrap().event().color, None, "back to its calendar's");
}

#[test]
fn deleting_the_event_in_the_editor_closes_it() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    act(&mut rt, |host| actions::edit(host, &standup));
    click(&mut rt, &key("delete"));
    assert!(!shown(&rt, KEY));
    assert!(rt.state.store.event(&standup).is_none());
}

#[test]
fn the_details_close_for_the_editor_and_its_menus_ask_over_the_window() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    rt.update(|host, _| host.half.browsing_mut().open(standup.clone()));
    act(&mut rt, |host| actions::edit(host, &standup));
    assert_eq!(rt.state.half.browsing().details(), None);
    assert_eq!(rt.state.half.browsing().picked(), Some(&standup), "it stays picked on the page");

    click(&mut rt, &key("repeat-trigger"));
    assert!(rt.state.half.is_asking());
    rt.update(|host, _| host.half.dismiss());
    assert!(!rt.state.half.is_asking() && rt.state.half.editor.is_open(), "leaving the calendar keeps the editor");
}

#[test]
fn deleting_an_event_deleted_elsewhere_meanwhile_closes_the_editor() {
    let mut rt = window(host(Kind::Week));
    let standup = id(OWN, "Standup");
    act(&mut rt, |host| actions::edit(host, &standup));
    type_into(&mut rt, "location", "Room 5");
    rt.update(|host, _| {
        let page = EventPage { calendar: OWN, events: Vec::new(), removed: vec![standup.clone()], listing: None };
        host.store.apply_events(page);
        crate::follow(host);
    });
    settle(&mut rt);
    click(&mut rt, &key("delete"));
    assert!(!shown(&rt, KEY) && !shown(&rt, &key("keep")), "gone, as asked");
}

/// The custom repeat sheet's part `name`.
fn sheet(name: &str) -> String {
    custom_repeat::key(name)
}

/// Opens the event's Repeat menu and picks Custom…, its last choice, scrolled to: the test window
/// leaves the menu room to show only some of its choices.
fn open_custom(rt: &mut Runtime<Host>) {
    click(rt, &key("repeat-trigger"));
    let (x, y) = rt.find(&key("repeat-option-never")).expect("the menu is open");
    rt.wheel(x, y, -400.0);
    settle(rt);
    click(rt, &key("repeat-option-custom"));
}

/// The repeat the sheet builds, while it is open.
fn building(rt: &Runtime<Host>) -> Option<&ore_calendar::repeat::CustomRepeat> {
    match &rt.state.half.editor.editor()?.over {
        Over::CustomRepeat(custom) => Some(custom),
        Over::Nothing | Over::Menu(_) | Over::FindingTime(_) => None,
    }
}

/// The lines saying how the draft repeats; none for a single event.
fn repeat_lines(rt: &Runtime<Host>) -> Vec<String> {
    match &draft(rt).unwrap().event().series {
        ore_calendar::Series::Recurring(recurrence) => recurrence.lines.clone(),
        _ => Vec::new(),
    }
}

#[test]
fn custom_builds_a_repeat_of_the_persons_own_and_done_gives_it_to_the_event() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    type_into(&mut rt, "title", "Swim");
    open_custom(&mut rt);
    assert!(shown(&rt, &sheet("dialog")) && rt.state.half.is_asking(), "the sheet asks over the window");
    assert!(shows(&rt, "Weekly on Wednesday"), "weekly on the first day to begin with: {:?}", texts(&rt));
    assert!(!shown(&rt, &sheet("times")) && !shown(&rt, &sheet("until")), "it never stops to begin with");

    click(&mut rt, &sheet("friday"));
    click(&mut rt, &format!("{}/stepper/increment", sheet("every")));
    click(&mut rt, &format!("{}/segment2", sheet("ends")));
    assert!(shown(&rt, &sheet("times")));
    click(&mut rt, &format!("{}/stepper/decrement", sheet("times")));
    assert!(shows(&rt, "Every 2 weeks on Wednesday and Friday, 9 times"), "{:?}", texts(&rt));
    assert!(repeat_lines(&rt).is_empty(), "nothing changes before Done");

    click(&mut rt, &sheet("done"));
    assert!(!shown(&rt, &sheet("dialog")) && !rt.state.half.is_asking());
    assert_eq!(repeat_lines(&rt), ["RRULE:FREQ=WEEKLY;INTERVAL=2;COUNT=9;BYDAY=WE,FR"]);
    assert!(shows(&rt, "Every 2 weeks on Wednesday and Friday, 9 times"), "the Repeat menu says it");

    open_custom(&mut rt);
    assert!(shows(&rt, "Every 2 weeks on Wednesday and Friday, 9 times"), "it opens again as it was built");
    click(&mut rt, &sheet("cancel"));
    click(&mut rt, &key("save"));
    assert!(!shown(&rt, KEY), "saved");
}

#[test]
fn a_weekly_repeat_keeps_one_day_and_a_monthly_one_keeps_a_date_or_a_weekday() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    open_custom(&mut rt);
    click(&mut rt, &sheet("wednesday"));
    assert!(building(&rt).unwrap().falls_on(jiff::civil::Weekday::Wednesday), "the last day it falls on stays");

    click(&mut rt, &format!("{}/segment2", sheet("frequency")));
    assert!(!shown(&rt, &sheet("wednesday")) && shown(&rt, &sheet("monthly")), "a month's days instead");
    assert!(shows(&rt, "On day 9") && shows(&rt, "On the second Wednesday"), "{:?}", texts(&rt));
    click(&mut rt, &format!("{}/items/item1", sheet("monthly")));
    click(&mut rt, &format!("{}/segment1", sheet("ends")));
    assert!(shown(&rt, &sheet("until")), "the last day, three months on to begin with");
    click(&mut rt, &sheet("done"));
    assert_eq!(repeat_lines(&rt), ["RRULE:FREQ=MONTHLY;UNTIL=20270309T235959Z;BYDAY=2WE"], "to the end of that day");
}

#[test]
fn cancel_escape_and_leaving_the_calendar_leave_the_event_as_it_was() {
    let mut rt = window(host(Kind::Week));
    act(&mut rt, actions::new_event);
    open_custom(&mut rt);
    click(&mut rt, &sheet("monday"));
    click(&mut rt, &sheet("cancel"));
    assert!(!shown(&rt, &sheet("dialog")) && repeat_lines(&rt).is_empty());

    open_custom(&mut rt);
    assert!(!building(&rt).unwrap().falls_on(jiff::civil::Weekday::Monday), "it opens on the event as it is");
    press(&mut rt, Key::Escape);
    assert!(!shown(&rt, &sheet("dialog")) && shown(&rt, KEY), "Escape closes the sheet, not the editor");
    assert!(repeat_lines(&rt).is_empty());

    open_custom(&mut rt);
    rt.update(|host, _| host.half.dismiss());
    settle(&mut rt);
    assert!(
        !shown(&rt, &sheet("dialog")) && rt.state.half.editor.is_open(),
        "leaving the calendar closes it, not the editor"
    );
}

#[test]
fn only_an_event_whose_repeat_is_the_persons_to_change_opens_the_sheet() {
    let mut rt = window(host(Kind::Week));
    assert!(!act(&mut rt, crate::custom_repeat), "the editor is closed");
    act(&mut rt, |host| actions::edit(host, &id(OWN, "Design review")));
    assert!(!act(&mut rt, crate::custom_repeat), "an invitation repeats as its organizer says");
    assert!(!shown(&rt, &sheet("dialog")));
}

/// An editor on the draft of event `remote`, new or already there.
fn editor(remote: &str, new: bool) -> Box<Editor> {
    let event = meeting(OWN, remote, "2026-12-09T09:00:00Z", "2026-12-09T10:00:00Z");
    let draft = if new {
        Draft::new(event)
    } else {
        let window = Window::days(date(2026, 12, 9), date(2026, 12, 9), &TimeZone::UTC);
        let mut store = crate::tests::store();
        store.apply_events(ore_calendar::store::EventPage {
            calendar: OWN,
            events: vec![event],
            removed: Vec::new(),
            listing: None,
        });
        let occurrence =
            store.occurrences(window, &TimeZone::UTC).into_iter().find(|each| each.event.remote == remote.into());
        Draft::of(&occurrence.unwrap())
    };
    Box::new(Editor::new(draft, Form::Beside, &TimeZone::UTC))
}

fn changed(mut editor: Box<Editor>) -> Box<Editor> {
    editor.change(&TimeZone::UTC, |draft| draft.set_title("Changed".to_owned()));
    editor
}

fn title(editing: &Editing) -> Option<&str> {
    match editing {
        Editing::Closed => None,
        Editing::Open(editor) | Editing::Discarding { editor, .. } => Some(&editor.draft.event().title),
    }
}

#[test]
fn opening_and_closing_ask_only_when_changes_would_be_lost() {
    let mut editing = Editing::Closed;
    step(&mut editing, Event::Open(editor("a", false)));
    step(&mut editing, Event::Open(editor("b", false)));
    assert_eq!(title(&editing), Some("b"), "nothing to lose: the next opens at once");
    step(&mut editing, Event::Close);
    assert!(matches!(editing, Editing::Closed));

    editing = Editing::Open(changed(editor("a", false)));
    step(&mut editing, Event::Open(editor("a", false)));
    assert_eq!(title(&editing), Some("Changed"), "the same event: open as it is, changes and all");
    step(&mut editing, Event::Open(editor("b", false)));
    assert!(matches!(editing, Editing::Discarding { then: Then::Open(_), .. }));
    step(&mut editing, Event::Open(editor("c", true)));
    assert!(
        matches!(&editing, Editing::Discarding { then: Then::Open(next), .. } if next.draft.event().title == "c"),
        "the last asked for opens"
    );
    step(&mut editing, Event::Discard);
    assert_eq!(title(&editing), Some("c"));

    editing = Editing::Open(changed(editor("a", true)));
    step(&mut editing, Event::Close);
    assert!(matches!(editing, Editing::Discarding { then: Then::Close, .. }));
    step(&mut editing, Event::Keep);
    assert_eq!(title(&editing), Some("Changed"));
    step(&mut editing, Event::Close);
    step(&mut editing, Event::Discard);
    assert!(matches!(editing, Editing::Closed));
}

#[test]
fn a_saved_event_closes_and_late_answers_change_nothing() {
    let mut editing = Editing::Open(changed(editor("a", true)));
    step(&mut editing, Event::Done);
    assert!(matches!(editing, Editing::Closed), "saved: it closes, asking nothing");
    for late in [Event::Close, Event::Discard, Event::Keep] {
        step(&mut editing, late);
        assert!(matches!(editing, Editing::Closed));
    }
    editing = Editing::Open(editor("a", false));
    step(&mut editing, Event::Discard);
    step(&mut editing, Event::Keep);
    assert_eq!(title(&editing), Some("a"), "nothing asked: still open");
}

#[test]
fn only_a_change_to_its_own_event_closes_it() {
    let editor = editor("a", false);
    let own = editor.draft.occurrence().unwrap().clone();
    let other = EventId { event: "b".into(), ..own.clone() };
    let delete = |occurrence: &EventId| CalendarIntent::Delete {
        occurrence: occurrence.clone(),
        scope: ore_calendar::intent::Scope::AllEvents,
        notify: false,
    };
    assert!(editor.is_done_by(&delete(&own)));
    assert!(!editor.is_done_by(&delete(&other)));

    let new = self::editor("c", true);
    let create = |event: &CalendarEvent| CalendarIntent::Create { event: Box::new(event.clone()), notify: false };
    assert!(new.is_done_by(&create(new.draft.event())));
    let another = meeting(OWN, "d", "2026-12-09T09:00:00Z", "2026-12-09T10:00:00Z");
    assert!(!new.is_done_by(&create(&another)));
}
