//! Files on their way into a message, from when the person picked, dropped or pasted them until each is
//! in it, couldn't be read, or they stopped it. A picture dropped on the message goes where the caret
//! was as it was dropped, wherever the person writes by the time it comes: that place is followed
//! through what they write meanwhile ([`Coming::follow`]). One pasted along with words stands among them
//! from the start, and what comes is for it alone.

use std::collections::HashSet;

use ore_core::picture::shows_in_mail;
use ore_core::{OutgoingAttachment, file_risk};
use rune::machine::{Attempt, Seq};

use super::Unattached;

/// Where files on their way into a composer go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Attached to the message.
    Files,
    /// Set among its words where the caret is, as Gmail's Insert Photo sets them: those that are
    /// pictures mail shows; anything else is attached.
    Text,
}

impl Place {
    /// Whether a file called `name` is attached there, rather than set among the words: as far as its name
    /// says, until it is read.
    pub(crate) fn attaches(self, name: &str) -> bool {
        self == Self::Files || !shows_in_mail(file_risk::mime_type(name))
    }
}

/// The files on their way into one message, those picked together a batch.
#[derive(Debug, Default)]
pub(crate) struct Coming {
    batches: Vec<Batch>,
    attempts: Seq,
    /// Every Content-ID a picture has stood by before it came: one that never did is still what ⌘Z
    /// may bring back, so no other picture goes by it.
    stood: HashSet<String>,
}

/// Files picked, dropped or pasted together, read one after the other.
#[derive(Debug)]
struct Batch {
    attempt: Attempt,
    /// Those not in the message yet, in the order they were picked.
    files: Vec<Awaited>,
    /// Those that came but couldn't be attached: said together once the last has come, rather than
    /// one alert after another.
    unattached: Vec<Unattached>,
    goes: Goes,
}

/// Where the files of a batch go.
#[derive(Debug)]
enum Goes {
    /// Attached to the message.
    Attached,
    /// Those that are pictures, among its words at this byte, the next one after the last; the rest,
    /// attached.
    At(usize),
    /// Each in the picture among the words that stands for it already, by its place among them.
    Standing(Vec<Stand>),
}

/// A picture that stands among the words before it has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stand {
    /// The Content-ID it goes by there.
    pub(crate) content_id: String,
    pub(crate) name: String,
    /// How wide and tall it showed where it was copied, in points, as far as that was said.
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
}

/// A file not in the message yet.
#[derive(Debug)]
struct Awaited {
    /// Its place among those picked.
    index: usize,
    name: String,
    /// It was read, and waits for the words to hold still to be set among them.
    read: Option<OutgoingAttachment>,
}

/// A file that has come, to be put in the message now.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Come {
    pub(crate) attempt: Attempt,
    pub(crate) file: OutgoingAttachment,
    pub(crate) into: Spot,
}

/// Where a file that has come goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    /// Attached to the message.
    Attached,
    /// Among its words, at this byte.
    At(usize),
    /// In the picture that stands for it among them already.
    Standing(Stand),
}

impl Coming {
    /// The files the message waits for, by name: not a picture the person has taken out of the words since,
    /// which `stands` tells.
    pub(crate) fn awaited(&self, stands: impl Fn(&str) -> bool) -> impl Iterator<Item = &str> {
        let files = self.batches.iter().flat_map(|batch| batch.files.iter().map(move |file| (batch, file)));
        let files = files.filter(move |(batch, file)| match &batch.goes {
            Goes::Attached | Goes::At(_) => true,
            Goes::Standing(pictures) => pictures.get(file.index).is_some_and(|stand| stands(&stand.content_id)),
        });
        files.map(|(_, file)| file.name.as_str())
    }

    /// Waits for none of them any longer.
    pub(crate) fn clear(&mut self) {
        self.batches.clear();
    }

    /// The files still to come that don't stand among the words meanwhile: the attempt that brings each,
    /// its place among those picked with it, and its name.
    pub(crate) fn files(&self) -> impl Iterator<Item = (Attempt, usize, &str)> {
        self.batches
            .iter()
            .filter(|batch| !matches!(batch.goes, Goes::Standing(_)))
            .flat_map(|batch| batch.files.iter().map(|file| (batch.attempt, file.index, file.name.as_str())))
    }

    /// How many of the files still to come will be attached, as far as their names say.
    pub(crate) fn to_attach(&self) -> usize {
        let attached = |batch: &Batch| {
            let place = match batch.goes {
                Goes::Attached => Place::Files,
                Goes::At(_) => Place::Text,
                Goes::Standing(_) => return 0,
            };
            batch.files.iter().filter(|file| place.attaches(&file.name)).count()
        };
        self.batches.iter().map(attached).sum()
    }

    /// Files named `names` are on their way, their pictures to be set at `at` among the words where
    /// it says so: the attempt that brings them.
    pub(crate) fn expect(&mut self, names: Vec<String>, at: Option<usize>) -> Attempt {
        self.add(names, at.map_or(Goes::Attached, Goes::At))
    }

    /// The pictures `standing` stand for among the words are on their way, in that order: the attempt that
    /// brings them.
    pub(crate) fn expect_standing(&mut self, standing: Vec<Stand>) -> Attempt {
        self.stood.extend(standing.iter().map(|stand| stand.content_id.clone()));
        self.add(standing.iter().map(|stand| stand.name.clone()).collect(), Goes::Standing(standing))
    }

    fn add(&mut self, names: Vec<String>, goes: Goes) -> Attempt {
        let attempt = self.attempts.next();
        let files = names.into_iter().enumerate().map(|(index, name)| Awaited { index, name, read: None }).collect();
        self.batches.push(Batch { attempt, files, unattached: Vec::new(), goes });
        attempt
    }

