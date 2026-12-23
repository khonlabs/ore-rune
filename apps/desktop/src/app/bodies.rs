//! The bodies the reader shows, as it shows them: each message's [`Document`] and its pictures.
//!
//! A body is read from the disk when its message is shown; one that isn't there downloads from its
//! server ([`App::body_missing`](super::App::body_missing)), and when its server can't give it, the
//! reader says why until the person tries again, the server that was out of reach is reached again
//! ([`Bodies::forget_failed`]), or it is no longer shown. One up to
//! [`READ_AT_ONCE`] long is turned into its document on the frame it arrives, about two milliseconds'
//! work; a longer one on a worker, so no body holds up a frame. Pictures decode on Rune's image
//! workers, one larger than [`PICTURE_LIMITS`] scaled down. Those on the web are fetched only once
//! the person allows them for their message, [`FETCHED_AT_ONCE`] at a time. What the reader stops
//! showing is let go, except for the last [`KEPT`] messages shown, so going back to one of them is
//! instant.
//!
//! The assistant's chat reads bodies the same way, for the mail a question is about: those are
//! read for their words alone, no picture asked for, and let go once it has them.
//!
//! What a composer's draft encloses, written in HTML, is read the same way into the page the
//! composer shows ([`enclosed`]), with the pictures it carries, and those on the web where the
//! person loads them unasked; it is let go once no composer shows it.
//!
//! The pictures the person sets among the words of what a composer writes decode the same way
//! ([`drafted`]), and are let go once no composer holds them.
//!
//! A message kept keeps its body too, and each picture's bytes as they came, for the web page that
//! shows it as its sender laid it out ([`super::web_pages`]); the pictures only that page names
//! load with the rest once it names them ([`Bodies::name_pictures`]).
//!
//! A message's body never changes once it is in the store (mail is sent once), so each one is
//! read only once while it is kept. One kept by an earlier Ore is shown so, while its server is
//! asked for the message again ([`App::body_here`](super::App::body_here)): what this Ore reads in
//! it takes its place where that says otherwise. The exception is a draft its server changes in
//! place: once it is there in another [version](DraftVersion), the store has forgotten what it
//! said, and the reader shows it as it was until it is read anew.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::document::{Document, Href, ImageSource, SourceId};
use ore_core::{Body, DraftVersion, InlineImage, MessageId, ServerError, Timestamp, Unsubscribe};
use ore_feature_composer::ComposerId;
use ore_feature_reader::{self as reader, Picture, Reading};
use ore_mime::document::of_body;
use ore_net::{Fetch, FetchError};
use ore_ui::format;
use rune::{Image, ImageCache, ImageLimits, probe_raster};

use super::App;
use super::disk::Disk;
use super::wake::Wake;
use super::workers::Workers;
use enclosed::Enclosed;

mod drafted;
mod enclosed;

/// The longest body read on the frame its message opens, in bytes: about two milliseconds' work, of
/// the eight a frame has.
const READ_AT_ONCE: usize = 16 * 1024;

/// How many messages keep their documents and pictures once the reader no longer shows them.
const KEPT: usize = 8;

/// The most pictures fetched from the web at once.
const FETCHED_AT_ONCE: usize = 4;

/// The largest picture decoded at its own size: 4096 pixels a side, 16 million in all (64 MB as RGBA).
const PICTURE_LIMITS: ImageLimits = ImageLimits::new().with_max_side(4096).with_max_pixels(4096 * 4096);

/// How many pixels a side a larger one is decoded at: more than a message shows a picture at, however
/// dense its display.
const SCALED_TO: f32 = 2048.0;

/// The largest picture decoded so: any a camera takes, up to a medium format's. Larger ones show their
/// words instead, as a file of a few bytes can claim to be any size.
const LARGE_PICTURE_LIMITS: ImageLimits =
    PICTURE_LIMITS.with_max_source_side(16_384).with_max_source_pixels(120_000_000);

