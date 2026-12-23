//! Alerts: the pop-up reminders occurrences call for, at the moments they go off, and how soon
//! each occurrence starts as an alert says it.
//!
//! Alerts are told as the clock reaches them: each look at the calendars tells the reminders gone
//! off since the one before ([`look`]), and says when the next goes off, for the caller to look
//! again then.

use std::collections::BTreeSet;

use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::calendar::Calendar;
use crate::event::{Event, EventId, Reminder, ReminderMethod, Response};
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
        let mut due = Vec::new();
        for occurrence in self.occurrences(reading, zone) {
            for minutes in self.leads(&occurrence) {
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

    /// The occurrence `id` names while alerts of it still stand: shown under that name, one of its
    /// copies calling for them. All-day events' days are read in `zone`.
    pub fn alerting(&self, id: &EventId, zone: &TimeZone) -> Option<Occurrence> {
        let on = alerted_of(&self.occurrence(id)?.time, zone);
        let mut shown = self.occurrences(on, zone).into_iter();
        shown.find(|occurrence| occurrence.is(id) && self.calling(occurrence).next().is_some())
    }

    /// How long before `occurrence` its alerts come, in minutes, each once: by the pop-up
    /// reminders of every copy that calls for alerts, its own or its calendar's when it uses
    /// those. The copy shown needn't be the one that reminds: a meeting made on a team's calendar
    /// shows as that one, and the person's invitation to it, on their own, has the reminders.
    fn leads(&self, occurrence: &Occurrence) -> BTreeSet<u32> {
        let all_day = occurrence.time.is_all_day();
        self.calling(occurrence)
            .flat_map(|(copy, calendar)| copy.reminders.effective(&calendar.default_reminders, all_day))
            .filter(|reminder| reminder.method == ReminderMethod::Popup)
            .map(|reminder| reminder.minutes)
            .collect()
    }

    /// The copies of `occurrence` that call for alerts, each with its calendar: those not declined,
    /// and answered where the account reminds only of what was.
    fn calling<'a>(&'a self, occurrence: &'a Occurrence) -> impl Iterator<Item = (&'a Event, &'a Calendar)> {
        occurrence.copies().filter_map(|copy| {
            let calendar = self.calendar(copy.calendar)?;
            let calls = match copy.my_response() {
                Some(Response::Declined) => false,
                Some(Response::NeedsAction) => !self.settings(calendar.account).reminds_answered_only,
                Some(Response::Accepted | Response::Tentative) | None => true,
            };
            calls.then_some((copy, calendar))
        })
    }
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

/// The stretch something at `time` is alerted of in: while it is on, and for [`A_MOMENT`] at least.
fn alerted_of(time: &EventTime, zone: &TimeZone) -> Window {
    let Window { start, end } = time.window(zone);
    Window::new(start, end.max(start.saturating_add(A_MOMENT).unwrap_or(start)))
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
    let is_on = |reminder: &DueReminder| alerted_of(&reminder.occurrence.time, zone).end > now;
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
