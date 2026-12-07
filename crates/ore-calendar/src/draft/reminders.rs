//! When the event reminds the person, as the editor changes it: as its calendar does, or by its own
//! reminders, up to as many as a calendar keeps.

use super::Draft;
use crate::event::{Reminder, ReminderMethod, Reminders};
use crate::store::CalendarStore;

/// Google Calendar's usual choices, in minutes before the start: from the start to a week before;
/// for an all-day event, minutes before its first midnight: the start of its day, or a day, two
/// days or a week before at 09:00.
const USUAL: [u32; 10] = [0, 5, 10, 15, 30, 60, 120, 1_440, 2_880, 10_080];
const USUAL_ALL_DAY: [u32; 4] = [0, 900, 2_340, 9_540];

/// The minutes before a first reminder comes: ten minutes before, or for an all-day event the day
/// before at 09:00.
fn new_minutes(all_day: bool) -> u32 {
    if all_day { 900 } else { 10 }
}

/// The minutes before a notification added beside those coming `taken` minutes before comes: the
/// first's time while it is free, else the next usual choice after it that is, else the nearest
/// before it, so no two come at once.
pub fn added_minutes(all_day: bool, taken: &[u32]) -> u32 {
    let usual: &[u32] = if all_day { &USUAL_ALL_DAY } else { &USUAL };
    let first = new_minutes(all_day);
    let later = usual.iter().copied().filter(|&minutes| minutes > first);
    let earlier = usual.iter().copied().filter(|&minutes| minutes < first).rev();
    std::iter::once(first).chain(later).chain(earlier).find(|minutes| !taken.contains(minutes)).unwrap_or(first)
}

/// What a reminder can be set to, in minutes before: the usual choices with those of `set` among
/// them, so one set elsewhere (25 minutes before, on the web) shows as it is.
pub fn reminder_choices(all_day: bool, set: &[Reminder]) -> Vec<u32> {
    let usual: &[u32] = if all_day { &USUAL_ALL_DAY } else { &USUAL };
    let mut choices: Vec<u32> = usual.iter().copied().chain(set.iter().map(|reminder| reminder.minutes)).collect();
    choices.sort_unstable();
    choices.dedup();
    choices
}

impl Draft {
    /// The event's own reminders: empty when it reminds as its calendar does, or not at all.
    pub fn reminders(&self) -> &[Reminder] {
        match &self.event.reminders {
            Reminders::Own(own) => own,
            Reminders::CalendarDefault => &[],
        }
    }

    pub fn uses_calendar_reminders(&self) -> bool {
        self.event.reminders == Reminders::CalendarDefault
    }

    /// Makes the event remind as its calendar does, or by its own reminders: those it had when the
    /// editor opened, else, to start from, the calendar's alerts (which are for events at a time of
    /// day; an all-day event starts from one the day before).
    pub fn use_calendar_reminders(&mut self, on: bool, store: &CalendarStore) {
        if on == self.uses_calendar_reminders() {
            return;
        }
        self.event.reminders = match (on, &self.original.reminders) {
            (true, _) => Reminders::CalendarDefault,
            (false, Reminders::Own(own)) if !own.is_empty() => Reminders::Own(own.clone()),
            (false, _) if self.event.time.is_all_day() => Reminders::Own(vec![Reminder::popup(new_minutes(true))]),
            (false, _) => {
                let defaults =
                    self.calendar(store).map(|calendar| calendar.default_reminders.as_slice()).unwrap_or_default();
                let alerts = defaults.iter().filter(|reminder| reminder.method == ReminderMethod::Popup);
                Reminders::Own(alerts.copied().take(Reminders::MOST).collect())
            }
        };
    }

    /// Adds a reminder of its own, up to as many as a calendar keeps.
    pub fn add_reminder(&mut self) {
        let all_day = self.event.time.is_all_day();
        if let Reminders::Own(own) = &mut self.event.reminders
            && own.len() < Reminders::MOST
        {
            let taken: Vec<u32> = own
                .iter()
                .filter(|reminder| reminder.method == ReminderMethod::Popup)
                .map(|reminder| reminder.minutes)
                .collect();
            own.push(Reminder::popup(added_minutes(all_day, &taken)));
        }
    }

    /// Takes off the reminder at `index` in [`reminders`](Self::reminders).
    pub fn remove_reminder(&mut self, index: usize) {
        if let Reminders::Own(own) = &mut self.event.reminders
            && index < own.len()
        {
            own.remove(index);
        }
    }

    /// Makes the reminder at `index` come `minutes` before, by the way it already comes.
    pub fn set_reminder_minutes(&mut self, index: usize, minutes: u32) {
        if let Reminders::Own(own) = &mut self.event.reminders
            && let Some(reminder) = own.get_mut(index)
        {
            *reminder = Reminder { minutes: minutes.min(Reminder::LONGEST_MINUTES), ..*reminder };
        }
    }
}

#[cfg(test)]
mod tests;