pub(crate) struct Bodies {
    kept: HashMap<MessageId, Kept>,
    /// The page each composer that shows one encloses.
    enclosed: HashMap<ComposerId, Enclosed>,
    /// The pictures set in what each composer writes, by Content-ID: few, so in a list.
    drafted: Vec<((ComposerId, String), Slot)>,
    /// The messages shown last, the latest first.
    recent: VecDeque<MessageId>,
    loader: Loader,
    /// Where workers send the bodies they read, and where those come in.
    read_out: Sender<ReadBody>,
    read_in: Receiver<ReadBody>,
    wake: Wake,
}

/// Whose page a body is: a message's, or what a composer's draft encloses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Of {
    Message(MessageId),
    Enclosure(ComposerId),
}

/// A body read on a worker.
struct ReadBody {
    of: Of,
    document: Document,
}

/// What is kept of one message's body.
struct Kept {
    stage: Stage,
    /// The version of the draft it was asked for as, when it is one its server changes in place.
    version: Option<DraftVersion>,
    /// The body, once it came: its HTML is what its web page is made from, and it has the pictures
    /// the message carries for its page to show.
    body: Option<Arc<Body>>,
    /// The pictures its web page names past those of its document, their ids after the
    /// document's.
    extra: Vec<ImageSource>,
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
    /// Read, of a draft that is in another version on its server now: shown so until that is read.
    Outdated(Document),
    /// [`Outdated`](Self::Outdated), and its server couldn't give what it says now, for this reason,
    /// as of then.
    Stale(Document, ServerError, Timestamp),
    /// None was saved and none is on a server Ore reaches, or it couldn't be read.
    Unavailable,
    /// Its server couldn't give it, for this reason, as of then.
    Failed(ServerError, Timestamp),
}

/// What brings pictures in: Rune's image cache decodes them, the fetcher gets those on the web.
struct Loader {
    images: ImageCache,
    fetcher: Workers<WebPicture, Fetched>,
}

/// A picture on the web to fetch: picture `source` of page `of`, at `href`.
struct WebPicture {
    of: Of,
    source: SourceId,
    href: Href,
}

/// A picture fetched, or why it wasn't.
struct Fetched {
    of: Of,
    source: SourceId,
    bytes: Result<Vec<u8>, FetchError>,
}

/// How far one picture has come.
enum Slot {
    /// On its way from the web.
    Fetching,
    /// Its bytes in hand, decoding.
    Decoding(Image, Arc<[u8]>),
    /// Decoded, or found to be something Ore can't draw (its [`Image::error`] says), its bytes
    /// as they came.
    Decoded(Image, Arc<[u8]>),
    /// Not to be had: the message has no such part, or the web didn't give it.
    Missing,
}

/// How far a picture's bytes have come, for a web page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PictureBytes<'a> {
    /// On their way, or waiting for the person to load pictures from the web.
    Coming,
    Here(&'a [u8]),
    /// Not to be had.
    Missing,
}

impl Bodies {
    /// Bodies whose pictures on the web come through `web`, waking the window through `wake`
    /// when work on other threads finishes.
    pub(crate) fn new(web: Arc<dyn Fetch>, wake: Wake) -> Self {
        let (read_out, read_in) = mpsc::channel();
        Self {
            kept: HashMap::new(),
            enclosed: HashMap::new(),
            drafted: Vec::new(),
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
            Some(Stage::Read(document) | Stage::Outdated(document) | Stage::Stale(document, ..)) => {
                Reading::Read(document)
            }
            Some(Stage::Unavailable) => Reading::Unavailable,
            Some(Stage::Failed(why, _)) => Reading::Failed(why),
            Some(Stage::Fetching | Stage::Downloading | Stage::Parsing) | None => Reading::Pending,
        }
    }

    /// How to leave the list `message` came from, once its body came and names one.
    pub(crate) fn unsubscribe(&self, message: MessageId) -> Option<&Unsubscribe> {
        self.kept.get(&message)?.body.as_ref()?.unsubscribe.as_ref()
    }

