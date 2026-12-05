//! Long text set for reading, such as a message's body: running text a step up from the
//! interface's own, headings above it, and room between its blocks. Built from the kit's type, so
//! it follows the theme.

use rune::TextStyle;
use rune_kit::Kit;

use crate::space;

/// The room between blocks of text: paragraphs, lists, quotes, pictures.
pub const BLOCK_GAP: f32 = space::SM + space::XS;

/// The room between a list's items, closer than between paragraphs so the list reads as one.
pub const ITEM_GAP: f32 = space::XS;

/// How wide the line beside quoted text is drawn.
pub const QUOTE_LINE: f32 = 2.0;

/// The weight of text set in bold: a heading, a table's header cells.
pub const BOLD: f32 = 600.0;

/// Running text.
pub fn body(k: &Kit) -> TextStyle {
    k.ty.body
}

/// A heading of `level` 1, the largest, to 6. Levels past 3 are running text in bold, as a page's
/// smallest headings read.
pub fn heading(k: &Kit, level: u8) -> TextStyle {
    let body = k.ty.body;
    let (size, line_height) = match level {
        1 => (22.0, 28.0),
        2 => (18.0, 24.0),
        3 => (16.0, 22.0),
        _ => (body.size, body.line_height),
    };
    TextStyle { size, line_height, weight: BOLD, ..body }
}

/// Text set as written, in the fixed-width face a size below running text, where code and text
/// laid out in columns read best.
pub fn preformatted(k: &Kit) -> TextStyle {
    TextStyle { size: 13.0, line_height: 20.0, ..k.ty.mono }
}

#[cfg(test)]
mod tests;
