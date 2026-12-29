//! How far Ore has read a Gmail account, as the sync cursor holds it: written for the store to keep,
//! and read back by the next sync ([`reading`](super::reading)).

use ore_core::{SyncCursor, Timestamp};

/// What a cursor this session writes starts with.
const VERSION: &str = "gmail2";
/// What one starts with from before Ore read Gmail's categories.
const UNSORTED: &str = "gmail1";
/// What the cursor of one label's reading back starts with.
const LABEL: &str = "gmail-label1:";
/// What stands for mail that came while Gmail kept no history of it, yet to be listed
/// ([`Left::Gap`]).
const GAP: &str = "gap";
/// What the id of a message Gmail failed to describe starts with when the message came.
const CAME: char = '+';

/// How far Ore has read the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cursor {
    /// The number of the last record of the history read.
    pub history: u64,
    /// Since when all that came is read, in milliseconds since 1970: where reading back goes on
    /// from. None while none has been read.
    pub back: Option<i64>,
    /// What is to be listed before the history is read on.
    pub left: Left,
    /// Whether the mail read so far is in the categories Gmail has it in. Not under a cursor from
    /// before Ore read them: the next sync asks for them.
    pub sorted: bool,
    /// The messages Gmail failed to describe: asked for again with each sync, so that none holds up
    /// the rest, and none is lost.
    pub failing: Vec<Failing>,
}

/// A message Gmail failed to describe as it was to be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Failing {
    pub id: String,
    /// The history says it came, whenever it turns out to have been received.
    pub came: bool,
}

/// What of the account is to be listed beside what its history says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Left {
    Nothing,
    /// So many more of the newest messages: the first read's.
    First(usize),
    /// What came while Gmail kept no history of it, newest first: all that Ore lacks and that came
    /// since the mail it had read, up to this moment in milliseconds since 1970, what came after it
    /// being listed already.
    Gap(Option<i64>),
}

impl Cursor {
    /// The cursor `cursor` writes, when this session wrote it.
    pub fn of(cursor: &SyncCursor) -> Option<Self> {
        let mut fields = cursor.as_str().split(':');
        let sorted = match fields.next()? {
            VERSION => true,
            UNSORTED => false,
            _ => return None,
        };
        let history = fields.next()?.parse().ok()?;
        let back = moment(fields.next()?)?;
        let left = match fields.next()? {
            "0" => Left::Nothing,
            left => match left.split_once('@') {
                Some((GAP, before)) => Left::Gap(moment(before)?),
                Some(_) => return None,
                None => Left::First(left.parse().ok()?),
            },
        };
        let failing = fields.next().map_or_else(Vec::new, |ids| ids.split(',').map(Failing::of).collect());
        fields.next().is_none().then_some(Self { history, back, left, sorted, failing })
    }

    /// Since when all that came is listed, but for what the history has yet to say: what is left
    /// is listed newest first. None while the newest is left.
    pub fn all_since(&self) -> Option<Timestamp> {
        let since = match self.left {
            Left::Nothing => return Some(Timestamp::UNIX_EPOCH),
            Left::First(_) => self.back,
            Left::Gap(before) => before,
        };
        Timestamp::from_millisecond(since?).ok()
    }

    pub fn write(&self) -> SyncCursor {
        let version = if self.sorted { VERSION } else { UNSORTED };
        let written = |moment: Option<i64>| moment.map_or_else(|| "-".to_owned(), |millis| millis.to_string());
        let left = match self.left {
            Left::Nothing => "0".to_owned(),
            Left::First(left) => left.to_string(),
            Left::Gap(before) => format!("{GAP}@{}", written(before)),
        };
        let mut cursor = format!("{version}:{}:{}:{left}", self.history, written(self.back));
        if !self.failing.is_empty() {
            cursor.push(':');
            cursor.push_str(&self.failing.iter().map(Failing::write).collect::<Vec<_>>().join(","));
        }
        SyncCursor::new(cursor)
    }
}

/// Since when all that came under one label is read, in milliseconds since 1970, as the cursor of that
/// label's own reading back holds it: none while none has been read, or this session didn't write it.
pub(super) fn label_back(cursor: Option<&SyncCursor>) -> Option<i64> {
    cursor?.as_str().strip_prefix(LABEL)?.parse().ok()
}

/// The cursor that [`label_back`] reads.
pub(super) fn write_label_back(back: i64) -> SyncCursor {
    SyncCursor::new(format!("{LABEL}{back}"))
}

impl Failing {
    fn of(written: &str) -> Self {
        let came = written.strip_prefix(CAME);
        Self { id: came.unwrap_or(written).to_owned(), came: came.is_some() }
    }

    fn write(&self) -> String {
        if self.came { format!("{CAME}{}", self.id) } else { self.id.clone() }
    }
}

/// The moment a cursor's field says, in milliseconds since 1970: `Some(None)` where it says none.
fn moment(field: &str) -> Option<Option<i64>> {
    if field == "-" { Some(None) } else { field.parse().ok().map(Some) }
}

#[cfg(test)]
mod tests;
