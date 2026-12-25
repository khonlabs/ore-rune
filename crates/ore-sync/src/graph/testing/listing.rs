//! (Tests only.) The lists of messages the Outlook in memory answers: a folder's messages, or the
//! account's, by `$filter` (dates, flags, Message-IDs, conversations) and `$orderby` or by a
//! `$search` in KQL, a page of `$top` at a time; and the rounds of a folder's delta, a page of the
//! size asked for at a time. What a `$search` finds is named by ids that change as mail moves
//! ([`ordinary`]), whatever ids the request prefers.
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
use super::routes::{Reply, not_found, ok, refused};
use super::{Change, Kept, State, What, conversation};
use crate::graph::api::ROOT;
use crate::web::testing::Query;

/// How many messages a page holds when the request doesn't say.
pub(super) const PAGE: usize = 10;
/// The most messages a `$search` finds, those sent last.
pub(super) const MOST_FOUND: usize = 1000;
/// The most ids translated at a time.
const MOST_TRANSLATED: usize = 1000;
/// How many changes back a round starts where Graph says again what it said.
const REPLAYED: u64 = 3;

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
    } else if search.is_some() {
        hits.sort_by(|a, b| b.1.sent().cmp(&a.1.sent()).then_with(|| b.0.cmp(a.0)));
        hits.truncate(state.finds);
    } else {
        hits.sort_by(|a, b| b.1.received.cmp(&a.1.received).then_with(|| b.0.cmp(a.0)));
    }
    let asked = Asked::by(query);
    let describe = |&(id, kept): &(&String, &Kept)| {
        let mut described = state.describe(id, &asked)?;
        if search.is_some() {
            described["id"] = json!(ordinary(id, &kept.folder));
        }
        Some(described)
    };
    page(state, hits.iter().filter_map(describe), path, query)
}

/// The id Graph has for message `id` while it is in `folder`, to whoever doesn't ask for one that lasts.
pub(crate) fn ordinary(id: &str, folder: &str) -> String {
    format!("{folder}!{id}")
}

/// The message that `name` names: by the id that lasts, or by the one it has where it is.
pub(super) fn named<'n>(state: &State, name: &'n str) -> &'n str {
    let ordinary = name.split_once('!');
    let is_there = |(folder, id): &(&str, &str)| state.messages.get(*id).is_some_and(|kept| kept.folder == *folder);
    ordinary.filter(is_there).map_or(name, |(_, id)| id)
}

