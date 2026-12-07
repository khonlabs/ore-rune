//! Long text set for reading, such as a message's body: running text a step up from the
//! interface's own, headings above it, and room between its blocks. Built from the kit's type, so
//! it follows the theme, at the size the person reads at ([`TextScale`]).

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

/// How large long text is set, as a share of the size it is written at: one of a few steps, so
/// growing and shrinking it always land on the same sizes and the size as written is one of them.
/// Only the text grows: the room between blocks stays on the grid and pictures keep their size,
/// so a page laid out in columns still fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextScale(u16);

impl TextScale {
    /// Every size, smallest first, in percent.
    pub const STEPS: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

    /// Text at the size it is written at.
    pub const ACTUAL: Self = Self(100);

    /// The step closest to `percent`, the smaller when two are as close: a size kept by another
    /// build, or edited by hand, still lands on one.
    pub fn nearest(percent: i64) -> Self {
        let [smallest, .., largest] = Self::STEPS;
        // Within the steps first, so the distances below stay small.
        let percent = percent.clamp(i64::from(smallest), i64::from(largest));
        Self::STEPS.into_iter().min_by_key(|&step| (i64::from(step) - percent).abs()).map_or(Self::ACTUAL, Self)
    }

    /// Its share of the size as written, in percent.
    pub fn percent(self) -> u16 {
        self.0
    }

    /// The next step up; `None` at the largest.
    pub fn bigger(self) -> Option<Self> {
        Self::STEPS.into_iter().find(|&step| step > self.0).map(Self)
    }

    /// The next step down; `None` at the smallest.
    pub fn smaller(self) -> Option<Self> {
        Self::STEPS.into_iter().rev().find(|&step| step < self.0).map(Self)
    }

    pub fn is_actual(self) -> bool {
        self == Self::ACTUAL
    }

    /// `style` at this size: its size and the height of its lines, the lines on whole points.
    pub fn style(self, style: TextStyle) -> TextStyle {
        TextStyle { size: self.length(style.size), line_height: self.length(style.line_height).round(), ..style }
    }

    /// `length`, measured by the text beside it (a list's markers), at this size.
    pub fn length(self, length: f32) -> f32 {
        length * f32::from(self.0) / 100.0
    }
}

/// The size as written, until the person grows or shrinks it.
impl Default for TextScale {
    fn default() -> Self {
        Self::ACTUAL
    }
}

/// Running text.
pub fn body(k: &Kit, scale: TextScale) -> TextStyle {
    scale.style(k.ty.body)
}

/// A heading of `level` 1, the largest, to 6. Levels past 3 are running text in bold, as a page's
/// smallest headings read.
pub fn heading(k: &Kit, level: u8, scale: TextScale) -> TextStyle {
    let body = k.ty.body;
    let (size, line_height) = match level {
        1 => (22.0, 28.0),
        2 => (18.0, 24.0),
        3 => (16.0, 22.0),
        _ => (body.size, body.line_height),
    };
    scale.style(TextStyle { size, line_height, weight: BOLD, ..body })
}

/// Text set as written, in the fixed-width face a size below running text, where code and text
/// laid out in columns read best.
pub fn preformatted(k: &Kit, scale: TextScale) -> TextStyle {
    scale.style(TextStyle { size: 13.0, line_height: 20.0, ..k.ty.mono })
}

#[cfg(test)]
mod tests;
