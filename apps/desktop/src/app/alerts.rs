//! Alerts before events, in the system's notifications: each pop-up reminder of the calendars
//! shown, as it goes off while Ore runs. What goes off when is the calendar domain's
//! ([`ore_calendar::alert`]); this follows the clock and the calendars, posts each alert through
//! the notifications' worker, shows one again when the person snoozes it, takes back the alert of
//! an event deleted, declined, hidden or moved before it starts, and does what a click on one asks.
//!
//! Each look at the calendars tells what went off since the one before and says when the next
//! goes off; the window wakes then, or looks again once the calendars change. An event the
//! calendars show only once its reminder has gone off (just made, moved or shared) is told of late
//! ([`LATE`]), while it hasn't started. A reminder that went off while Ore wasn't running isn't told
//! later: by then the calendar's other devices have.

mod content;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::event::Conference;
use ore_calendar::{CalendarStore, EventId, InstanceStart, Occurrence, Window, alert};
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

/// How long after its reminder went off an event met only since is still told of, not having
/// started: a meeting added minutes before it starts is, one tomorrow whose reminder was this
/// morning isn't.
const LATE: SignedDuration = SignedDuration::from_hours(1);

/// How long Snooze puts an alert off.
pub(crate) const SNOOZE: SignedDuration = SignedDuration::from_mins(5);

/// The alerts' side of the window's state.
#[derive(Debug, Default)]
pub(crate) struct Alerts {
    following: Following,
    /// The alerts told that may still be taken back or shown again, one to an occurrence.
    told: Vec<Told>,
}

/// Whether the alerts follow the calendars, and where they are in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Following {
    /// The person turned alerts off.
    #[default]
    Off,
    /// The calendars are followed since `began`, and were last looked at at `looked`, at `revision`
    /// and in `zone`. The next look is due at `due`, or as soon as any of those is another.
    On { began: Timestamp, looked: Timestamp, due: Timestamp, revision: u64, zone: TimeZone },
}

/// The alert told of an occurrence.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Told {
    id: EventId,
    /// When the occurrence starts: at another time, it is told of again.
    start: InstanceStart,
    /// Its reminders that went off before this moment are told.
    by: Timestamp,
    standing: Standing,
}

/// Where an alert told stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// In the system's notifications.
    Showing,
    /// The person put it off: it shows again at `until`, unless another reminder shows it sooner.
    PutOff { until: Timestamp },
}

