//! The calendar half of a window: the switch to it and back, what it keeps between launches, and
//! the changes to the calendars it can't make.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use jiff::civil::Weekday;
use ore_calendar::change::CalendarListChange;
use ore_calendar::{CalendarId, CalendarIntent, EventId, Scope};
use ore_core::Scope as MailScope;
use ore_feature_calendar::sidebar::calendar_key;
use ore_feature_calendar::{CalendarChoice, WeekStart};
use rune::prefs::Prefs;
use rune::{Key, Mods, Runtime};

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::app::sync::demo;
use crate::app::{Mail, Outside};
use crate::testing::{
    click, press, press_tab, reading, right_click, settle, shift_command, shows, texts, told, type_key, type_text,
    window,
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
    assert_eq!(rt.state.half, Half::Calendar);
    assert!(shown(&rt, &calendar_key(own)), "the calendar's sidebar, its calendars listed");
    assert!(shown(&rt, "day-columns"), "the week");

    switch_to(&mut rt, &woken, Half::Mail);
    assert_eq!(rt.state.half, Half::Mail);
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
    assert_eq!(next.state.half, Half::Calendar, "on the half it was left on");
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
fn the_toolbars_search_finds_an_event_and_a_press_shows_it_on_its_day() {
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
