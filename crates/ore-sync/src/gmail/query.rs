//! What a search asks, in Gmail's own search words: the query its search box reads, which Gmail's
//! API and its IMAP server (X-GM-RAW) both search by.

use ore_core::search::{DateBound, Term};
use ore_core::{Categories, Category, SearchQuery, TimeZone, Timestamp};

/// `query` in Gmail's search words: each group of terms one word, its terms in braces when there
/// are several (any of them). Dates are the moments they stand for in `tz`, in seconds.
pub(crate) fn words(query: &SearchQuery, now: Timestamp, tz: &TimeZone) -> String {
    let mut words: Vec<String> = Vec::new();
    for group in &query.clauses {
        let terms: Vec<String> = group.iter().map(term).collect();
        match terms.as_slice() {
            [] => {}
            [term] => words.push(term.clone()),
            terms => words.push(format!("{{{}}}", terms.join(" "))),
        }
    }
    let second = |bound: DateBound| bound.resolve(now, tz).map(|at| at.as_second());
    words.extend(query.after.and_then(second).map(|at| format!("after:{at}")));
    words.extend(query.before.and_then(second).map(|at| format!("before:{at}")));
    let mark =
        |wanted: Option<bool>, yes: &str, no: &str| wanted.map(|wanted| if wanted { yes } else { no }.to_owned());
    words.extend(mark(query.unread, "is:unread", "is:read"));
    words.extend(mark(query.flagged, "is:starred", "-is:starred"));
    words.extend(mark(query.important, "is:important", "-is:important"));
    words.extend(query.categories.map(categories).filter(|words| !words.is_empty()));
    words.extend(mark(query.attachment, "has:attachment", "-has:attachment"));
    // In bytes, so Gmail weighs a K as Ore does.
    words.extend(query.larger.map(|size| format!("larger:{size}")));
    words.extend(query.smaller.map(|size| format!("smaller:{size}")));
    words.join(" ")
}

/// The mail whose Message-ID is one of `ids`, in Gmail's search words; none when Gmail can't search
/// for any of them. Only one Gmail would read as more than a word goes in quotes.
pub(super) fn message_ids(ids: &[String]) -> Option<String> {
    let named = ids.iter().filter(|id| !id.contains('"')).map(|id| {
        let is_word = !id.contains(|c: char| c.is_whitespace() || "{}()".contains(c));
        if is_word { format!("rfc822msgid:{id}") } else { format!("rfc822msgid:\"{id}\"") }
    });
    let named: Vec<String> = named.collect();
    // Any of the words in braces will do.
    (!named.is_empty()).then(|| format!("{{{}}}", named.join(" ")))
}

/// Mail in one of `wanted`. Primary is the mail no other category takes, as Ore reads Gmail's
/// labels, so with it the rest are left out instead: nothing, when it is every category.
fn categories(wanted: Categories) -> String {
    let named = |categories: Categories, sign: &str| -> Vec<String> {
        categories.iter().map(|category| format!("{sign}category:{}", category.name())).collect()
    };
    if wanted.has(Category::Primary) {
        return named(wanted.others(), "-").join(" ");
    }
    format!("{{{}}}", named(wanted, "").join(" "))
}

/// `term` as one of Gmail's search words.
fn term(term: &Term) -> String {
    let sign = if term.negated { "-" } else { "" };
    format!("{sign}{}{}", term.field.operator(), quoted(&term.value, term.phrase))
}

/// `value` as Gmail reads it as it is: in quotes when it is a phrase, or holds what Gmail would
/// read otherwise (spaces, its operators and brackets). Gmail has no way to search for a quote mark.
fn quoted(value: &str, phrase: bool) -> String {
    let value = value.replace('"', " ");
    let value = value.trim();
    let plain = value.chars().all(|c| c.is_alphanumeric() || "@._+'&".contains(c));
    let operator = matches!(value, "OR" | "AND" | "AROUND");
    if phrase || !plain || operator || value.is_empty() { format!("\"{value}\"") } else { value.to_owned() }
}

#[cfg(test)]
mod tests;
