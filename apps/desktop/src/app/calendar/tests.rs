//! The calendar half of a window: the switch to it and back, what it keeps between launches, and
//! the changes to the calendars it can't make.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use jiff::civil::Weekday;
use ore_calendar::change::{CalendarListChange, EventChanges};
use ore_calendar::{CalendarId, CalendarIntent, EventId, Response, Scope};
use ore_core::Scope as MailScope;
use ore_feature_calendar::sidebar::calendar_key;
use ore_feature_calendar::{CalendarChoice, WeekStart};
use ore_feature_settings::Removal;
use rune::prefs::Prefs;
use rune::{Key, Mods, Runtime};

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::app::sync::demo;
use crate::app::{Mail, Outside};
use crate::testing::{
    click, command, press, press_tab, reading, right_click, settle, shift_command, shows, texts, told, type_key,
    type_text, typing, window,
};

/// Presses the switch's segment for `half`.
fn switch_to(rt: &mut Runtime<App>, woken: &Receiver<()>, half: Half) {
    press_tab(rt, woken, half.title());
}

fn shown(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The demo, a message open in its inbox, beside the demo account and its calendars.
fn with_calendars() -> (Runtime<App>, Receiver<()>, CalendarId) {
    let (mut app, _) = reading(MailScope::AllInboxes);
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let own = rt.state.calendars.calendar_named(demo::ACCOUNT, &demo::account().email).expect("its own calendar").id;
    (rt, woken, own)
}

#[test]
fn the_switch_shows_the_calendar_and_the_mail_again_each_as_it_was_left() {
    let (mut rt, woken, own) = with_calendars();
    let open = rt.state.selection.open().expect("a message is open");

    switch_to(&mut rt, &woken, Half::Calendar);
    assert_eq!(rt.state.half(), Half::Calendar);
    assert!(shown(&rt, &calendar_key(own)), "the calendar's sidebar, its calendars listed");
    assert!(shown(&rt, "day-columns"), "the week");

    switch_to(&mut rt, &woken, Half::Mail);
    assert_eq!(rt.state.half(), Half::Mail);
    assert_eq!(rt.state.selection.open(), Some(open), "the message still open");
    assert!(!shown(&rt, "day-columns"));
}

#[test]
fn leaving_for_the_mail_closes_a_calendars_menu() {
    let (mut rt, woken, own) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    right_click(&mut rt, &woken, &calendar_key(own));
    assert!(shown(&rt, "calendar-menu-all"), "its menu, where the person pressed");

    switch_to(&mut rt, &woken, Half::Mail);
    switch_to(&mut rt, &woken, Half::Calendar);
    assert!(!shown(&rt, "calendar-menu-all"), "closed as the person left");
}

#[test]
fn a_choice_lays_the_calendar_out_again_and_it_opens_so_next_time_where_it_was_left() {
    let folder = tempfile::tempdir().unwrap();
    let (mail, prefs) = (folder.path().join("Mail.sqlite"), folder.path().join("prefs.json"));
    let open = || {
        App::on_file(
            mail.clone(),
            Outside { prefs: Prefs::at(&prefs), ..Outside::memory(Arc::new(FakeWeb::default()), None) },
        )
    };
    let (mut rt, woken) = window(open());
    settle(&mut rt, &woken);
    assert_eq!(rt.state.mail, Mail::Open);
    switch_to(&mut rt, &woken, Half::Calendar);
    rt.update(|app, _| {
        app.make_calendar_choice(CalendarChoice::WeekStart(WeekStart::Sunday));
        app.make_calendar_choice(CalendarChoice::Weekends(false));
    });
    settle(&mut rt, &woken);
    let page = rt.state.calendar.half.browsing().page().clone();
    assert_eq!(page.days().len(), 5, "the week again, without its weekend");
    assert_eq!(page.first().weekday(), Weekday::Monday, "Sunday's week, its weekend left out");
    rt.update(|app, tx| app.close(tx));

    let (mut next, woken) = window(open());
    settle(&mut next, &woken);
    assert_eq!(next.state.half(), Half::Calendar, "on the half it was left on");
    assert_eq!(next.state.calendar.choices.week_start, WeekStart::Sunday);
    assert_eq!(next.state.calendar.half.browsing().page().days().len(), 5);
}

#[test]
fn a_change_the_calendars_cant_make_says_why() {
    let (mut rt, woken, own) = with_calendars();
    let gone = EventId { calendar: own, event: "gone".to_owned(), instance: None };
    rt.update(|app, _| {
        app.change_calendars(CalendarIntent::Delete { occurrence: gone, scope: Scope::ThisEvent, notify: false });
    });
    settle(&mut rt, &woken);
    let told: Vec<String> = told(&rt).into_iter().map(|(_, text)| text).collect();
    assert_eq!(told, ["The calendar couldn’t be changed. It’s no longer in the calendar."]);
}

/// What the notices showing say, oldest first.
fn said(rt: &Runtime<App>) -> Vec<String> {
    told(rt).into_iter().map(|(_, text)| text).collect()
}

#[test]
fn a_change_to_the_calendars_is_said_and_taken_back_by_its_undo_or_command_z() {
    let (mut rt, woken, own) = with_calendars();
    let review = EventId { calendar: own, event: "review".to_owned(), instance: None };
    let delete = || CalendarIntent::Delete { occurrence: review.clone(), scope: Scope::AllEvents, notify: false };
    rt.update(|app, _| {
        app.change_calendars(delete());
    });
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.event(&review).is_none());
    let [(id, what)] = &told(&rt)[..] else { panic!("one notice: {:?}", told(&rt)) };
    assert_eq!(what, "Event deleted");

    click(&mut rt, &woken, &format!("notice-{id}-undo"));
    assert!(rt.state.calendars.event(&review).is_some(), "back before its service heard of it");
    assert!(told(&rt).is_empty());

    rt.update(|app, _| {
        app.change_calendars(delete());
    });
    settle(&mut rt, &woken);
    press(&mut rt, Key::Command('z'), command());
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.event(&review).is_some(), "⌘Z takes back the newest change");
    assert!(told(&rt).is_empty());
}

