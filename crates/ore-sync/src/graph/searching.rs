//! Searching Outlook: the query in KQL, the search words Outlook reads, over the whole account at
//! once, or one folder at a time when the search looks in mailboxes. Outlook can't search by
//! whether mail is read or flagged, so those are checked on each hit, as are the query's dates to
//! the second (KQL's dates are whole days). A query of nothing but those two is listed by them
//! instead.
//!
//! Outlook lists what it finds by when it was sent, the newest first, and no more than a thousand of
//! them (<https://learn.microsoft.com/en-us/graph/search-query-parameter>). Mail in Deleted Items counts
//! among them, as does what the search checks itself and passes over. So once a listing that took several
//! pages ends, mail sent before the last it listed is searched for, until there is none ([`Stretch`]).
//!
//! It names them by ids that change as a message moves, whatever ids it is asked for: those of each page are
//! translated into the ones Ore knows its messages by before anything is made of them ([`Api::lasting`]).
//!
//! A page lists at most its limit of hits new to Ore in each part; the hits Ore holds come with
//! them, costing nothing ([`crate::searching`]). Mail in folders Ore doesn't list is no hit. New mail
//! is one like any other: sync says that it came ([`ChangeSet::came`]).

use ore_core::search::{DateBound, Field, Term};
use ore_core::server_search::SearchArea;
use ore_core::{
    ChangeSet, Flags, RemoteMailbox, SearchHits, SearchPage, SearchQuery, ServerError, ServerSearch, TimeZone,
    Timestamp,
};

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::api::{Api, Got, Page, query, read, segment};
use super::messages::{self, Message};
use super::reading::by_folder;
use crate::searching::{self, Find, Finds};

/// How many hits one page of a listing holds: room to pass over those Ore holds.
const LISTING: &str = "100";
/// What a listing asks of each hit: where it is, and what the search checks itself.
const FIELDS: &str = "parentFolderId,receivedDateTime,sentDateTime,isRead,flag,hasAttachments";
/// What KQL reads within a word as its own: property restrictions, wildcards and groups. A word
/// is read as it is otherwise, in any script.
const KQL_SYNTAX: [char; 7] = ['(', ')', ':', '=', '<', '>', '*'];
/// How far KQL's whole days are widened, so a day in any time zone falls inside them: a day.
const DAY: i64 = 86_400;

/// Outlook, asked for one search.
struct Finder<'a> {
    api: &'a Api,
    search: &'a ServerSearch,
    wanted: Wanted,
}

/// What of a query Outlook is asked.
enum Asked {
    /// What this KQL finds, by when it was sent.
    Kql(String),
    /// What this filter lets through, by when it came.
    Filter(String),
}

/// Where a search goes on in what Outlook finds, as the shared search keeps it between pages
/// ([`Finds::next`]): a listing's next page, or another listing, of mail before what the last one listed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Stretch {
    /// Lists only mail from about this moment and before, in seconds since 1970: all of it, for none.
    before: Option<i64>,
    /// The link to its next page; none for its first.
    link: Option<String>,
    /// The moment of the last message it listed.
    last: Option<i64>,
}

/// What the query asks of Outlook, and what is checked on each hit it lists.
struct Wanted {
    asked: Asked,
    after: Option<Timestamp>,
    before: Option<Timestamp>,
    unread: Option<bool>,
    flagged: Option<bool>,
    attachment: Option<bool>,
}

/// One page of what Outlook finds for `search`, each part's hits to `found` as soon as they are
/// read.
pub(super) fn search(
    api: &Api,
    search: &ServerSearch,
    found: &mut dyn FnMut(SearchHits),
) -> Result<SearchPage, ServerError> {
    let Some(wanted) = wanted(&search.query, search.now, &search.tz)? else { return Ok(SearchPage::default()) };
    searching::search(&mut Finder { api, search, wanted }, search, found)
}

