//! The bodies the reader shows, as it shows them: each message's [`Document`] and its pictures.
//!
//! A body up to [`READ_AT_ONCE`] long is read on the frame its message opens, about a
//! millisecond's work. A longer one is read on a worker while its preview shows, so no body holds
//! up a frame. Pictures decode on Rune's image workers, within [`PICTURE_LIMITS`]. Those on the
//! web are fetched only once the person allows them for their message, a few at a time
//! ([`fetch`]). What the reader stops showing is let go, except for the last [`KEPT`] messages
//! shown, so going back to one of them is instant.
//!
//! A message's body never changes once it is in the store (mail is sent once), so each one is
//! read only once while it is kept.

mod fetch;

use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};

use ore_core::document::{Document, ImageSource, SourceId};
use ore_core::{Body, MailStore, MessageId};
use ore_feature_reader::Picture;
use ore_mime::document::of_body;
use ore_net::Fetch;
use rune::{Image, ImageCache, ImageLimits, Waker};

use fetch::{Fetcher, Job};

/// The longest body read on the frame its message opens, in bytes.
const READ_AT_ONCE: usize = 64 * 1024;

/// How many messages keep their documents and pictures once the reader no longer shows them.
const KEPT: usize = 8;

/// The largest picture decoded: 4096 pixels a side, 16 million in all (64 MB as RGBA). Larger
/// ones show their words instead.
const PICTURE_LIMITS: ImageLimits = ImageLimits::new().with_max_side(4096).with_max_pixels(4096 * 4096);

pub(crate) struct Bodies {
    kept: HashMap<MessageId, Kept>,
    /// The messages shown last, the latest first.
    recent: VecDeque<MessageId>,
    loader: Loader,
    /// Where workers send the bodies they read, and where those come in.
    read_out: Sender<ReadBody>,
    read_in: Receiver<ReadBody>,
    wake: Wake,
}

/// A body read on a worker.
struct ReadBody {
    message: MessageId,
    document: Document,
}

/// What is kept of one message's body.
struct Kept {
    reading: Reading,
    /// Each picture asked for so far.
    pictures: HashMap<SourceId, Slot>,
}

/// How far reading a body has come.
enum Reading {
    /// On a worker.
    Underway,
    Done(Document),
}

/// What brings pictures in: Rune's image cache decodes them, the fetcher gets those on the web.
struct Loader {
    images: ImageCache,
    fetcher: Fetcher,
}

/// How far one picture has come.
enum Slot {
    /// On its way from the web.
    Fetching,
    /// Its bytes in hand, decoding.
    Decoding(Image),
    /// Decoded, or found to be something Ore can't draw (its [`Image::error`] says).
    Decoded(Image),
    /// Not to be had: the message has no such part, or the web didn't give it.
    Missing,
}

impl Bodies {
    /// Bodies whose pictures on the web come through `web`.
    pub(crate) fn new(web: Arc<dyn Fetch>) -> Self {
        let wake = Wake::default();
        let (read_out, read_in) = mpsc::channel();
        Self {
            kept: HashMap::new(),
            recent: VecDeque::new(),
            loader: Loader { images: ImageCache::new(wake.waker()), fetcher: Fetcher::new(web, wake.clone()) },
            read_out,
            read_in,
            wake,
        }
    }

    /// From now on, work finished on other threads wakes the window with `waker`.
    pub(crate) fn set_waker(&self, waker: Waker) {
        self.wake.set(waker);
    }

    /// `message`'s document, once it has been read.
    pub(crate) fn document(&self, message: MessageId) -> Option<&Document> {
        match &self.kept.get(&message)?.reading {
            Reading::Done(document) => Some(document),
            Reading::Underway => None,
        }
    }

