//! What Google Calendar takes of an event, as its reference and the errors it is known to give say:
//! in memory, one it wouldn't take is refused the same (400), for the reason it would give.

use ore_calendar::event::{Reminder, Reminders};
use ore_calendar::{Ends, Rule, Until};
use ore_net::Response;
use serde_json::Value;

use super::events::bounds;
use crate::google::testing::refusing;

/// Why Google Calendar turns an event down: its reason, and what it says.
type Refusal = (&'static str, &'static str);

/// What a new `event` is refused for beside what [`kept`] refuses: an id that isn't base32hex, or a
/// kind of event made without saying what that kind does.
pub(super) fn made(event: &Value) -> Option<Response> {
    let id = event["id"].as_str().unwrap_or_default();
    let base32hex = id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'v'));
    let properties = match event["eventType"].as_str() {
        Some("outOfOffice") => Some("outOfOfficeProperties"),
        Some("focusTime") => Some("focusTimeProperties"),
        Some("workingLocation") => Some("workingLocationProperties"),
        Some("birthday") => Some("birthdayProperties"),
        _ => None,
    };
    let refusal = if !base32hex || !(5..=1024).contains(&id.len()) {
        Some(("invalid", "Invalid resource id value."))
    } else if event["eventType"] == "fromGmail" {
        Some(("eventTypeRestriction", "Events from Gmail can’t be created using this method."))
    } else if properties.is_some_and(|properties| !event[properties].is_object()) {
        Some(("required", "Missing properties of the event type."))
    } else {
        None
    };
    refusal.map(refuse)
}

/// What an `event` made or changed to be so is refused for, on the account's own calendar
/// (`primary`) or another.
pub(super) fn kept(event: &Value, primary: bool) -> Option<Response> {
    times(event)
        .or_else(|| recurrence(event))
        .or_else(|| reminders(event))
        .or_else(|| guests(event))
        .or_else(|| kind(event, primary))
        .map(refuse)
}

fn refuse((reason, message): Refusal) -> Response {
    refusing(400, reason, message)
}

/// A start and an end, both days or both moments, the end not before the start.
fn times(event: &Value) -> Option<Refusal> {
    let is_day = |name: &str| match (&event[name]["date"], &event[name]["dateTime"]) {
        (Value::String(_), Value::Null) => Ok(true),
        (Value::Null, Value::String(_)) => Ok(false),
        (Value::Null, Value::Null) => Err("required"),
        _ => Err("invalid"),
    };
    let (starts, ends) = match (is_day("start"), is_day("end")) {
        (Err(reason), _) => return Some((reason, "Invalid start time.")),
        (_, Err(reason)) => return Some((reason, "Invalid end time.")),
        (Ok(starts), Ok(ends)) => (starts, ends),
    };
    if starts != ends {
        return Some(("invalid", "The start and end times must either both be date or both be dateTime."));
    }
    match bounds(event) {
        (Some(start), Some(end)) if end < start => Some(("timeRangeEmpty", "The specified time range is empty.")),
        (Some(_), Some(_)) => None,
        _ => Some(("invalid", "Invalid value for start or end time.")),
    }
}

/// A series counts in a zone it says, by rules that end as it starts, on a day or at a moment; an
/// instance has none.
fn recurrence(event: &Value) -> Option<Refusal> {
    let lines = event["recurrence"].as_array().filter(|lines| !lines.is_empty())?;
    if event.get("recurringEventId").is_some() {
        return Some(("invalid", "Cannot turn an instance of a recurring event into a recurring event itself."));
    }
    let all_day = event["start"]["date"].is_string();
    if !all_day && !(event["start"]["timeZone"].is_string() && event["end"]["timeZone"].is_string()) {
        return Some(("required", "Missing time zone definition for start time."));
    }
    let takes = |line: &str| match line.split_once(':') {
        Some(("RRULE" | "EXRULE", rule)) => rule.parse::<Rule>().is_ok_and(|rule| match rule.ends {
            Ends::On(Until::Date(_)) => all_day,
            Ends::On(Until::At(_) | Until::Local(_)) => !all_day,
            Ends::Never | Ends::After(_) => true,
        }),
        Some((name, _)) => name.starts_with("RDATE") || name.starts_with("EXDATE"),
        None => false,
    };
    let valid = lines.iter().all(|line| line.as_str().is_some_and(takes));
    (!valid).then_some(("invalid", "Invalid recurrence rule."))
}

/// The calendar's own reminders, or a few of the event's.
fn reminders(event: &Value) -> Option<Refusal> {
    let own = event["reminders"]["overrides"].as_array().map(Vec::as_slice).unwrap_or_default();
    if own.is_empty() {
        return None;
    }
    if event["reminders"]["useDefault"] == true {
        return Some((
            "cannotUseDefaultRemindersAndSpecifyOverride",
            "Cannot specify both default reminders and overrides at the same time.",
        ));
    }
    let longest = u64::from(Reminder::LONGEST_MINUTES);
    let taken = own.len() <= Reminders::MOST
        && own.iter().all(|reminder| {
            reminder["minutes"].as_u64().is_some_and(|minutes| minutes <= longest)
                && ["popup", "email"].iter().any(|method| reminder["method"] == *method)
        });
    (!taken).then_some(("invalid", "Invalid value for reminders."))
}

/// Guests known by their addresses, each once.
fn guests(event: &Value) -> Option<Refusal> {
    let guests = event["attendees"].as_array().map(Vec::as_slice).unwrap_or_default();
    let known = guests.iter().all(|guest| guest["email"].as_str().is_some_and(|email| email.contains('@')));
    (!known).then_some(("invalid", "Invalid attendee email."))
}

/// Time out of the office, focus time and where someone works go on their own calendar, each at the
/// times that kind takes, and what someone works on is shown to anyone and takes no time.
fn kind(event: &Value, primary: bool) -> Option<Refusal> {
    let kind =
        event["eventType"].as_str().filter(|kind| ["outOfOffice", "focusTime", "workingLocation"].contains(kind))?;
    if !primary {
        return Some(("eventTypeRestriction", "The event type is only taken on a primary calendar."));
    }
    let all_day = event["start"]["date"].is_string();
    if kind != "workingLocation" {
        return all_day.then_some(("invalid", "The event type cannot be an all-day event."));
    }
    let one_day = match bounds(event) {
        (Some(start), Some(end)) => end.duration_since(start).as_hours() <= 24,
        _ => false,
    };
    let shown = event["visibility"] == "public" && event["transparency"] == "transparent";
    (!shown || all_day && !one_day).then_some(("invalid", "Invalid working location event."))
}
