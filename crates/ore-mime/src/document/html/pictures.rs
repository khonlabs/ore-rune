//! Pictures: shown in a line of text or on lines of their own, in the box their styles draw
//! round them; pictures and blends of colour behind boxes; and where each one's bytes are.

use ore_core::document::{
    Approximation, Atom, Block, Frame, Href, Image, ImageSource, Layer, LayerSize, Length, Look, Paint, SourceId,
};
use ore_core::single_line;

use super::super::MAX_IMAGES;
use super::super::css::{Declared, Dimension, Display, LayerPaint, LayerSizeValue};
use super::super::tree::{Content, Tag};
use super::Builder;
use super::boxes::Role;
use super::cascade::Styled;
use super::computed::Standing;
use super::look;
use super::place::{Place, standing_apart};
use crate::content_id;
use crate::headers::percent_decoded;
use crate::transfer;

/// The widest a picture is that shows nothing but room, or tells its sender the mail was read.
const HAIR: f32 = 2.0;

impl Builder<'_> {
    /// A picture, unless it shows nothing this reader can load. One of a pixel or two is never
    /// asked for: both ways it is nothing, and one way only the room it takes.
    pub(super) fn picture(&mut self, tag: &Tag, styled: &Styled) {
        let Styled { declared, display } = styled;
        let computed = self.compute(&tag.name, declared, Standing::Inline, None);
        let by = self.by(&computed);
        let takes_room = |size: Option<Dimension>| {
            let size = size.filter(|size| size.is_length())?;
            Some(size.in_px(by.scale).is_none_or(|size| size > HAIR))
        };
        let source = match (takes_room(declared.width), takes_room(declared.height)) {
            (Some(false), Some(true)) | (Some(true), Some(false)) => None,
            (Some(false), _) | (_, Some(false)) => return,
            _ => {
                let address = tag.attribute(if tag.name == "video" { "poster" } else { "src" });
                let Some(source) = address.and_then(image_source).and_then(|source| self.source_id(source)) else {
                    return;
                };
                Some(source)
            }
        };
        // A picture is no part of a table or a list, whatever its styles say.
        let display = match *display {
            Display::ListItem => Display::Block,
            display if display.is_table_part() || display == Display::Contents => Display::Inline,
            display => display,
        };
        let (place, _) = self.place_of(declared, display, Content::More);
        let mut look = look::look(declared, by);
        self.paint(declared, &mut look);
        if place == Place::Boxed(Role::Block) {
            let (above, below) = look::room(declared, 0.0, by);
            self.add_room(above);
            let picture = self.shown(tag, source, look, declared);
            self.add(block(picture));
            return self.add_room(below);
        }
        look = look::with_margins(look, declared, 0.0, by);
        if place == Place::Boxed(Role::Item) {
            self.arrange(declared, &mut look);
            let (outer, held) = standing_apart(look);
            let picture = self.shown(tag, source, held, declared);
            return self.add_item(Frame { look: outer, blocks: vec![block(picture)], ..Frame::default() });
        }
        let vertical = look::vertical(declared.vertical, by);
        let picture = match self.shown(tag, source, look, declared) {
            Atom::Image(image) => Atom::Image(Image { vertical, ..image }),
            Atom::Frame(frame) => Atom::Frame(Frame { vertical, ..frame }),
        };
        if place == Place::Boxed(Role::Aside) {
            self.note_aside(picture.look());
            self.add_aside(picture);
        } else {
            self.add_atom(picture);
        }
    }

    /// The picture at `source` in a box of `look`, or that box alone where it has none.
    fn shown(&self, tag: &Tag, source: Option<SourceId>, look: Look, declared: &Declared) -> Atom {
        let Some(source) = source else { return Atom::Frame(Frame { look, ..Frame::default() }) };
        let alt = tag.attribute("alt").map(|alt| single_line(alt).split_whitespace().collect::<Vec<_>>().join(" "));
        Atom::Image(Image {
            source,
            alt: alt.unwrap_or_default(),
            look,
            fit: declared.fit.unwrap_or_default(),
            link: self.computed().link.as_deref().cloned(),
            vertical: None,
        })
    }

    /// Paints on `look` the pictures and blends of colour `declared` has behind its box, or, where
    /// they show through its letters alone, nothing.
    pub(super) fn paint(&mut self, declared: &Declared, look: &mut Look) {
        if declared.clips_to_text {
            look.fill = None;
            return;
        }
        let by = self.by(self.computed());
        let length = |length: Dimension| length.length(by.scale).unwrap_or_default();
        for (place, paint) in declared.layers.iter().enumerate() {
            let paint = match paint {
                LayerPaint::Nothing => continue,
                LayerPaint::Blend(blend) => Paint::Blend(blend.blend(by.window.scheme, by.ink)),
                LayerPaint::Picture(address) => {
                    let Some(source) = image_source(address).and_then(|source| self.source_id(source)) else {
                        continue;
                    };
                    Paint::Picture(source)
                }
            };
            let mut layer = Layer::new(paint);
            if let Some(size) = in_turn(&declared.layer_sizes, place) {
                layer.size = match size {
                    LayerSizeValue::Own => LayerSize::Own,
                    LayerSizeValue::Cover => LayerSize::Cover,
                    LayerSizeValue::Contain => LayerSize::Contain,
                    LayerSizeValue::Set(sides) => LayerSize::Set(sides.map(|side| side.map(length))),
                };
            }
            layer.at = in_turn(&declared.layer_places, place).map_or([Length::ZERO; 2], |at| at.map(length));
            layer.repeats = in_turn(&declared.layer_repeats, place).unwrap_or([true; 2]);
            look.layers.push(layer);
        }
    }

    /// The place of `source` among the document's sources, added there the first time it shows;
    /// `None` once [`MAX_IMAGES`] others have.
    fn source_id(&mut self, source: ImageSource) -> Option<SourceId> {
        let names = &mut self.names;
        if let Some(&id) = names.source_ids.get(&source) {
            return Some(id);
        }
        if names.sources.len() >= MAX_IMAGES {
            self.approximations.insert(Approximation::PicturesCut);
            return None;
        }
        let id = SourceId(names.sources.len() as u32);
        names.sources.push(source.clone());
        names.source_ids.insert(source, id);
        Some(id)
    }
}

/// `atom` on lines of its own.
fn block(atom: Atom) -> Block {
    match atom {
        Atom::Image(image) => Block::Image(image),
        Atom::Frame(frame) => Block::Frame(frame),
    }
}

/// What `list` says of the layer at `place`: a list shorter than the layers starts over.
fn in_turn<T: Copy>(list: &[T], place: usize) -> Option<T> {
    list.get(place % list.len().max(1)).copied()
}

/// Where a picture's bytes are: a part of the message (`cid:`), the page itself (`data:`) or the
/// web. Any other source, a relative one included, shows nothing.
pub(in crate::document) fn image_source(src: &str) -> Option<ImageSource> {
    let src = src.trim();
    let (scheme, rest) = src.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "cid" => content_id::named_by(src).map(ImageSource::Attached),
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
