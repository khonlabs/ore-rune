//! The page a composer's draft encloses: the message it answers or forwards, read from the HTML
//! it was written in ([`Enclosure::html`]) as the reader reads a body, with the pictures it
//! carries. Read here when short, else on a worker; read again only when what it encloses changes,
//! and let go once no composer shows it.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use ore_core::Enclosure;
use ore_core::InlineImage;
use ore_core::document::{Document, SourceId};
use ore_feature_composer::ComposerId;
use ore_feature_reader::Picture;
use ore_mime::document::from_html;

use super::{Bodies, Of, READ_AT_ONCE, Slot};

/// What is kept of the page one composer encloses.
pub(super) struct Enclosed {
    /// The HTML it was read from: what it encloses changing reads it again.
    html: Arc<str>,
    /// `None` while it is read on a worker.
    document: Option<Document>,
    /// The pictures the message carries for its page to show.
    images: Vec<InlineImage>,
    /// Each picture asked for so far.
    pictures: HashMap<SourceId, Slot>,
}

impl Enclosed {
    /// Takes `document`, read on a worker. True when that changed what the composer draws.
    pub(super) fn read(&mut self, document: Document) -> bool {
        let first = self.document.is_none();
        self.document = Some(document);
        first
    }

    pub(super) fn pictures_mut(&mut self) -> &mut HashMap<SourceId, Slot> {
        &mut self.pictures
    }

    /// Whether it is read, and its pictures are as `settled` says.
    pub(super) fn is_settled(&self, settled: impl Fn(&HashMap<SourceId, Slot>) -> bool) -> bool {
        self.document.is_some() && settled(&self.pictures)
    }
}

impl Bodies {
    /// The page composer `composer` encloses, once read.
    pub(crate) fn enclosed_page(&self, composer: ComposerId) -> Option<&Document> {
        self.enclosed.get(&composer)?.document.as_ref()
    }

    /// How far picture `source` of the page composer `composer` encloses has come.
    pub(crate) fn enclosed_picture(&self, composer: ComposerId, source: SourceId) -> Picture<'_> {
        Slot::shown(self.enclosed.get(&composer).and_then(|enclosed| enclosed.pictures.get(&source)))
    }

    /// Brings the pages the composers show up to date with `shown`, what each encloses: reads
    /// each that is new or changed, loads its pictures (from the web only where `allows_web` says
    /// so), and lets go of the rest. True when anything the composers draw changed.
    pub(crate) fn refresh_enclosed<'e>(
        &mut self,
        shown: impl Iterator<Item = (ComposerId, &'e Enclosure)>,
        allows_web: impl Fn(ComposerId) -> bool,
    ) -> bool {
        let mut changed = false;
        let mut wanted = Vec::new();
        for (composer, enclosure) in shown {
            let Some(html) = enclosure.html.as_deref() else { continue };
            wanted.push(composer);
            changed |= self.enclose(composer, html, &enclosure.images);
            changed |= self.load_enclosed_pictures(composer, allows_web(composer));
        }
        let fetcher = &self.loader.fetcher;
        self.enclosed.retain(|composer, _| {
            let keep = wanted.contains(composer);
            if !keep {
                fetcher.drop_waiting(|job| job.of == Of::Enclosure(*composer));
            }
            keep
        });
        changed
    }

    /// Reads `html`, what composer `composer` encloses with its `images`, unless it is read or
    /// being read already. True when that changed what the composer draws.
    fn enclose(&mut self, composer: ComposerId, html: &str, images: &[InlineImage]) -> bool {
        if self.enclosed.get(&composer).is_some_and(|enclosed| *enclosed.html == *html) {
            return false;
        }
        self.loader.fetcher.drop_waiting(|job| job.of == Of::Enclosure(composer));
        let html: Arc<str> = Arc::from(html);
        let on_worker =
            html.len() > READ_AT_ONCE && self.read_on_worker(Of::Enclosure(composer), html.clone(), from_html);
        // Short, or with no thread to read it on: read here rather than not at all.
        let document = (!on_worker).then(|| from_html(&html));
        let shows = document.is_some();
        let enclosed = Enclosed { html, document, images: images.to_vec(), pictures: HashMap::new() };
        self.enclosed.insert(composer, enclosed);
        shows
    }

    /// Asks for each picture of the page composer `composer` encloses not asked for yet, those
    /// on the web only when `allows_web`, and notes those that finished decoding. True when one
    /// changed how it is drawn.
    fn load_enclosed_pictures(&mut self, composer: ComposerId, allows_web: bool) -> bool {
        let Some(Enclosed { document: Some(document), images, pictures, .. }) = self.enclosed.get_mut(&composer) else {
            return false;
        };
        let mut changed = false;
        for (id, source) in document.sources_with_ids() {
            let slot = match pictures.entry(id) {
                Entry::Occupied(asked) => asked.into_mut(),
                Entry::Vacant(unasked) => {
                    let asked = self.loader.ask(images, Of::Enclosure(composer), id, source, allows_web);
                    let Some(slot) = asked else { continue };
                    changed |= matches!(slot, Slot::Missing);
                    unasked.insert(slot)
                }
            };
            changed |= slot.settle();
        }
        changed
    }
}
