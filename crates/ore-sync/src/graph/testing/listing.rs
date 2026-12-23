//! (Tests only.) The lists of messages the Outlook in memory answers: a folder's messages, or the
//! account's, by `$filter` (dates, flags, Message-IDs, conversations) and `$orderby` or by a
//! `$search` in KQL, a page of `$top` at a time; and the rounds of a folder's delta, a page of the
//! size asked for at a time.
//!
//! A delta link holds the change its round goes on from; a page's link within a round also holds
//! the change the round reads up to, and how far into it the page is. A first round names every
//! message the folder holds; a later one each message that changed in the folder since, in it still
//! or `@removed`.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use ore_core::Timestamp;
use serde_json::{Value, json};

use super::describing::Asked;
use super::finding::finds;
use super::routes::{Query, Reply, not_found, ok, refused};
use super::{Kept, State, What, conversation};
use crate::graph::api::ROOT;

/// How many messages a page holds when the request doesn't say.
pub(super) const PAGE: usize = 10;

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
    let hidden = |kept: &Kept| state.folders.iter().any(|folder| folder.id == kept.folder && folder.hidden);
    for (id, kept) in state.messages.iter().filter(|(_, kept)| !hidden(kept)) {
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
    if sorted_by == Some("lastModifiedDateTime") {
        hits.sort_by_key(|(id, _)| Reverse(state.modified(id)));
    } else {
        hits.sort_by(|a, b| b.1.received.cmp(&a.1.received).then_with(|| b.0.cmp(a.0)));
    }
    let (skip, top) = (query.number("$skip").unwrap_or(0), query.number("$top").unwrap_or(PAGE));
    let asked = Asked::by(query);
    let page: Vec<Value> = hits.iter().skip(skip).take(top).filter_map(|(id, _)| state.describe(id, &asked)).collect();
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
        ("receivedDateTime", "lt") => Some(kept.received < value.parse::<Timestamp>().ok()?),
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

/// Where a page of a delta round is: the change the round goes on from, the one it reads up to, how
/// far into it the page is, and the fields the round was started for, which a link keeps.
struct Place {
    since: u64,
    upto: u64,
    offset: usize,
    fields: Option<String>,
}

impl Place {
    /// Where `token` of a link says, `now` being the last change; none for a token Graph wouldn't read.
    fn of(token: &str, now: u64) -> Option<Self> {
        let mut parts = token.splitn(4, '.');
        let since = parts.next()?.parse().ok()?;
        let upto = parts.next()?;
        let offset = parts.next()?.parse().ok()?;
        let fields = parts.next().filter(|fields| !fields.is_empty()).map(str::to_owned);
        Some(Self { since, upto: if upto == "-" { now } else { upto.parse().ok()? }, offset, fields })
    }
}

/// The page of a delta round of `folder` that `query` goes on from, of `page` entries at most.
pub(super) fn delta(state: &State, folder: &str, query: &Query, page: Option<usize>) -> Reply {
    let Some(folder) = state.folder_id(folder) else { return not_found() };
    if query.get("$expand").is_some() {
        return refused(400, "RequestBroker--ParseUri", "Parsing OData Select and Expand failed.");
    }
    let place = match query.get("$deltatoken").or(query.get("$skiptoken")) {
        Some(token) => match Place::of(token, state.seq) {
            Some(place) if place.since.max(1) < state.forgotten => {
                return refused(410, "syncStateNotFound", "The sync state generation is not found.");
            }
            Some(place) => place,
            None => return refused(400, "syncStateInvalid", "The delta token is malformed."),
        },
        None => Place { since: 0, upto: state.seq, offset: 0, fields: query.get("$select").map(str::to_owned) },
    };
    let Place { since, upto, offset, fields } = place;
    let mut ids: Vec<&str> = Vec::new();
    if since == 0 {
        ids.extend(state.messages.iter().filter(|(_, kept)| kept.folder == folder).map(|(id, _)| id.as_str()));
        let sorted = query.get("$orderby").is_some_and(|order| order == "receivedDateTime desc");
        if sorted {
            ids.sort_by_key(|id| Reverse(state.messages[*id].received));
        }
    } else {
        for change in state.changes.iter().filter(|change| change.seq > since && change.seq <= upto) {
            ids.retain(|id| *id != change.id);
            ids.push(&change.id);
        }
    }
    let selected = fields.clone().map(|fields| Query::selecting(&fields)).unwrap_or_default();
    let asked = Asked::by(&selected);
    let entries: Vec<Value> = ids
        .iter()
        .filter_map(|id| {
            if since == 0 { state.describe(id, &asked) } else { entry(state, &folder, id, since, upto, &asked) }
        })
        .collect();
    let size = page.unwrap_or(PAGE);
    let link = format!("{ROOT}/me/mailFolders/{folder}/messages/delta");
    let fields = fields.unwrap_or_default();
    let mut answer = json!({ "value": entries.iter().skip(offset).take(size).collect::<Vec<_>>() });
    if offset + size < entries.len() {
        answer["@odata.nextLink"] = json!(format!("{link}?$skiptoken={since}.{upto}.{}.{fields}", offset + size));
    } else {
        answer["@odata.deltaLink"] = json!(format!("{link}?$deltatoken={upto}.-.0.{fields}"));
    }
    ok(answer)
}

/// What a round of `folder` from change `since` up to `upto` says of message `id`, asked for what
/// `asked` says: that it is gone, when it left, even if it is back; its reading alone, when nothing
/// else of it changed; nothing, when nothing asked for did.
fn entry(state: &State, folder: &str, id: &str, since: u64, upto: u64, asked: &Asked) -> Option<Value> {
    let (mut came, mut left, mut fields) = (false, false, BTreeSet::new());
    for change in state.changes.iter().filter(|change| change.id == id && change.seq > since && change.seq <= upto) {
        match &change.what {
            What::Came { folder: to } => came |= to == folder,
            What::Left { from, to } => {
                left |= from == folder;
                came |= to.as_deref() == Some(folder);
            }
            What::Fields { folder: at, fields: changed } if at == folder => fields.extend(changed.iter().copied()),
            What::Fields { .. } => {}
        }
    }
    if left {
        return Some(json!({ "id": id, "@removed": { "reason": "deleted" } }));
    }
    if came {
        return state.describe(id, asked);
    }
    let reads = fields.remove("isRead");
    // Whatever else changed of it, its version did.
    if !fields.is_empty() {
        fields.insert("changeKey");
        fields.insert("lastModifiedDateTime");
    }
    if fields.iter().any(|field| asked.names(field)) {
        return state.describe(id, asked);
    }
    (reads && asked.names("isRead")).then(|| {
        let read = state.messages.get(id).is_some_and(|kept| kept.read);
        json!({ "@odata.type": "#microsoft.graph.message", "id": id, "isRead": read })
    })
}
