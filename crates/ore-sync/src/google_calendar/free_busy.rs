//! Reading a calendar shared with the account for its free and busy times alone. Google Calendar
//! gives no series of it, for they would say how its events repeat: each time one takes is an event
//! of its own, on and on. Read as any other calendar, from a year back with no end, a colleague's
//! daily meeting would come once for every day of the years ahead
//! (<https://github.com/home-assistant/core/pull/81894>). So such a calendar is read as far ahead as
//! it is back, and whole again before that comes near.
//!
//! What is read from next says how far that was ([`ReadTo`]). One of a calendar read when the
//! account might see more of it, or less, is read whole again: what it lists is of another kind.

use jiff::{SignedDuration, Timestamp};
use ore_calendar::sync::{EventRead, HORIZON};
use ore_calendar::{AccessRole, Calendar, Window};

/// How little may be left of the time ahead before the calendar is read whole again: more than its
/// pages show at once.
const LEAST_AHEAD: SignedDuration = SignedDuration::from_hours(180 * 24);

/// What [`ReadTo`] is written after, which no token of Google Calendar's holds.
const UNTIL: &str = "until ";

/// How far a calendar shared for its free and busy times was read, and the token Google Calendar
/// gave to read what changes since, where it gave one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ReadTo {
    until: Timestamp,
    token: Option<String>,
}

impl ReadTo {
    fn written(&self) -> String {
        format!("{UNTIL}{} {}", self.until, self.token.as_deref().unwrap_or_default())
    }

    /// What [`Self::written`] wrote; none for a token of Google Calendar's own.
    fn read(token: &str) -> Option<Self> {
        let (until, token) = token.strip_prefix(UNTIL)?.split_once(' ')?;
        Some(Self {
            until: until.parse().ok()?,
            token: Some(token).filter(|token| !token.is_empty()).map(str::to_owned),
        })
    }
}

/// What to ask Google Calendar for `read`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Asking {
    /// This; the token it ends with is kept as it is.
    Of(EventRead),
    /// This, which goes no further than `until`.
    Until { read: EventRead, until: Timestamp },
    /// Nothing: the calendar is to be read whole again.
    Whole,
}

/// How `read`, of `calendar`, is asked at `now`: its first page (`begins`), or one after it.
pub(super) fn asking(calendar: &Calendar, read: &EventRead, begins: bool, now: Timestamp) -> Asking {
    let is_free_busy = calendar.access == AccessRole::FreeBusyReader;
    match read {
        EventRead::Since(since) if is_free_busy => {
            let until = since.saturating_add(HORIZON + HORIZON).unwrap_or(Timestamp::MAX);
            Asking::Until { read: EventRead::Between(Window::new(*since, until)), until }
        }
        EventRead::Changes(token) => match ReadTo::read(token) {
            Some(ReadTo { until, token: Some(token) })
                if is_free_busy && !(begins && until.duration_since(now) < LEAST_AHEAD) =>
            {
                Asking::Until { read: EventRead::Changes(token), until }
            }
            None if !is_free_busy => Asking::Of(read.clone()),
            _ => Asking::Whole,
        },
        read => Asking::Of(read.clone()),
    }
}

/// What to read from next, a read that went no further than `until` having ended with `token`.
pub(super) fn next_from(until: Timestamp, token: Option<String>) -> String {
    ReadTo { until, token }.written()
}

#[cfg(test)]
mod tests;
