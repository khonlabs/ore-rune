use std::collections::BTreeMap;

use ore_core::AccountId;

use super::CalendarEdit;
use crate::calendar::{AccessRole, Calendar, CalendarId, Palette, Swatch};
use crate::change::CalendarListChange;
use crate::event::{Reminder, ReminderMethod};

/// Ploy's calendar, shared with the person to write to, in the palette's colour 2, reminding ten
/// minutes before and by email a day before.
fn ploys() -> Calendar {
    Calendar {
        access: AccessRole::Writer,
        background: Some("#7BD148".to_owned()),
        foreground: Some("#000000".to_owned()),
        default_reminders: vec![Reminder::popup(10), Reminder { method: ReminderMethod::Email, minutes: 1_440 }],
        ..Calendar::new(CalendarId(4), AccountId(1), "ploy@example.com", "Ploy")
    }
}

fn swatch(background: &str) -> Swatch {
    Swatch { background: background.to_owned(), foreground: "#1d1d1d".to_owned() }
}

/// Colours 1, 2 and 10 of the service.
fn palette() -> Palette {
    let calendars: BTreeMap<String, Swatch> =
        [("1", "#ac725e"), ("2", "#7bd148"), ("10", "#16a765")].map(|(id, hex)| (id.to_owned(), swatch(hex))).into();
    Palette { calendars, ..Palette::default() }
}

#[test]
fn nothing_changed_saves_nothing() {
    let calendar = ploys();
    let edit = CalendarEdit::of(&calendar);
    assert_eq!((edit.calendar(), edit.name(), edit.alerts()), (CalendarId(4), "Ploy", &[10][..]));
    assert_eq!(edit.color(&calendar, &palette()), Some("2"), "its colour, whatever its letters’ case");
    assert!(edit.changes(&calendar, &palette()).is_empty());
}

#[test]
fn a_name_of_the_persons_own_shows_in_place_of_the_calendars_until_cleared() {
    let calendar = ploys();
    let mut edit = CalendarEdit::of(&calendar);
    edit.set_name("  Ploy (work) ");
    let renamed = edit.changes(&calendar, &palette());
    assert_eq!(renamed, [CalendarListChange::Name(Some("Ploy (work)".to_owned()))]);

    let calendar = renamed[0].applied_to(&calendar);
    let mut edit = CalendarEdit::of(&calendar);
    assert_eq!(edit.name(), "Ploy (work)");
    for back in ["", "   ", "Ploy"] {
        edit.set_name(back);
        assert_eq!(edit.changes(&calendar, &palette()), [CalendarListChange::Name(None)], "{back:?}");
    }
}

#[test]
fn a_colour_picked_from_the_palette_is_saved_as_its_service_gives_it() {
    let calendar = ploys();
    let mut edit = CalendarEdit::of(&calendar);
    edit.pick_color(Some("10"));
    assert_eq!(edit.color(&calendar, &palette()), Some("10"));
    let background = "#16a765".to_owned();
    let foreground = "#1d1d1d".to_owned();
    assert_eq!(edit.changes(&calendar, &palette()), [CalendarListChange::Color { background, foreground }]);
    edit.pick_color(Some("2"));
    assert!(edit.changes(&calendar, &palette()).is_empty(), "the colour it has");

    let own = Calendar { background: Some("#123456".to_owned()), ..ploys() };
    let mut edit = CalendarEdit::of(&own);
    assert_eq!(edit.color(&own, &palette()), None, "a colour the palette hasn’t");
    edit.pick_color(Some("10"));
    edit.pick_color(None);
    assert_eq!(edit.color(&own, &palette()), None, "back to its own");
    assert!(edit.changes(&own, &palette()).is_empty(), "which it keeps");
}

#[test]
fn notifications_are_set_up_to_as_many_as_a_calendar_keeps_and_its_emails_stay() {
    let calendar = ploys();
    let mut edit = CalendarEdit::of(&calendar);
    edit.set_alert_minutes(0, 25);
    assert_eq!(edit.alert_choices(), [0, 5, 10, 15, 25, 30, 60, 120, 1_440, 2_880, 10_080], "one set elsewhere");
    edit.set_alert_minutes(0, 30);
    for _ in 0..6 {
        edit.add_alert();
    }
    assert_eq!(edit.alerts(), [30, 10, 15, 60, 120], "each at a time none comes at yet");
    edit.remove_alert(4);
    edit.remove_alert(9);
    edit.set_alert_minutes(3, 99_999);
    edit.set_alert_minutes(2, 10);
    assert_eq!(edit.alerts(), [30, 10, 10, Reminder::LONGEST_MINUTES]);
    let email = Reminder { method: ReminderMethod::Email, minutes: 1_440 };
    let saved = [Reminder::popup(30), Reminder::popup(10), Reminder::popup(Reminder::LONGEST_MINUTES), email];
    assert_eq!(
        edit.changes(&calendar, &palette()),
        [CalendarListChange::DefaultReminders(saved.to_vec())],
        "one of each"
    );

    for _ in 0..4 {
        edit.remove_alert(0);
    }
    assert_eq!(edit.changes(&calendar, &palette()), [CalendarListChange::DefaultReminders(vec![email])]);
}

#[test]
fn a_calendar_of_busy_times_alone_has_no_notifications_to_set() {
    let busy = Calendar { access: AccessRole::FreeBusyReader, ..ploys() };
    assert!(!CalendarEdit::sets_alerts(&busy) && CalendarEdit::sets_alerts(&ploys()));
    let mut edit = CalendarEdit::of(&busy);
    edit.add_alert();
    assert!(edit.changes(&busy, &palette()).is_empty());
}
