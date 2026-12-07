//! Alerts before events, in the system's notifications: each pop-up reminder of the calendars
//! shown, as it goes off while Ore runs. What goes off when is the calendar domain's
//! ([`ore_calendar::alert`]); this follows the clock and the calendars, posts each alert through
//! the notifications' worker, shows one again when the person snoozes it, takes back the alert of
//! an event deleted, declined, hidden or moved before it starts, and does what a click on one asks.
//!
//! Each look at the calendars tells what went off since the one before and says when the next
//! goes off; the window wakes then, or looks again once the calendars change. A reminder that went
//! off while Ore wasn't running isn't told later: by then the calendar's other devices have.

mod content;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::layout::days_of;
use ore_calendar::{CalendarStore, EventId, Occurrence, Window, alert};
use ore_ui::format;
use rune::{Tx, WakeKey};
use rune_notify::Notification;

use super::{App, Half};
pub(crate) use content::{Act, alert_of};

/// The wake that looks at the calendars again when the next reminder goes off.
const ALERT_DUE: WakeKey = WakeKey::new(7);

/// How far ahead each look reads for the next reminder. The calendars are looked at again by then
/// whatever goes off, should the clock or the zone have been set meanwhile.
const AHEAD: SignedDuration = SignedDuration::from_hours(1);

/// How long Snooze puts an alert off.
pub(crate) const SNOOZE: SignedDuration = SignedDuration::from_mins(5);

/// The alerts' side of the window's state.
#[derive(Debug, Default)]
pub(crate) struct Alerts {
    following: Following,
    /// The alerts the person put off, each to show again when it comes.
    snoozed: Vec<Snoozed>,
    /// The alerts showing whose events haven't started.
    posted: Vec<Posted>,
}

/// Whether the alerts follow the calendars, and where they are in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Following {
    /// The person turned alerts off.
    #[default]
    Off,
    /// The next look tells the reminders gone off from `since`. It is due at `due`, or as soon as
    /// the calendars move on from `revision`.
    On { since: Timestamp, due: Timestamp, revision: u64 },
}

/// An alert put off until `at`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snoozed {
    id: EventId,
    at: Timestamp,
}

/// An alert showing, of an occurrence that starts at `start`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Posted {
    id: EventId,
    start: Timestamp,
}

/// What following the calendars at one moment came to.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Followed {
    /// The alerts to post, soonest first.
    pub(crate) post: Vec<Notification>,
    /// The names of the alerts to take back.
    pub(crate) take_back: Vec<String>,
    /// When to follow again should nothing change first; None while alerts are off.
    pub(crate) next: Option<Timestamp>,
}

impl Alerts {
    /// Follows `calendars` as of `now`, alerts `on` or off, all-day events' days read in `zone`:
    /// what to post and take back, and when to follow again. Turned on, alerts tell what goes off
    /// from then on; turned off, they forget what was put off.
    pub(crate) fn follow(&mut self, calendars: &CalendarStore, on: bool, now: Timestamp, zone: &TimeZone) -> Followed {
        if !on {
            *self = Self::default();
            return Followed::default();
        }
        let mut followed = Followed::default();
        let due = match self.following {
            Following::On { due, revision, .. } if now < due && calendars.revision() == revision => due,
            Following::On { since, .. } => self.look(calendars, since, now, zone, &mut followed),
            Following::Off => self.look(calendars, now, now, zone, &mut followed),
        };
        self.show_snoozed(calendars, now, zone, &mut followed);
        let snoozed = self.snoozed.iter().map(|snoozed| snoozed.at).min();
        followed.next = Some(snoozed.map_or(due, |snoozed| snoozed.min(due)));
        followed
    }

    /// Puts the alert of occurrence `id` off for [`SNOOZE`] from `now`.
    pub(crate) fn snooze(&mut self, id: EventId, now: Timestamp) {
        self.snoozed.retain(|snoozed| snoozed.id != id);
        self.snoozed.push(Snoozed { id, at: now.saturating_add(SNOOZE).unwrap_or(now) });
    }

    /// Looks at `calendars` at `now` for what went off from `since`: posts it, takes back what no
    /// longer stands, and says when the next look is due.
    fn look(
        &mut self,
        calendars: &CalendarStore,
        since: Timestamp,
        now: Timestamp,
        zone: &TimeZone,
        followed: &mut Followed,
    ) -> Timestamp {
        let ahead = now.saturating_add(AHEAD).unwrap_or(Timestamp::MAX);
        let look = alert::look(calendars.reminders(Window::new(since, ahead), zone), now, zone);
        self.take_back(calendars, now, zone, followed);
        for reminder in look.due {
            self.post(&reminder.occurrence, now, zone, followed);
        }
        let due = look.next.map_or(ahead, |next| next.min(ahead));
        self.following = Following::On { since: now, due, revision: calendars.revision() };
        due
    }

