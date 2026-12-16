//! The logos faces show, as the window shows them. Each poll the window says whose faces it
//! shows ([`Avatars::show`]): for each sender writing from a company's domain
//! ([`MailStore::logo_domain`](ore_core::MailStore::logo_domain)), what Ore knows of the domain's
//! logo moves on ([`avatar::step`]) by what is wanted, what the disk recalls and what the web
//! answers, and each logo is decoded to draw.
//!
//! A domain not seen this run is recalled from the disk first. One the disk has nothing fresh
//! for is asked of the web ([`LogoSource`]), [`FETCHED_AT_ONCE`] at a time. A logo the web gives
//! is decoded on the worker that fetched it, and taken only as a picture Ore draws at least
//! [`LEGIBLE_PIXELS`] across; anything less is no logo. What the web said goes to the disk for
//! the next run. Logos are a few kilobytes each, and stay decoded for the run.

mod sources;

use std::collections::HashMap;
use std::sync::Arc;

use ore_core::Timestamp;
use ore_core::avatar::{self, Answer, Effect, Event, Kept, LEGIBLE_PIXELS, Logos};
use ore_feature_autopilot as autopilot;
use ore_feature_home as home;
use ore_feature_message_list as message_list;
use ore_feature_overview as overview;
use ore_feature_reader as reader;
use ore_feature_sidebar as sidebar;
use ore_feature_workspace::Shows;
use ore_ui::format;
use rune::{Image, ImageCache, ImageLimits};

use super::App;
use super::disk::Disk;
use super::wake::Wake;
use super::workers::Workers;

pub(crate) use sources::{DemoLogos, LogoSource, WebLogos};

/// The most logos fetched from the web at once.
const FETCHED_AT_ONCE: usize = 4;

/// The largest logo decoded: favicons come at 128 pixels, and a face draws at a quarter of that.
/// One animated shows its first frame.
const LOGO_LIMITS: ImageLimits =
    ImageLimits::new().with_max_side(1024).with_max_pixels(1024 * 1024).with_first_frame_only(true);

pub(crate) struct Avatars {
    logos: Logos,
    /// The logo of each domain that has one, decoding or decoded.
    pictures: HashMap<String, Picture>,
    images: Arc<ImageCache>,
    fetcher: Workers<String, Fetched>,
}

/// A logo decoding, or decoded, from `bytes`.
struct Picture {
    bytes: Arc<[u8]>,
    image: Image,
    /// Whether it finished decoding, as the window last looked: it is drawn only then.
    ready: bool,
}

/// What the web said of a domain's logo, a logo decoded already.
struct Fetched {
    domain: String,
    answer: Answer,
    /// The logo the answer gives, decoded on the worker. Held until the window loads the same
    /// bytes, so they decode once.
    decoded: Option<Image>,
}

impl Avatars {
    /// Faces whose logos come from `source`, waking the window through `wake` as they do.
    pub(crate) fn new(source: Arc<dyn LogoSource>, wake: Wake) -> Self {
        let images = Arc::new(ImageCache::new(wake.waker()));
        let fetcher = {
            let images = images.clone();
            Workers::new("ore-fetch-logo", FETCHED_AT_ONCE, wake, move |domain: String| {
                let (answer, decoded) = legible(source.logo(&domain), &images);
                Fetched { domain, answer, decoded }
            })
        };
        Self { logos: Logos::default(), pictures: HashMap::new(), images, fetcher }
    }

    /// The logo of `domain`, once decoded.
    pub(crate) fn logo(&self, domain: &str) -> Option<&Image> {
        self.pictures.get(domain).filter(|picture| picture.ready && picture.image.error().is_none()).map(|p| &p.image)
    }

    /// Whether every logo wanted has come, or is known not to: none recalled, fetched or decoding.
    pub(crate) fn is_settled(&self) -> bool {
        self.logos.is_settled() && self.pictures.values().all(|picture| picture.ready)
    }

    /// Takes in what the web answered, then wants the logos of `domains`, those whose faces the
    /// window shows, at `now`. True when a logo the window draws came or changed.
    pub(crate) fn show(&mut self, domains: &[String], disk: &mut Disk, now: Timestamp) -> bool {
        let fetched: Vec<Fetched> = self.fetcher.finished().collect();
        let mut changed = false;
        for Fetched { domain, answer, decoded } in fetched {
            // Loaded while the worker's decode is held, the logo comes decoded from its entry in
            // the cache.
            changed |= self.step(Event::Fetched { domain, answer }, disk, now);
            drop(decoded);
        }
        for domain in domains {
            changed |= self.step(Event::Wanted(domain.clone()), disk, now);
        }
        changed | self.take_decoded()
    }

