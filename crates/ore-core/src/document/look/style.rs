//! How a page sets its text.

use super::length::Px;
use super::paint::Color;

/// How a run of text is set. Each is its own choice: a run can be bold and italic at once. What
/// it leaves unset, the reader sets: its ink, its size, its lines, its typeface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Style {
    pub weight: Weight,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub overline: bool,
    /// In a fixed-width font, as code is.
    pub code: bool,
    pub color: Option<Color>,
    /// Painted behind the run, as a highlighter marks text.
    pub background: Option<Color>,
    /// The colour of the lines under, through and over it, where that isn't its own.
    pub rule: Option<Color>,
    pub size: Option<Px>,
    /// How tall its lines are: as tall as its typeface asks where `None`.
    pub line: Option<LineHeight>,
    /// The page took the line from under it: a link it set without one, as a button's label is.
    pub unlined: bool,
    /// Drawn in capitals, in lower case or each word with a capital, as written where `None`.
    pub case: Option<Case>,
    /// Room between its letters other than the font's own (CSS `letter-spacing`), or, negative,
    /// taken from between them.
    pub tracking: Px,
    /// Room added to each space between its words (CSS `word-spacing`).
    pub spacing: Px,
    /// How far its baseline is above that of the text around it, or below when negative.
    pub raised: Px,
    /// Whether its lines may break inside its words.
    pub split: Split,
    /// Its typefaces: a place in the document's [`families`](super::super::Document::families).
    pub family: Option<FamilyId>,
}

impl Style {
    /// Text its page says nothing of.
    pub const PLAIN: Self = Self {
        weight: Weight::NORMAL,
        italic: false,
        underline: false,
        strike: false,
        overline: false,
        code: false,
        color: None,
        background: None,
        rule: None,
        size: None,
        line: None,
        unlined: false,
        case: None,
        tracking: Px::ZERO,
        spacing: Px::ZERO,
        raised: Px::ZERO,
        split: Split::Longer,
        family: None,
    };

    pub fn is_plain(&self) -> bool {
        *self == Self::PLAIN
    }

    /// Whether it is set in bold.
    pub fn is_bold(&self) -> bool {
        self.weight >= Weight::SEMIBOLD
    }

    /// Whether it sets a colour of its own.
    pub fn colours(&self) -> bool {
        self.color.is_some() || self.background.is_some() || self.rule.is_some()
    }
}

impl Default for Style {
    fn default() -> Self {
        Self::PLAIN
    }
}

/// How heavy text is drawn, from 1 to 1000 (CSS `font-weight`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Weight(pub u16);

impl Weight {
    pub const NORMAL: Self = Self(400);
    pub const SEMIBOLD: Self = Self(600);
    pub const BOLD: Self = Self(700);
}

impl Default for Weight {
    fn default() -> Self {
        Self::NORMAL
    }
}

/// A list of typefaces a page names, in its document's [`families`](super::super::Document::families).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FamilyId(pub u16);

/// How tall a line of text is: so many pixels, or a multiple of the text's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineHeight {
    Px(Px),
    /// In thousandths of the text's size.
    Times(u16),
}

impl LineHeight {
    pub fn times(factor: f32) -> Self {
        let thousandths = if factor.is_finite() { (factor.clamp(0.0, 60.0) * 1000.0).round() } else { 0.0 };
        Self::Times(thousandths as u16)
    }

    /// In points, for text `size` points large.
    pub fn resolve(self, size: f32) -> f32 {
        match self {
            Self::Px(px) => px.get(),
            Self::Times(thousandths) => size * f32::from(thousandths) / 1000.0,
        }
    }
}

/// Whether a line of text may break inside a word (CSS `overflow-wrap` and `word-break`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Split {
    /// Only in one longer than its line, which makes the box it is in no narrower than itself.
    #[default]
    Longer,
    /// Only in one longer than its line, which its box may be narrower than (`anywhere`).
    Anywhere,
    /// Between any two letters, however short the word (`break-all`).
    Letters,
}

/// Which case a run of text is drawn in, whatever case it is written in (CSS `text-transform`).
/// Its words stay as written: copying them gives what the page says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Case {
    Upper,
    Lower,
    /// Each word's first letter a capital, the rest as written.
    Words,
}
