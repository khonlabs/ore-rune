//! Changes to where a message is filed and how it is flagged, kept as what they change rather
//! than as where they leave it. A change made here is kept so until its server has it, and shown
//! over whatever the server reports meanwhile: a flag set here stays set however the others change
//! there, and a label put on stays on whatever else is put on or taken off.

use crate::{Flags, MailboxId, Message, Organization};

/// Where a message is filed and how it is flagged. `M` names mailboxes, as in [`Change`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement<M = MailboxId> {
    /// Sorted, without repeats.
    pub mailboxes: Vec<M>,
    pub flags: Flags,
}

impl Placement {
    pub fn of(message: &Message) -> Self {
        Self { mailboxes: message.mailboxes.to_vec(), flags: message.flags }
    }
}

/// What a change does to a message: the flags it sets and clears, and where it files it. `M`
/// names mailboxes: Ore's own, or the server's once the change is asked of it
/// ([`RemoteMailboxId`](crate::RemoteMailboxId)).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Change<M = MailboxId> {
    pub set: Flags,
    pub clear: Flags,
    pub refile: Option<Refile<M>>,
}

/// Where a change files a message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Refile<M = MailboxId> {
    /// In these mailboxes, and out of every other: a message in folders is in one at a time, so
    /// moving it says where it ends up, wherever it was.
    To(Vec<M>),
    /// These labels put on and these taken off, whatever else it carries.
    Labels { add: Vec<M>, remove: Vec<M> },
}

impl Change {
    /// What turns `from` into `to`, in an account whose mail is organized so; none when they are
    /// the same.
    pub fn between(from: &Placement, to: &Placement, organization: Organization) -> Option<Self> {
        let refile = (from.mailboxes != to.mailboxes).then(|| match organization {
            Organization::Folders => Refile::To(to.mailboxes.clone()),
            Organization::Labels => Refile::Labels {
                add: to.mailboxes.iter().filter(|m| !from.mailboxes.contains(m)).copied().collect(),
                remove: from.mailboxes.iter().filter(|m| !to.mailboxes.contains(m)).copied().collect(),
            },
        });
        let change = Change { set: to.flags.difference(from.flags), clear: from.flags.difference(to.flags), refile };
        (!change.is_empty()).then_some(change)
    }
}

impl<M: Clone + Ord> Change<M> {
    /// `placement` with this change made: its flags set and cleared, the others as they were, and
    /// filed where it says.
    pub fn applied_to(&self, placement: &Placement<M>) -> Placement<M> {
        let mut mailboxes = match &self.refile {
            None => placement.mailboxes.clone(),
            Some(Refile::To(to)) => to.clone(),
            Some(Refile::Labels { add, remove }) => {
                placement.mailboxes.iter().filter(|m| !remove.contains(m)).chain(add).cloned().collect()
            }
        };
        mailboxes.sort_unstable();
        mailboxes.dedup();
        Placement { mailboxes, flags: placement.flags.union(self.set).difference(self.clear) }
    }
}

impl<M> Change<M> {
    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.clear.is_empty() && self.refile.is_none()
    }

    /// Every mailbox it files a message in or out of.
    pub fn mailboxes(&self) -> impl Iterator<Item = &M> {
        let (first, second): (&[M], &[M]) = match &self.refile {
            None => (&[], &[]),
            Some(Refile::To(to)) => (to, &[]),
            Some(Refile::Labels { add, remove }) => (add, remove),
        };
        first.iter().chain(second)
    }

    /// What of it can still be made once each mailbox is what `now` says of it, none where it is no more:
    /// all but filing in one that is no more, which leaves a message filed as it was. Taking a message out
    /// of one is done. None when nothing is left.
    pub fn over(self, now: impl Fn(&M) -> Option<M>) -> Option<Self> {
        let every = |mailboxes: &[M]| mailboxes.iter().map(&now).collect::<Option<Vec<M>>>();
        let refile = match self.refile {
            Some(Refile::To(to)) => every(&to).map(Refile::To),
            Some(Refile::Labels { add, remove }) => every(&add).and_then(|add| {
                let remove: Vec<M> = remove.iter().filter_map(&now).collect();
                (!add.is_empty() || !remove.is_empty()).then_some(Refile::Labels { add, remove })
            }),
            None => None,
        };
        let left = Change { refile, ..self };
        (!left.is_empty()).then_some(left)
    }

    /// What of it the mailboxes `there` picks allow, each part of it for itself: a label that isn't
    /// among them is neither put on nor taken off, and a move to a folder that isn't leaves a message
    /// where it is. None when nothing is left. This takes a change back as far as can be; one that
    /// goes forward is made of a piece ([`over`](Self::over)).
    pub fn within(self, there: impl Fn(&M) -> bool) -> Option<Self> {
        let refile = match self.refile {
            Some(Refile::Labels { mut add, mut remove }) => {
                add.retain(&there);
                remove.retain(&there);
                (!add.is_empty() || !remove.is_empty()).then_some(Refile::Labels { add, remove })
            }
            Some(Refile::To(to)) => to.iter().all(there).then_some(Refile::To(to)),
            None => None,
        };
        let left = Change { refile, ..self };
        (!left.is_empty()).then_some(left)
    }

    /// The same change with each mailbox called by `name`; none when one has no name there.
    pub fn named<N>(&self, mut name: impl FnMut(&M) -> Option<N>) -> Option<Change<N>> {
        let mut all = |mailboxes: &[M]| mailboxes.iter().map(&mut name).collect::<Option<Vec<N>>>();
        let refile = match &self.refile {
            None => None,
            Some(Refile::To(to)) => Some(Refile::To(all(to)?)),
            Some(Refile::Labels { add, remove }) => Some(Refile::Labels { add: all(add)?, remove: all(remove)? }),
        };
        Some(Change { set: self.set, clear: self.clear, refile })
    }
}

#[cfg(test)]
mod tests;
