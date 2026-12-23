//! How a Gmail account's mail stands, asked over IMAP: the flags and labels of each message Ore
//! holds, and which messages it lacks and should have. A pass reads what Gmail says changed since
//! the ones before it, and Gmail says nothing of a label it renamed, or may say it before it shows
//! the change: what was missed so is found here, and read again.
//!
//! Only as much of each folder is asked for as Ore read back, a few words of each message. What Trash
//! or Spam holds while Gmail won't open it can't be told; any other message that isn't said to stand
//! anywhere is taken to be gone.

use std::cmp::Reverse;

use ore_core::{Flags, RemoteMailboxId, RemoteRef, ServerError, Standing, Survey, SyncState};
use ore_imap::{Fetch, UidSet};

use super::super::link::{Choose, Dial, Link};
use super::super::names::{Cursor, Name};
use super::super::outline;
use super::cursor::AccountCursor;
use super::places::{Folder, Opening, Places};

/// How many UIDs are asked about in one command: what Gmail answers of so many is kept whole until
/// it is read.
const AT_ONCE: u32 = 5_000;

/// A folder Gmail opens, and how far Ore has read it under the UIDs it has now: none where it hasn't
/// been.
struct Opened<'r> {
    folder: Folder,
    mailbox: RemoteMailboxId,
    validity: u32,
    read: Option<&'r Cursor>,
}

/// How the account's mail stands, and what of it Ore, which holds it as `state` says, lacks and
/// should have. What a pass found and hasn't listed yet isn't said to lack: it is on its way.
pub(super) fn survey<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    state: &SyncState,
) -> Result<Survey, ServerError> {
    let read = state.progress.cursor.as_ref().and_then(AccountCursor::of).unwrap_or_default();
    let mut survey = Survey::default();
    for (folder, mailbox) in places.folders() {
        match folder.open(link, &mailbox)? {
            Opening::Open(selected) => {
                let validity = selected.uid_validity;
                let read = read.get(folder, &mailbox).filter(|cursor| cursor.validity == validity);
                add(link, places, &Opened { folder, mailbox, validity, read }, state, &mut survey)?;
            }
            Opening::Gone => {}
            Opening::Closed => {
                let of = |known: &&RemoteRef| Name::of(known).is_some_and(|name| name.mailbox == mailbox);
                survey.unsaid.extend(state.known.iter().filter(of).cloned());
            }
        }
    }
    Ok(survey)
}

/// Adds to `survey` how the messages of `opened` stand.
fn add<D: Dial>(
    link: &mut Link<D>,
    places: &mut Places,
    opened: &Opened<'_>,
    state: &SyncState,
    survey: &mut Survey,
) -> Result<(), ServerError> {
    let Opened { folder, mailbox, validity, read } = opened;
    let named = |uid: u32| Name::new(mailbox, *validity, uid).reference();
    let held = state.known.iter().filter_map(Name::of);
    let held: Vec<u32> =
        held.filter(|name| name.mailbox == *mailbox && name.validity == *validity).map(|name| name.uid).collect();
    link.select(mailbox, Choose::AsItWas)?;
    let mut lacking = Vec::new();
    for set in asked(link, &held, *read)? {
        let fetched = link.run(|client| client.uid_fetch(&set, "(UID FLAGS X-GM-LABELS)", None))?;
        places.learn(link, fetched.iter().filter_map(Fetch::gmail_labels).flatten())?;
        for (uid, standing) in fetched.iter().filter_map(|fetch| standing(places, *folder, fetch)) {
            if !state.known.contains(&named(uid)) && read.is_some_and(|read| should_hold(read, uid, standing.flags)) {
                lacking.push(uid);
            }
            survey.standings.insert(named(uid), standing);
        }
    }
    lacking.sort_unstable_by_key(|&uid| Reverse(uid));
    survey.lacking.extend(lacking.into_iter().map(named));
    Ok(())
}

/// The messages to ask about in the folder chosen, as many to a command as one is to name: those Ore
/// holds (`held`), those as far back as it `read` the folder, and what is flagged further back.
fn asked<D: Dial>(link: &mut Link<D>, held: &[u32], read: Option<&Cursor>) -> Result<Vec<UidSet>, ServerError> {
    let (oldest, next) = read.map_or((1, 1), |read| (read.oldest.max(1), read.next));
    let read_back = oldest..next.max(oldest);
    let flagged = if oldest > 1 {
        link.run(|client| client.uid_search(&format!("UID 1:{} FLAGGED", oldest - 1)))?.uids
    } else {
        Vec::new()
    };
    let apart = held.iter().copied().chain(flagged).filter(|uid| !read_back.contains(uid));
    let runs = read_back.clone().step_by(AT_ONCE as usize);
    let runs = runs.map(|first| UidSet::of(first..read_back.end.min(first.saturating_add(AT_ONCE))));
    Ok(std::iter::once(UidSet::of(apart)).chain(runs).collect())
}

/// How the message `fetch` describes, in `folder`, stands: its UID, and all Gmail says of it. Gmail
/// doesn't sort mail into categories for IMAP to see. One marked to be deleted is as good as gone.
fn standing(places: &Places, folder: Folder, fetch: &Fetch) -> Option<(u32, Standing)> {
    if outline::is_deleted(fetch) {
        return None;
    }
    let standing = Standing {
        mailboxes: places.filed(folder, fetch.gmail_labels()?),
        flags: outline::flags(fetch.flags()?),
        category: None,
    };
    Some((fetch.uid()?, standing))
}

/// Whether Ore, which has read a folder as far as `read`, should hold message `uid` of it, flagged
/// `flags`: it was listed, or is flagged however old it is.
fn should_hold(read: &Cursor, uid: u32, flags: Flags) -> bool {
    let was_listed = (read.oldest..read.next).contains(&uid) && !read.unlisted.contains(&uid);
    was_listed || (uid < read.oldest && flags.contains(Flags::FLAGGED))
}

#[cfg(test)]
mod tests;