    /// How far picture `source` of `message` has come.
    pub(crate) fn picture(&self, message: MessageId, source: SourceId) -> Picture<'_> {
        Slot::shown(self.kept.get(&message).and_then(|kept| kept.pictures.get(&source)))
    }

    /// Whether `message`'s body is kept: shown, or shown lately.
    pub(crate) fn keeps(&self, message: MessageId) -> bool {
        self.kept.contains_key(&message)
    }

    /// `message`'s body and its document, once it is read and has HTML: what its web page is made
    /// from.
    pub(crate) fn page(&self, message: MessageId) -> Option<(&Arc<Body>, &Document)> {
        let kept = self.kept.get(&message)?;
        let (document, body) = (kept.stage.document()?, kept.body.as_ref()?);
        body.html.is_some().then_some((body, document))
    }

    /// Names `sources` the pictures of `message`'s web page, which start with its document's: the
    /// rest load with them from now on, their ids after the document's.
    pub(crate) fn name_pictures(&mut self, message: MessageId, sources: &[ImageSource]) {
        let Some(Kept { stage, extra, .. }) = self.kept.get_mut(&message) else { return };
        let Some(document) = stage.document() else { return };
        if let Some(rest) = sources.strip_prefix(document.sources()) {
            rest.clone_into(extra);
        }
    }

    /// How far the bytes of picture `id` of `message`'s web page have come.
    pub(crate) fn picture_bytes(&self, message: MessageId, id: SourceId) -> PictureBytes<'_> {
        match self.kept.get(&message).and_then(|kept| kept.pictures.get(&id)) {
            Some(Slot::Decoding(_, bytes) | Slot::Decoded(_, bytes)) => PictureBytes::Here(bytes),
            Some(Slot::Missing) => PictureBytes::Missing,
            Some(Slot::Fetching) | None => PictureBytes::Coming,
        }
    }

    /// Whether everything asked for has come: every body read, every picture fetched and decoded.
    pub(crate) fn is_settled(&self) -> bool {
        let settled = |pictures: &HashMap<SourceId, Slot>| {
            pictures.values().all(|slot| matches!(slot, Slot::Decoded(..) | Slot::Missing))
        };
        self.kept.values().all(|kept| {
            let stands =
                matches!(kept.stage, Stage::Read(_) | Stage::Stale(..) | Stage::Unavailable | Stage::Failed(..));
            stands && settled(&kept.pictures)
        }) && self.enclosed.values().all(|enclosed| enclosed.is_settled(settled))
            && self.drafted.iter().all(|(_, slot)| matches!(slot, Slot::Decoded(..) | Slot::Missing))
    }

    /// Brings the bodies of the `shown` messages up to date, and those of the messages `read`
    /// for their words alone: takes in what workers finished, asks the disk for each body not
    /// kept as the `version` its message is in now, loads the pictures of those shown and read
    /// (from the web only where `allows_web` says so), and lets go of what is no longer kept. True
    /// when anything the reader draws changed.
    pub(crate) fn refresh(
        &mut self,
        disk: &mut Disk,
        shown: &[MessageId],
        read: &[MessageId],
        version: impl Fn(MessageId) -> Option<DraftVersion>,
        allows_web: impl Fn(MessageId) -> bool,
    ) -> bool {
        let mut changed = self.take_finished();
        for &message in shown {
            self.remember(message);
            self.ask(disk, message, version(message));
            changed |= self.load_pictures(message, allows_web(message));
        }
        for &message in read {
            self.ask(disk, message, version(message));
        }
        self.let_go(|message| shown.contains(&message) || read.contains(&message));
        changed
    }

    /// Asks `disk` for `message`'s body, unless it is kept or on its way as the `version` it is now.
    fn ask(&mut self, disk: &mut Disk, message: MessageId, version: Option<DraftVersion>) {
        match self.kept.entry(message) {
            Entry::Vacant(unasked) => {
                unasked.insert(Kept::new(Stage::Fetching, version, None));
            }
            Entry::Occupied(mut kept) if kept.get().version != version => kept.get_mut().outdate(version),
            Entry::Occupied(_) => return,
        }
        disk.body(message);
    }

    /// `message`'s body came from the disk: `None` when it has none. It is read here when short,
    /// else on a worker. True when that changed what the reader draws.
    pub(crate) fn arrived(&mut self, message: MessageId, body: Option<Body>) -> bool {
        let awaits = |kept: &Kept| matches!(kept.stage, Stage::Fetching | Stage::Outdated(_));
        // Let go of meanwhile, or asked for twice in between and come already.
        if !self.kept.get(&message).is_some_and(awaits) {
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
    pub(crate) fn downloaded(&mut self, message: MessageId, body: Result<Body, ServerError>) -> bool {
        // Not shown since, or downloaded ahead of being shown.
        let Some(kept) = self.kept.get_mut(&message) else { return false };
        match (&mut kept.stage, body) {
            (Stage::Fetching | Stage::Downloading, Ok(body)) => self.settle(message, Some(body)),
            (Stage::Fetching | Stage::Downloading, Err(why)) => {
                kept.stage = Stage::Failed(why, format::now());
                true
            }
            // Read again, as an earlier Ore made something else of it, or its server has changed it.
            (Stage::Read(_) | Stage::Outdated(_) | Stage::Stale(..), Ok(body))
                if kept.body.as_deref() != Some(&body) =>
            {
                self.settle(message, Some(body))
            }
            // Only how it stands there changed.
            (Stage::Outdated(document) | Stage::Stale(document, ..), Ok(_)) => {
                kept.stage = Stage::Read(std::mem::take(document));
                false
            }
            (Stage::Outdated(document), Err(why)) => {
                kept.stage = Stage::Stale(std::mem::take(document), why, format::now());
                false
            }
            _ => false,
        }
    }

    /// Forgets `message`'s body, so the next [`refresh`](Self::refresh) that shows it reads it
    /// afresh: the person asked to try again after its server couldn't give it.
    pub(crate) fn forget(&mut self, message: MessageId) {
        self.kept.remove(&message);
        self.loader.fetcher.drop_waiting(|job| job.of == Of::Message(message));
    }

    /// Forgets the body of each message that `now` calls another, having given way to it: that one's
    /// is read as its own, and nothing more comes for the one gone.
    pub(crate) fn follow_successors(&mut self, now: impl Fn(MessageId) -> MessageId) {
        let gone: Vec<MessageId> = self.kept.keys().copied().filter(|&message| now(message) != message).collect();
        for message in gone {
            self.forget(message);
        }
    }

    /// Asks again, as each is shown, for the bodies their server couldn't give that `may_come` says
    /// it may now, told why it couldn't and when: the server is in reach again, or its account
    /// signed in. What is shown of an earlier version stays until then. True when there was any.
    pub(crate) fn forget_failed(&mut self, may_come: impl Fn(MessageId, &ServerError, Timestamp) -> bool) -> bool {
        let mut failed = Vec::new();
        let mut stale = false;
        for (&message, kept) in &mut self.kept {
            match &kept.stage {
                Stage::Failed(why, at) if may_come(message, why, *at) => failed.push(message),
                Stage::Stale(_, why, at) if may_come(message, why, *at) => {
                    // Not the version its message is in: that is asked for.
                    kept.version = None;
                    stale = true;
                }
                _ => {}
            }
        }
        for &message in &failed {
            self.forget(message);
        }
        stale || !failed.is_empty()
    }

    /// Takes `body`, `message`'s body come at last (`None` when it has none to be had): read here
    /// when short, else on a worker. True when that changed what the reader draws.
    fn settle(&mut self, message: MessageId, body: Option<Body>) -> bool {
        let body = body.map(Arc::new);
        let stage = body.as_ref().map_or(Stage::Unavailable, |body| self.read(message, body));
        let shows = !matches!(stage, Stage::Parsing);
        if let Some(kept) = self.kept.get_mut(&message) {
            *kept = Kept::new(stage, kept.version.take(), body);
        }
        shows
    }

    /// Takes in the bodies read and the pictures fetched since the last look. True when one
    /// changed what the reader draws.
    fn take_finished(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ReadBody { of, document }) = self.read_in.try_recv() {
            changed |= match of {
                Of::Message(message) => match self.kept.get_mut(&message) {
                    Some(kept) if matches!(kept.stage, Stage::Parsing) => {
                        kept.stage = Stage::Read(document);
                        true
                    }
                    _ => false,
                },
                Of::Enclosure(composer) => self.enclosed.get_mut(&composer).is_some_and(|e| e.read(document)),
            };
        }
        for fetched in self.loader.fetcher.finished() {
            let pictures = match fetched.of {
                Of::Message(message) => self.kept.get_mut(&message).map(|kept| &mut kept.pictures),
                Of::Enclosure(composer) => self.enclosed.get_mut(&composer).map(Enclosed::pictures_mut),
            };
            let slot = pictures.and_then(|pictures| pictures.get_mut(&fetched.source));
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
    fn read(&self, message: MessageId, body: &Arc<Body>) -> Stage {
        if body.content().len() > READ_AT_ONCE && self.read_on_worker(Of::Message(message), body.clone(), of_body) {
            return Stage::Parsing;
        }
        // Short, or with no thread to read it on: read here rather than not at all.
        Stage::Read(of_body(body))
    }

    /// Reads `source` into page `of`'s document with `reading` on a worker, sending it back;
    /// false when no worker could start.
    fn read_on_worker<T: Send + Sync + ?Sized + 'static>(
        &self,
        of: Of,
        source: Arc<T>,
        reading: fn(&T) -> Document,
    ) -> bool {
        let (done, wake) = (self.read_out.clone(), self.wake.clone());
        let work = move || {
            // Sending fails only once the app has gone, and with it anyone to wake.
            if done.send(ReadBody { of, document: reading(&source) }).is_ok() {
                wake.wake();
            }
        };
        rune::task::spawn("ore-read-body", work).is_ok()
    }

    /// Asks for each picture of `message`'s document and its web page not asked for yet, those on
    /// the web only when `allows_web`, and notes those that finished decoding. True when one
    /// changed how it is drawn.
    fn load_pictures(&mut self, message: MessageId, allows_web: bool) -> bool {
        let Some(Kept { stage, body, extra, pictures, .. }) = self.kept.get_mut(&message) else { return false };
        let Some(document) = stage.document() else { return false };
        let images = body.as_ref().map_or(&[][..], |body| &body.images);
        let mut changed = false;
        for (id, source) in (0..).map(SourceId).zip(document.sources().iter().chain(extra.iter())) {
            let slot = match pictures.entry(id) {
                Entry::Occupied(asked) => asked.into_mut(),
                Entry::Vacant(unasked) => {
                    let Some(slot) = self.loader.ask(images, Of::Message(message), id, source, allows_web) else {
                        continue;
                    };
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
    /// still waiting. One its server couldn't give, or not as it is there now, is let go once not
    /// wanted, so that showing it again tries again.
    fn let_go(&mut self, wanted: impl Fn(MessageId) -> bool) {
        let (recent, fetcher) = (&self.recent, &self.loader.fetcher);
        self.kept.retain(|message, kept| {
            let failed = matches!(kept.stage, Stage::Failed(..) | Stage::Stale(..));
            let keep = wanted(*message) || (recent.contains(message) && !failed);
            if !keep {
                fetcher.drop_waiting(|job| job.of == Of::Message(*message));
            }
            keep
        });
    }
}

impl Kept {
    /// `body`, of the draft in `version` where it is one, come so far as `stage` says, none of its
    /// pictures asked for yet.
    fn new(stage: Stage, version: Option<DraftVersion>, body: Option<Arc<Body>>) -> Self {
        Self { stage, version, body, extra: Vec::new(), pictures: HashMap::new() }
    }

    /// Its message is in `version` now, asked of the disk again: what was read of it stays shown.
    fn outdate(&mut self, version: Option<DraftVersion>) {
        self.version = version;
        self.stage = match std::mem::replace(&mut self.stage, Stage::Fetching) {
            Stage::Read(document) | Stage::Outdated(document) | Stage::Stale(document, ..) => Stage::Outdated(document),
            Stage::Fetching | Stage::Downloading | Stage::Parsing | Stage::Unavailable | Stage::Failed(..) => {
                Stage::Fetching
            }
        };
    }
}

impl Stage {
    /// The document read, of what its message says now or said before.
    fn document(&self) -> Option<&Document> {
        match self {
            Self::Read(document) | Self::Outdated(document) | Self::Stale(document, ..) => Some(document),
            Self::Fetching | Self::Downloading | Self::Parsing | Self::Unavailable | Self::Failed(..) => None,
        }
    }
}

impl App {
    /// Reads the bodies the reader shows and loads their pictures, and reads those the
    /// assistant's requests wait for, a few at a time until none that came is left unread; then
    /// the pages the composers enclose, their pictures on the web loaded where the person loads
    /// them unasked; and the pictures set in what the composers write.
    pub(crate) fn refresh_bodies(&mut self) -> bool {
        let shown = reader::shown(self);
        let from_web: HashSet<MessageId> =
            shown.iter().copied().filter(|&message| reader::loads_remote_images(self, message)).collect();
        let mut changed = false;
        loop {
            let read = self.read_for_assistant();
            let version = |message| self.store.server_copy(message)?.version.clone();
            let allows_web = |message| from_web.contains(&message);
            changed |= self.bodies.refresh(&mut self.disk, &shown, &read, version, allows_web);
            if !self.take_read_for_assistant() {
                break;
            }
        }
        let from_web = self.choices.remote_content.loads_unasked(false);
        changed
            | self.bodies.refresh_enclosed(self.dock.enclosures(), from_web)
            | self.bodies.refresh_drafted(self.dock.pictures())
    }
}

/// Workers fetching pictures from `web`, waking the window through `wake` with each.
fn fetcher(web: Arc<dyn Fetch>, wake: Wake) -> Workers<WebPicture, Fetched> {
    Workers::new("ore-fetch-picture", FETCHED_AT_ONCE, wake, move |job: WebPicture| Fetched {
        bytes: web.picture(job.href.as_str()),
        of: job.of,
        source: job.source,
    })
}

impl Loader {
    /// The slot of picture `id` of page `of`, from `source`; `None` while a picture on the web
    /// waits for the person to allow it. `images` are those the page carries.
    fn ask(
        &self,
        images: &[InlineImage],
        of: Of,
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
                if self.fetcher.ask(WebPicture { of, source: id, href: href.clone() }).is_ok() {
                    Slot::Fetching
                } else {
                    Slot::Missing
                }
            }
            ImageSource::Remote(_) => return None,
        };
        Some(slot)
    }

    /// A picture's bytes, decoding: at its own size, moving if it moves, or scaled down where that is more
    /// than is drawn, as a photograph's is.
    fn decode(&self, bytes: impl Into<Arc<[u8]>>) -> Slot {
        let bytes = bytes.into();
        let is_large =
            probe_raster(&bytes, PICTURE_LIMITS).is_err() && probe_raster(&bytes, LARGE_PICTURE_LIMITS).is_ok();
        let image = if is_large {
            self.images.load_scaled_with_limits(bytes.clone(), SCALED_TO, 1.0, LARGE_PICTURE_LIMITS)
        } else {
            self.images.load_with_limits(bytes.clone(), PICTURE_LIMITS)
        };
        Slot::Decoding(image, bytes)
    }
}

impl Slot {
    /// How far the picture in `slot` has come, as a page draws it: one not asked for is on its way.
    fn shown(slot: Option<&Self>) -> Picture<'_> {
        match slot {
            Some(Self::Fetching) | None => Picture::Pending,
            Some(Self::Decoding(image, _) | Self::Decoded(image, _)) => Picture::Loaded(image),
            Some(Self::Missing) => Picture::Unavailable,
        }
    }

    /// Done decoding, it is drawn, or its words are. True when that happened just now.
    fn settle(&mut self) -> bool {
        let Self::Decoding(image, bytes) = self else { return false };
        if !image.is_ready() && image.error().is_none() {
            return false;
        }
        *self = Self::Decoded(image.clone(), bytes.clone());
        true
    }
}

#[cfg(test)]
mod conformance_tests;
#[cfg(test)]
mod designed_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod tests;
