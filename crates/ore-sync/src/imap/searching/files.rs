//! What a search asks of the files mail carries, which IMAP has no key for: whether there are any
//! (`has:attachment`), and what they are called (`filename:`). The server is asked for the rest of
//! the query, and each message it finds for its structure, which says what files it is listed with.
//! A page looks through so many messages at most, newest first, and may come to its end with few
//! hits or none: the next goes on from there.

use std::collections::HashMap;

use ore_core::search::{Field, Folded, Matcher, Needle, Searchable, Term};
use ore_core::{Attachment, SearchQuery, ServerError, TimeZone, Timestamp};
use ore_imap::{Fetch, Structure, UidSet};
use ore_mime::listing;

use super::super::link::{Dial, Link};
use super::super::outline::outline;
use super::super::reading::fetch_each;
use super::{Covered, Last};

/// How many messages one command asks the structure of. A structure takes from a few hundred bytes
/// to a few thousand.
const BATCH: usize = 100;

/// The most messages a page looks through in one mailbox: what a server says of them in some
/// seconds.
const MOST: usize = 5 * BATCH;

/// What a query asks of files.
#[derive(Clone, Debug)]
pub(in crate::imap) struct Files {
    /// Whether there are any.
    carried: Option<bool>,
    /// What they are called.
    named: Option<Matcher>,
}

/// Whether every term of `group` asks what a file is called.
pub(super) fn is_of_names(group: &[Term]) -> bool {
    group.iter().all(|term| term.field == Field::Filename)
}

impl Files {
    /// What `query` asks of files, when it does.
    pub(super) fn of(query: &SearchQuery, now: Timestamp, tz: &TimeZone) -> Option<Self> {
        let names: Vec<Vec<Term>> = query.clauses.iter().filter(|group| is_of_names(group)).cloned().collect();
        let named =
            (!names.is_empty()).then(|| SearchQuery { clauses: names, ..SearchQuery::default() }.matcher(now, tz));
        let files = Self { carried: query.attachment, named };
        (files.carried.is_some() || files.named.is_some()).then_some(files)
    }

    /// What a page covers of the messages the server `found`, newest first, in the chosen mailbox,
    /// each with whether Ore holds it: up to `limit` hits new to Ore.
    pub(super) fn cover<D: Dial>(
        &self,
        link: &mut Link<D>,
        found: &[(u32, bool)],
        limit: usize,
    ) -> Result<Covered, ServerError> {
        let mut hits = Vec::new();
        let (mut looked_at, mut new, mut came) = (0, 0, None);
        for batch in found[..found.len().min(MOST)].chunks(BATCH) {
            if new == limit {
                break;
            }
            let said = describe(link, batch.iter().map(|&(uid, _)| uid))?;
            for &(uid, known) in batch {
                if new == limit {
                    break;
                }
                let said = said.get(&uid);
                looked_at += 1;
                came = said.and_then(Fetch::internal_date).or(came);
                if self.are_in(said.and_then(Fetch::structure)) {
                    hits.push((uid, known));
                    new += usize::from(!known);
                }
            }
        }
        let last = found[..looked_at].last().filter(|_| looked_at < found.len());
        Ok(Covered { hits, last: last.map(|&(uid, _)| Last { uid, came }) })
    }

    /// Whether a message of `structure` carries files as asked. Of one whose structure the server
    /// gave in no words Ore can read, what the files are called isn't known; whether there are any
    /// is judged once it is listed, by its header.
    fn are_in(&self, structure: Option<&Structure>) -> bool {
        let Some(structure) = structure else { return self.named.is_none() };
        let mut files = listing::attachments(&outline(structure));
        files.retain(|file| !file.inline);
        self.carried.is_none_or(|carried| carried != files.is_empty())
            && self.named.as_ref().is_none_or(|named| named.finds(&Names::of(&files)))
    }
}

/// What the server says of each message `uids` names of the chosen mailbox: when it came, and its
/// structure. One it can't describe is as one Ore can't read.
fn describe<D: Dial>(link: &mut Link<D>, uids: impl Iterator<Item = u32>) -> Result<HashMap<u32, Fetch>, ServerError> {
    let uids = UidSet::of(uids);
    let said = fetch_each(link, &uids, "(UID INTERNALDATE BODYSTRUCTURE)")?;
    Ok(said.into_iter().filter_map(|fetch| Some((fetch.uid()?, fetch))).collect())
}

/// What a message's files are called, for a query's words to be looked for in.
struct Names(Folded);

impl Names {
    fn of(files: &[Attachment]) -> Self {
        Self(Folded::new(&files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>().join("\n")))
    }
}

impl Searchable for Names {
    fn has(&self, field: Field, needle: &Needle) -> bool {
        field == Field::Filename && self.0.contains(needle)
    }
}

#[cfg(test)]
mod tests;
