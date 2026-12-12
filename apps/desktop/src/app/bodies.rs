//! The bodies the reader shows, as it shows them: each message's [`Document`] and its pictures.
//!
//! A body is read from the disk when its message is shown; one that isn't there downloads from its
//! server ([`App::body_missing`](super::App::body_missing)), and when its server can't give it, the
//! reader says why until the person tries again or it is no longer shown. One up to
//! [`READ_AT_ONCE`] long is turned into its document on the frame it arrives, about a millisecond's
//! work; a longer one on a worker, so no body holds up a frame. Pictures decode on Rune's image
//! workers, within [`PICTURE_LIMITS`]. Those on the web are fetched only once the person allows
//! them for their message, [`FETCHED_AT_ONCE`] at a time. What the reader stops showing is let go,
//! except for the last [`KEPT`] messages shown, so going back to one of them is instant.
//!
//! The assistant's chat reads bodies the same way, for the mail a question is about: those are
//! read for their words alone, no picture asked for, and let go once it has them.
//!
//! A message's body never changes once it is in the store (mail is sent once), so each one is
//! read only once while it is kept.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::document::{Document, Href, ImageSource, SourceId};
use ore_core::{Body, InlineImage, MessageId, Unsubscribe};
use ore_feature_reader::{self as reader, Picture, Reading};
use ore_mime::document::of_body;
use ore_net::{Fetch, FetchError};
use rune::{Image, ImageCache, ImageLimits};

use super::App;
use super::disk::Disk;
use super::wake::Wake;
use super::workers::Workers;

/// The longest body read on the frame its message opens, in bytes.
const READ_AT_ONCE: usize = 64 * 1024;

/// How many messages keep their documents and pictures once the reader no longer shows them.
const KEPT: usize = 8;

/// The most pictures fetched from the web at once.
const FETCHED_AT_ONCE: usize = 4;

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
    stage: Stage,
    /// The pictures the message carries for its page to show, once its body came.
    images: Vec<InlineImage>,
    /// How to leave the list the message came from, once its body came and names one.
    unsubscribe: Option<Unsubscribe>,
    /// Each picture asked for so far.
    pictures: HashMap<SourceId, Slot>,
}

/// How far a body has come.
enum Stage {
    /// Asked of the disk.
    Fetching,
    /// None was saved: asked of its server.
    Downloading,
    /// Being turned into its document on a worker.
    Parsing,
    Read(Document),
    /// None was saved and none is on a server Ore reaches, or it couldn't be read.
    Unavailable,
    /// Its server couldn't give it, for this reason.
    Failed(String),
}

/// What brings pictures in: Rune's image cache decodes them, the fetcher gets those on the web.
struct Loader {
    images: ImageCache,
    fetcher: Workers<WebPicture, Fetched>,
}

/// A picture on the web to fetch: picture `source` of `message`, at `href`.
struct WebPicture {
    message: MessageId,
    source: SourceId,
    href: Href,
}

/// A picture fetched, or why it wasn't.
struct Fetched {
    message: MessageId,
    source: SourceId,
    bytes: Result<Vec<u8>, FetchError>,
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
    /// Bodies whose pictures on the web come through `web`, waking the window through `wake`
    /// when work on other threads finishes.
    pub(crate) fn new(web: Arc<dyn Fetch>, wake: Wake) -> Self {
        let (read_out, read_in) = mpsc::channel();
        Self {
            kept: HashMap::new(),
            recent: VecDeque::new(),
            loader: Loader { images: ImageCache::new(wake.waker()), fetcher: fetcher(web, wake.clone()) },
            read_out,
            read_in,
            wake,
        }
    }