    /// Shows again the alerts put off until `now`, of occurrences still to alert of.
    fn show_snoozed(&mut self, calendars: &CalendarStore, now: Timestamp, zone: &TimeZone, followed: &mut Followed) {
        let (ready, waiting) = std::mem::take(&mut self.snoozed).into_iter().partition(|snoozed| snoozed.at <= now);
        self.snoozed = waiting;
        for snoozed in ready {
            let alerting = calendars.alerting(&snoozed.id).filter(|occurrence| ends(occurrence, zone) > now);
            if let Some(occurrence) = alerting {
                self.post(&occurrence, now, zone, followed);
            }
        }
    }

    fn post(&mut self, occurrence: &Occurrence, now: Timestamp, zone: &TimeZone, followed: &mut Followed) {
        let id = occurrence.id();
        self.posted.retain(|posted| posted.id != id);
        self.posted.push(Posted { id, start: starts(occurrence, zone) });
        followed.post.push(content::notification(occurrence, now, zone));
    }

    /// Takes back the alerts showing of occurrences not yet started that no longer call for them,
    /// or start at another time; forgets those that have started, which stay.
    fn take_back(&mut self, calendars: &CalendarStore, now: Timestamp, zone: &TimeZone, followed: &mut Followed) {
        self.posted.retain(|posted| {
            if posted.start <= now {
                return false;
            }
            let stands =
                calendars.alerting(&posted.id).is_some_and(|occurrence| starts(&occurrence, zone) == posted.start);
            if !stands {
                followed.take_back.push(content::name(&posted.id));
            }
            stands
        });
    }
}

fn starts(occurrence: &Occurrence, zone: &TimeZone) -> Timestamp {
    occurrence.time.window(zone).start
}

fn ends(occurrence: &Occurrence, zone: &TimeZone) -> Timestamp {
    occurrence.time.window(zone).end
}

impl App {
    /// Posts the alerts gone off by the clock, takes back those that no longer stand, and wakes
    /// for the next; `now` is the window's clock.
    pub(super) fn poll_alerts(&mut self, now: f64, tx: &mut Tx) {
        let at = format::now();
        let followed = self.alerts.follow(&self.calendars, self.choices.event_alerts, at, &format::zone());
        for notification in followed.post {
            self.notifications.alert(notification);
        }
        if !followed.take_back.is_empty() {
            self.notifications.remove(followed.take_back);
        }
        match followed.next {
            Some(next) => tx.wake_at_key(ALERT_DUE, now + at.duration_until(next).as_secs_f64().max(0.0)),
            None => tx.cancel_wake(ALERT_DUE),
        }
    }

    /// Whether there are alerts to post: alerts on, and a calendar shown to alert of.
    pub(super) fn alerts_wanted(&self) -> bool {
        self.choices.event_alerts && self.calendars.calendars().iter().any(|calendar| calendar.is_shown())
    }

    /// Does what a click on the alert of occurrence `id` asks: the alert brings Ore forward on its
    /// event; Join opens the event's call, Ore staying where it is; Snooze shows it again later.
    pub(super) fn answer_alert(&mut self, id: EventId, act: Option<Act>, tx: &mut Tx) {
        match act {
            None => self.show_event(id),
            Some(Act::Join) => self.join_call(&id, tx),
            Some(Act::Snooze) => self.alerts.snooze(id, format::now()),
        }
    }

    /// Brings Ore forward on the calendar, occurrence `id` shown with its details open; on the
    /// calendar as it is once the event is gone.
    fn show_event(&mut self, id: EventId) {
        self.settings.close();
        self.calendar.half.close_settings();
        self.show_half(Half::Calendar);
        if let Some(occurrence) = self.calendars.occurrence(&id) {
            let (day, _) = days_of(&occurrence.time, self.calendar.half.zone());
            self.calendar.half.browsing_mut().reveal(id, day);
        }
        self.notifications.bring_to_front();
    }

    /// Opens occurrence `id`'s video call. Says so when that fails.
    fn join_call(&mut self, id: &EventId, tx: &mut Tx) {
        let occurrence = self.calendars.occurrence(id);
        let conference = occurrence.as_ref().and_then(|occurrence| occurrence.event.conference.as_ref());
        let Some(link) = conference.and_then(|conference| conference.video_link()) else { return };
        let asked = tx.open_url_then(link, |app: &mut App, opened, _| {
            if let Err(err) = opened {
                app.link_failed(err);
            }
        });
        if let Err(err) = asked {
            self.link_failed(err);
        }
    }
}

#[cfg(test)]
mod tests;
