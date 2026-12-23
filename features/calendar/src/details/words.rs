//! What an event's details say, in words: when it happens, how to join its call, who is coming and
//! when its reminders come.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ore_calendar::event::{Attendee, Conference, EntryPoint, Response};
use ore_calendar::time::EventTime;
use ore_core::document::{Href, Text};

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

/// Where a mail or phone link written as an event's place goes, as it is written: without its
/// scheme, or the subject and the like a mail link may carry.
pub(crate) fn address(written: &str) -> String {
    let (_, address) = written.split_once(':').unwrap_or(("", written));
    address.split('?').next().unwrap_or(address).trim().to_owned()
}

/// A way to dial into a call: its number as the call writes it, and its PIN.
pub(crate) fn phone(entry: &EntryPoint) -> String {
    let number = phone_number(entry);
    pin(entry).map_or_else(|| number.to_owned(), |pin| format!("{number}, {pin}"))
}

/// The number to dial into a call on, as the call writes it: its label, else its address.
pub(crate) fn phone_number(entry: &EntryPoint) -> &str {
    let label = entry.label.as_deref().map(str::trim).filter(|label| !label.is_empty());
    label.unwrap_or_else(|| entry.uri.strip_prefix("tel:").unwrap_or(&entry.uri))
}

/// What to key in once through to a call: `PIN 123456`.
pub(crate) fn pin(entry: &EntryPoint) -> Option<String> {
    entry.code.as_deref().map(str::trim).filter(|code| !code.is_empty()).map(|code| format!("PIN {code}"))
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

/// Who a guest is, in full: their name, and the address they are invited by on a line under it.
pub(crate) fn who(person: &Attendee) -> String {
    let (name, address) = (person.display_name(), person.email.as_str());
    if name == address || address.is_empty() { name.to_owned() } else { format!("{name}\n{address}") }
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

/// Where to look for `place` on a map: its words, without the addresses that are links in it, as in
/// one that gives its call's address too. Empty when they say nothing.
pub(crate) fn to_look_for(place: &Text) -> String {
    let mut words = place.content().to_owned();
    if place.links().is_empty() {
        return words;
    }
    for link in place.links().iter().rev() {
        words.replace_range(link.range.clone(), " ");
    }
    let said: Vec<&str> = words.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).collect();
    said.join(" ").trim_end_matches([',', ';', ':']).to_owned()
}

/// A map of `place`, a place written out: Apple's maps on a Mac, which open in its Maps, and
/// Google's elsewhere, which open in the browser. None for one that says nothing.
pub(crate) fn map_of(place: &str) -> Option<Href> {
    if place.is_empty() {
        return None;
    }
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