    /// What the disk kept of `domain`'s logo. True when a logo the window draws came.
    pub(crate) fn recalled(&mut self, domain: String, kept: Option<Kept>, disk: &mut Disk, now: Timestamp) -> bool {
        self.step(Event::Recalled { domain, kept }, disk, now) | self.take_decoded()
    }

    /// Forgets every logo, here and on the disk: the person turned them off. Turned on again,
    /// they are fetched afresh. True when a logo was drawn.
    pub(crate) fn forget(&mut self, disk: &mut Disk, now: Timestamp) -> bool {
        self.step(Event::Forget, disk, now)
    }

    /// Moves what Ore knows of the logos on by `event`, has the disk and the web do what that
    /// asks, and decodes the logo it gives. True when a logo was let go or changed.
    fn step(&mut self, event: Event, disk: &mut Disk, now: Timestamp) -> bool {
        for effect in avatar::step(&mut self.logos, event, now) {
            match effect {
                Effect::Recall(domain) => disk.recall_logo(domain),
                Effect::Fetch(domain) => {
                    // No worker could start: the web can't be asked, for now.
                    if let Err(domain) = self.fetcher.ask(domain) {
                        self.step(Event::Fetched { domain, answer: Answer::Unreached }, disk, now);
                    }
                }
                Effect::Keep { domain, kept } => disk.keep_logo(domain, kept),
                Effect::Clear => disk.clear_logos(),
            }
        }
        self.follow_logos()
    }

    /// Decodes each logo Ore now has that isn't decoded from the same bytes, and lets go of those
    /// it no longer has. True when one the window drew was let go.
    fn follow_logos(&mut self) -> bool {
        let logos = &self.logos;
        let before = self.pictures.len();
        self.pictures.retain(|domain, _| logos.logo(domain).is_some());
        let mut changed = self.pictures.len() != before;
        for (domain, bytes) in self.logos.logos() {
            let current = self.pictures.get(domain).is_some_and(|picture| Arc::ptr_eq(&picture.bytes, bytes));
            if !current {
                let image = self.images.load_with_limits(bytes.clone(), LOGO_LIMITS);
                let replaced =
                    self.pictures.insert(domain.to_owned(), Picture { bytes: bytes.clone(), image, ready: false });
                changed |= replaced.is_some_and(|picture| picture.ready);
            }
        }
        changed
    }

    /// Notes the logos that finished decoding. True when one did.
    fn take_decoded(&mut self) -> bool {
        let mut changed = false;
        for picture in self.pictures.values_mut().filter(|picture| !picture.ready) {
            if picture.image.is_ready() {
                picture.ready = true;
                changed = true;
            }
        }
        changed
    }
}

/// `answer`, a logo in it taken only when it decodes in `images` to at least [`LEGIBLE_PIXELS`]
/// across, with its decoded picture. Runs on a worker: it waits for the decode.
fn legible(answer: Answer, images: &ImageCache) -> (Answer, Option<Image>) {
    let Answer::Logo(bytes) = answer else { return (answer, None) };
    let image = images.load_with_limits(bytes.clone(), LOGO_LIMITS);
    match image.wait() {
        Ok([width, height]) if width.min(height) >= LEGIBLE_PIXELS => (Answer::Logo(bytes), Some(image)),
        // A 16-pixel favicon, a smudge at a face's size, or not a picture Ore draws.
        Ok(_) | Err(_) => (Answer::Lacking, None),
    }
}

impl App {
    /// The logo the face of the person writing from `email` shows, where the person shows logos
    /// and one has come.
    pub(crate) fn logo(&self, email: &str) -> Option<&Image> {
        if !self.choices.sender_logos {
            return None;
        }
        self.avatars.logo(&self.store.logo_domain(email)?)
    }

    /// Has the logos of the faces the window shows come, while the person shows logos: those in the
    /// sidebar and the list, the reader's or home's, and the glance's and the autopilot's where they
    /// are open. True when one the window draws came or changed.
    pub(super) fn refresh_faces(&mut self) -> bool {
        let domains: Vec<String> = if self.choices.sender_logos {
            let page = if self.selection.is_empty() { home::faces(self) } else { reader::faces(self) };
            let glance = if self.shows_pane(Shows::Glance) { overview::faces(self) } else { Vec::new() };
            let mail = sidebar::faces(self).into_iter().chain(message_list::faces(self));
            let faces = mail.chain(page).chain(glance).chain(autopilot::faces(self));
            faces.filter_map(|email| self.store.logo_domain(email)).collect()
        } else {
            Vec::new()
        };
        self.avatars.show(&domains, &mut self.disk, format::now())
    }
}

#[cfg(test)]
mod tests;
