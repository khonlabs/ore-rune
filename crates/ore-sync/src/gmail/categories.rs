//! Gmail's categories, the tabs of its Inbox, each a label Gmail puts on the mail it sorts there. A
//! message shows under the tab Gmail has it under, never under Ore's guess: its category is read
//! from its labels as it comes and as they change ([`of`]). Mail read before Ore read these has its
//! category asked for once, all of it together ([`sorted`]).

use std::collections::{HashMap, HashSet};

use ore_core::{Category, RemoteRef, ServerError};

use super::api::Api;
use super::messages;

/// The label of each category but Primary, which takes the mail no other does.
const LABELS: [(&str, Category); 4] = [
    ("CATEGORY_PROMOTIONS", Category::Promotions),
    ("CATEGORY_SOCIAL", Category::Social),
    ("CATEGORY_UPDATES", Category::Updates),
    ("CATEGORY_FORUMS", Category::Forums),
];

/// How many messages one listing of a category names: the most Gmail gives at once.
const LISTING: &str = "500";

/// The category Gmail has a message under `labels` in.
pub(super) fn of(labels: &[String]) -> Category {
    LABELS.iter().find(|(id, _)| labels.iter().any(|label| label == id)).map_or(Category::Primary, |&(_, named)| named)
}

/// The category Gmail has each of `known` in now. Asked for a category at a time, as Gmail lists
/// every message in one for a fraction of what reading each message's labels takes of the quota.
pub(super) fn sorted(api: &Api, known: &HashSet<RemoteRef>) -> Result<Vec<(RemoteRef, Category)>, ServerError> {
    if known.is_empty() {
        return Ok(Vec::new());
    }
    let mut categories: HashMap<RemoteRef, Category> = HashMap::new();
    for (label, category) in LABELS {
        let mut page_token: Option<String> = None;
        loop {
            let mut pairs = vec![("labelIds", label), ("includeSpamTrash", "true"), ("maxResults", LISTING)];
            pairs.extend(page_token.as_deref().map(|token| ("pageToken", token)));
            let listing = messages::list(api, &pairs)?;
            for listed in listing.messages {
                categories.entry(RemoteRef::new(listed.id)).or_insert(category);
            }
            page_token = listing.next_page_token;
            if page_token.is_none() {
                break;
            }
        }
    }
    let of = |message: &RemoteRef| categories.get(message).copied().unwrap_or(Category::Primary);
    Ok(known.iter().map(|message| (message.clone(), of(message))).collect())
}

#[cfg(test)]
mod tests;