#[test]
fn each_change_says_what_it_did_and_an_answer_shows_for_itself() {
    let (mut rt, woken, own) = with_calendars();
    let team = rt.state.calendars.calendars().into_iter().find(|c| c.account == demo::ACCOUNT && c.title() == "Team");
    let team = team.expect("the demo account's team calendar").id;
    let review = EventId { calendar: own, event: "review".to_owned(), instance: None };
    rt.update(|app, _| {
        let changes = EventChanges::default();
        app.change_calendars(CalendarIntent::Move { occurrence: review, seen: None, to: team, changes, notify: false });
    });
    settle(&mut rt, &woken);
    assert_eq!(said(&rt), ["Event moved to Team"]);

    let planning = EventId { calendar: own, event: "planning".to_owned(), instance: None };
    rt.update(|app, _| {
        app.change_calendars(CalendarIntent::Respond { target: planning, response: Response::Accepted, comment: None });
    });
    settle(&mut rt, &woken);
    assert_eq!(said(&rt), ["Event moved to Team"], "the answer shows on the event");
}

#[test]
fn an_invitation_declined_is_let_go_once_the_person_hides_those() {
    let (mut rt, woken, own) = with_calendars();
    let planning = EventId { calendar: own, event: "planning".to_owned(), instance: None };
    rt.update(|app, _| {
        let declined =
            CalendarIntent::Respond { target: planning.clone(), response: Response::Declined, comment: None };
        assert!(app.change_calendars(declined));
        app.calendar.half.browsing_mut().pick(Some(planning.clone()));
    });
    settle(&mut rt, &woken);
    assert_eq!(rt.state.calendar.half.browsing().picked(), Some(&planning), "shown, struck through");

    rt.update(|app, _| app.make_calendar_choice(CalendarChoice::Declined(false)));
    settle(&mut rt, &woken);
    assert_eq!(rt.state.calendar.half.browsing().picked(), None, "out of sight, out of the keys' reach");
}