    /// How far picture `source` of `message` has come.
    pub(crate) fn picture(&self, message: MessageId, source: SourceId) -> Picture<'_> {
        match self.kept.get(&message).and_then(|kept| kept.pictures.get(&source)) {
            Some(Slot::Fetching) | None => Picture::Pending,
            Some(Slot::Decoding(image) | Slot::Decoded(image)) => Picture::Loaded(image),
            Some(Slot::Missing) => Picture::Unavailable,
        }
    }

    /// Whether everything asked for has come: every body read, every picture fetched and decoded.
    pub(crate) fn is_settled(&self) -> bool {
        self.kept.values().all(|kept| {
            matches!(kept.reading, Reading::Done(_))
                && kept.pictures.values().all(|slot| matches!(slot, Slot::Decoded(_) | Slot::Missing))
        })
    }

    /// Brings the bodies of the `shown` messages up to date: takes in what workers finished, reads
    /// each body, loads its pictures (those on the web only where `allows_web` says so), and lets
    /// go of what is no longer kept. True when anything the reader draws changed.
    pub(crate) fn refresh(
        &mut self,
        store: &MailStore,
        shown: &[MessageId],
        allows_web: impl Fn(MessageId) -> bool,
    ) -> bool {
        let mut changed = self.take_finished();
        for &message in shown {
            self.remember(message);
            changed |= self.read(store, message);
            changed |= self.load_pictures(store, message, allows_web(message));
        }
        self.let_go(shown);
        changed
    }

    /// Takes in the bodies read and the pictures fetched since the last look. True when one
    /// changed what the reader draws.
    fn take_finished(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ReadBody { message, document }) = self.read_in.try_recv() {
            if let Some(kept) = self.kept.get_mut(&message) {
                kept.reading = Reading::Done(document);
                changed = true;
            }
        }
        for fetched in self.loader.fetcher.finished() {
            let slot = self.kept.get_mut(&fetched.message).and_then(|kept| kept.pictures.get_mut(&fetched.source));
            let Some(slot @ Slot::Fetching) = slot else { continue };
            // Bytes go on to decode, which looks the same as fetching; a failure shows the words.
            *slot = match fetched.bytes {
                Ok(bytes) => self.loader.decode(bytes),
                Err(_) => {
                    changed = true;
                    Slot::Missing
                }
            };
        }
        changed
    }

    /// Starts reading `message`'s body unless it is kept already: here when it is short, else on
    /// a worker. True when it was read here.
    fn read(&mut self, store: &MailStore, message: MessageId) -> bool {
        if self.kept.contains_key(&message) {
            return false;
        }
        let Some(body) = store.body(message) else { return false };
        if body.content().len() > READ_AT_ONCE && self.read_on_worker(message, body.clone()) {
            self.kept.insert(message, Kept { reading: Reading::Underway, pictures: HashMap::new() });
            return false;
        }
        // Short, or with no thread to read it on: read here rather than not at all.
        self.kept.insert(message, Kept { reading: Reading::Done(of_body(body)), pictures: HashMap::new() });
        true
    }

    /// Reads `body` on a worker, sending its document back; false when no worker could start.
    fn read_on_worker(&self, message: MessageId, body: Body) -> bool {
        let (done, wake) = (self.read_out.clone(), self.wake.clone());
        let work = move || {
            // Sending fails only once the app has gone, and with it anyone to wake.
            if done.send(ReadBody { message, document: of_body(&body) }).is_ok() {
                wake.wake();
            }
        };
        rune::task::spawn("ore-read-body", work).is_ok()
    }

    /// Asks for each picture of `message`'s document not asked for yet, those on the web only
    /// when `allows_web`, and notes those that finished decoding. True when one changed how it
    /// is drawn.
    fn load_pictures(&mut self, store: &MailStore, message: MessageId, allows_web: bool) -> bool {
        let Some(Kept { reading: Reading::Done(document), pictures }) = self.kept.get_mut(&message) else {
            return false;
        };
        let mut changed = false;
        for (id, source) in document.sources_with_ids() {
            let slot = match pictures.entry(id) {
                Entry::Occupied(asked) => asked.into_mut(),
                Entry::Vacant(unasked) => {
                    let Some(slot) = self.loader.ask(store, message, id, source, allows_web) else { continue };
                    changed |= matches!(slot, Slot::Missing);
                    unasked.insert(slot)
                }
            };
            changed |= slot.settle();
        }
        changed
    }

    /// Puts `message` first among the messages shown last.
    fn remember(&mut self, message: MessageId) {
        if self.recent.front() == Some(&message) {
            return;
        }
        self.recent.retain(|recent| *recent != message);
        self.recent.push_front(message);
        self.recent.truncate(KEPT);
    }

    /// Lets go of every body neither `shown` nor shown lately, with the fetches of its pictures
    /// still waiting.
    fn let_go(&mut self, shown: &[MessageId]) {
        let (recent, fetcher) = (&self.recent, &self.loader.fetcher);
        self.kept.retain(|message, _| {
            let keep = shown.contains(message) || recent.contains(message);
            if !keep {
                fetcher.forget(*message);
            }
            keep
        });
    }
}

impl Loader {
    /// The slot of picture `id` of `message`, from `source`; `None` while a picture on the web
    /// waits for the person to allow it.
    fn ask(
        &self,
        store: &MailStore,
        message: MessageId,
        id: SourceId,
        source: &ImageSource,
        allows_web: bool,
    ) -> Option<Slot> {
        let slot = match source {
            ImageSource::Attached(content_id) => match store.body(message).and_then(|body| body.image(content_id)) {
                Some(part) => self.decode(part.data.clone()),
                None => Slot::Missing,
            },
            ImageSource::Embedded { data, .. } => self.decode(data.clone()),
            ImageSource::Remote(href) if allows_web => {
                if self.fetcher.fetch(Job { message, source: id, href: href.clone() }) {
                    Slot::Fetching
                } else {
                    Slot::Missing
                }
            }
            ImageSource::Remote(_) => return None,
        };
        Some(slot)
    }

    /// A picture's bytes, decoding.
    fn decode(&self, bytes: impl Into<Arc<[u8]>>) -> Slot {
        Slot::Decoding(self.images.load_with_limits(bytes, PICTURE_LIMITS))
    }
}

impl Slot {
    /// Done decoding, it is drawn, or its words are. True when that happened just now.
    fn settle(&mut self) -> bool {
        let Self::Decoding(image) = self else { return false };
        if !image.is_ready() && image.error().is_none() {
            return false;
        }
        *self = Self::Decoded(image.clone());
        true
    }
}

/// Wakes the window from another thread once the window has handed over its waker. Work can
/// start before then: until then it is the frames already coming that see what it finished.
#[derive(Clone, Default)]
struct Wake(Arc<OnceLock<Waker>>);

impl Wake {
    /// The window's waker. Only the first counts: a window keeps its waker.
    fn set(&self, waker: Waker) {
        self.0.get_or_init(|| waker);
    }

    fn wake(&self) {
        if let Some(waker) = self.0.get() {
            waker();
        }
    }

    /// This, as a waker to hand to Rune's own workers.
    fn waker(&self) -> Waker {
        let wake = self.clone();
        Arc::new(move || wake.wake())
    }
}

#[cfg(test)]
mod tests;
