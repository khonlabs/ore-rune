//! Filing a draft in Gmail's Drafts. Gmail files it in All Mail too, where it is named: the newest
//! message All Mail gave since that carries its Message-ID.
//!
//! All Mail may show it a moment after Gmail took it, and a connection may be lost before Gmail
//! says that it did. So the session keeps where each draft it hasn't found yet was filed from
//! ([`Filings`]): the next try looks for it from there, and files it again only where the try before
//! may not have reached Gmail. A session begun since has nothing but Gmail's search to look with,
//! whose index runs behind what Gmail holds.

use std::collections::HashMap;

use ore_core::{DraftSave, Flags, RemoteMailboxId, ServerError};
use ore_imap::UidSet;
use ore_mime::message::HeaderSummary;

use super::super::changing::{filed, identified};
use super::super::link::{Choose, Dial, Link};
use super::super::names::Name;
use super::super::outline;
use super::moving::{LOOKS, uid_next};

/// The drafts filed and not found in All Mail yet, by Message-ID.
#[derive(Debug, Default)]
pub(super) struct Filings(HashMap<String, Filing>);

/// Where filing a draft stands: `since` is the UID All Mail gave new messages from before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filing {
    /// Gmail was asked to file it, and hasn't said that it did.
    Asked { since: u32 },
    /// Gmail took it.
    Taken { since: u32 },
}

impl Filing {
    fn since(self) -> u32 {
        match self {
            Self::Asked { since } | Self::Taken { since } => since,
        }
    }
}

impl Filings {
    /// Files `source`, the draft `save` uploads, in Gmail's Drafts, unless a try before may have
    /// (`again`) and did: its name in `all_mail`. One Gmail took and doesn't show yet is looked for
    /// again by the next tries.
    pub fn file<D: Dial>(
        &mut self,
        link: &mut Link<D>,
        all_mail: &RemoteMailboxId,
        save: &DraftSave,
        source: &[u8],
        again: bool,
    ) -> Result<Name, ServerError> {
        let message_id = HeaderSummary::of_message(source).message_id;
        let message_id = message_id
            .ok_or_else(|| ServerError::Garbled("The draft has no Message-ID for Ore to find it by.".to_owned()))?;
        let before = self.0.get(&message_id).copied();
        let mut kept = match before {
            Some(filing) => newest_since(link, all_mail, filing.since(), &message_id)?,
            None if again => filed(link, all_mail, source)?,
            None => None,
        };
        if kept.is_none() && !matches!(before, Some(Filing::Taken { .. })) {
            let since = before.map_or_else(|| uid_next(link, all_mail), |filing| Ok(filing.since()))?;
            self.0.insert(message_id.clone(), Filing::Asked { since });
            append(link, save, source)?;
            self.0.insert(message_id.clone(), Filing::Taken { since });
            kept = newest_since(link, all_mail, since, &message_id)?;
        }
        if kept.is_none() && save.tries < LOOKS {
            return Err(ServerError::Unavailable("Gmail kept the draft, and doesn’t show where yet.".to_owned()));
        }
        self.0.remove(&message_id);
        kept.ok_or_else(|| ServerError::Garbled("Gmail kept the draft where Ore can’t find it.".to_owned()))
    }
}

/// Has Gmail file `source` in Drafts, flagged as `save` says.
fn append<D: Dial>(link: &mut Link<D>, save: &DraftSave, source: &[u8]) -> Result<(), ServerError> {
    let flags = outline::flag_names(save.flags.union(Flags::DRAFT));
    link.run(|client| client.append(save.mailbox.as_str().as_bytes(), &flags, Some(save.stamp.date), source)).map(drop)
}

/// The newest message of `all_mail` from UID `since` on whose Message-ID is `message_id`.
fn newest_since<D: Dial>(
    link: &mut Link<D>,
    all_mail: &RemoteMailboxId,
    since: u32,
    message_id: &str,
) -> Result<Option<Name>, ServerError> {
    let selected = link.select(all_mail, Choose::Afresh)?;
    let came = identified(link, &UidSet::starting_at(since))?;
    let newest = came.iter().filter(|message| message.message_id == message_id).map(|message| message.uid).max();
    Ok(newest.map(|uid| Name::new(all_mail, selected.uid_validity, uid)))
}
