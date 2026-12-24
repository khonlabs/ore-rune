use jiff::civil::date;

use super::*;
use crate::draft::tests::{occurrence, random, review, store, tuesday_ten};
use crate::event::Event;
use crate::event::ReminderMethod;
use crate::time::EventTime;

#[test]
fn the_choices_are_googles_usual_ones_with_those_set_elsewhere() {
    assert_eq!(
        reminder_choices(false, &[Reminder::popup(25), Reminder::popup(10)]),
        [0, 5, 10, 15, 25, 30, 60, 120, 1_440, 2_880, 10_080]
    );
    assert_eq!(reminder_choices(true, &[]), [0, 900, 2_340, 9_540]);
}

#[test]
fn a_notification_added_comes_when_none_does_yet() {
    assert_eq!(added_minutes(false, &[]), 10);
    assert_eq!(added_minutes(false, &[10, 15]), 30, "the next usual choice after ten minutes");
    let after: Vec<u32> = USUAL.iter().copied().filter(|&minutes| minutes >= 10).collect();
    assert_eq!(added_minutes(false, &after), 5, "then the nearest before");
    assert_eq!(added_minutes(false, &USUAL), 10, "all taken, ten minutes still");
    assert_eq!(added_minutes(true, &[900]), 2_340, "an all-day event's: two days before at nine");
}

#[test]
fn turning_off_the_calendars_reminders_starts_from_its_alerts() {
    let store = store();
    let mut draft = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    assert!(draft.uses_calendar_reminders() && draft.reminders().is_empty());
    draft.use_calendar_reminders(false, &store);
    assert_eq!(draft.reminders(), [Reminder::popup(10)], "its alerts, not its emails");
    draft.use_calendar_reminders(true, &store);
    assert_eq!(draft.event().reminders, Reminders::CalendarDefault);

    let mut day = Draft::new_at(&store, EventTime::day(date(2026, 12, 8)), &mut random()).unwrap();
    day.use_calendar_reminders(false, &store);
    assert_eq!(day.reminders(), [Reminder::popup(900)], "the day before at nine");
}

#[test]
fn turned_off_and_on_again_an_events_own_reminders_come_back() {
    let store = store();
    let own = Event { reminders: Reminders::Own(vec![Reminder::popup(30)]), ..review() };
    let mut draft = Draft::of(&occurrence(&own));
    draft.use_calendar_reminders(true, &store);
    draft.use_calendar_reminders(false, &store);
    assert_eq!(draft.reminders(), [Reminder::popup(30)]);
    assert!(!draft.has_changes());
}

#[test]
fn reminders_are_added_up_to_five_changed_in_place_and_taken_off() {
    let store = store();
    let email = Reminder { method: ReminderMethod::Email, minutes: 60 };
    let mut draft = Draft::of(&occurrence(&Event { reminders: Reminders::Own(vec![email]), ..review() }));
    for _ in 0..6 {
        draft.add_reminder();
    }
    assert_eq!(draft.reminders().len(), Reminders::MOST);
    let added: Vec<Reminder> = [10, 15, 30, 60].map(Reminder::popup).into();
    assert_eq!(draft.reminders()[1..], added, "each at a time no other alert comes at, the email’s hour among them");

    draft.set_reminder_minutes(0, 120);
    assert_eq!(draft.reminders()[0], Reminder { method: ReminderMethod::Email, minutes: 120 }, "by email still");
    draft.remove_reminder(1);
    draft.remove_reminder(9);
    assert_eq!(draft.reminders().len(), 4);

    let mut default = Draft::new_at(&store, tuesday_ten(), &mut random()).unwrap();
    default.add_reminder();
    assert!(default.uses_calendar_reminders(), "the calendar's are added to only once turned off");
}

#[test]
fn a_reminder_set_to_come_when_another_does_is_saved_once() {
    let email = Reminder { method: ReminderMethod::Email, minutes: 30 };
    let own = Reminders::Own(vec![Reminder::popup(10), email]);
    let mut draft = Draft::of(&occurrence(&Event { reminders: own.clone(), ..review() }));
    draft.add_reminder();
    assert_eq!(draft.reminders()[2], Reminder::popup(15));
    draft.set_reminder_minutes(2, 10);
    assert_eq!(draft.reminders().len(), 3, "shown as set, until saved");
    assert_eq!(draft.edited().reminders, own, "the same alert twice comes once");
    assert!(!draft.has_changes(), "nothing new");

    draft.set_reminder_minutes(2, 30);
    let both = Reminders::Own(vec![Reminder::popup(10), email, Reminder::popup(30)]);
    assert_eq!(draft.edited().reminders, both, "an email and an alert at once are two ways to be told");
}