#[test]
fn removing_an_account_lets_go_of_its_calendars_changes() {
    let (mut rt, woken, own) = with_calendars();
    let review = EventId { calendar: own, event: "review".to_owned(), instance: None };
    rt.update(|app, _| {
        app.change_calendars(CalendarIntent::Delete { occurrence: review, scope: Scope::AllEvents, notify: false });
    });
    settle(&mut rt, &woken);
    assert_eq!(said(&rt), ["Event deleted"]);

    rt.update(|app, tx| app.remove_account(demo::ACCOUNT, Removal::Here, tx.clock()));
    settle(&mut rt, &woken);
    assert!(told(&rt).is_empty(), "nothing is left to take back");
    assert_eq!(rt.state.history.latest(), None);
}

#[test]
fn showing_a_calendar_shown_already_changes_nothing_and_says_nothing() {
    let (mut rt, woken, own) = with_calendars();
    let revision = rt.state.calendars.revision();
    assert!(rt.state.calendars.calendar(own).is_some_and(|calendar| calendar.selected));
    rt.update(|app, _| {
        app.change_calendars(CalendarIntent::ChangeCalendar {
            calendar: own,
            change: CalendarListChange::Selected(true),
        });
    });
    settle(&mut rt, &woken);
    assert!(told(&rt).is_empty());
    assert_eq!(rt.state.calendars.revision(), revision);
}

#[test]
fn the_sidebars_search_finds_an_event_and_a_press_shows_it_on_its_day() {
    let (mut rt, woken, _) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    rt.update(|app, _| app.calendar.half.focus_search());
    settle(&mut rt, &woken);
    type_text(&mut rt, "lunch");
    settle(&mut rt, &woken);
    assert!(!shown(&rt, "day-columns"), "the found events in place of the week");
    let lunch = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref().is_some_and(|key| key.starts_with("calendar-found-")))
        .and_then(|e| e.key)
        .expect("an event found");
    assert!(shows(&rt, "Team lunch"), "{:?}", texts(&rt));

    click(&mut rt, &woken, &lunch);
    let half = &rt.state.calendar.half;
    assert!(!half.is_searching());
    let picked = half.browsing().picked().cloned().expect("the event picked");
    assert_eq!(rt.state.calendars.event(&picked).map(|event| event.title.as_str()), Some("Team lunch"));
    assert!(shown(&rt, "day-columns"), "the page again, the event on it");
}

#[test]
fn the_calendar_service_is_searched_for_an_event_older_than_ore_keeps() {
    let (mut rt, woken, _) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    rt.update(|app, _| app.calendar.half.search_for("kickoff"));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "No Events Match “kickoff”"), "two years back, not kept: {:?}", texts(&rt));

    click(&mut rt, &woken, "calendar-search-older");
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Project kickoff"), "{:?}", texts(&rt));
    let title = demo::account().title().to_owned();
    assert!(shows(&rt, &format!("Searched {title} for older events.")), "{:?}", texts(&rt));
}

#[test]
fn go_to_date_hangs_a_month_under_the_toolbars_title_and_goes_to_the_day_picked() {
    let (mut rt, woken, _) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    let picker = "calendar-go-to-date-picker";
    click(&mut rt, &woken, "calendar-heading");
    assert!(shown(&rt, picker));

    // Nothing behind it moves while it asks.
    type_key(&mut rt, 'd');
    assert_eq!(rt.state.calendar.half.browsing().kind(), Kind::Week);
    let today = rt.state.calendar.half.browsing().today();
    let day = if today.day() == 1 { today.last_of_month() } else { today.first_of_month() };
    click(&mut rt, &woken, &format!("{picker}-day-{}", day.strftime("%Y-%m-%d")));
    assert!(!shown(&rt, picker));
    assert_eq!(rt.state.calendar.half.browsing().anchor(), day);

    type_key(&mut rt, 'g');
    settle(&mut rt, &woken);
    assert!(shown(&rt, picker), "g opens it");
    press(&mut rt, Key::Escape, Mods::default());
    settle(&mut rt, &woken);
    assert!(!shown(&rt, picker));
    press(&mut rt, Key::Command('t'), shift_command());
    settle(&mut rt, &woken);
    assert!(shown(&rt, picker), "and so does ⇧⌘T");
}

