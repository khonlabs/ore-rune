//! Gmail's categories, the tabs of its Inbox, each a label Gmail puts on the mail it sorts there. A
//! message shows under the tab Gmail has it under, never under Ore's guess: its category is read
//! from its labels ([`of`]) as it comes, and again once one that [`sorts`] mail changes. Mail read
//! before Ore read these has its category asked for once, all of it together ([`sorted`]).

use std::collections::HashMap;

use ore_core::{Category, Known, RemoteRef, ServerError};

use super::api::Api;
use super::messages;

/// The label of each category but Primary, which takes the mail no other does.
const LABELS: [(&str, Category); 4] = [
    ("CATEGORY_PROMOTIONS", Category::Promotions),
    ("CATEGORY_SOCIAL", Category::Social),
    ("CATEGORY_UPDATES", Category::Updates),
    ("CATEGORY_FORUMS", Category::Forums),
];

/// The category Gmail has a message under `labels` in.
pub(super) fn of(labels: &[impl AsRef<str>]) -> Category {
    let carried = |id: &str| labels.iter().any(|label| label.as_ref() == id);
    LABELS.iter().find(|(id, _)| carried(id)).map_or(Category::Primary, |&(_, named)| named)
}

/// The labels that sort mail ([`sorts`]).
pub(super) fn labels() -> impl Iterator<Item = &'static str> {
    LABELS.iter().map(|(id, _)| *id)
}

/// Whether `label` sorts mail: a message it is put on or taken off may be in another category.
pub(super) fn sorts(label: &str) -> bool {
    labels().any(|id| id == label)
}

/// The category Gmail has each of `known` in now. Asked for a category at a time, as Gmail lists
/// every message in one for a fraction of what reading each message's labels takes of the quota.
pub(super) fn sorted(api: &Api, known: &Known) -> Result<Vec<(RemoteRef, Category)>, ServerError> {
    if known.is_empty() {
        return Ok(Vec::new());
    }
    let mut categories: HashMap<RemoteRef, Category> = HashMap::new();
    for (label, category) in LABELS {
        for id in messages::under(api, label)? {
            categories.entry(RemoteRef::new(id)).or_insert(category);
        }
    }
    let of = |message: &RemoteRef| categories.get(message).copied().unwrap_or(Category::Primary);
    Ok(known.iter().map(|message| (message.clone(), of(message))).collect())
}

#[cfg(test)]
mod tests;
