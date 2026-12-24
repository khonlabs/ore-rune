//! Sets of UIDs, as commands name messages by and COPYUID answers with: ranges, written
//! `4:7,9`. "Every UID from 100 on" is written up to the largest UID there can be rather than
//! `100:*`, which a server reads as "at least the newest message" even when that one is older.

use std::fmt;

/// How many ranges one command names at most. Each takes up to 22 characters, and a server reads no
/// line of a command much longer than 8,000 (RFC 7162 §4): this leaves room for the command's name
/// and what else it says.
const RANGES_PER_COMMAND: usize = 300;

/// UIDs from `first` to `last`, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UidRange {
    pub first: u32,
    pub last: u32,
}

/// Some UIDs, as ranges in the order they were given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UidSet {
    ranges: Vec<UidRange>,
}

impl UidSet {
    /// `uids`, in as few ranges as they make, smallest first.
    pub fn of(uids: impl IntoIterator<Item = u32>) -> Self {
        let mut uids: Vec<u32> = uids.into_iter().filter(|&uid| uid > 0).collect();
        uids.sort_unstable();
        uids.dedup();
        let mut ranges: Vec<UidRange> = Vec::new();
        for uid in uids {
            match ranges.last_mut() {
                Some(range) if range.last.checked_add(1) == Some(uid) => range.last = uid,
                _ => ranges.push(UidRange { first: uid, last: uid }),
            }
        }
        Self { ranges }
    }

    /// Every UID there can be.
    pub fn everything() -> Self {
        Self::starting_at(1)
    }

    /// Every UID from `first` on, however new.
    pub fn starting_at(first: u32) -> Self {
        Self::between(first, u32::MAX)
    }

    /// Every UID from `first` to `last`.
    pub fn between(first: u32, last: u32) -> Self {
        Self::of_ranges(vec![UidRange { first: first.max(1), last }])
    }

    /// This set and every UID from `first` on, however new: one whose UIDs are all older.
    pub fn and_from(mut self, first: u32) -> Self {
        self.ranges.extend(Self::starting_at(first).ranges);
        self
    }

    /// `ranges` as a server wrote them, each one turned to run upwards.
    pub(crate) fn of_ranges(ranges: Vec<UidRange>) -> Self {
        let ranges = ranges
            .into_iter()
            .map(|range| UidRange { first: range.first.min(range.last), last: range.first.max(range.last) })
            .collect();
        Self { ranges }
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    pub fn contains(&self, uid: u32) -> bool {
        self.ranges.iter().any(|range| (range.first..=range.last).contains(&uid))
    }

    pub fn ranges(&self) -> &[UidRange] {
        &self.ranges
    }

    /// The set in as many as it takes for a command to name each on a line a server reads, in
    /// order: none for an empty one.
    pub(crate) fn per_command(&self) -> impl Iterator<Item = Self> + '_ {
        self.ranges.chunks(RANGES_PER_COMMAND).map(|ranges| Self { ranges: ranges.to_vec() })
    }

    /// The set in two: its UIDs before `uid`, and those from it on.
    pub(crate) fn split_at(&self, uid: u32) -> (Self, Self) {
        let part = |first: u32, last: u32| {
            let within =
                self.ranges.iter().map(|range| UidRange { first: range.first.max(first), last: range.last.min(last) });
            Self { ranges: within.filter(|range| range.first <= range.last).collect() }
        };
        (part(1, uid.saturating_sub(1)), part(uid, u32::MAX))
    }

    /// Each UID, range by range: only for a set of messages that exist, as COPYUID names.
    pub fn uids(&self) -> impl Iterator<Item = u32> + '_ {
        self.ranges.iter().flat_map(|range| range.first..=range.last)
    }
}

impl fmt::Display for UidSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, range) in self.ranges.iter().enumerate() {
            if index > 0 {
                f.write_str(",")?;
            }
            if range.first == range.last {
                write!(f, "{}", range.first)?;
            } else {
                write!(f, "{}:{}", range.first, range.last)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
