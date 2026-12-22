//! How the whole account stands at Gmail: which messages carry each label that says something of
//! them (a place, a flag, a category). Gmail lists five hundred of them for a fraction of what
//! reading one takes of the quota, so all of an account costs what reading a few messages does.
//!
//! Its history is what Ore follows Gmail by, and says only what changed since it was last read.
//! This is asked for beside it, for what the history never said or Ore once took wrongly.

use std::collections::{BTreeSet, HashMap};

use ore_core::{RemoteRef, ServerError, Standing, Survey};

use super::api::Api;
use super::labels::{self, Labels, Places};
use super::{categories, messages};

/// How each of the account's messages stands, by the labels Gmail lists it under.
pub(super) fn survey(api: &Api, labels: &mut Labels) -> Result<Survey, ServerError> {
    let listed = labels.list()?;
    let places = Places::of(listed);
    let mut telling: BTreeSet<&str> = labels::filing(listed).collect();
    for mark in labels::flagging().chain(categories::labels()) {
        telling.insert(mark);
    }
    let every = messages::under(api, None)?;
    let mut carried: HashMap<String, Vec<String>> = every.into_iter().map(|id| (id, Vec::new())).collect();
    for label in telling {
        for id in messages::under(api, Some(label))? {
            // One not among them came since they were listed: the history says so.
            if let Some(labels) = carried.get_mut(&id) {
                labels.push(label.to_owned());
            }
        }
    }
    let standing = |labels: &[String]| Standing {
        mailboxes: places.filed(labels),
        flags: labels::flags(labels),
        category: categories::of(labels),
    };
    Ok(carried.into_iter().map(|(id, labels)| (RemoteRef::new(id), standing(&labels))).collect())
}

#[cfg(test)]
mod tests;
