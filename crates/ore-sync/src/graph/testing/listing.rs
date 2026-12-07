//! (Tests only.) The lists of messages the Outlook in memory answers: a folder's messages, or the
//! account's, by `$filter` (dates, flags, Message-IDs, conversations) and `$orderby` or by a
//! `$search` in KQL, a page of `$top` at a time; and the rounds of a folder's delta, a page of the
//! size asked for at a time.
//!
//! A delta link holds the change its round goes on from; a page's link within a round also holds
//! the change the round reads up to, and how far into it the page is. A first round names every
//! message the folder holds; a later one each message that changed in the folder since, in it still
//! or `@removed`.

use ore_core::Timestamp;
use serde_json::{Value, json};

use super::finding::finds;
use super::routes::{Query, Reply, not_found, ok, refused};
use super::{Kept, State, conversation};
use crate::graph::api::ROOT;

/// How many messages a page holds when the request doesn't say.
const PAGE: usize = 10;

/// The messages in `folder` (the account's, for none) that `query` asks for, newest first.
pub(super) fn list(state: &State, folder: Option<&str>, path: &str, query: &Query) -> Reply {
    let folder = match folder.map(|name| state.folder_id(name)) {
        Some(None) => return not_found(),
        Some(Some(id)) => Some(id),
        None => None,
    };
    let search = query.get("$search");
    let filter = query.get("$filter").unwrap_or_default();
    if search.is_some() && (query.get("$filter").is_some() || query.get("$orderby").is_some()) {
        return refused(400, "ErrorInvalidUrlQuery", "$search can't be combined with $filter or $orderby.");
    }
    // Graph sorts a filtered list by a field only when the filter names it first.
    let sorted_by = query.get("$orderby").map(|order| order.split(' ').next().unwrap_or_default());
    if !filter.is_empty() && sorted_by.is_some_and(|field| !filter.starts_with(field)) {
        return refused(400, "InefficientFilter", "The restriction or sort order is too complex for this operation.");
    }
    let conditions: Vec<&str> = filter.split(" and ").filter(|condition| !condition.is_empty()).collect();
    let mut hits: Vec<(&String, &Kept)> = Vec::new();
    for (id, kept) in &state.messages {
        if folder.as_ref().is_some_and(|folder| kept.folder != *folder) {
            continue;
        }
        let mut meets = true;
        for condition in &conditions {
            match meets_condition(condition, kept) {
                Some(met) => meets &= met,
                None => return refused(400, "BadRequest", &format!("Invalid filter clause: {condition}")),
            }
        }
        if meets && search.is_none_or(|search| finds(&unquoted(search), kept)) {
            hits.push((id, kept));
        }
    }
    hits.sort_by(|a, b| b.1.received.cmp(&a.1.received).then_with(|| b.0.cmp(a.0)));
    let (skip, top) = (query.number("$skip").unwrap_or(0), query.number("$top").unwrap_or(PAGE));
    let page: Vec<Value> = hits.iter().skip(skip).take(top).filter_map(|(id, _)| state.describe(id)).collect();
    let mut answer = json!({ "value": page });
    if skip + top < hits.len() {
        answer["@odata.nextLink"] = json!(format!("{ROOT}{path}?{}", query.with("$skip", &(skip + top).to_string())));
    }
    ok(answer)
}

/// Whether `kept` meets `condition`, one of a `$filter`'s; none for one Graph wouldn't read.
fn meets_condition(condition: &str, kept: &Kept) -> Option<bool> {
    let mut words = condition.splitn(3, ' ');
    let (field, operator, value) = (words.next()?, words.next()?, words.next()?);
    let literal = || value.strip_prefix('\'').and_then(|value| value.strip_suffix('\'')).map(|v| v.replace("''", "'"));
    match (field, operator) {
        ("receivedDateTime", "le") => Some(kept.received <= value.parse::<Timestamp>().ok()?),
        ("receivedDateTime", "ge") => Some(kept.received >= value.parse::<Timestamp>().ok()?),
        ("isRead", "eq") => Some(kept.read == value.parse::<bool>().ok()?),
        ("flag/flagStatus", "eq") => Some(kept.flagged == (literal()? == "flagged")),
        ("flag/flagStatus", "ne") => Some(kept.flagged != (literal()? == "flagged")),
        ("conversationId", "eq") => Some(conversation(&kept.source) == Some(literal()?)),
        ("internetMessageId", "eq") => {
            let id = ore_mime::message::HeaderSummary::of_message(&kept.source).message_id;
            Some(id.map(|id| format!("<{id}>")) == Some(literal()?))
        }
        _ => None,
    }
}

/// A `$search` value without its quotes, the quotes and backslashes in it unescaped.
fn unquoted(search: &str) -> String {
    let inner = search.strip_prefix('"').and_then(|search| search.strip_suffix('"')).unwrap_or(search);
    let mut text = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => text.extend(chars.next()),
            c => text.push(c),
        }
    }
    text
}

/// The page of a delta round of `folder` that `query` goes on from, of `page` entries at most.
pub(super) fn delta(state: &State, folder: &str, query: &Query, page: Option<usize>) -> Reply {
    let Some(folder) = state.folder_id(folder) else { return not_found() };
    let token = |name: &str| query.get(name).map(|token| token.split('.').map(str::parse::<u64>).collect::<Vec<_>>());
    let (since, upto, offset) = match (token("$deltatoken").as_deref(), token("$skiptoken").as_deref()) {
        (Some([Ok(since)]), None) => (*since, state.seq, 0),
        (None, Some([Ok(since), Ok(upto), Ok(offset)])) => (*since, *upto, *offset as usize),
        (None, None) => (0, state.seq, 0),
        _ => return refused(400, "syncStateInvalid", "The delta token is malformed."),
    };
    let started = if since > 0 { since } else { upto };
    if query.get("$deltatoken").or(query.get("$skiptoken")).is_some() && started < state.forgotten {
        return refused(410, "syncStateNotFound", "The sync state generation is not found.");
    }
    let entries: Vec<Value> = if since == 0 {
        state
            .messages
            .iter()
            .filter(|(_, kept)| kept.folder == folder)
            .filter_map(|(id, _)| state.describe(id))
            .collect()
    } else {
        let mut ids: Vec<&str> = Vec::new();
        for change in state.changes.iter().filter(|change| change.seq > since && change.seq <= upto) {
            if change.folders.contains(&folder) {
                ids.retain(|id| *id != change.id);
                ids.push(&change.id);
            }
        }
        ids.iter()
            .map(|id| match state.messages.get(*id).filter(|kept| kept.folder == folder) {
                Some(_) => state.describe(id).unwrap(),
                None => json!({ "id": id, "@removed": { "reason": "deleted" } }),
            })
            .collect()
    };
    let size = page.unwrap_or(PAGE);
    let link = format!("{ROOT}/me/mailFolders/{folder}/messages/delta");
    let mut answer = json!({ "value": entries.iter().skip(offset).take(size).collect::<Vec<_>>() });
    if offset + size < entries.len() {
        answer["@odata.nextLink"] = json!(format!("{link}?$skiptoken={since}.{upto}.{}", offset + size));
    } else {
        answer["@odata.deltaLink"] = json!(format!("{link}?$deltatoken={upto}"));
    }
    ok(answer)
}