impl searching::Finder for Finder<'_> {
    fn finds(&mut self, folder: Option<&str>, page: Option<&str>) -> Result<Option<Finds>, ServerError> {
        let Stretch { before, link, last } = page.map(|page| read(page.as_bytes())).transpose()?.unwrap_or_default();
        let at = link.clone().unwrap_or_else(|| first_page(folder, &self.wanted.asked, before));
        let got = match self.wanted.asked {
            Asked::Kql(_) => self.api.find(&at)?,
            Asked::Filter(_) => self.api.read(&at, None)?,
        };
        let page: Page<Message> = match got {
            Got::Found(page) => page,
            // Outlook lost its place in the listing: what it is yet to give is in another.
            Got::Expired => Page { value: Vec::new(), next_link: None, delta_link: None },
            // The folder is gone: it has no hits.
            Got::Missing => return Ok(None),
        };
        let last = page.value.last().and_then(|entry| self.wanted.asked.moment(entry)).or(last);
        let next = match page.next_link {
            Some(link) => Some(Stretch { before, link: Some(link), last }),
            None if link.is_some() => self.wanted.asked.further(before, last),
            None => None,
        };
        let find = |entry: Message| Find {
            is_hit: !self.wanted.asked.gave(&entry, before) && is_hit(&entry, &self.wanted, self.search),
            id: entry.id,
        };
        let mut found: Vec<Find> = page.value.into_iter().map(find).collect();
        if matches!(self.wanted.asked, Asked::Kql(_)) {
            self.rename(&mut found)?;
        }
        Ok(Some(Finds { found, next: next.map(|next| json!(next).to_string()) }))
    }

    fn list(&mut self, ids: &[String]) -> Result<Vec<ChangeSet>, ServerError> {
        let found = messages::fetch(self.api, ids)?.found;
        let header = |message| Some(messages::header(message, listed(message, self.search)?.id.clone()));
        Ok(by_folder(found.iter().filter_map(header).collect()))
    }
}

impl Finder<'_> {
    /// Has each of `found`, which a search names by ids that change with a move, go by the id Ore knows its
    /// message by. One that Graph has no such id for, moved or gone since, is no hit.
    fn rename(&self, found: &mut [Find]) -> Result<(), ServerError> {
        let ids: Vec<&str> = found.iter().map(|find| find.id.as_str()).collect();
        let lasting = self.api.lasting(&ids)?;
        for find in found {
            match lasting.get(&find.id) {
                Some(id) => find.id.clone_from(id),
                None => find.is_hit = false,
            }
        }
        Ok(())
    }
}

impl Asked {
    /// The query string that asks it, of mail from about `before` and before, where that is given.
    fn pairs(&self, before: Option<i64>) -> Vec<(&'static str, String)> {
        match self {
            Self::Kql(kql) => {
                let kql = match before.and_then(day_past) {
                    Some(day) => format!("({kql}) AND sent<{day}"),
                    None => kql.clone(),
                };
                vec![("$search", format!("\"{kql}\""))]
            }
            Self::Filter(filter) => {
                let bound = before.and_then(|before| Timestamp::from_second(before).ok());
                let bound = bound.map(|before| format!(" and receivedDateTime le {before}")).unwrap_or_default();
                vec![("$filter", format!("{filter}{bound}")), ("$orderby", "receivedDateTime desc".to_owned())]
            }
        }
    }

    /// The moment `entry` is listed by. Mail may say it was sent after it came.
    fn moment(&self, entry: &Message) -> Option<i64> {
        let received = entry.received();
        let by = match self {
            Self::Kql(_) => entry.sent().max(received),
            Self::Filter(_) => received,
        };
        by.map(Timestamp::as_second)
    }

    /// Whether `entry`, of a listing of mail `before` a moment, is one that a listing before it gave: KQL goes
    /// back by whole days.
    fn gave(&self, entry: &Message, before: Option<i64>) -> bool {
        let is_sent_after = |before: i64| entry.sent().is_some_and(|sent| sent.as_second() > before);
        matches!(self, Self::Kql(_)) && before.is_some_and(is_sent_after)
    }

