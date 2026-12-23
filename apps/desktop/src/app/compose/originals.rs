//! What each composer that answers a message, or takes up a draft written elsewhere, waits for
//! while what it starts from is read. The disk is asked first; a message whose body isn't on this
//! computer, or a file it carries, is asked of its server, and read from the disk again once it
//! came. The composer starts from the last read, or from the first should its server not give it.

use std::collections::BTreeMap;

use ore_core::MessageId;
use ore_feature_composer::{ComposerId, Original};

/// What one composer waits for.
#[derive(Debug)]
enum Reading {
    /// The disk to read the message it starts from: `message`, with its files when `files`.
    Disk { message: MessageId, files: bool },
    /// The same, its server having given the message since the disk was asked: a read that missed
    /// it is made again, rather than the server asked twice.
    Overtaken { message: MessageId, files: bool },
    /// Its server to give the message, which the disk didn't have whole. `read` is what the disk did
    /// have, which the composer starts from should the server not give it.
    Server { message: MessageId, files: bool, read: Original },
    /// The disk to read the message again, once its server gave it: the composer starts from what
    /// this read gives.
    Downloaded,
}

/// What moves the composers' reading on.
#[derive(Debug)]
pub(crate) enum Event<C = ComposerId> {
    /// Composer `composer` starts from `message`, with its files when `files`.
    Open { composer: C, message: MessageId, files: bool },
    /// The disk read what composer `composer` starts from.
    Read(C, Original),
    /// The disk can't be asked for what composer `composer` starts from.
    Unreadable(C),
    /// `message` came from its server and is kept, or won't come (not `came`).
    Downloaded { message: MessageId, came: bool },
}

/// What a step asks of the app.
#[derive(Debug, PartialEq)]
pub(crate) enum Effect<C = ComposerId> {
    /// Have the disk read `message` for `composer`, with its files when `files`, once what changed
    /// is written.
    Read { composer: C, message: MessageId, files: bool },
    /// Ask `message`'s server for it whole.
    Download(MessageId),
    /// Start `composer` from `original`.
    Start(C, Original),
}

/// The composers waiting for what they start from, by their ids, `C`: the dock's.
#[derive(Debug)]
pub(crate) struct Originals<C = ComposerId> {
    waiting: BTreeMap<C, Reading>,
}

impl<C> Default for Originals<C> {
    fn default() -> Self {
        Self { waiting: BTreeMap::new() }
    }
}

impl Reading {
    /// The message whose coming from its server moves it on.
    fn message(&self) -> Option<MessageId> {
        match self {
            Self::Disk { message, .. } | Self::Overtaken { message, .. } | Self::Server { message, .. } => {
                Some(*message)
            }
            Self::Downloaded => None,
        }
    }

    /// Where `composer`'s reading stands once the disk read `original`, if it still waits, and
    /// what the app is to do for it.
    fn read<C>(self, composer: C, original: Original) -> (Option<Self>, Option<Effect<C>>) {
        match self {
            // The disk wasn't asked: nothing it says is awaited.
            server @ Self::Server { .. } => (Some(server), None),
            _ if original.is_whole() => (None, Some(Effect::Start(composer, original))),
            Self::Disk { message, files } => {
                (Some(Self::Server { message, files, read: original }), Some(Effect::Download(message)))
            }
            Self::Overtaken { message, files } => {
                (Some(Self::Downloaded), Some(Effect::Read { composer, message, files }))
            }
            Self::Downloaded => (None, Some(Effect::Start(composer, original))),
        }
    }

    /// Where `composer`'s reading stands once its message came from its server, or won't (not
    /// `came`), if it still waits, and what the app is to do for it.
    fn downloaded<C>(self, composer: C, came: bool) -> (Option<Self>, Option<Effect<C>>) {
        match (self, came) {
            (Self::Disk { message, files }, true) => (Some(Self::Overtaken { message, files }), None),
            (Self::Server { message, files, .. }, true) => {
                (Some(Self::Downloaded), Some(Effect::Read { composer, message, files }))
            }
            (Self::Server { read, .. }, false) => (None, Some(Effect::Start(composer, read))),
            (unmoved, _) => (Some(unmoved), None),
        }
    }
}

impl<C: Copy + Ord> Originals<C> {
    /// Moves the composers on by `event`. What the app is to do for it, in order.
    pub(crate) fn step(&mut self, event: Event<C>) -> Vec<Effect<C>> {
        match event {
            Event::Open { composer, message, files } => {
                self.waiting.insert(composer, Reading::Disk { message, files });
                vec![Effect::Read { composer, message, files }]
            }
            Event::Read(composer, original) => self.moved(composer, |reading| reading.read(composer, original)),
            Event::Unreadable(composer) => {
                self.moved(composer, |_| (None, Some(Effect::Start(composer, Original::default()))))
            }
            Event::Downloaded { message, came } => {
                // In the order they opened.
                let waiting: Vec<C> = self
                    .waiting
                    .iter()
                    .filter(|(_, reading)| reading.message() == Some(message))
                    .map(|(&composer, _)| composer)
                    .collect();
                waiting
                    .into_iter()
                    .flat_map(|composer| self.moved(composer, |reading| reading.downloaded(composer, came)))
                    .collect()
            }
        }
    }

    /// Calls each message a composer starts from as `now` calls it: one that gave way to another
    /// comes from its server as that one (`MailStore::goes_on_as`).
    pub(crate) fn rename(&mut self, now: impl Fn(MessageId) -> MessageId) {
        for reading in self.waiting.values_mut() {
            match reading {
                Reading::Disk { message, .. }
                | Reading::Overtaken { message, .. }
                | Reading::Server { message, .. } => *message = now(*message),
                Reading::Downloaded => {}
            }
        }
    }

    /// Forgets the composers that no longer wait, by `waits`: those closed while they did.
    pub(crate) fn retain(&mut self, waits: impl Fn(C) -> bool) {
        self.waiting.retain(|&composer, _| waits(composer));
    }

    /// Moves `composer`'s reading on by `step`, when it waits. What the app is to do for it.
    fn moved(
        &mut self,
        composer: C,
        step: impl FnOnce(Reading) -> (Option<Reading>, Option<Effect<C>>),
    ) -> Vec<Effect<C>> {
        let Some(reading) = self.waiting.remove(&composer) else { return Vec::new() };
        let (next, effect) = step(reading);
        if let Some(next) = next {
            self.waiting.insert(composer, next);
        }
        effect.into_iter().collect()
    }
}

#[cfg(test)]
mod tests;