/// What following the calendars at one moment came to.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Followed {
    /// The alerts to post, soonest first, each in place of any showing under its name.
    pub(crate) post: Vec<Notification>,
    /// The names of the alerts to take back: none of those to post.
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
        let due = match &self.following {
            Following::On { looked, due, revision, zone: seen, .. }
                if (*looked..*due).contains(&now) && *revision == calendars.revision() && seen == zone =>
            {
                *due
            }
            &Following::On { began, looked, .. } => self.look(calendars, began, looked, now, zone, &mut followed),
            Following::Off => self.look(calendars, now, now, now, zone, &mut followed),
        };
        self.show_put_off(calendars, now, zone, &mut followed);
        let put_off = self.told.iter().filter_map(|told| match told.standing {
            Standing::PutOff { until } => Some(until),
            Standing::Showing => None,
        });
        followed.next = put_off.chain([due]).min();
        followed
    }

    /// Puts the alert of `occurrence` off for [`SNOOZE`] from `now`.
    pub(crate) fn snooze(&mut self, occurrence: &Occurrence, now: Timestamp) {
        let until = now.saturating_add(SNOOZE).unwrap_or(now);
        self.note(occurrence, now, Standing::PutOff { until });
    }

    /// Looks at `calendars` at `now`, followed since `began` and last looked at at `looked`: posts
    /// what went off since, and what went off before it of an event met only now, takes back what no
    /// longer stands, and says when the next look is due.
    fn look(
        &mut self,
        calendars: &CalendarStore,
        began: Timestamp,
        looked: Timestamp,
        now: Timestamp,
        zone: &TimeZone,
        followed: &mut Followed,
    ) -> Timestamp {
        // What a clock since set back had yet to come goes off, by the clock as it is, once more.
        let (began, looked) = (began.min(now), looked.min(now));
        for told in &mut self.told {
            told.by = told.by.min(now);
        }
        let since = looked.min(now.checked_sub(LATE).unwrap_or(Timestamp::MIN)).max(began);
        let ahead = now.checked_add(AHEAD).unwrap_or(Timestamp::MAX);
        let look = alert::look(calendars.reminders(Window::new(since, ahead), zone), now, zone);
        for reminder in look.due {
            let occurrence = &reminder.occurrence;
            let in_time = reminder.at >= looked || occurrence.time.window(zone).start > now;
            if in_time && !self.has_told(occurrence, reminder.at) {
                self.tell(occurrence, now, zone, followed);
            }
        }
        self.take_back(calendars, now, zone, followed);
        let due = look.next.map_or(ahead, |next| next.min(ahead));
        self.following = Following::On { began, looked: now, due, revision: calendars.revision(), zone: zone.clone() };
        due
    }

    /// Whether the reminder of `occurrence` that went off at `at` was told, the occurrence starting
    /// when it does.
    fn has_told(&self, occurrence: &Occurrence, at: Timestamp) -> bool {
        let start = occurrence.time.instance_start();
        self.told.iter().any(|told| occurrence.is(&told.id) && told.start == start && at < told.by)
    }

    /// Shows again the alerts put off until `now`, of occurrences not over by then: one with no
    /// length, a pill to take or a deadline, never is, as there was no more of it to miss.
    fn show_put_off(&mut self, calendars: &CalendarStore, now: Timestamp, zone: &TimeZone, followed: &mut Followed) {
        let ready = |told: &mut Told| matches!(told.standing, Standing::PutOff { until } if until <= now);
        let is_over = |occurrence: &Occurrence| {
            let Window { start, end } = occurrence.time.window(zone);
            start < end && end <= now
        };
        for told in self.told.extract_if(.., ready).collect::<Vec<_>>() {
            if let Some(occurrence) = calendars.alerting(&told.id, zone).filter(|occurrence| !is_over(occurrence)) {
                self.tell(&occurrence, now, zone, followed);
            }
        }
    }

    fn tell(&mut self, occurrence: &Occurrence, now: Timestamp, zone: &TimeZone, followed: &mut Followed) {
        self.note(occurrence, now, Standing::Showing);
        followed.post.push(content::notification(occurrence, now, zone));
    }

    /// The alert of `occurrence` is told by `now`, and stands so.
    fn note(&mut self, occurrence: &Occurrence, now: Timestamp, standing: Standing) {
        self.told.retain(|told| !occurrence.is(&told.id));
        let start = occurrence.time.instance_start();
        self.told.push(Told { id: occurrence.id(), start, by: now, standing });
    }

    /// Takes back the alerts showing of occurrences not yet started that no longer call for them,
    /// or start at another time; those that have started stay, and are forgotten. One put off isn't
    /// shown again for an occurrence such as that.
    fn take_back(&mut self, calendars: &CalendarStore, now: Timestamp, zone: &TimeZone, followed: &mut Followed) {
        self.told.retain(|told| {
            let showing = told.standing == Standing::Showing;
            if showing && told.start.first_moment(zone) <= now {
                return false;
            }
            let alerting = calendars.alerting(&told.id, zone);
            let stands = alerting.is_some_and(|occurrence| occurrence.time.instance_start() == told.start);
            if showing && !stands {
                followed.take_back.push(content::name(&told.id));
            }
            stands
        });
    }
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
            Some(Act::Snooze) => {
                if let Some(occurrence) = self.calendars.alerting(&id, &format::zone()) {
                    self.alerts.snooze(&occurrence, format::now());
                }
            }
        }
    }

    /// Brings Ore forward on the calendar, occurrence `id` shown with its details open; on the
    /// calendar as it is once the event is gone.
    fn show_event(&mut self, id: EventId) {
        self.close_settings();
        self.show_half(Half::Calendar);
        ore_feature_calendar::reveal_event(self, id);
        self.notifications.bring_to_front();
    }

    /// Opens occurrence `id`'s video call. Says so when that fails.
    fn join_call(&mut self, id: &EventId, tx: &mut Tx) {
        let occurrence = self.calendars.occurrence(id);
        let conference = occurrence.as_ref().and_then(|occurrence| occurrence.event.conference.as_ref());
        if let Some(link) = conference.and_then(Conference::video_link) {
            self.open_link(&link, tx);
        }
    }
}

#[cfg(test)]
mod tests;
