//! The pictures of a message whose page a web view shows ([`super::super::web_pages`]), as they came: the
//! web view decodes them itself. Those a message carries it has already; the bytes of one on the web are
//! kept beside what Ore decoded them to while a web view shows its message, and let go of when Ore does.
//! The pictures only the web view's page names, in styles Ore draws nothing of, are fetched for it alone.

use std::collections::HashMap;
use std::sync::Arc;

use ore_core::document::{Document, ImageSource, SourceId};
use ore_core::{Body, InlineImage, MessageId};

use super::{Bodies, Kept, Loader, Of, Slot, WebPicture};

/// What is kept for the web view that shows a message.
#[derive(Default)]
pub(super) struct Served {
    /// The pictures its page names past those of the message's document, their ids after the document's.
    extra: Vec<ImageSource>,
    /// Each picture on the web asked for, but those of the document still on their way.
    from_web: HashMap<SourceId, Bytes>,
}

/// How far the bytes of a picture on the web have come.
enum Bytes {
    Coming,
    Here(Arc<[u8]>),
    /// The web didn't give it.
    Missing,
}

/// How far a picture has come for a web view to be given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PictureBytes<'a> {
    /// On its way, or waiting for the person to load pictures from the web.
    Coming,
    Here(&'a [u8]),
    /// Not to be had.
    Missing,
}

impl Served {
    /// Picture `id` came from the web as `bytes`, or didn't.
    pub(super) fn came(&mut self, id: SourceId, bytes: Option<&Arc<[u8]>>) {
        self.from_web.insert(id, bytes.map_or(Bytes::Missing, |bytes| Bytes::Here(bytes.clone())));
    }

    /// Whether every picture asked for has come.
    pub(super) fn is_settled(&self) -> bool {
        !self.from_web.values().any(|bytes| matches!(bytes, Bytes::Coming))
    }

    /// Asks `loader` for each picture on the web that only `message`'s page in its web view names, not
    /// asked for yet: the first of them after the `drawn` ones of its document.
    pub(super) fn load(&mut self, loader: &Loader, message: MessageId, drawn: usize) {
        for (id, source) in (0..).map(SourceId).skip(drawn).zip(&self.extra) {
            if let ImageSource::Remote(href) = source
                && !self.from_web.contains_key(&id)
            {
                let job = WebPicture { of: Of::Message(message), source: id, href: href.clone() };
                let asked = loader.fetcher.ask(job).is_ok();
                self.from_web.insert(id, if asked { Bytes::Coming } else { Bytes::Missing });
            }
        }
    }

    /// How far picture `id`, from `source`, has come, `carried` by its message where it is attached.
    fn picture<'a>(&'a self, id: SourceId, source: &'a ImageSource, carried: &'a [InlineImage]) -> PictureBytes<'a> {
        match source {
            ImageSource::Attached(content_id) => carried
                .iter()
                .find(|part| part.content_id == *content_id)
                .map_or(PictureBytes::Missing, |part| PictureBytes::Here(&part.data)),
            ImageSource::Embedded { data, .. } => PictureBytes::Here(data),
            ImageSource::Remote(_) => match self.from_web.get(&id) {
                Some(Bytes::Here(bytes)) => PictureBytes::Here(bytes),
                Some(Bytes::Missing) => PictureBytes::Missing,
                Some(Bytes::Coming) | None => PictureBytes::Coming,
            },
        }
    }
}

impl Kept {
    /// Keeps what a web view needs where one shows the message (`in_web_view`), else lets go of it. What Ore
    /// has decoded from the web already came with nothing kept: it is asked for again.
    pub(super) fn serve(&mut self, in_web_view: bool) {
        if in_web_view == self.served.is_some() {
            return;
        }
        self.served = in_web_view.then(Served::default);
        if in_web_view && let Some(document) = self.stage.document() {
            let is_remote = |id: &SourceId| matches!(document.source(*id), Some(ImageSource::Remote(_)));
            self.pictures.retain(|id, slot| !is_remote(id) || matches!(slot, Slot::Fetching));
        }
    }
}

impl Bodies {
    /// `message`'s body and its document, once it is read and has HTML: what its page in a web view is made
    /// from.
    pub(crate) fn page(&self, message: MessageId) -> Option<(&Arc<Body>, &Document)> {
        let kept = self.kept.get(&message)?;
        let (document, body) = (kept.stage.document()?, kept.body.as_ref()?);
        body.html.is_some().then_some((body, document))
    }

    /// Names `sources` the pictures of `message`'s page in a web view, which start with its document's: the
    /// rest load with them from now on, their ids after the document's.
    pub(crate) fn name_pictures(&mut self, message: MessageId, sources: &[ImageSource]) {
        let Some(Kept { stage, served: Some(served), .. }) = self.kept.get_mut(&message) else { return };
        if let Some(rest) = stage.document().and_then(|document| sources.strip_prefix(document.sources())) {
            rest.clone_into(&mut served.extra);
        }
    }

    /// How far picture `id`, from `source`, of `message`'s page in a web view has come.
    pub(crate) fn picture_bytes<'a>(
        &'a self,
        message: MessageId,
        id: SourceId,
        source: &'a ImageSource,
    ) -> PictureBytes<'a> {
        let Some(Kept { body, served: Some(served), .. }) = self.kept.get(&message) else {
            return PictureBytes::Missing;
        };
        served.picture(id, source, body.as_ref().map_or(&[], |body| &body.images))
    }
}