    /// Where what is left to find is listed from, a listing of mail `before` a moment having ended with the
    /// message of moment `last`: none where that would list no less.
    fn further(&self, before: Option<i64>, last: Option<i64>) -> Option<Stretch> {
        let asks = |moment: i64| self.pairs(Some(moment));
        let gets_further = |last: &i64| before.is_none_or(|before| *last < before && asks(*last) != asks(before));
        last.filter(gets_further).map(|last| Stretch { before: Some(last), ..Stretch::default() })
    }
}

/// A day as KQL writes one that starts after the moment `second` in every time zone.
fn day_past(second: i64) -> Option<String> {
    Timestamp::from_second(second + 2 * DAY).ok().map(|at| at.to_zoned(TimeZone::UTC).date().to_string())
}

/// The first page of what `asked` finds in `folder` (the whole account, for none), `before` a moment.
fn first_page(folder: Option<&str>, asked: &Asked, before: Option<i64>) -> String {
    let base = match folder {
        Some(folder) => format!("/me/mailFolders/{}/messages", segment(folder)),
        None => "/me/messages".to_owned(),
    };
    let asked = asked.pairs(before);
    let mut pairs: Vec<(&str, &str)> = asked.iter().map(|(name, value)| (*name, value.as_str())).collect();
    pairs.extend([("$top", LISTING), ("$select", FIELDS)]);
    format!("{base}{}", query(&pairs))
}

/// The mailbox `message` is in, when it is one Ore lists.
fn listed<'s>(message: &Message, search: &'s ServerSearch) -> Option<&'s RemoteMailbox> {
    let folder = message.folder()?;
    search.mailboxes.iter().find(|mailbox| mailbox.id == folder)
}

/// Whether `entry`, one Outlook listed, is a hit: where the search looks, and as `wanted` asks.
fn is_hit(entry: &Message, wanted: &Wanted, search: &ServerSearch) -> bool {
    let Some(mailbox) = listed(entry, search) else { return false };
    if search.area == SearchArea::AllMail && mailbox.discarded().is_some() {
        return false;
    }
    let received = entry.received();
    let flags = entry.flags();
    let fits = |wanted: Option<bool>, has: bool| wanted.is_none_or(|wanted| wanted == has);
    let in_dates = wanted.after.is_none_or(|after| received.is_some_and(|received| received >= after))
        && wanted.before.is_none_or(|before| received.is_some_and(|received| received < before));
    in_dates
        && fits(wanted.unread, !flags.contains(Flags::SEEN))
        && fits(wanted.flagged, flags.contains(Flags::FLAGGED))
        && fits(wanted.attachment, entry.has_attachments == Some(true))
}

/// What `query` asks of Outlook, its dates the moments they stand for in `tz`; none for a query
/// that asks nothing.
fn wanted(query: &SearchQuery, now: Timestamp, tz: &TimeZone) -> Result<Option<Wanted>, ServerError> {
    let after = query.after.and_then(|bound: DateBound| bound.resolve(now, tz));
    let before = query.before.and_then(|bound: DateBound| bound.resolve(now, tz));
    let (unread, flagged) = (query.unread, query.flagged);
    let asked = match kql(query, after, before)? {
        Some(kql) => Asked::Kql(kql),
        None if unread.is_some() || flagged.is_some() => {
            // Outlook lists by a field only when the filter names it first.
            let mut filter = vec!["receivedDateTime ge 1900-01-01T00:00:00Z".to_owned()];
            filter.extend(unread.map(|unread| format!("isRead eq {}", !unread)));
            filter.extend(
                flagged.map(|flagged| format!("flag/flagStatus {} 'flagged'", if flagged { "eq" } else { "ne" })),
            );
            Asked::Filter(filter.join(" and "))
        }
        None => return Ok(None),
    };
    Ok(Some(Wanted { asked, after, before, unread, flagged, attachment: query.attachment }))
}