    /// How far `message`'s body has come.
    pub(crate) fn reading(&self, message: MessageId) -> Reading<'_> {
        match self.kept.get(&message).map(|kept| &kept.stage) {
            Some(Stage::Read(document)) => Reading::Read(document),
            Some(Stage::Unavailable) => Reading::Unavailable,
            Some(Stage::Failed(why)) => Reading::Failed(why),
            Some(Stage::Fetching | Stage::Downloading | Stage::Parsing) | None => Reading::Pending,
        }
    }

    /// How to leave the list `message` came from, once its body came and names one.
    pub(crate) fn unsubscribe(&self, message: MessageId) -> Option<&Unsubscribe> {
        self.kept.get(&message)?.unsubscribe.as_ref()
    }

    /// How far picture `source` of `message` has come.
    pub(crate) fn picture(&self, message: MessageId, source: SourceId) -> Picture<'_> {
        match self.kept.get(&message).and_then(|kept| kept.pictures.get(&source)) {
            Some(Slot::Fetching) | None => Picture::Pending,
            Some(Slot::Decoding(image) | Slot::Decoded(image)) => Picture::Loaded(image),
            Some(Slot::Missing) => Picture::Unavailable,
        }
    }

    /// Whether `message`'s body is kept: shown, or shown lately.
    pub(crate) fn keeps(&self, message: MessageId) -> bool {
        self.kept.contains_key(&message)
    }

    /// Whether everything asked for has come: every body read, every picture fetched and decoded.
    pub(crate) fn is_settled(&self) -> bool {
        self.kept.values().all(|kept| {
            matches!(kept.stage, Stage::Read(_) | Stage::Unavailable | Stage::Failed(_))
                && kept.pictures.values().all(|slot| matches!(slot, Slot::Decoded(_) | Slot::Missing))
        })
    }

    /// Brings the bodies of the `shown` messages up to date, and those of the messages `read`
    /// for their words alone: takes in what workers finished, asks the disk for each body not
    /// kept, loads the pictures of those shown and read (from the web only where `allows_web`
    /// says so), and lets go of what is no longer kept. True when anything the reader draws
    /// changed.
    pub(crate) fn refresh(
        &mut self,
        disk: &mut Disk,
        shown: &[MessageId],
        read: &[MessageId],
        allows_web: impl Fn(MessageId) -> bool,
    ) -> bool {
        let mut changed = self.take_finished();
        for &message in shown {
            self.remember(message);
            self.ask(disk, message);
            changed |= self.load_pictures(message, allows_web(message));
        }
        for &message in read {
            self.ask(disk, message);
        }
        self.let_go(|message| shown.contains(&message) || read.contains(&message));
        changed
    }

    /// Asks `disk` for `message`'s body, unless it is kept or on its way.
    fn ask(&mut self, disk: &mut Disk, message: MessageId) {
        if let Entry::Vacant(unasked) = self.kept.entry(message) {
            disk.body(message);
            unasked.insert(Kept {
                stage: Stage::Fetching,
                images: Vec::new(),
                unsubscribe: None,
                pictures: HashMap::new(),
            });
        }
    }

    /// `message`'s body came from the disk: `None` when it has none. It is read here when short,
    /// else on a worker. True when that changed what the reader draws.
    pub(crate) fn arrived(&mut self, message: MessageId, body: Option<Body>) -> bool {
        // Let go of meanwhile, or asked for twice in between and come already.
        if !self.is_at(message, |stage| matches!(stage, Stage::Fetching)) {
            return false;
        }
        self.settle(message, body)
    }

    /// `message`'s body, not on the disk, is on its way from its server.
    pub(crate) fn downloading(&mut self, message: MessageId) -> bool {
        if let Some(kept) = self.kept.get_mut(&message)
            && matches!(kept.stage, Stage::Fetching)
        {
            kept.stage = Stage::Downloading;
        }
        false
    }

    /// `message`'s body came from its server, or why it didn't. True when that changed what the
    /// reader draws.
    pub(crate) fn downloaded(&mut self, message: MessageId, body: Result<Body, String>) -> bool {
        // Not shown since, or downloaded ahead of being shown.
        if !self.is_at(message, |stage| matches!(stage, Stage::Fetching | Stage::Downloading)) {
            return false;
        }
        match body {
            Ok(body) => self.settle(message, Some(body)),
            Err(why) => {
                if let Some(kept) = self.kept.get_mut(&message) {
                    kept.stage = Stage::Failed(why);
                }
                true
            }
        }
    }

    /// Forgets `message`'s body, so the next [`refresh`](Self::refresh) that shows it reads it
    /// afresh: the person asked to try again after its server couldn't give it.
    pub(crate) fn forget(&mut self, message: MessageId) {
        self.kept.remove(&message);
        self.loader.fetcher.drop_waiting(|job| job.message == message);
    }

    /// Whether `message`'s body is kept, at a stage `at` accepts.
    fn is_at(&self, message: MessageId, at: impl Fn(&Stage) -> bool) -> bool {
        self.kept.get(&message).is_some_and(|kept| at(&kept.stage))
    }

    /// Takes `body`, `message`'s body come at last (`None` when it has none to be had): read here
    /// when short, else on a worker. True when that changed what the reader draws.
    fn settle(&mut self, message: MessageId, body: Option<Body>) -> bool {
        let (stage, images, unsubscribe) = match body {
            Some(mut body) => {
                let images = std::mem::take(&mut body.images);
                let unsubscribe = body.unsubscribe.take();
                (self.read(message, body), images, unsubscribe)
            }
            None => (Stage::Unavailable, Vec::new(), None),
        };
        let shows = !matches!(stage, Stage::Parsing);
        if let Some(kept) = self.kept.get_mut(&message) {
            *kept = Kept { stage, images, unsubscribe, pictures: HashMap::new() };
        }
        shows
    }

    /// Takes in the bodies read and the pictures fetched since the last look. True when one
    /// changed what the reader draws.
    fn take_finished(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ReadBody { message, document }) = self.read_in.try_recv() {
            if let Some(kept) = self.kept.get_mut(&message)
                && matches!(kept.stage, Stage::Parsing)
            {
                kept.stage = Stage::Read(document);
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

    /// Turns `body` into its document: here when it is short, else on a worker.
    fn read(&self, message: MessageId, body: Body) -> Stage {
        let body = Arc::new(body);
        if body.content().len() > READ_AT_ONCE && self.read_on_worker(message, body.clone()) {
            return Stage::Parsing;
        }
        // Short, or with no thread to read it on: read here rather than not at all.
        Stage::Read(of_body(&body))
    }

    /// Reads `body` on a worker, sending its document back; false when no worker could start.
    fn read_on_worker(&self, message: MessageId, body: Arc<Body>) -> bool {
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
    fn load_pictures(&mut self, message: MessageId, allows_web: bool) -> bool {
        let Some(Kept { stage: Stage::Read(document), images, pictures, .. }) = self.kept.get_mut(&message) else {
            return false;
        };
        let mut changed = false;
        for (id, source) in document.sources_with_ids() {
            let slot = match pictures.entry(id) {
                Entry::Occupied(asked) => asked.into_mut(),
                Entry::Vacant(unasked) => {
                    let Some(slot) = self.loader.ask(images, message, id, source, allows_web) else { continue };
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

    /// Lets go of every body neither `wanted` nor shown lately, with the fetches of its pictures
    /// still waiting. One its server couldn't give is let go once not wanted, so that showing it
    /// again tries again.
    fn let_go(&mut self, wanted: impl Fn(MessageId) -> bool) {
        let (recent, fetcher) = (&self.recent, &self.loader.fetcher);
        self.kept.retain(|message, kept| {
            let failed = matches!(kept.stage, Stage::Failed(_));
            let keep = wanted(*message) || (recent.contains(message) && !failed);
            if !keep {
                fetcher.drop_waiting(|job| job.message == *message);
            }
            keep
        });
    }
}

impl App {
    /// Reads the bodies the reader shows and loads their pictures, and reads those the
    /// assistant's requests wait for, a few at a time until none that came is left unread.
    pub(crate) fn refresh_bodies(&mut self) -> bool {
        let shown = reader::shown(self);
        let from_web: HashSet<MessageId> =
            shown.iter().copied().filter(|&message| reader::loads_remote_images(self, message)).collect();
        let mut changed = false;
        loop {
            let read = self.read_for_assistant();
            changed |= self.bodies.refresh(&mut self.disk, &shown, &read, |message| from_web.contains(&message));
            if !self.take_read_for_assistant() {
                return changed;
            }
        }
    }
}

/// Workers fetching pictures from `web`, waking the window through `wake` with each.
fn fetcher(web: Arc<dyn Fetch>, wake: Wake) -> Workers<WebPicture, Fetched> {
    Workers::new("ore-fetch-picture", FETCHED_AT_ONCE, wake, move |job: WebPicture| Fetched {
        bytes: web.picture(job.href.as_str()),
        message: job.message,
        source: job.source,
    })
}

impl Loader {
    /// The slot of picture `id` of `message`, from `source`; `None` while a picture on the web
    /// waits for the person to allow it. `images` are those the message carries.
    fn ask(
        &self,
        images: &[InlineImage],
        message: MessageId,
        id: SourceId,
        source: &ImageSource,
        allows_web: bool,
    ) -> Option<Slot> {
        let slot = match source {
            ImageSource::Attached(content_id) => match images.iter().find(|part| part.content_id == *content_id) {
                Some(part) => self.decode(part.data.clone()),
                None => Slot::Missing,
            },
            ImageSource::Embedded { data, .. } => self.decode(data.clone()),
            ImageSource::Remote(href) if allows_web => {
                if self.fetcher.ask(WebPicture { message, source: id, href: href.clone() }).is_ok() {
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

#[cfg(test)]
mod conformance_tests;
#[cfg(test)]
mod designed_tests;
#[cfg(test)]
mod tests;
