//! What an IMAP session writes into the store's opaque names: a message's name on the server, and
//! how far a mailbox has been read. Both are read back only by this session.

use std::collections::BTreeMap;

use ore_core::{RemoteMailboxId, RemoteRef, SyncCursor};

/// The most UIDs a cursor holds as still to be listed: more than any mailbox gets between syncs,
/// few enough that a cursor that claims more is taken for garbled.
const MOST_UNLISTED: usize = 1_000_000;

/// A message's name on an IMAP server: the mailbox it is in, the UIDVALIDITY its UID is good for,
/// and its UID. Written `<mailbox>:<uidvalidity>:<uid>`, read from the right, since a mailbox's
/// name may hold a colon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Name {
    pub mailbox: RemoteMailboxId,
    pub validity: u32,
    pub uid: u32,
}

impl Name {
    pub fn new(mailbox: &RemoteMailboxId, validity: u32, uid: u32) -> Self {
        Self { mailbox: mailbox.clone(), validity, uid }
    }

    /// The name `reference` writes, when this session wrote it.
    pub fn of(reference: &RemoteRef) -> Option<Self> {
        let mut fields = reference.as_str().rsplitn(3, ':');
        let uid = fields.next()?.parse().ok().filter(|&uid| uid > 0)?;
        let validity = fields.next()?.parse().ok()?;
        let mailbox = fields.next().filter(|mailbox| !mailbox.is_empty())?;
        Some(Self { mailbox: RemoteMailboxId::new(mailbox), validity, uid })
    }

    pub fn reference(&self) -> RemoteRef {
        RemoteRef::new(format!("{}:{}:{}", self.mailbox, self.validity, self.uid))
    }

    /// Whether it is of a message in `mailbox`, as that is numbered under `validity`.
    pub fn is_in(&self, mailbox: &RemoteMailboxId, validity: u32) -> bool {
        self.mailbox == *mailbox && self.validity == validity
    }

    /// The UIDs of those of `names`, names of one mailbox, that hold while it is under `validity`.
    pub fn uids(names: &[Self], validity: u32) -> Vec<u32> {
        names.iter().filter(|name| name.validity == validity).map(|name| name.uid).collect()
    }
}

/// The names `references` write, by the mailbox each is in, and those of `references` this session
/// never wrote, which name nothing on the server.
pub(super) fn by_mailbox(references: &[RemoteRef]) -> (BTreeMap<RemoteMailboxId, Vec<Name>>, Vec<RemoteRef>) {
    let mut by_mailbox: BTreeMap<RemoteMailboxId, Vec<Name>> = BTreeMap::new();
    let mut nameless = Vec::new();
    for reference in references {
        match Name::of(reference) {
            Some(name) => by_mailbox.entry(name.mailbox.clone()).or_default().push(name),
            None => nameless.push(reference.clone()),
        }
    }
    (by_mailbox, nameless)
}

/// How far a mailbox has been read: the UIDVALIDITY it was read under, the UID new mail is looked
/// for from, the mod-sequences its flags were read at (CONDSTORE), the oldest UID it is read back
/// to, and the UIDs found but not yet listed, which are listed newest first. Every message from
/// `oldest` up to `next` is listed, or among `unlisted`, or gone.
///
/// It goes no further than what was read: a server may count a change in the numbers it says of a
/// mailbox (UIDNEXT, HIGHESTMODSEQ) a moment before it shows the change, as Gmail does, and a cursor
/// moved to them would leave it behind for good.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cursor {
    pub validity: u32,
    /// Past the newest message found so far.
    pub next: u32,
    pub modseq: ModSeqs,
    pub oldest: u32,
    /// Ascending, without repeats.
    pub unlisted: Vec<u32>,
}

/// The mod-sequences a mailbox said it was at as the last two passes began, none where it kept
/// none. What changed is read from the earlier, so each change is read by two passes: one the
/// server counted and didn't show yet to the first is there for the second. Once a mailbox said the
/// same twice, nothing of it is read until it says another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ModSeqs {
    /// Up to where every change has been read.
    pub read: Option<u64>,
    /// Where the mailbox last said it was.
    pub said: Option<u64>,
}

impl ModSeqs {
    /// Moves on at the end of a pass that began with the mailbox at `now`.
    pub fn passed(&mut self, now: Option<u64>) {
        *self = Self { read: self.said, said: now };
    }

    /// Has all of the mailbox read again by the next pass, whatever it says changed.
    pub fn forget(&mut self) {
        self.read = None;
    }