/// The ids `body` asks for in the other form, those that last for the ordinary ones: each on its own,
/// so that one of nothing Graph keeps says so in its place.
pub(super) fn translate(state: &State, body: &Value) -> Reply {
    if (&body["sourceIdType"], &body["targetIdType"]) != (&json!("restId"), &json!("restImmutableEntryId")) {
        return refused(400, "ErrorInvalidIdType", "The id types aren't ones Ore has to do with.");
    }
    let asked: Vec<&str> = body["inputIds"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if asked.is_empty() || asked.len() > MOST_TRANSLATED {
        return refused(400, "ErrorInvalidRequest", "Between 1 and 1000 ids are translated at a time.");
    }
    let translated = asked.into_iter().map(|name| match named(state, name) {
        id if id != name => json!({ "sourceId": name, "targetId": id }),
        _ => json!({ "sourceId": name, "errorDetails": { "code": "ErrorItemNotFound", "message": "Not found." } }),
    });
    ok(json!({ "value": translated.collect::<Vec<_>>() }))
}

/// The page of what a list at `path` holds, `items`, that `query` asks for, with the link to the next.
pub(super) fn page(state: &State, items: impl Iterator<Item = Value>, path: &str, query: &Query) -> Reply {
    let (skip, top) = (query.number("$skip").unwrap_or(0), query.number("$top").unwrap_or(PAGE));
    let top = state.fits(top, query.get("$skip").is_some());
    let mut items = items.skip(skip);
    let mut answer = json!({ "value": items.by_ref().take(top).collect::<Vec<_>>() });
    if items.next().is_some() {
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

/// Where a page of a delta round is: the change the round goes on from, the one it reads up to, the
/// message, or the change, the page before ended with, and the fields the round was started for, which a link keeps.
struct Place {
    since: u64,
    upto: u64,
    after: Option<String>,
    fields: Option<String>,
}

impl Place {
    /// Where `token` of a link says, `now` being the last change; none for a token Graph wouldn't read.
    fn of(token: &str, now: u64) -> Option<Self> {
        let mut parts = token.splitn(4, '.');
        let since = parts.next()?.parse().ok()?;
        let upto = parts.next()?;
        let after = parts.next().filter(|after| !after.is_empty()).map(str::to_owned);
        let fields = parts.next().filter(|fields| !fields.is_empty()).map(str::to_owned);
        Some(Self { since, upto: if upto == "-" { now } else { upto.parse().ok()? }, after, fields })
    }

    /// The change its round started from: a first round, which goes on from none, from the last there was.
    fn started(&self) -> u64 {
        if self.since == 0 { self.upto } else { self.since }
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
            Some(place) if place.started() < state.forgotten => {
                return refused(410, "syncStateNotFound", "The sync state generation is not found.");
            }
            Some(place) => place,
            None => return refused(400, "syncStateInvalid", "The delta token is malformed."),
        },
        None => Place { since: 0, upto: state.seq, after: None, fields: query.get("$select").map(str::to_owned) },
    };
    let Place { since, upto, after, fields } = place;
    let selected = fields.clone().map(|fields| Query::of("$select", &fields)).unwrap_or_default();
    let asked = Asked::by(&selected);
    let said = |id: &str| {
        if since == 0 { state.describe(id, &asked) } else { entry(state, &folder, id, since, upto, &asked) }
    };
    // What leaves or is gone as the round is read shifts no other onto a page already read.
    let named = if since == 0 {
        named_first(state, &folder, after.as_deref())
    } else {
        named_since(state, since, upto, after.as_deref().map_or(since, |after| after.parse().unwrap()))
    };
    let mut entries = named.into_iter().filter_map(|(mark, id)| said(id).map(|entry| (mark, entry)));
    let asked_for = page.unwrap_or(PAGE);
    let most = state.delta_page.map_or(asked_for, |most| most.min(asked_for));
    let size = state.fits(most, query.get("$skiptoken").is_some());
    let page: Vec<(String, Value)> = entries.by_ref().take(size).collect();
    let link = format!("{ROOT}/me/mailFolders/{folder}/messages/delta");
    let fields = fields.unwrap_or_default();
    let next = if entries.next().is_some() {
        let last = page.last().map(|(mark, _)| mark.clone()).or(after).unwrap_or_default();
        ("@odata.nextLink", format!("{link}?$skiptoken={since}.{upto}.{last}.{fields}"))
    } else {
        // The next round may say again what this one did.
        let from = if state.is_sparing { upto.saturating_sub(REPLAYED).max(state.forgotten).max(1) } else { upto };
        ("@odata.deltaLink", format!("{link}?$deltatoken={from}.-..{fields}"))
    };
    let mut answer = json!({ "value": page.into_iter().map(|(_, entry)| entry).collect::<Vec<_>>() });
    answer[next.0] = json!(next.1);
    ok(answer)
}

/// The messages in `folder` a first round names past `after`, by their ids: each with what marks its place.
fn named_first<'s>(state: &'s State, folder: &str, after: Option<&str>) -> Vec<(String, &'s str)> {
    let in_folder = state.messages.iter().filter(|(_, kept)| kept.folder == folder).map(|(id, _)| id.as_str());
    let mut ids: Vec<&str> = in_folder.filter(|id| after.is_none_or(|after| *id > after)).collect();
    ids.sort_unstable();
    ids.into_iter().map(|id| (id.to_owned(), id)).collect()
}

/// The messages changed after change `since` and up to `upto`, by the changes past `after`, each marked by its
/// own: one changed more than once by the last of them alone, or by each where Graph says them so.
fn named_since(state: &State, since: u64, upto: u64, after: u64) -> Vec<(String, &str)> {
    let round: Vec<&Change> = state.changes.iter().filter(|change| change.seq > since && change.seq <= upto).collect();
    let is_last = |place: usize| round[place + 1..].iter().all(|later| later.id != round[place].id);
    let named = (0..round.len()).filter(|&place| round[place].seq > after && (state.is_sparing || is_last(place)));
    named.map(|place| (round[place].seq.to_string(), round[place].id.as_str())).collect()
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
