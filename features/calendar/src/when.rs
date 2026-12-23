//! Times and dates as the calendar writes them: on the 24-hour clock, as the rest of Ore does.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::layout::days_of;
use ore_calendar::time::EventTime;
use ore_calendar::words::range;

/// `09:41`, in `zone`.
pub(crate) fn time(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned(zone.clone()).strftime("%H:%M").to_string()
}

/// An hour on the grid's ruler: `09:00`.
pub(crate) fn hour(hour: u8) -> String {
    format!("{hour:02}:00")
}

/// When an event happens on `day`, as a list under each of its days says it, in `zone`:
/// `09:00 – 10:30` within the day, `All day` for whole days, and for one across days `From 22:00`
/// on its first, `Until 01:00` on its last and `All day` on those between.
pub(crate) fn on_day(time: &EventTime, day: Date, zone: &TimeZone) -> String {
    let (first, last) = days_of(time, zone);
    match time {
        EventTime::AllDay { .. } => "All day".to_owned(),
        EventTime::Timed { .. } if first == last => range(time, zone),
        EventTime::Timed { start, .. } if day == first => format!("From {}", self::time(*start, zone)),
        EventTime::Timed { end, .. } if day == last => format!("Until {}", self::time(*end, zone)),
        EventTime::Timed { .. } => "All day".to_owned(),
    }
}

/// When an event happens, for a screen reader to say wherever the event is drawn: its day, which
/// the page says by where it draws it, and its time; the run of days or times of one across days.
pub(crate) fn spoken(time: &EventTime, zone: &TimeZone) -> String {
    let (first, last) = days_of(time, zone);
    let time = range(time, zone);
    if first == last { format!("{}, {time}", weekday_and_date(first)) } else { time }
}

/// A day with its weekday: `Wed 9 Dec`.
pub(crate) fn weekday_and_date(day: Date) -> String {
    day.strftime("%a %-d %b").to_string()
}

/// A day of a page for a screen reader, which can't see today's circle: `Wed 9 Dec, today`.
pub(crate) fn spoken_day(day: Date, today: bool) -> String {
    let named = weekday_and_date(day);
    if today { format!("{named}, today") } else { named }
}

/// A short weekday: `Wed`.
pub(crate) fn short_weekday(day: Date) -> String {
    day.strftime("%a").to_string()
}

/// A weekday's initial, as a month's columns are headed: `W`.
pub(crate) fn narrow_weekday(day: Date) -> String {
    short_weekday(day).chars().take(1).collect()
}

/// An element key naming an event wherever it is drawn: its calendar, its id there and, for an
/// instance of a series, where the series put it.
pub(crate) fn event_key(id: &EventId) -> String {
    match &id.instance {
        Some(instance) => format!("event-{}-{}-{}", id.calendar.0, id.event, instance.key()),
        None => format!("event-{}-{}", id.calendar.0, id.event),
    }
}

/// The key of event `id` as a view draws it from `day`, for the views that draw an event more
/// than once: the month in each week it reaches, the schedule under each of its days.
pub(crate) fn event_key_on(id: &EventId, day: Date) -> String {
    format!("{}-on-{day}", event_key(id))
}

#[cfg(test)]
mod tests;
