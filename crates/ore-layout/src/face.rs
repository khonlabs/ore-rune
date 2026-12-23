//! The type a block's text is set in where its page says nothing of it.

use ore_core::document::{Block, Heading, LineHeight, READING, Style, Weight};

use crate::{Font, Manner};

/// How large a browser sets each level of heading, by the size of the text around it.
const HEADINGS: [f32; 6] = [2.0, 1.5, 1.17, 1.0, 0.83, 0.67];

/// How large a browser sets code, the same way.
const CODE: f32 = 13.0 / 14.0;

/// The type of a block's text: what a run of it is set in that says nothing, or only something, of
/// itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    size: f32,
    /// How tall its lines are, by the size of what is on them: as its typeface asks where `None`.
    line: Option<f32>,
    /// How heavy text in bold is, where the reader says.
    bold: Option<Weight>,
    /// All of it is code; how large code among it is, by the size of the text around that.
    code: bool,
    code_share: f32,
    /// How much larger than written the person reads it.
    scale: f32,
    /// Whether it is in the typefaces its page names, rather than the reader's.
    is_named: bool,
}

impl Face {
    /// That of `block` on a page set in `manner`.
    pub(crate) fn of(block: &Block, manner: &Manner) -> Self {
        let level = match block {
            Block::Heading(Heading { level, .. }) => Some(usize::from(level.saturating_sub(1)).min(HEADINGS.len() - 1)),
            _ => None,
        };
        let code = matches!(block, Block::Preformatted(_));
        match manner {
            Manner::Designed => {
                let times = if code { CODE } else { level.map_or(1.0, |level| HEADINGS[level]) };
                Self {
                    size: READING * times,
                    line: None,
                    bold: None,
                    code,
                    code_share: CODE,
                    scale: 1.0,
                    is_named: true,
                }
            }
            Manner::Read(reading) => {
                let set = match level {
                    Some(level) => reading.headings[level],
                    None if code => reading.code,
                    None => reading.body,
                };
                Self {
                    size: set.size,
                    line: Some(set.line / set.size),
                    bold: Some(reading.bold),
                    code,
                    code_share: reading.code.size / reading.body.size,
                    scale: reading.scale,
                    is_named: false,
                }
            }
        }
    }

    /// The face a run in `style` is drawn in, in a block set in `base`.
    pub fn font(&self, style: &Style, base: &Style) -> Font {
        // Code no typeface is named for is a size below the words around it, as browsers have it.
        let is_small = style.code && !self.code && style.family.is_none();
        let own = if is_small { self.size * self.code_share } else { self.size };
        Font {
            family: style.family.filter(|_| self.is_named),
            code: style.code || self.code,
            size: style.size.or(base.size).map_or(own, |size| size.get() * self.scale),
            weight: self.bold.filter(|_| style.is_bold()).unwrap_or(style.weight),
            italic: style.italic,
            tracking: style.tracking.get() * self.scale,
        }
    }

    /// How tall lines of `style` are, its letters `size` large: as their typeface asks where `None`.
    pub(crate) fn line(&self, style: &Style, size: f32) -> Option<f32> {
        match (style.line, self.line) {
            (Some(LineHeight::Px(line)), _) => Some(line.get() * self.scale),
            (Some(line), _) => Some(line.resolve(size)),
            (None, own) => own.map(|times| (times * size).round()),
        }
    }
}
