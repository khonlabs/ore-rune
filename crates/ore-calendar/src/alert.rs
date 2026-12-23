//! Alerts: the pop-up reminders occurrences call for, at the moments they go off, and how soon
//! each occurrence starts as an alert says it.
//!
//! Alerts are told as the clock reaches them: each look at the calendars tells the reminders gone
//! off since the one before ([`look`]), and says when the next goes off, for the caller to look
//! again then.

use std::collections::HashMap;

use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_core::AccountId;

use crate::calendar::{Calendar, CalendarId, Settings};
use crate::event::{EventId, Reminder, ReminderMethod, Response, Status};
use crate::layout::days_of;
use crate::occurrence::Occurrence;
use crate::store::CalendarStore;
use crate::time::{EventTime, Window, instant};

/// The longest a pop-up reminder comes before its event: how far past a window its occurrences
/// are read for the reminders going off in it.
pub const LONGEST_LEAD: SignedDuration = SignedDuration::from_mins(Reminder::LONGEST_MINUTES as i64);

/// How long after its start an occurrence as short as this, or with no length at all, is still
/// alerted of: a deadline's reminder at its own time is told by a look that comes just after it.
const A_MOMENT: SignedDuration = SignedDuration::from_mins(5);

/// A pop-up reminder of one occurrence: what an alert is set for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueReminder {
    pub occurrence: Occurrence,
    /// How long before the occurrence starts.
    pub minutes: u32,
    /// When it goes off.
    pub at: Timestamp,
}

/// What one look at the calendars finds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The alerts to tell: of each occurrence a reminder went off for since the look before and
    /// that hasn't ended, the reminder gone off last, nearest its start. Soonest first.
    pub due: Vec<DueReminder>,
    /// When the next reminder goes off, if one does among the reminders looked through.
    pub next: Option<Timestamp>,
}

/// How soon an occurrence starts, as its alert says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lead {
    /// A timed occurrence: the minutes until it starts, to the nearest; fewer than none once it
    /// has started.
    Minutes(i64),
    /// An all-day one: the days until its first, today none; fewer than none once it has begun.
    Days(i32),
}

impl CalendarStore {
    /// The pop-up reminders on the calendars shown that go off in `window`, soonest first. All-day
    /// events' days are read in `zone`.
    pub fn reminders(&self, window: Window, zone: &TimeZone) -> Vec<DueReminder> {
        let reading = Window::new(window.start, window.end.checked_add(LONGEST_LEAD).unwrap_or(Timestamp::MAX));
        let occurrences = self.occurrences(reading, zone);
        let calendars = self.calendars().into_iter().map(|calendar| (calendar.id, calendar)).collect();
        let settings = self.accounts().into_iter().map(|account| (account, self.settings(account))).collect();
        due_reminders(&occurrences, &calendars, &settings, window, zone)
    }

    /// The occurrence `id` names while it still calls for alerts: on a calendar shown, neither
    /// cancelled nor declined, and answered where its account reminds only of what was.
    pub fn alerting(&self, id: &EventId) -> Option<Occurrence> {
        let occurrence = self.occurrence(id)?;
        let calendar = self.calendar(occurrence.event.calendar).filter(|calendar| calendar.is_shown())?;
        alerts(&occurrence, self.settings(calendar.account)).then_some(occurrence)
    }
}

/// The pop-up reminders `occurrences` call for that go off in `window`, soonest first: each
/// event's own, or its calendar's when it uses those. None for events that no longer call for
/// alerts (cancelled, declined, or unanswered where the account reminds only of invitations
/// answered), or on calendars the person doesn't show. All-day events' days are read in `zone`.
pub fn due_reminders(
    occurrences: &[Occurrence],
    calendars: &HashMap<CalendarId, &Calendar>,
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
        if !alerts(occurrence, settings.get(&calendar.account).copied().unwrap_or_default()) {
            continue;
        }
        let reminders = event.reminders.effective(&calendar.default_reminders, occurrence.time.is_all_day());
        let mut leads: Vec<u32> = reminders
            .iter()
            .filter(|reminder| reminder.method == ReminderMethod::Popup)
            .map(|reminder| reminder.minutes)
            .collect();
        leads.sort_unstable();
        leads.dedup();
        for minutes in leads {
            let at = goes_off(&occurrence.time, minutes, zone);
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

/// When a reminder `minutes` before something at `time` goes off: so long before a moment, but for
/// whole days as far back on the clock of `zone` from their first midnight, so "the day before at
/// 09:00" is at 09:00 whatever the clocks do that night.
fn goes_off(time: &EventTime, minutes: u32, zone: &TimeZone) -> Timestamp {
    let lead = SignedDuration::from_mins(minutes.into());
    match time {
        EventTime::AllDay { start, .. } => {
            instant(start.to_datetime(Time::midnight()).checked_sub(lead).unwrap_or(DateTime::MIN), zone)
        }
        EventTime::Timed { start, .. } => start.checked_sub(lead).unwrap_or(Timestamp::MIN),
    }
}

/// Whether `occurrence` calls for alerts, its account's `settings` as they are.
fn alerts(occurrence: &Occurrence, settings: Settings) -> bool {
    let event = &occurrence.event;
    let response = event.my_response();
    !(event.status == Status::Cancelled
        || response == Some(Response::Declined)
        || (settings.reminds_answered_only && response == Some(Response::NeedsAction)))
}

/// What a look at `now` finds in `reminders`, those going off from the look before on, as
/// [`CalendarStore::reminders`] gives them: the alerts to tell, and when the next goes off. A
/// look that comes late, as after a sleep, tells each occurrence's alert once, and none of an
/// occurrence that has ended meanwhile; one with no length ends as it starts, and is told of for
/// [`A_MOMENT`] more.
pub fn look(reminders: Vec<DueReminder>, now: Timestamp, zone: &TimeZone) -> Look {
    let (gone_off, ahead): (Vec<DueReminder>, Vec<DueReminder>) =
        reminders.into_iter().partition(|reminder| reminder.at < now);
    let mut due: Vec<DueReminder> = Vec::new();
    let is_on = |reminder: &DueReminder| {
        let Window { start, end } = reminder.occurrence.time.window(zone);
        end.max(start.saturating_add(A_MOMENT).unwrap_or(start)) > now
    };
    for reminder in gone_off.into_iter().filter(is_on) {
        let id = reminder.occurrence.id();
        match due.iter_mut().find(|told| told.occurrence.is(&id)) {
            Some(told) => *told = reminder,
            None => due.push(reminder),
        }
    }
    due.sort_by_key(|reminder| reminder.at);
    Look { due, next: ahead.iter().map(|reminder| reminder.at).min() }
}

/// How soon `occurrence` starts as of `now`: in minutes for a timed one, in days, read in `zone`,
/// for one all day.
pub fn lead(occurrence: &Occurrence, now: Timestamp, zone: &TimeZone) -> Lead {
    if occurrence.time.is_all_day() {
        let (first, _) = days_of(&occurrence.time, zone);
        let today = now.to_zoned(zone.clone()).date();
        return Lead::Days(today.until(first).map_or(0, |span| span.get_days()));
    }
    let seconds = occurrence.time.window(zone).start.duration_since(now).as_secs();
    // To the nearest minute, a half rounding away from the start.
    Lead::Minutes((seconds + 30 * seconds.signum()) / 60)
}

#[cfg(test)]
mod tests;
