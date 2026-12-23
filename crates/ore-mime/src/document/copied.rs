//! The pictures of a page the person copied words out of ([`CopiedPicture`]), for a message those
//! words are pasted into to hold.

use ore_core::copied::{CopiedPicture, Shows, is_emoji};
use ore_core::document::ImageSource;

use super::MAX_IMAGES;
use super::css::{self, Declared};
use super::html::{attribute_dimension, image_source};
use super::tree::{Tag, Tree};

/// How large a page's text is, for sizes said in it: a browser's own.
const FONT: f32 = 16.0;

/// The narrowest a picture shows anything, in pixels: a spacer or a tracking pixel is no more.
const LEAST: f32 = 2.0;

/// The pictures of `html`, in the order they come among its words, those past [`MAX_IMAGES`] left out.
pub fn copied_pictures(html: &str) -> Vec<CopiedPicture> {
    let tree = Tree::parse(html);
    let pictures = tree.elements("img").filter_map(|(tag, _)| {
        let address = tag.attribute("src")?.trim();
        (!address.is_empty()).then(|| CopiedPicture { address: address.to_owned(), shows: shows(tag) })
    });
    pictures.take(MAX_IMAGES).collect()
}

/// Where the bytes of a picture at `address` are ([`CopiedPicture::address`]); `None` where nothing
/// can be had of it.
pub fn picture_source(address: &str) -> Option<ImageSource> {
    image_source(address)
}

/// What the `<img>` of `tag` shows.
fn shows(tag: &Tag) -> Shows {
    let style = tag.attribute("style").map(Declared::read).unwrap_or_default();
    let size = |styled: Option<css::Dimension>, name: &str| {
        let said = styled.or_else(|| tag.attribute(name).and_then(attribute_dimension))?;
        said.px(FONT)
    };
    let (width, height) = (size(style.width, "width"), size(style.height, "height"));
    if style.hidden() || [width, height].into_iter().flatten().any(|side| side <= LEAST) {
        return Shows::Nothing;
    }
    let name = tag.attribute("alt").map(|alt| alt.split_whitespace().collect::<Vec<_>>().join(" "));
    match name.filter(|name| !name.is_empty()) {
        Some(name) if is_emoji(&name) => Shows::Emoji(name),
        name => Shows::Picture { name, width: width.map(points), height: height.map(points) },
    }
}

/// `pixels` of a page as whole points: a page's pixel is a point.
fn points(pixels: f32) -> u32 {
    pixels.round() as u32
}

#[cfg(test)]
mod tests;
