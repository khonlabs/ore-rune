//! A calendar's settings in its account's list as the person edits them, before they are saved:
//! the name it shows under, its colour from its service's palette, and the notifications its events
//! get when they remind as it does. Saving makes a change for each setting changed
//! ([`CalendarEdit::changes`]), and those reach its service as any change does.

use super::{AccessRole, Calendar, CalendarId, Palette};
use crate::change::CalendarListChange;
use crate::draft::{added_minutes, reminder_choices};
use crate::event::{Reminder, ReminderMethod, Reminders};

/// One calendar's settings being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarEdit {
    calendar: CalendarId,
    /// The name typed: blank, or the calendar's own, goes back to its own.
    name: String,
    /// The palette colour picked, by the service's id for it; none leaves the colour as it is.
    color: Option<String>,
    /// How long before an event each notification comes, in minutes.
    alerts: Vec<u32>,
}

impl CalendarEdit {
    /// `calendar`'s settings as they are.
    pub fn of(calendar: &Calendar) -> Self {
        Self { calendar: calendar.id, name: calendar.title().to_owned(), color: None, alerts: alerts_of(calendar) }
    }

    pub fn calendar(&self) -> CalendarId {
        self.calendar
    }

    /// Whether the person sets the notifications of `calendar`'s events: those of a calendar
    /// whose events they can see.
    pub fn sets_alerts(calendar: &Calendar) -> bool {
        calendar.access >= AccessRole::Reader
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
    }

    /// The palette colour that shows as picked, by its id: the one picked, else the one `calendar`
    /// has; none while it has a colour of its own the palette hasn't.
    pub fn color<'a>(&'a self, calendar: &Calendar, palette: &'a Palette) -> Option<&'a str> {
        if let Some(picked) = &self.color {
            return Some(picked);
        }
        let background = calendar.background.as_deref()?;
        palette
            .calendar_colors()
            .into_iter()
            .find(|(_, swatch)| swatch.background.eq_ignore_ascii_case(background))
            .map(|(id, _)| id)
    }

    /// Picks the palette colour `id`.
    pub fn pick_color(&mut self, id: &str) {
        self.color = Some(id.to_owned());
    }

    pub fn alerts(&self) -> &[u32] {
        &self.alerts
    }

    /// What a notification can be set to, in minutes before: the usual choices with those set
    /// among them.
    pub fn alert_choices(&self) -> Vec<u32> {
        let set: Vec<Reminder> = self.alerts.iter().copied().map(Reminder::popup).collect();
        reminder_choices(false, &set)
    }

    /// Adds a notification at a time none comes at yet ([`added_minutes`]), up to as many as a
    /// calendar keeps.
    pub fn add_alert(&mut self) {
        if self.alerts.len() < Reminders::MOST {
            self.alerts.push(added_minutes(false, &self.alerts));
        }
    }

    /// Makes the notification at `index` come `minutes` before.
    pub fn set_alert_minutes(&mut self, index: usize, minutes: u32) {
        if let Some(alert) = self.alerts.get_mut(index) {
            *alert = minutes.min(Reminder::LONGEST_MINUTES);
        }
    }

    pub fn remove_alert(&mut self, index: usize) {
        if index < self.alerts.len() {
            self.alerts.remove(index);
        }
    }

    /// What saving does to `calendar`, whose service offers the colours of `palette`: a change for
    /// each setting the person changed. The emails the calendar's service sends before its events
    /// stay as they are.
    pub fn changes(&self, calendar: &Calendar, palette: &Palette) -> Vec<CalendarListChange> {
        let mut changes = Vec::new();
        let name = own_name(calendar, &self.name);
        if name != own_name(calendar, calendar.summary_override.as_deref().unwrap_or_default()) {
            changes.push(CalendarListChange::Name(name));
        }
        let picked = self.color.as_ref().and_then(|id| palette.calendars.get(id));
        if let Some(swatch) = picked
            && !calendar.background.as_deref().is_some_and(|now| now.eq_ignore_ascii_case(&swatch.background))
        {
            let (background, foreground) = (swatch.background.clone(), swatch.foreground.clone());
            changes.push(CalendarListChange::Color { background, foreground });
        }
        let mut alerts: Vec<u32> = Vec::with_capacity(self.alerts.len());
        for &minutes in &self.alerts {
            if !alerts.contains(&minutes) {
                alerts.push(minutes);
            }
        }
        if Self::sets_alerts(calendar) && alerts != alerts_of(calendar) {
            let emails = calendar.default_reminders.iter().filter(|reminder| reminder.method == ReminderMethod::Email);
            let reminders = alerts.into_iter().map(Reminder::popup).chain(emails.copied()).collect();
            changes.push(CalendarListChange::DefaultReminders(reminders));
        }
        changes
    }
}

/// How long before an event each of `calendar`'s notifications comes, in minutes.
fn alerts_of(calendar: &Calendar) -> Vec<u32> {
    let popups = calendar.default_reminders.iter().filter(|reminder| reminder.method == ReminderMethod::Popup);
    popups.map(|reminder| reminder.minutes).collect()
}

/// The person's own name for `calendar` that `typed` makes: none when blank, or its own name.
fn own_name(calendar: &Calendar, typed: &str) -> Option<String> {
    let name = typed.trim();
    (!name.is_empty() && name != calendar.summary).then(|| name.to_owned())
}

#[cfg(test)]
mod tests;