    /// Whether a picture has stood by `content_id` before it came, whatever became of it.
    pub(crate) fn has_stood(&self, content_id: &str) -> bool {
        self.stood.contains(content_id)
    }

    /// The picture still to come that stands by `content_id` among the words, if one does.
    pub(crate) fn standing(&self, content_id: &str) -> Option<&Stand> {
        self.batches.iter().find_map(|batch| {
            let Goes::Standing(pictures) = &batch.goes else { return None };
            let mut awaited = batch.files.iter().filter_map(|file| pictures.get(file.index));
            awaited.find(|stand| stand.content_id == content_id)
        })
    }

    /// What stands among the words for file `index` of those `attempt` brings, if anything does.
    pub(crate) fn stand_of(&self, attempt: Attempt, index: usize) -> Option<&Stand> {
        let batch = self.batches.iter().find(|batch| batch.attempt == attempt)?;
        match &batch.goes {
            Goes::Attached | Goes::At(_) => None,
            Goes::Standing(pictures) => pictures.get(index),
        }
    }

    /// Whether file `index` of those `attempt` brings is still to be read.
    pub(crate) fn awaits(&self, attempt: Attempt, index: usize) -> bool {
        let batch = self.batches.iter().find(|batch| batch.attempt == attempt);
        batch.is_some_and(|batch| batch.files.iter().any(|file| file.index == index && file.read.is_none()))
    }

    /// How many bytes were read of files not in the message yet.
    pub(crate) fn held(&self) -> u64 {
        let files = self.batches.iter().flat_map(|batch| &batch.files);
        files.filter_map(|file| file.read.as_ref()).map(|file| file.data.len() as u64).sum()
    }

    /// File `index` of those `attempt` brings was `read`, or couldn't be. Nothing happens for one the
    /// person stopped, nor one never expected.
    pub(crate) fn came(&mut self, attempt: Attempt, index: usize, read: Result<OutgoingAttachment, Unattached>) {
        if !self.awaits(attempt, index) {
            return;
        }
        let Some(batch) = self.batches.iter_mut().find(|batch| batch.attempt == attempt) else { return };
        match read {
            Ok(file) => {
                if let Some(awaited) = batch.files.iter_mut().find(|file| file.index == index) {
                    awaited.read = Some(file);
                }
            }
            Err(unattached) => {
                batch.files.retain(|file| file.index != index);
                batch.unattached.push(unattached);
            }
        }
    }

    /// The person stopped file `index` of those `attempt` brings: it is waited for no longer, and let
    /// go should it come.
    pub(crate) fn stop(&mut self, attempt: Attempt, index: usize) {
        if let Some(batch) = self.batches.iter_mut().find(|batch| batch.attempt == attempt) {
            batch.files.retain(|file| file.index != index);
        }
    }

    /// The next file that has come and can go in the message, taken from those waited for: a picture among
    /// the words only while they hold `still`.
    pub(crate) fn next(&mut self, still: bool) -> Option<Come> {
        self.batches.iter_mut().find_map(|batch| {
            let into = |awaited: &Awaited| match &batch.goes {
                Goes::At(at) if awaited.read.as_ref().is_some_and(|file| shows_in_mail(&file.mime_type)) => {
                    Spot::At(*at)
                }
                Goes::Attached | Goes::At(_) => Spot::Attached,
                Goes::Standing(pictures) => pictures.get(awaited.index).cloned().map_or(Spot::Attached, Spot::Standing),
            };
            let can_go = |file: &Awaited| file.read.is_some() && (still || into(file) == Spot::Attached);
            let place = batch.files.iter().position(can_go)?;
            let into = into(batch.files.get(place)?);
            let file = batch.files.remove(place).read?;
            Some(Come { attempt: batch.attempt, file, into })
        })
    }

    /// The files that couldn't be attached of each batch none is left to come of, which is done with.
    pub(crate) fn left_out(&mut self) -> Vec<Unattached> {
        self.batches.extract_if(.., |batch| batch.files.is_empty()).flat_map(|batch| batch.unattached).collect()
    }

    /// The picture `attempt` brought was set at `at` among the words, taking `len` bytes: what comes
    /// for the same place goes after it, in the order it was picked.
    pub(crate) fn set(&mut self, attempt: Attempt, at: usize, len: usize) {
        for batch in &mut self.batches {
            let is_later = batch.attempt.0 >= attempt.0;
            if let Goes::At(place) = &mut batch.goes
                && (*place > at || (*place == at && is_later))
            {
                *place += len;
            }
        }
    }

    /// The words read `after` now, and read `before` until then: the place each picture is to be set at
    /// stays between the words it was between.
    pub(crate) fn follow(&mut self, before: &str, after: &str) {
        for batch in &mut self.batches {
            if let Goes::At(place) = &mut batch.goes {
                *place = followed(*place, before, after);
            }
        }
    }
}

/// Where byte `at` of `before` is in `after`, which one change made of it: where it was when the change is
/// after it, and after what the change put there otherwise.
fn followed(at: usize, before: &str, after: &str) -> usize {
    let same = |(a, b): &(char, char)| a == b;
    let bytes = |chars: (char, char)| chars.0.len_utf8();
    let start: usize = before.chars().zip(after.chars()).take_while(same).map(bytes).sum();
    if at <= start {
        return at;
    }
    let ends = before[start..].chars().rev().zip(after[start..].chars().rev());
    let end: usize = ends.take_while(same).map(bytes).sum();
    after.len() - end.min(before.len().saturating_sub(at))
}

#[cfg(test)]
mod tests;