    /// Those `field` writes: `90/100`, a side none was kept at `-`, or one for both when they are
    /// the same.
    fn of(field: &str) -> Option<Self> {
        let one = |written: &str| match written {
            "-" => Some(None),
            modseq => modseq.parse().ok().map(Some),
        };
        let (read, said) = field.split_once('/').unwrap_or((field, field));
        Some(Self { read: one(read)?, said: one(said)? })
    }

    fn field(self) -> String {
        let one = |modseq: Option<u64>| modseq.map_or_else(|| "-".to_owned(), |modseq| modseq.to_string());
        if self.read == self.said { one(self.said) } else { format!("{}/{}", one(self.read), one(self.said)) }
    }
}

/// What every cursor starts with, so one written by an older session reads as none.
const VERSION: &str = "imap1";

impl Cursor {
    /// The cursor `cursor` writes, when this session wrote it.
    pub fn of(cursor: &SyncCursor) -> Option<Self> {
        let mut fields = cursor.as_str().split(' ');
        if fields.next()? != VERSION {
            return None;
        }
        let cursor = Self::read(&mut fields)?;
        fields.next().is_none().then_some(cursor)
    }

    pub fn write(&self) -> SyncCursor {
        SyncCursor::new(format!("{VERSION} {}", self.fields()))
    }

    /// The cursor the next of `fields` write, as [`fields`](Self::fields) writes them.
    pub fn read<'w>(fields: &mut impl Iterator<Item = &'w str>) -> Option<Self> {
        let validity = fields.next()?.parse().ok()?;
        let next = fields.next()?.parse().ok()?;
        let modseq = ModSeqs::of(fields.next()?)?;
        let oldest = fields.next()?.parse().ok()?;
        let unlisted = uids(fields.next()?)?;
        Some(Self { validity, next, modseq, oldest, unlisted })
    }

    /// The cursor as fields between spaces, none of them empty or holding a space:
    /// `<uidvalidity> <next> <mod-sequences> <oldest> <unlisted|->`.
    pub fn fields(&self) -> String {
        let unlisted = if self.unlisted.is_empty() { "-".to_owned() } else { ranges(&self.unlisted) };
        format!("{} {} {} {} {unlisted}", self.validity, self.next, self.modseq.field(), self.oldest)
    }

    /// Takes those of `found` from `next` on as new mail still to list, and moves `next` past them.
    pub fn take_new<'f>(&mut self, found: impl IntoIterator<Item = &'f u32>) {
        let found = found.into_iter().copied().filter(|&uid| uid >= self.next);
        self.unlisted.extend(found);
        self.unlisted.sort_unstable();
        self.unlisted.dedup();
        let past_found = self.unlisted.last().map_or(0, |&uid| uid.saturating_add(1));
        self.next = self.next.max(past_found);
    }

    /// The newest `count` UIDs still to list, taken off the list.
    pub fn take_batch(&mut self, count: usize) -> Vec<u32> {
        let keep = self.unlisted.len().saturating_sub(count);
        self.unlisted.split_off(keep)
    }

    /// Whether reading back found the mailbox's oldest message.
    pub fn reached_end(&self) -> bool {
        self.oldest <= 1
    }
}

/// `uids`, ascending, as runs: `4:7,9`.
fn ranges(uids: &[u32]) -> String {
    let mut written = String::new();
    let mut runs = uids.iter().copied().peekable();
    while let Some(first) = runs.next() {
        let mut last = first;
        while runs.peek() == Some(&last.saturating_add(1)) {
            last = runs.next().unwrap_or(last);
        }
        if !written.is_empty() {
            written.push(',');
        }
        if first == last {
            written += &first.to_string();
        } else {
            written += &format!("{first}:{last}");
        }
    }
    written
}

/// The UIDs `written` lists as runs, or `-` for none: ascending, without repeats.
fn uids(written: &str) -> Option<Vec<u32>> {
    if written == "-" {
        return Some(Vec::new());
    }
    let mut uids = Vec::new();
    for run in written.split(',') {
        let (first, last) = run.split_once(':').unwrap_or((run, run));
        let (first, last): (u32, u32) = (first.parse().ok()?, last.parse().ok()?);
        let after = uids.last().copied().unwrap_or(0);
        if first <= after || last < first || uids.len() + (last - first) as usize >= MOST_UNLISTED {
            return None;
        }
        uids.extend(first..=last);
    }
    Some(uids)
}

#[cfg(test)]
mod tests;
