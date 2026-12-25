//! The Date field (RFC 5322 §3.3), read leniently and written in UTC.

use jiff::Timestamp;
use jiff::fmt::rfc2822::DateTimeParser;
use jiff::tz::TimeZone;
use ore_core::without_comments;

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// The instant a Date value names, or `None` when it names none.
///
/// Reads RFC 5322 dates and the obsolete forms senders still write: two-digit years, zone names
/// (`GMT`, `EST`, military letters), no seconds, comments anywhere (`(ICT)`), a
/// weekday in full, without its comma or wrong, a month in full, and no zone at all (read as UTC).
pub fn parse(raw: &str) -> Option<Timestamp> {
    let text = normalized(raw);
    if text.is_empty() {
        return None;
    }
    let parser = DateTimeParser::new().relaxed_weekday(true);
    parser.parse_timestamp(&text).or_else(|_| parser.parse_timestamp(format!("{text} +0000"))).ok()
}

/// `at` as a Date value: `Sat, 05 Dec 2026 09:30:00 +0000`. In UTC, so a message doesn't tell its
/// recipients where its sender is.
pub fn format(at: Timestamp) -> String {
    at.to_zoned(TimeZone::UTC).strftime("%a, %d %b %Y %H:%M:%S %z").to_string()
}

/// `raw` as the strict parser reads it: without comments or the weekday (it says nothing the date
/// doesn't), months abbreviated, words one space apart.
fn normalized(raw: &str) -> String {
    let (text, _) = without_comments(raw);
    // One that never closes ends the date.
    let text = text.split('(').next().unwrap_or_default().trim();
    let without_weekday = text.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let text = if without_weekday.len() < text.len() {
        without_weekday.trim_start_matches(|c: char| c == ',' || c == '.' || c.is_whitespace())
    } else {
        text
    };
    let words: Vec<&str> = text.split_whitespace().map(abbreviated_month).collect();
    words.join(" ")
}

/// "October" as "Oct"; any other word as it is.
fn abbreviated_month(word: &str) -> &str {
    let is_month = word.len() > 3
        && word.chars().all(|c| c.is_ascii_alphabetic())
        && MONTHS.iter().any(|month| word[..3].eq_ignore_ascii_case(month));
    if is_month { &word[..3] } else { word }
}

#[cfg(test)]
mod tests;
