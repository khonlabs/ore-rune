//! Pictures: shown in a line of text or on lines of their own, in the box their styles draw
//! round them; pictures behind boxes; and where each one's bytes are.

use ore_core::document::{
    Approximation, Backdrop, BackdropFit, Block, Frame, Href, Image, ImageSource, Length, Px, SourceId, Style,
};
use ore_core::single_line;

use super::super::MAX_IMAGES;
use super::super::css::{self, Declared, Dimension, Display};
use super::super::tree::Tag;
use super::Builder;
use super::style::{self, Styled};
use crate::content_id;
use crate::headers::percent_decoded;
use crate::transfer;

impl Builder<'_> {
    /// A picture, unless it is a tracking pixel or spacer, or shows nothing this reader can load.
    pub(super) fn image(&mut self, tag: &Tag, styled: &Styled, text: Style) {
        let declared = &styled.declared;
        let font = style::font_px(text);
        let width = declared.width.or_else(|| tag.attribute("width").and_then(attribute_dimension));
        let height = declared.height.or_else(|| tag.attribute("height").and_then(attribute_dimension));
        let tiny = |dimension: Option<Dimension>| dimension.and_then(|d| d.px(font)).is_some_and(|px| px <= 2.0);
        if tiny(width) || tiny(height) {
            return;
        }
        let Some(source) = tag.attribute("src").and_then(image_source).and_then(|source| self.source_id(source)) else {
            return;
        };
        let alt = tag.attribute("alt").map(|alt| single_line(alt).split_whitespace().collect::<Vec<_>>().join(" "));
        let mut look = style::look(declared, font, text.color);
        look.width = None;
        look.height = None;
        // The picture's own size is its content's: sizes that take in its padding and frame lines
        // lose them.
        let (across, down) = match declared.border_box {
            Some(true) => {
                let ([top, right, bottom, left], lines) = (look.padding.to_array(), look.border.to_array());
                let line = |n: usize| lines[n].width.get();
                (left.get() + right.get() + line(1) + line(3), top.get() + bottom.get() + line(0) + line(2))
            }
            _ => (0.0, 0.0),
        };
        let image = Image {
            source,
            alt: alt.unwrap_or_default(),
            width: width.and_then(|width| match width {
                Dimension::Percent(percent) => Some(Length::percent(percent)),
                width => width.px(font).map(|width| Length::px(width - across)),
            }),
            height: height.and_then(|height| height.px(font)).map(|height| Px::new(height - down)),
            link: self.flow.link().cloned(),
            look,
            vertical: declared.vertical,
        };
        if self.in_flex_row() {
            // A picture right inside a flexible row is one of its boxes.
            self.flush();
            if let Some(super::containers::Container::Row { row, loose }) =
                self.containers.last_mut().map(|entry| &mut entry.container)
            {
                if let Some(frame) = loose.take().filter(|frame| !frame.blocks.is_empty()) {
                    row.items.push(frame);
                }
                row.items.push(Frame { blocks: vec![Block::Image(image)], ..Frame::default() });
            }
            return;
        }
        if styled.display != Display::Inline {
            self.flush();
            return self.push_block(Block::Image(image));
        }
        // A picture that starts a line ends the paragraph before it, and waits for words to join
        // it on its line; one after words on its line stands among them.
        if self.flow.starts_line() {
            self.before_atom();
        }
        self.flow.picture(image);
    }

    /// `<hr>`: a line across, apart from what is around it.
    pub(super) fn rule(&mut self, styled: &Styled, text: Style) {
        self.flush();
        let (before, after) = style::spaces("p", &styled.declared, style::font_px(text), false);
        self.add_space(before);
        self.push_block(Block::Rule);
        self.add_space(after);
    }

    /// The picture `declared` draws behind a box, as one of the document's sources.
    pub(super) fn backdrop(&mut self, declared: &Declared) -> Option<Backdrop> {
        let source = image_source(declared.backdrop.as_deref()?)?;
        let source = self.source_id(source)?;
        Some(Backdrop { source, fit: declared.backdrop_fit.unwrap_or(BackdropFit::Tiled) })
    }

    /// The place of `source` among the document's sources, added there the first time it shows;
    /// `None` once [`MAX_IMAGES`] others have.
    fn source_id(&mut self, source: ImageSource) -> Option<SourceId> {
        if let Some(&id) = self.source_ids.get(&source) {
            return Some(id);
        }
        if self.sources.len() >= MAX_IMAGES {
            self.approximations.insert(Approximation::PicturesCut);
            return None;
        }
        let id = SourceId(self.sources.len() as u32);
        self.sources.push(source.clone());
        self.source_ids.insert(source, id);
        Some(id)
    }
}

/// A picture's `width` or `height` attribute: pixels, or a percentage.
fn attribute_dimension(value: &str) -> Option<Dimension> {
    let value = value.trim();
    match value.strip_suffix('%') {
        Some(percent) => css::length(percent).map(Dimension::Percent),
        None => css::length(value).map(Dimension::Px),
    }
}

/// Where a picture's bytes are: a part of the message (`cid:`), the page itself (`data:`) or the
/// web. Any other source, a relative one included, shows nothing.
pub(in crate::document) fn image_source(src: &str) -> Option<ImageSource> {
    let src = src.trim();
    let (scheme, rest) = src.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "cid" => {
            let id = content_id::normalized(&String::from_utf8_lossy(&percent_decoded(rest)));
            (!id.is_empty()).then_some(ImageSource::Attached(id))
        }
        "data" => embedded(rest),
        "http" | "https" => Href::image(src).map(ImageSource::Remote),
        _ => None,
    }
}

/// The picture in a `data:` URL: `image/png;base64,iVBOR…`, or escaped bytes without `base64`.
fn embedded(url: &str) -> Option<ImageSource> {
    let (meta, payload) = url.split_once(',')?;
    let mut parameters = meta.split(';');
    let mime_type = parameters.next()?.trim().to_ascii_lowercase();
    if !mime_type.starts_with("image/") {
        return None;
    }
    let data = if parameters.any(|p| p.trim().eq_ignore_ascii_case("base64")) {
        transfer::decode_base64(payload.as_bytes())
    } else {
        percent_decoded(payload)
    };
    (!data.is_empty()).then(|| ImageSource::Embedded { mime_type, data: data.into() })
}

#[cfg(test)]
mod tests;
