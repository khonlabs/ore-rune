//! How the whole account stands at Gmail: which messages carry each label that says something of
//! them (a place, a flag, a category). Gmail lists five hundred of them for a fraction of what
//! reading one takes of the quota, so all of an account costs what reading a few messages does.
//!
//! Its history is what Ore follows Gmail by, and says only what changed since it was last read.
//! This is asked for beside it, for what the history never said or Ore once took wrongly, and in its
//! place once Gmail no longer keeps the history from where Ore read it to.

use std::collections::{BTreeSet, HashMap, HashSet};

use ore_core::{Flags, RemoteRef, ServerError, Standing, Survey, SyncState};

use super::api::Api;
use super::cursor::{Cursor, Left};
use super::labels::{self, Labels, Places};
use super::{categories, messages};

/// How the account's mail stands, and what of it Ore, which holds it as `state` says, lacks and
/// should have. While mail is yet to be listed before the history is read on, nothing is said to
/// lack: it is on its way. No one waits for it.
pub(super) fn survey(api: &Api, labels: &mut Labels, state: &SyncState) -> Result<Survey, ServerError> {
    let api = &api.in_background();
    let Standings { every, by_name: standings } = standings(api, labels)?;
    let caught_up = state.progress.cursor.as_ref().and_then(Cursor::of).filter(|cursor| cursor.left == Left::Nothing);
    let Some(cursor) = caught_up else { return Ok(Survey { standings, ..Survey::default() }) };
    let since: HashSet<RemoteRef> = match cursor.back {
        Some(back) if !state.progress.reached_end => {
            // Of the second the oldest message read came in, some may be older mail, not read yet.
            messages::since(api, back.div_euclid(1000) + 1)?.into_iter().map(RemoteRef::new).collect()
        }
        _ => every.iter().cloned().collect(),
    };
    let starred = |message: &RemoteRef| standings[message].flags.contains(Flags::FLAGGED);
    let lacking = every
        .into_iter()
        .filter(|message| !state.known.contains(message) && (since.contains(message) || starred(message)))
        .collect();
    Ok(Survey { standings, lacking, ..Survey::default() })
}

/// How each of the account's messages stands, by the labels Gmail lists it under.
pub(super) struct Standings {
    /// Every message, newest first.
    pub every: Vec<RemoteRef>,
    pub by_name: HashMap<RemoteRef, Standing>,
}

/// How each of the account's messages stands now.
pub(super) fn standings(api: &Api, labels: &mut Labels) -> Result<Standings, ServerError> {
    let listed = labels.list()?;
    let places = Places::of(listed);
    let mut telling: BTreeSet<&str> = labels::filing(listed).collect();
    for mark in labels::flagging().chain(categories::labels()) {
        telling.insert(mark);
    }
    let every = messages::mail(api)?;
    let mut carried: HashMap<String, Vec<String>> = every.iter().map(|id| (id.clone(), Vec::new())).collect();
    for label in telling {
        for id in messages::under(api, label)? {
            // One not among them came since they were listed: the history says so.
            if let Some(labels) = carried.get_mut(&id) {
                labels.push(label.to_owned());
            }
        }
    }
    let standing = |labels: &[String]| Standing {
        mailboxes: places.filed(labels),
        flags: labels::flags(labels),
        category: Some(categories::of(labels)),
    };
    Ok(Standings {
        every: every.into_iter().map(RemoteRef::new).collect(),
        by_name: carried.into_iter().map(|(id, labels)| (RemoteRef::new(id), standing(&labels))).collect(),
    })
}

#[cfg(test)]
mod tests;
