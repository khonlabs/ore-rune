//! Gets the pictures the person pasted along with words, off the UI thread: from the web, or out of the
//! address itself, a few at a time. Each goes in the message as one mail shows: what isn't is drawn anew as
//! a PNG. One behind a sign-in, on the person's own disk or in the message it was copied from can't be had
//! by its address.

use std::sync::Arc;

use ore_core::document::ImageSource;
use ore_core::picture::shows_in_mail;
use ore_core::{OutgoingAttachment, picture};
use ore_feature_composer::{Dock, FileBatch, Unattached};
use ore_net::Fetch;
use rune::{ImageLimits, SvgRasterOptions, encode_png_rgba8, raster_rgba_contain, svg_rgba_with_options};

use super::attaching::FileRead;
use crate::app::wake::Wake;
use crate::app::workers::Workers;

/// The most pictures got at once.
const AT_ONCE: usize = 4;

/// The largest a picture drawn anew is, in pixels a side: more than a message shows one at.
const LARGEST: u32 = 4096;

/// The pictures pasted that are on their way.
pub(crate) struct Pasting {
    workers: Workers<Wanted, FileRead>,
    /// Those that never will be, there having been no worker to get them.
    unasked: Vec<FileRead>,
    wake: Wake,
}

/// A picture to get: `index` of those of `batch`, at `address`.
struct Wanted {
    batch: FileBatch,
    index: usize,
    address: String,
}

impl Pasting {
    /// Gets pictures on the web through `web`, waking the window through `wake` with each.
    pub(crate) fn new(web: Arc<dyn Fetch>, wake: Wake) -> Self {
        let work = move |Wanted { batch, index, address }| FileRead {
            batch,
            index,
            read: got(&*web, &address).ok_or(Unattached::Unavailable),
        };
        let workers = Workers::new("ore-paste-picture", AT_ONCE, wake.clone(), work);
        Self { workers, unasked: Vec::new(), wake }
    }

    /// Gets the pictures at `addresses` for `batch`: each comes in [`Pasting::got`].
    pub(super) fn start(&mut self, batch: FileBatch, addresses: Vec<String>) {
        for (index, address) in addresses.into_iter().enumerate() {
            if self.workers.ask(Wanted { batch, index, address }).is_err() {
                self.unasked.push(FileRead { batch, index, read: Err(Unattached::Unavailable) });
                self.wake.wake();
            }
        }
    }

    /// The pictures got since the last look. Those `dock` no longer waits for aren't gone for any more.
    pub(super) fn got(&mut self, dock: &Dock) -> Vec<FileRead> {
        self.workers.drop_waiting(|wanted| dock.takes(wanted.batch, wanted.index).is_none());
        self.unasked.drain(..).chain(self.workers.finished()).collect()
    }
}

/// The picture at `address`, as mail shows one: `None` where it can't be had, or is none.
fn got(web: &dyn Fetch, address: &str) -> Option<OutgoingAttachment> {
    let bytes: Arc<[u8]> = match ore_mime::document::picture_source(address)? {
        ImageSource::Embedded { data, .. } => data,
        ImageSource::Remote(href) => web.picture(href.as_str()).ok()?.into(),
        // In a message elsewhere, which its address doesn't say.
        ImageSource::Attached(_) => return None,
    };
    let (mime_type, data) = match picture::picture_type(&bytes).filter(|mime_type| shows_in_mail(mime_type)) {
        Some(mime_type) => (mime_type, bytes),
        None => ("image/png", drawn(&bytes)?.into()),
    };
    // It goes by the name it has where it stands among the words.
    Some(OutgoingAttachment { name: String::new(), mime_type: mime_type.to_owned(), data })
}

/// The picture `bytes` hold, of a kind mail doesn't show, as a PNG: `None` where they hold none.
fn drawn(bytes: &[u8]) -> Option<Vec<u8>> {
    // A drawing has no pixels of its own: twice as many as the points it says it is, for a dense display.
    let drawing = || svg_rgba_with_options(bytes, &SvgRasterOptions::new(0));
    let raster = raster_rgba_contain(bytes, LARGEST, LARGEST, ImageLimits::new());
    let (width, height, pixels) = raster.or_else(|_| drawing()).ok()?;
    encode_png_rgba8(width, height, &pixels).ok()
}

#[cfg(test)]
mod tests;