/// The titles of the events on today's page.
fn today(rt: &Runtime<App>) -> Vec<String> {
    let half = &rt.state.calendar.half;
    let day = half.browsing().today();
    let window = ore_calendar::time::Window::days(day, day, half.zone());
    let found = rt.state.calendars.occurrences(window, half.zone());
    found.into_iter().map(|occurrence| occurrence.event.title.clone()).collect()
}

#[test]
fn a_new_event_is_added_with_command_s_and_taken_back_like_any_change() {
    let (mut rt, woken, _) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    press(&mut rt, Key::Command('n'), command());
    settle(&mut rt, &woken);
    assert!(shown(&rt, "calendar-editor"));
    click(&mut rt, &woken, "calendar-editor-title");
    type_text(&mut rt, "Lunch with Mika");
    // ⌘S saves from the field being typed in.
    press(&mut rt, Key::Command('s'), command());
    settle(&mut rt, &woken);
    assert!(!shown(&rt, "calendar-editor"), "added: the editor closes");
    assert!(today(&rt).contains(&"Lunch with Mika".to_owned()), "{:?}", today(&rt));
    assert_eq!(said(&rt), ["Event added"]);

    assert!(!typing(&mut rt), "the keyboard is the calendar's again, not a field's beside the editor");
    press(&mut rt, Key::Command('z'), command());
    settle(&mut rt, &woken);
    assert!(!today(&rt).contains(&"Lunch with Mika".to_owned()), "⌘Z takes it back");
}

#[test]
fn the_toolbars_plus_adds_an_event_in_a_sentence_taken_back_like_any_change() {
    let (mut rt, woken, _) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    click(&mut rt, &woken, "calendar-new-event");
    click(&mut rt, &woken, "calendar-quick-event-field");
    type_text(&mut rt, "Lunch with Mika today");
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt, &woken);
    assert!(!shown(&rt, "calendar-quick-event-field"), "added: the field closes");
    assert!(today(&rt).contains(&"Lunch with Mika".to_owned()), "{:?}", today(&rt));
    assert_eq!(said(&rt), ["Event added"]);

    press(&mut rt, Key::Command('z'), command());
    settle(&mut rt, &woken);
    assert!(!today(&rt).contains(&"Lunch with Mika".to_owned()), "⌘Z takes it back");
}

#[test]
fn keys_pressed_in_the_editor_leave_the_event_behind_it_alone() {
    let (mut rt, woken, own) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    let review = EventId { calendar: own, event: "review".to_owned(), instance: None };
    rt.update(|app, _| app.calendar.half.browsing_mut().pick(Some(review.clone())));
    press(&mut rt, Key::Command('e'), command());
    settle(&mut rt, &woken);
    assert!(shown(&rt, "calendar-editor"), "⌘E edits the event picked");

    click(&mut rt, &woken, "calendar-editor-location");
    type_text(&mut rt, "Room 5");
    press(&mut rt, Key::Backspace, Mods::default());
    click(&mut rt, &woken, "calendar-editor-all-day");
    press(&mut rt, Key::Backspace, Mods::default());
    settle(&mut rt, &woken);
    assert!(rt.state.calendars.event(&review).is_some(), "⌫ deletes nothing while the editor is open");
    assert!(told(&rt).is_empty());
}