/// What of `query` KQL can ask, its dates from `after` to `before`; none for nothing. Refused for a
/// mailing list, and when the words it asks for are all left out: KQL finds mail by what it holds.
fn kql(
    query: &SearchQuery,
    after: Option<Timestamp>,
    before: Option<Timestamp>,
) -> Result<Option<String>, ServerError> {
    let mut held: Vec<String> = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    for group in &query.clauses {
        let terms = group.iter().map(kql_terms).collect::<Result<Vec<_>, _>>()?.concat();
        let any = match terms.as_slice() {
            [] => continue,
            [term] => term.clone(),
            terms => format!("({})", terms.join(" OR ")),
        };
        // A word left out stands in a group of its own.
        if group.iter().any(|term| term.negated) { left_out.push(any) } else { held.push(any) }
    }
    let day = |at: Timestamp, by: i64| {
        Timestamp::from_second(at.as_second() + by).ok().map(|at| at.to_zoned(TimeZone::UTC).date().to_string())
    };
    held.extend(after.and_then(|after| day(after, -DAY)).map(|day| format!("received>={day}")));
    held.extend(before.and_then(|before| day(before, DAY)).map(|day| format!("received<{day}")));
    held.extend(query.attachment.map(|attachment| format!("hasAttachments:{attachment}")));
    if query.larger.is_some() || query.smaller.is_some() {
        // KQL weighs by a range of whole bytes, both ends in it; Outlook keeps no message of 4 GB.
        let least = query.larger.map_or(0, |larger| larger.saturating_add(1));
        let most = query.smaller.map_or(u64::from(u32::MAX), |smaller| smaller.saturating_sub(1));
        held.push(format!("size:{least}..{most}"));
    }
    match (held.is_empty(), left_out.is_empty()) {
        (true, true) => Ok(None),
        (true, false) => {
            Err(ServerError::Refused("Outlook can’t search for mail by words it leaves out alone.".to_owned()))
        }
        (false, _) => Ok(Some(left_out.iter().fold(held.join(" AND "), |kql, term| format!("({kql}) NOT {term}")))),
    }
}

/// `term` in KQL, any of these finding what it does, without its sign: one excluded is said so by
/// where it stands. Refused for a mailing list, which KQL has no word for.
fn kql_terms(term: &Term) -> Result<Vec<String>, ServerError> {
    let properties: &[&str] = match term.field {
        // Alone, a word is looked for in the sender, the subject and the body.
        Field::Any => &["", "recipients:", "attachment:"],
        Field::From => &["from:"],
        Field::To => &["to:"],
        Field::Cc => &["cc:"],
        Field::Bcc => &["bcc:"],
        Field::Subject => &["subject:"],
        Field::Filename => &["attachment:"],
        Field::List => return Err(ServerError::Refused("Outlook can’t search by mailing list.".to_owned())),
    };
    let value = kql_value(&term.value, term.phrase);
    Ok(properties.iter().map(|property| format!("{property}{value}")).collect())
}

/// `value` as KQL reads it as it is: quoted when it is a phrase, or holds what KQL would read
/// otherwise (spaces, its operators, and [`KQL_SYNTAX`]). The whole query is itself quoted, so
/// these quotes are escaped; KQL has no way to search for a quote mark or a backslash.
fn kql_value(value: &str, phrase: bool) -> String {
    let value = value.replace(['"', '\\'], " ");
    let value = value.trim();
    let syntax = value.starts_with(['-', '+'])
        || value.contains("..")
        || value.chars().any(|c| c.is_whitespace() || c.is_control() || KQL_SYNTAX.contains(&c));
    let operator = matches!(value, "AND" | "OR" | "NOT" | "NEAR");
    if phrase || syntax || operator || value.is_empty() { format!("\\\"{value}\\\"") } else { value.to_owned() }
}

#[cfg(test)]
mod tests;
