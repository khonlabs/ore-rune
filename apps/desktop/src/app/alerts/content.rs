//! What an alert before an event says, and the name it is posted under: the occurrence's own
//! (`event.<calendar>.<instance>.<event>`), so a snoozed alert showing again takes the place of
//! the first.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_calendar::alert::{self, Lead};
use ore_calendar::{CalendarId, EventId, InstanceStart, Occurrence};
use ore_feature_calendar::when;
use rune_notify::Notification;

/// What the person can do from an alert besides opening its event, which brings Ore forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Opens the event's video call, Ore staying where it is.
    Join,
    /// Shows the alert again in [`SNOOZE`](super::SNOOZE).
    Snooze,
}

impl Act {
    const ALL: [Act; 2] = [Act::Join, Act::Snooze];

    /// The id its button comes back with.
    fn id(self) -> &'static str {
        match self {
            Act::Join => "join",
            Act::Snooze => "snooze",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Act::Join => "Join",
            Act::Snooze => "Snooze 5 Minutes",
        }
    }

    /// The one whose button comes back as `id`.
    pub(crate) fn of(id: &str) -> Option<Act> {
        Act::ALL.into_iter().find(|act| act.id() == id)
    }
}

const ALERT: &str = "event.";
/// Stands in the name for the instance of a single event, which has none.
const SINGLE: &str = "-";

/// The name the alert of occurrence `id` is posted under.
pub(crate) fn name(id: &EventId) -> String {
    let instance = id.instance.map_or_else(|| SINGLE.to_owned(), |instance| instance.key());
    format!("{ALERT}{}.{instance}.{}", id.calendar.0, id.event)
}

/// The occurrence whose alert is posted under `name`; None for a name no alert is posted under.
pub(crate) fn alert_of(name: &str) -> Option<EventId> {
    let (calendar, rest) = name.strip_prefix(ALERT)?.split_once('.')?;
    let (instance, event) = rest.split_once('.')?;
    let instance = match instance {
        SINGLE => None,
        key => Some(InstanceStart::from_key(key)?),
    };
    Some(EventId { calendar: CalendarId(calendar.parse().ok()?), event: event.to_owned(), instance })
}

/// The alert of `occurrence` as of `now`: its title above when it happens and how soon, in
/// `zone`, and where. It offers Join while the event has a video call, and Snooze.
pub(crate) fn notification(occurrence: &Occurrence, now: Timestamp, zone: &TimeZone) -> Notification {
    let event = &occurrence.event;
    let title = if event.title.trim().is_empty() { "(No title)" } else { event.title.trim() };
    let when = format!("{} · {}", when::range(&occurrence.time, zone), lead(alert::lead(occurrence, now, zone)));
    let location = event.location.trim();
    let body = if location.is_empty() { when } else { format!("{when}\n{location}") };
    let calls = event.conference.as_ref().and_then(|conference| conference.video_link()).is_some();
    let acts = Act::ALL.into_iter().filter(|act| calls || *act != Act::Join);
    let notification = Notification::new(name(&occurrence.id()), title).body(body).sound(true);
    acts.fold(notification, |notification, act| notification.action(act.id(), act.label()))
}

/// How soon an event starts: `Starting now`, `In 10 minutes`, `Started 5 minutes ago`; for one all
/// day, `Today`, `Tomorrow`, `In 3 days`.
pub(crate) fn lead(lead: Lead) -> String {
    match lead {
        Lead::Days(..=0) => "Today".to_owned(),
        Lead::Days(1) => "Tomorrow".to_owned(),
        Lead::Days(days) => format!("In {days} days"),
        Lead::Minutes(0) => "Starting now".to_owned(),
        Lead::Minutes(minutes @ 1..) => format!("In {}", span(minutes)),
        Lead::Minutes(minutes) => format!("Started {} ago", span(-minutes)),
    }
}

/// A stretch of `minutes`, in the largest units that say it whole: `1 day`, `2 hours`,
/// `1 hour 30 minutes`, `10 minutes`.
fn span(minutes: i64) -> String {
    let count = |amount: i64, unit: &str| if amount == 1 { format!("1 {unit}") } else { format!("{amount} {unit}s") };
    let (days, hours) = (minutes / (24 * 60), minutes / 60);
    if minutes % (24 * 60) == 0 {
        count(days, "day")
    } else if minutes % 60 == 0 {
        count(hours, "hour")
    } else if hours > 0 {
        format!("{} {}", count(hours, "hour"), count(minutes % 60, "minute"))
    } else {
        count(minutes, "minute")
    }
}

#[cfg(test)]
mod tests;
