//! Days, times of day and weekdays as rune-kit's date and time fields and its month picker hold
//! them.

use jiff::civil::{Date, Time, Weekday};
use rune_kit::{DateValue, TimeValue};

/// `date` as a field or picker holds it; none before year 1 or after 9999, which they can't show.
pub(crate) fn date_value(date: Date) -> Option<DateValue> {
    let (month, day) = (u8::try_from(date.month()).ok()?, u8::try_from(date.day()).ok()?);
    DateValue::new(i32::from(date.year()), month, day)
}

/// The day `value` is; a field's and a picker's years all are.
pub(crate) fn date(value: DateValue) -> Option<Date> {
    let year = i16::try_from(value.year()).ok()?;
    let (month, day) = (i8::try_from(value.month()).ok()?, i8::try_from(value.day()).ok()?);
    Date::new(year, month, day).ok()
}

/// `time` to the minute, as a time field holds it.
pub(crate) fn time_value(time: Time) -> Option<TimeValue> {
    TimeValue::hm(u8::try_from(time.hour()).ok()?, u8::try_from(time.minute()).ok()?)
}

/// The time of day `value` is, to the minute.
pub(crate) fn time(value: TimeValue) -> Option<Time> {
    Time::new(i8::try_from(value.hour()).ok()?, i8::try_from(value.minute()).ok()?, 0, 0).ok()
}

pub(crate) fn weekday(day: Weekday) -> rune_kit::Weekday {
    rune_kit::Weekday::from_sunday_index(day.to_sunday_zero_offset().unsigned_abs())
}
