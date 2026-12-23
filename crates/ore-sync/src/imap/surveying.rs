//! How the whole account stands on an IMAP server: what each mailbox holds, and which of it is
//! unread or flagged, by its searches alone, so all of an account costs three short questions a
//! mailbox.
//!
//! Ore follows a mailbox by what the server says changed since a mod-sequence (CONDSTORE), so a
//! flag the server changed and never said would stay wrong here for good. This is asked for beside
//! it. It is also how a message flagged on another device, older than the mailbox was read back
//! to, comes to show in Flagged.

use std::collections::HashSet;

use ore_core::{Flags, RemoteMailbox, RemoteRef, ServerError, Standing, Survey, SyncScope, SyncState};

use super::link::{Choose, Dial, Link};
use super::names::Name;
use crate::session::mailbox_scopes;

/// How the account's mail stands, and what is flagged of it that Ore, which holds the account as
/// `state` says, lacks. What it lacks of the mail a mailbox was read back to, the mailbox's own
/// pass lists.
pub(super) fn survey<D: Dial>(link: &mut Link<D>, state: &SyncState) -> Result<Survey, ServerError> {
    let mailboxes = link.mailboxes()?;
    let mut survey = Survey::default();
    for scope in mailbox_scopes(&mailboxes) {
        let Some(mailbox) = mailboxes.iter().find(|mailbox| scope == SyncScope::Mailbox(mailbox.id.clone())) else {
            continue;
        };
        match survey_mailbox(link, mailbox, state, &mut survey) {
            // The others stand no less surely for one the server can't read.
            Err(ServerError::Refused(_)) => {
                let of = |known: &&RemoteRef| Name::of(known).is_some_and(|name| name.mailbox == mailbox.id);
                survey.unsaid.extend(state.known.iter().filter(of).cloned());
            }
            said => said?,
        }
    }
    Ok(survey)
}

/// How the mail in `mailbox` stands, into `survey`.
fn survey_mailbox<D: Dial>(
    link: &mut Link<D>,
    mailbox: &RemoteMailbox,
    state: &SyncState,
    survey: &mut Survey,
) -> Result<(), ServerError> {
    let Some(selected) = link.open(&mailbox.id, Choose::Afresh)? else { return Ok(()) };
    let mut search = |criteria: &str| -> Result<HashSet<u32>, ServerError> {
        Ok(link.run(|client| client.uid_search(criteria))?.uids.into_iter().collect())
    };
    let unread = search("UNSEEN UNDELETED")?;
    let flagged = search("FLAGGED UNDELETED")?;
    let named = |uid: u32| Name::new(&mailbox.id, selected.uid_validity, uid).reference();
    for uid in search("UNDELETED")? {
        let seen = if unread.contains(&uid) { Flags::empty() } else { Flags::SEEN };
        let flags = if flagged.contains(&uid) { seen.union(Flags::FLAGGED) } else { seen };
        let standing = Standing { mailboxes: vec![mailbox.id.clone()], flags, category: None };
        survey.standings.insert(named(uid), standing);
    }
    // What is thrown away shows in Flagged no more than anywhere else.
    if mailbox.discarded().is_none() {
        let mut flagged: Vec<u32> = flagged.into_iter().collect();
        flagged.sort_unstable_by(|a, b| b.cmp(a));
        survey.lacking.extend(flagged.into_iter().map(named).filter(|reference| state.lacks(reference)));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
