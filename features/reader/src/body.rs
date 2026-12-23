//! A message's body as the reader shows it: its [`Document`] drawn as [`ore_page`] draws a page,
//! one selection from top to bottom, in type at the size the person reads at.
//!
//! What a reply quotes of the conversation and the signature its sender closes with are trimmed,
//! as Gmail trims them: three dots on a quiet pill stand where they were, and show them there,
//! and hide them again, as the reader remembers for the open conversation. A link opens at once
//! when nothing about it could mislead, else once the person has seen where it goes
//! ([`links::press`]). Pictures on the web wait for the person, as the message allows; one the
//! message carries opens and saves from its menu ([`menu::open_on_message`]).
//!
//! The body is keyed `reader-body-<message>`; each picture `reader-picture-<message>-<n>`, the
//! n-th in reading order, as [`Document::images`] lists them; the pill `reader-trimmed-<message>`
//! and what it shows `reader-trimmed-<message>-content`.

use ore_core::document::{ColorScheme, Fresh, Href, ImageSource, SourceId};
use ore_core::{Document, MessageId, document::Block};
use ore_page::{Picture, Source};
use ore_ui::Scheme;
use rune::{El, PointerPress, Tx};
use rune_kit::Kit;

use crate::{ReaderHost, links, menu};

/// `message`'s `document` as the window drawn with `scheme` reads it, keyed `reader-body-<id>`:
/// whole, but for what it trims, which shows under its toggle while the person asks.
pub(crate) fn view<H: ReaderHost>(host: &H, message: MessageId, document: &Document, scheme: &Scheme) -> El {
    ore_page::view(host, Body(message), document, scheme, host.text_scale())
}

/// `document` as the window drawn with `k` reads it: in the window's colour scheme, where the page
/// reads in both.
pub(crate) fn shown<'d>(document: &'d Document, k: &Kit) -> &'d Document {
    ore_page::shown(document, k)
}

/// The colour scheme of the window drawn with `k`.
pub(crate) fn window(k: &Kit) -> ColorScheme {
    ore_page::window(k)
}

/// `blocks` of `document`, `message`'s page as [`shown`] reads it, as [`view`] shows the whole of
/// it: what a chat's bubble shows of it while brief.
pub(crate) fn view_blocks<'b, H: ReaderHost>(
    host: &H,
    message: MessageId,
    document: &Document,
    blocks: impl IntoIterator<Item = &'b Block>,
    scheme: &Scheme,
) -> El {
    ore_page::view_blocks(host, Body(message), document, blocks, scheme, host.text_scale())
}

/// `said`, what `message`'s page `document` says itself as [`shown`] reads it, and where it trims
/// what it quotes and its signature, the toggle that shows them there.
pub(crate) fn view_fresh<H: ReaderHost>(
    host: &H,
    message: MessageId,
    document: &Document,
    said: &Fresh<'_>,
    scheme: &Scheme,
) -> El {
    ore_page::view_fresh(host, Body(message), document, said, scheme, host.text_scale())
}

/// A message's body, as a page the reader draws.
#[derive(Clone, Copy, Debug)]
struct Body(MessageId);

impl<H: ReaderHost> Source<H> for Body {
    fn key(self, part: &str) -> String {
        format!("reader-{part}-{}", self.0.0)
    }

    fn picture(self, host: &H, source: SourceId) -> Picture<'_> {
        host.picture(self.0, source)
    }

    fn loads_remote_images(self, host: &H) -> bool {
        crate::loads_remote_images(host, self.0)
    }

    fn follows_links(self) -> bool {
        true
    }

    fn follow(self, host: &mut H, window: ColorScheme, href: &Href, tx: &mut Tx) {
        links::press(host, self.0, window, href, tx);
    }

    fn has_picture_menu(self) -> bool {
        true
    }

    fn open_picture_menu(self, host: &mut H, picture: &ImageSource, at: PointerPress) {
        menu::open_on_message(host, self.0, Some(picture), at);
    }

    fn shows_trimmed(self, host: &H) -> bool {
        host.reader().shows_trimmed(self.0)
    }

    fn turn_trimmed(self, host: &mut H) {
        host.reader_mut().turn_trimmed(self.0);
    }
}

#[cfg(test)]
mod tests;
