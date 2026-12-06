//! What an event's details say, in words: when it happens, how to join its call, who is coming and
//! when its reminders come.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::{Attendee, Conference, EntryPoint, Response};
use ore_calendar::layout::days_of;
use ore_calendar::time::EventTime;
use ore_core::document::Href;

use crate::when;

/// When an event happens, in `zone`: `Tuesday 8 December · 09:00 – 09:15` within a day,
/// `Tuesday 8 December` for a whole day, and the run of days or times for one across days. A day
/// in another year than `today` says its year.
pub(crate) fn when(time: &EventTime, zone: &TimeZone, today: Date) -> String {
    let (first, last) = days_of(time, zone);
    match time {
        EventTime::AllDay { .. } if first == last => long_day(first, today),
        EventTime::Timed { .. } if first == last => format!("{} · {}", long_day(first, today), when::range(time, zone)),
        EventTime::AllDay { .. } | EventTime::Timed { .. } => when::range(time, zone),
    }
}

/// A day in full: `Tuesday 8 December`, and `Friday 8 January 2027` in another year than `today`.
fn long_day(day: Date, today: Date) -> String {
    let format = if day.year() == today.year() { "%A %-d %B" } else { "%A %-d %B %Y" };
    day.strftime(format).to_string()
}

/// The event's own zone, when its clock reads differently from `zone`'s at `start`: its city, as
/// the zones are named in Settings. Both offsets are taken then, as either may be on daylight
/// saving at the event and not now.
pub(crate) fn own_zone(time: &EventTime, start: Timestamp, zone: &TimeZone) -> Option<String> {
    let own = time.zone()?;
    let differs = own.to_offset(start) != zone.to_offset(start);
    differs.then(|| own.iana_name().map_or_else(|| "Its own time zone".to_owned(), ore_calendar::zones::city))
}

/// What the button that joins `conference`'s call says: "Join with Google Meet".
pub(crate) fn join(conference: &Conference) -> String {
    match conference.solution_name.as_deref().map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("Join with {name}"),
        None => "Join Video Call".to_owned(),
    }
}

/// Where a call is, as an address bar shows it: `meet.google.com/abc-defg-hij`.
pub(crate) fn call_address(link: &Href) -> String {
    let address = link.as_str();
    let without_scheme = address.split_once("://").map_or(address, |(_, rest)| rest);
    without_scheme.trim_end_matches('/').to_owned()
}

/// A way to dial into a call: its number as the call writes it, and its PIN.
pub(crate) fn phone(entry: &EntryPoint) -> String {
    let number = entry.label.as_deref().filter(|label| !label.trim().is_empty());
    let number = number.unwrap_or_else(|| entry.uri.strip_prefix("tel:").unwrap_or(&entry.uri));
    match entry.code.as_deref().filter(|code| !code.is_empty()) {
        Some(code) => format!("{number}, PIN {code}"),
        None => number.to_owned(),
    }
}

/// How many guests there are and how they answered: `8 guests · 5 yes · 1 maybe · 2 awaiting`.
/// The people a guest brings count as guests.
pub(crate) fn guests(people: &[&Attendee]) -> String {
    let count: u64 = people.iter().map(|person| 1 + u64::from(person.additional_guests)).sum();
    let mut parts = vec![if count == 1 { "1 guest".to_owned() } else { format!("{count} guests") }];
    let answered = |response: Response| people.iter().filter(|person| person.response == response).count();
    for (response, word) in [
        (Response::Accepted, "yes"),
        (Response::Tentative, "maybe"),
        (Response::Declined, "no"),
        (Response::NeedsAction, "awaiting"),
    ] {
        let count = answered(response);
        if count > 0 {
            parts.push(format!("{count} {word}"));
        }
    }
    parts.join(" · ")
}

/// What a guest's answer says beside their name.
pub(crate) fn answer(response: Response) -> &'static str {
    match response {
        Response::Accepted => "Going",
        Response::Tentative => "Maybe",
        Response::Declined => "Not going",
        Response::NeedsAction => "Awaiting",
    }
}

/// When a reminder `minutes` ahead comes: "10 minutes before", "1 hour 30 minutes before", "2 days
/// before", "At the start". For an all-day event, minutes before its first midnight, the day and
/// the time it comes, as Google Calendar writes them: "1 day before at 09:00", "On the day at
/// 09:00".
pub(crate) fn reminder(minutes: u32, all_day: bool) -> String {
    const DAY: u32 = 24 * 60;
    if all_day {
        let days = minutes.div_ceil(DAY);
        let after_midnight = days * DAY - minutes;
        let time = format!("{:02}:{:02}", after_midnight / 60, after_midnight % 60);
        return match days {
            0 => format!("On the day at {time}"),
            days => format!("{} before at {time}", amount_of_days(days)),
        };
    }
    if minutes == 0 {
        return "At the start".to_owned();
    }
    let amount = if minutes.is_multiple_of(DAY) {
        amount_of_days(minutes / DAY)
    } else {
        let (hours, minutes) = (minutes / 60, minutes % 60);
        let hours = (hours > 0).then(|| counted(hours, "hour"));
        let minutes = (minutes > 0).then(|| counted(minutes, "minute"));
        hours.into_iter().chain(minutes).collect::<Vec<_>>().join(" ")
    };
    format!("{amount} before")
}

/// `days` as weeks when they are whole weeks: "2 weeks", "3 days".
fn amount_of_days(days: u32) -> String {
    if days.is_multiple_of(7) { counted(days / 7, "week") } else { counted(days, "day") }
}

/// "1 day", "3 days".
fn counted(count: u32, unit: &str) -> String {
    if count == 1 { format!("1 {unit}") } else { format!("{count} {unit}s") }
}

/// A map of `place`, a place written out: Apple's maps on a Mac, which open in its Maps, and
/// Google's elsewhere, which open in the browser.
pub(crate) fn map_of(place: &str) -> Option<Href> {
    let base = if cfg!(target_os = "macos") {
        "https://maps.apple.com/?q="
    } else {
        "https://www.google.com/maps/search/?api=1&query="
    };
    Href::parse(&format!("{base}{}", query(place)))
}

/// `words` as a query component: every byte but letters, digits and `-._~` escaped.
fn query(words: &str) -> String {
    let mut escaped = String::with_capacity(words.len());
    for byte in words.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => escaped.push(char::from(byte)),
            _ => escaped.push_str(&format!("%{byte:02X}")),
        }
    }
    escaped
}

#[cfg(test)]
mod tests;