#[test]
fn the_people_a_guest_could_be_are_those_met_on_events_then_in_mail_never_the_person() {
    let (rt, _, _) = with_calendars();
    let found =
        |typed: &str| rt.state.people_matching(typed, 8).into_iter().map(|person| person.email).collect::<Vec<_>>();
    assert_eq!(found("pl"), ["ploy@ore.example"]);
    let everyone = found("ore");
    assert_eq!(everyone[0], "ploy@ore.example", "Ploy, the demo account's guest, first: {everyone:?}");
    assert!(everyone.contains(&"builds@ore.example".to_owned()), "then whom there is mail from");
    for own in rt.state.store.accounts().iter().flat_map(ore_core::Account::senders) {
        let local = own.email.split('@').next().unwrap_or_default();
        assert!(!found(local).iter().any(|email| ore_core::same_email(email, &own.email)), "never {}", own.email);
    }
}

/// The demo account's calendar called `title`.
fn demo_calendar(rt: &Runtime<App>, title: &str) -> Option<CalendarId> {
    let calendars = rt.state.calendars.calendars();
    calendars.into_iter().find(|calendar| calendar.account == demo::ACCOUNT && calendar.title() == title).map(|c| c.id)
}

#[test]
fn a_calendars_settings_open_from_its_row_and_save_its_new_name() {
    let (mut rt, woken, _) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    let team = demo_calendar(&rt, "Team").expect("the demo account's team calendar");
    right_click(&mut rt, &woken, &calendar_key(team));
    click(&mut rt, &woken, "calendar-menu-settings");
    assert!(shown(&rt, "calendar-settings-dialog"));
    assert!(
        shown(&rt, "calendar-settings-remove"),
        "the team's calendar, not the account's own, can come off its list"
    );

    click(&mut rt, &woken, "calendar-settings-name");
    type_text(&mut rt, " (design)");
    click(&mut rt, &woken, "calendar-settings-save");
    assert!(!shown(&rt, "calendar-settings-dialog"));
    assert_eq!(demo_calendar(&rt, "Team (design)"), Some(team));
    assert!(told(&rt).is_empty(), "a sheet saved says nothing more");
}

#[test]
fn a_calendar_removed_from_its_settings_comes_back_with_undo() {
    let (mut rt, woken, _) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    let holidays = demo_calendar(&rt, "Holidays in Thailand").expect("the holidays the demo account follows");
    right_click(&mut rt, &woken, &calendar_key(holidays));
    click(&mut rt, &woken, "calendar-menu-settings");
    click(&mut rt, &woken, "calendar-settings-remove");
    click(&mut rt, &woken, "calendar-settings-remove-confirm");
    assert!(!shown(&rt, &calendar_key(holidays)), "off the list at once");
    let [(id, what)] = &told(&rt)[..] else { panic!("one notice: {:?}", told(&rt)) };
    assert_eq!(what, "Calendar removed");

    click(&mut rt, &woken, &format!("notice-{id}-undo"));
    assert!(shown(&rt, &calendar_key(holidays)), "back before its service heard of it");
    assert!(told(&rt).is_empty());
}

#[test]
fn coming_back_to_the_window_catches_the_calendar_up_with_the_clock() {
    let (mut rt, woken, _) = with_calendars();
    switch_to(&mut rt, &woken, Half::Calendar);
    let today = rt.state.calendar.half.browsing().today();
    rt.window_focus(false);
    // As if the window was left a day ago, and nothing has drawn since.
    let left = format::now().checked_sub(jiff::SignedDuration::from_hours(24)).expect("a day ago");
    let zone = rt.state.calendar.half.zone().clone();
    rt.state.calendar.half.keep_time(left, zone);
    assert_ne!(rt.state.calendar.half.browsing().today(), today);
    rt.window_focus(true);
    settle(&mut rt, &woken);
    assert_eq!(rt.state.calendar.half.browsing().today(), today, "today again, whatever zone the system is in now");
}
