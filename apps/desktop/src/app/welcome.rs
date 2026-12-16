//! What the window shows before Ore has any account: the welcome, headed by Ore's mark, the app
//! icon its bundle carries. The mark decodes on Rune's image threads once the window is up, and
//! the welcome draws a glyph in its place until it has.

use rune::{Image, ImageCache, Waker};

use super::{App, Half, Mail};

/// Ore's app icon as the bundle carries it for Linux's desktop entry: 256 pixels a side, enough
/// for the welcome's mark at twice its size in points.
const ICON: &[u8] = include_bytes!("../../bundle/com.khonlabs.ore.png");

/// Where Ore's mark stands.
#[derive(Debug, Default)]
pub(crate) enum Mark {
    /// Not asked for: the window isn't up yet.
    #[default]
    Unasked,
    /// On the image threads, which wake the window once it is decoded.
    Decoding(Image),
    /// Decoded, or found to be something Ore can't draw (its [`Image::error`] says).
    Decoded(Image),
}

impl Mark {
    /// Has the image threads decode the mark, waking the window through `waker` once they have.
    pub(crate) fn load(&mut self, waker: Waker) {
        if matches!(self, Self::Unasked) {
            *self = Self::Decoding(ImageCache::new(waker).load(ICON));
        }
    }

    /// Notes the mark finished decoding. True when it did just now.
    pub(crate) fn settle(&mut self) -> bool {
        let Self::Decoding(image) = self else { return false };
        if !image.is_ready() && image.error().is_none() {
            return false;
        }
        *self = Self::Decoded(image.clone());
        true
    }

    /// The mark to draw, once decoded.
    pub(crate) fn image(&self) -> Option<&Image> {
        match self {
            Self::Decoded(image) if image.error().is_none() => Some(image),
            Self::Unasked | Self::Decoding(_) | Self::Decoded(_) => None,
        }
    }

    /// Whether nothing is decoding.
    pub(crate) fn is_settled(&self) -> bool {
        !matches!(self, Self::Decoding(_))
    }
}

impl App {
    /// Whether the window welcomes the person: their mail is open, and holds no account yet. The
    /// calendar, while they are in it, shows all the same.
    pub(crate) fn welcomes(&self) -> bool {
        self.mail == Mail::Open && self.store.accounts().is_empty() && self.half() == Half::Mail
    }
}

#[cfg(test)]
mod tests;
