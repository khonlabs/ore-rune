//! How the event reminds the person, as the editor shows it: as its calendar does, or by its own
//! notifications, each some time before it, up to as many as a calendar keeps.

use ore_calendar::draft::reminder_choices;
use ore_calendar::event::{Reminder, ReminderMethod, Reminders};
use ore_ui::{icons, space};
use rune::{El, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, SelectOption, Switch};

use super::sections::{Sections, section as titled};
use super::{KEY, Menu, change};
use crate::CalendarHost;
use crate::details::words::reminder as reminder_words;

/// The section, its menus laid over the window in `layer`.
pub(super) fn section<H: CalendarHost>(sections: &Sections<H>, layer: &mut Vec<El>) -> El {
    let k = sections.kit();
    let draft = &sections.editor.draft;
    let may = sections.permissions().change_own_settings;
    let uses_calendar = draft.uses_calendar_reminders();
    let switch = Switch::new(uses_calendar)
        .label("Use the calendar’s notifications")
        .disabled(!may)
        .on_toggle(move |host: &mut H| {
            change(host, |draft, host| draft.use_calendar_reminders(!uses_calendar, host.calendars()));
        })
        .build(k)
        .key(format!("{KEY}-calendar-reminders"));
    let mut parts = vec![switch];
    if uses_calendar {
        let words = calendar_reminders(sections);
        parts.push(text(words).font(k.ty.ui).color(k.c.text_muted).wrap().key(format!("{KEY}-calendar-reminders-are")));
    } else {
        let all_day = draft.event().time.is_all_day();
        let own = draft.reminders();
        let choices = reminder_choices(all_day, own);
        for (at, reminder) in own.iter().enumerate() {
            parts.push(row_of(sections, at, reminder, &choices, may, layer));
        }
        if own.len() < Reminders::MOST {
            let add = Button::new("Add Notification")
                .variant(ButtonVariant::Neutral)
                .icon(&icons::ADD)
                .disabled(!may)
                .on_press(|host: &mut H| change(host, |draft, _| draft.add_reminder()))
                .build(k)
                .key(format!("{KEY}-add-reminder"));
            parts.push(row().child(add));
        }
    }
    titled(k, "Notifications", "notifications", parts)
}

/// What the calendar's notifications for the event are: those for events at a time of day; an
/// all-day event has the calendar's all-day ones, which Google Calendar keeps and doesn't give.
fn calendar_reminders<H: CalendarHost>(sections: &Sections<H>) -> String {
    let draft = &sections.editor.draft;
    if draft.event().time.is_all_day() {
        return "Google Calendar’s for all-day events".to_owned();
    }
    let calendar = draft.calendar(sections.host.calendars());
    let alerts: Vec<String> = calendar
        .map(|calendar| calendar.default_reminders.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|reminder| reminder.method == ReminderMethod::Popup)
        .map(|reminder| reminder_words(reminder.minutes, false))
        .collect();
    if alerts.is_empty() { "None".to_owned() } else { alerts.join(", ") }
}

/// The notification at place `at` of the event's own: how long before it comes, by email when it
/// is an email, and the button that takes it off.
fn row_of<H: CalendarHost>(
    sections: &Sections<H>,
    at: usize,
    reminder: &Reminder,
    choices: &[u32],
    may: bool,
    layer: &mut Vec<El>,
) -> El {
    let k = sections.kit();
    let all_day = sections.editor.draft.event().time.is_all_day();
    let options: Vec<SelectOption> = choices
        .iter()
        .map(|&minutes| SelectOption::new(minutes.to_string(), reminder_words(minutes, all_day)))
        .collect();
    let menu = sections.menu(Menu::Reminder(at), &options, &reminder.minutes.to_string(), move |host: &mut H, id| {
        let Ok(minutes) = id.parse() else { return };
        change(host, |draft, _| draft.set_reminder_minutes(at, minutes));
    });
    let remove = IconButton::new(&icons::CLOSE)
        .variant(IconButtonVariant::GhostMuted)
        .label("Remove Notification")
        .help("Remove Notification")
        .disabled(!may)
        .on_press(move |host: &mut H| change(host, |draft, _| draft.remove_reminder(at)))
        .build(k)
        .key(format!("{KEY}-remove-reminder-{at}"));
    let mut line = row().w_full().gap(space::XS).center_y().child(menu.disabled(!may).build(k, layer));
    if reminder.method == ReminderMethod::Email {
        line = line.child(text("by email").font(k.ty.ui).color(k.c.text_muted).a11y_hidden());
    }
    line.child(remove)
}
