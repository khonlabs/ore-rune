//! Alerts: the pop-up reminders occurrences call for, at the moments they go off.

use std::collections::HashMap;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_core::AccountId;

use crate::calendar::{Calendar, CalendarId, Settings};
use crate::event::{ReminderMethod, Response, Status};
use crate::occurrence::Occurrence;
use crate::time::Window;

/// A pop-up reminder of one occurrence: what an alert is set for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueReminder {
    pub occurrence: Occurrence,
    /// How long before the occurrence starts.
    pub minutes: u32,
    /// When it goes off.
    pub at: Timestamp,
}

/// The pop-up reminders `occurrences` call for that go off in `window`, soonest first: each
/// event's own, or its calendar's when it uses those. None for events cancelled or declined, for
/// invitations not answered yet where the account asks only for answered ones, or on calendars the
/// person doesn't show. All-day events' days are read in `zone`.
pub fn due_reminders(
    occurrences: &[Occurrence],
    calendars: &HashMap<CalendarId, Calendar>,
    settings: &HashMap<AccountId, Settings>,
    window: Window,
    zone: &TimeZone,
) -> Vec<DueReminder> {
    let mut due = Vec::new();
    for occurrence in occurrences {
        let event = &occurrence.event;
        let Some(calendar) = calendars.get(&event.calendar).filter(|calendar| calendar.is_shown()) else {
            continue;
        };
        let answered_only = settings.get(&calendar.account).is_some_and(|settings| settings.reminds_answered_only);
        let response = event.my_response();
        if event.status == Status::Cancelled
            || response == Some(Response::Declined)
            || (answered_only && response == Some(Response::NeedsAction))
        {
            continue;
        }
        let start = occurrence.time.window(zone).start;
        let reminders = event.reminders.effective(&calendar.default_reminders, occurrence.time.is_all_day());
        let mut leads: Vec<u32> = reminders
            .iter()
            .filter(|reminder| reminder.method == ReminderMethod::Popup)
            .map(|reminder| reminder.minutes)
            .collect();
        leads.sort_unstable();
        leads.dedup();
        for minutes in leads {
            let lead = SignedDuration::from_mins(i64::from(minutes));
            let Ok(at) = start.checked_sub(lead) else { continue };
            if window.contains(at) {
                due.push(DueReminder { occurrence: occurrence.clone(), minutes, at });
            }
        }
    }
    due.sort_by(|a, b| {
        (a.at, &a.occurrence.event.remote, a.minutes).cmp(&(b.at, &b.occurrence.event.remote, b.minutes))
    });
    due
}

#[cfg(test)]
mod tests;
