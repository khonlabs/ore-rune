//! How a page the sender designed looks: the colours, room, frames, widths and alignment of its
//! boxes, and the colour and size of its text.
//!
//! These are values read from the page, never instructions that run: a colour, a length or a side.
//! Lengths are CSS pixels, which Ore draws as points; each is kept to a quarter of one, so two
//! documents read from the same page are equal and no length is negative.

/// A colour the page set, its alpha included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const BLACK: Self = Self::rgb(0, 0, 0);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Whether nothing of it shows.
    pub fn is_clear(self) -> bool {
        self.a == 0
    }
}

/// The colours a page is drawn in (CSS `color-scheme`): dark ink on a light canvas, or light ink
/// on a dark one. A page's colours were chosen for one of them, and read as designed only on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    /// What mail is written on unless it says otherwise.
    #[default]
    Light,
    Dark,
}

/// A length in CSS pixels, at least zero, to a quarter of a pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Px(u32);

impl Px {
    pub const ZERO: Self = Self(0);

    /// The longest length kept: past it a page is only trying to push its boxes off any screen.
    const MOST: f32 = 100_000.0;

    /// `pixels`, rounded to a quarter; a negative or unreadable length is zero.
    pub fn new(pixels: f32) -> Self {
        if !pixels.is_finite() || pixels <= 0.0 {
            return Self::ZERO;
        }
        Self((pixels.min(Self::MOST) * 4.0).round() as u32)
    }

    pub fn get(self) -> f32 {
        self.0 as f32 / 4.0
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }
}

/// How large a length is asked to be: so many pixels, or a share of what holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Length {
    Px(Px),
    /// In hundredths of a percent: 10 000 is all of it.
    Percent(u16),
}

impl Length {
    pub fn px(pixels: f32) -> Self {
        Self::Px(Px::new(pixels))
    }

    /// `percent` of what holds it, between none and all of it.
    pub fn percent(percent: f32) -> Self {
        let hundredths = if percent.is_finite() { (percent.clamp(0.0, 100.0) * 100.0).round() } else { 0.0 };
        Self::Percent(hundredths as u16)
    }

    /// Its share of what holds it, from 0 to 1; `None` for a length in pixels.
    pub fn fraction(self) -> Option<f32> {
        match self {
            Self::Px(_) => None,
            Self::Percent(hundredths) => Some(f32::from(hundredths) / 10_000.0),
        }
    }

    pub fn is_zero(self) -> bool {
        match self {
            Self::Px(px) => px.is_zero(),
            Self::Percent(hundredths) => hundredths == 0,
        }
    }
}

impl Default for Length {
    fn default() -> Self {
        Self::Px(Px::ZERO)
    }
}

/// One value for each side of a box, in the order CSS lists them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sides<T> {
    pub top: T,
    pub right: T,
    pub bottom: T,
    pub left: T,
}

impl<T: Copy> Sides<T> {
    pub const fn all(value: T) -> Self {
        Self { top: value, right: value, bottom: value, left: value }
    }

    /// `[top, right, bottom, left]`.
    pub fn to_array(self) -> [T; 4] {
        [self.top, self.right, self.bottom, self.left]
    }
}

/// The room beside a box: a length, or what is left over, which sets a box narrower than its
/// place in the middle when it is on both sides (`margin: 0 auto`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Margin {
    #[default]
    None,
    Px(Px),
    Auto,
}

/// One side's frame line. A colour of `None` is the colour of the box's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Border {
    pub width: Px,
    pub color: Option<Color>,
}

impl Border {
    pub fn shows(self) -> bool {
        !self.width.is_zero() && !self.color.is_some_and(Color::is_clear)
    }
}

/// Which way a box's lines run up to: the side the page set its text against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Side {
    #[default]
    Left,
    Center,
    Right,
}

/// Where a box's content sits across it: its lines of text and pictures, and, when `boxes`, the
/// narrower boxes inside it too, as the HTML `align` attribute and `<center>` set them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Alignment {
    pub side: Side,
    pub boxes: bool,
}

/// Where a table cell's content sits down it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VerticalAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

/// How a picture behind a box fills it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BackdropFit {
    /// At its own size, repeated across the box.
    #[default]
    Tiled,
    /// Over the whole box, cropped where it runs past.
    Cover,
    /// Whole, inside the box.
    Contain,
}

/// A picture the page drew behind a box: one of the document's sources.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Backdrop {
    pub source: super::SourceId,
    pub fit: BackdropFit,
}

/// How a box the page designed looks and takes room. Its room above and below is the blocks
/// around it ([`super::Space`]); what it leaves unset, Ore's reading style decides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    /// Where its content sits across it, when it sets that; inside boxes keep it until they set
    /// their own.
    pub alignment: Option<Alignment>,
    pub fill: Option<Color>,
    pub backdrop: Option<Backdrop>,
    pub border: Sides<Border>,
    /// Corner by corner: top left, top right, bottom right, bottom left.
    pub radius: [Length; 4],
    pub padding: Sides<Px>,
    pub margin_left: Margin,
    pub margin_right: Margin,
    pub width: Option<Length>,
    pub min_width: Option<Px>,
    pub max_width: Option<Length>,
    /// The least height it takes, as a box's or a table cell's height does.
    pub height: Option<Px>,
    /// Its share of the room a row of boxes leaves over (`flex-grow`), in hundredths.
    pub grow: u16,
    /// Where it sits across a row of boxes when it says so itself (`align-self`, or auto margins
    /// above and below it), rather than where the row puts its boxes.
    pub cross: Option<super::Cross>,
}

impl Look {
    /// Whether it draws or takes any room of its own, so it is a box rather than its content alone.
    pub fn shows(&self) -> bool {
        *self != Self { alignment: self.alignment, ..Self::default() }
    }

    /// Whether it draws anything: a fill, a picture, a frame line.
    pub fn paints(&self) -> bool {
        self.fill.is_some_and(|fill| !fill.is_clear())
            || self.backdrop.is_some()
            || self.border.to_array().into_iter().any(Border::shows)
    }

    /// Whether its frame line or padding keeps what is inside from the box's top edge, so the
    /// room above the first block stays inside it.
    pub fn closes_top(&self) -> bool {
        !self.padding.top.is_zero() || self.border.top.shows()
    }

    /// As [`Self::closes_top`], at the bottom edge.
    pub fn closes_bottom(&self) -> bool {
        !self.padding.bottom.is_zero() || self.border.bottom.shows()
    }

    /// Whether it sets colours of its own: a fill, a frame line's colour or a picture behind it.
    pub fn colours(&self) -> bool {
        self.fill.is_some()
            || self.backdrop.is_some()
            || self.border.to_array().into_iter().any(|border| border.color.is_some())
    }
}

/// How large text is set: so many pixels, or a share of the size the person reads at, as the
/// page's relative sizes (`small`, `1.2em`, a heading's) are of a browser's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextSize {
    Px(Px),
    /// In hundredths: 100 is the size the person reads at.
    Relative(u16),
}

impl TextSize {
    /// `share` of the size the person reads at.
    pub fn relative(share: f32) -> Self {
        let hundredths = if share.is_finite() { (share.clamp(0.0, 40.0) * 100.0).round() } else { 100.0 };
        Self::Relative(hundredths as u16)
    }

    /// In points, where the person reads at `reading` points.
    pub fn resolve(self, reading: f32) -> f32 {
        match self {
            Self::Px(px) => px.get(),
            Self::Relative(hundredths) => reading * f32::from(hundredths) / 100.0,
        }
    }

    /// Whether text this size takes no room, as `font-size: 0` hides what it sets.
    pub fn is_zero(self) -> bool {
        matches!(self, Self::Px(px) if px.is_zero()) || self == Self::Relative(0)
    }

    /// This size times `factor`, as `2em` is twice the size around it.
    pub fn times(self, factor: f32) -> Self {
        match self {
            Self::Px(px) => Self::Px(Px::new(px.get() * factor)),
            Self::Relative(hundredths) => Self::relative(f32::from(hundredths) / 100.0 * factor),
        }
    }
}

/// How tall a line of text is: so many pixels, or a multiple of the text's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineHeight {
    Px(Px),
    /// In hundredths of the text's size.
    Times(u16),
}

impl LineHeight {
    pub fn times(factor: f32) -> Self {
        let hundredths = if factor.is_finite() { (factor.clamp(0.0, 10.0) * 100.0).round() } else { 0.0 };
        Self::Times(hundredths as u16)
    }

    /// In points, for text `size` points large.
    pub fn resolve(self, size: f32) -> f32 {
        match self {
            Self::Px(px) => px.get(),
            Self::Times(hundredths) => size * f32::from(hundredths) / 100.0,
        }
    }
}

/// Which case a run of text is drawn in, whatever case it is written in (CSS `text-transform`).
/// Its words stay as written: copying them gives what the page says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Case {
    Upper,
    Lower,
}

/// Room added after each letter (CSS `letter-spacing`), or taken away, drawing letters closer:
/// so many pixels, or a share of the text's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tracking {
    /// In quarters of a pixel.
    Px(i16),
    /// In thousandths of the text's size: 80 is `0.08em`.
    Em(i16),
}

impl Tracking {
    /// The most room a page adds or takes between letters, in pixels or in its text's size: past
    /// it, letters are only being spread across or piled on each other.
    const MOST_PX: f32 = 64.0;
    const MOST_EM: f32 = 2.0;

    /// `pixels` between letters, to a quarter of a pixel.
    pub fn px(pixels: f32) -> Self {
        let pixels = if pixels.is_finite() { pixels.clamp(-Self::MOST_PX, Self::MOST_PX) } else { 0.0 };
        Self::Px((pixels * 4.0).round() as i16)
    }

    /// `share` of the text's size between letters, as `0.08em` is.
    pub fn em(share: f32) -> Self {
        let share = if share.is_finite() { share.clamp(-Self::MOST_EM, Self::MOST_EM) } else { 0.0 };
        Self::Em((share * 1000.0).round() as i16)
    }

    /// In points, between letters of text `size` points large.
    pub fn resolve(self, size: f32) -> f32 {
        match self {
            Self::Px(quarters) => f32::from(quarters) / 4.0,
            Self::Em(thousandths) => size * f32::from(thousandths) / 1000.0,
        }
    }
}

/// Room the page leaves between the blocks around it: so many pixels, and where it is the room
/// between paragraphs that the page left to the reader (a paragraph's own margin), that room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Space {
    pub px: Px,
    pub paragraph: bool,
}

impl Space {
    /// The room between paragraphs, as the reader sets it.
    pub const PARAGRAPH: Self = Self { px: Px::ZERO, paragraph: true };

    pub fn px(pixels: Px) -> Self {
        Self { px: pixels, paragraph: false }
    }

    pub fn is_none(self) -> bool {
        self.px.is_zero() && !self.paragraph
    }

    /// The room of two margins that meet, which is the larger, as CSS margins collapse.
    pub fn meet(self, other: Self) -> Self {
        Self { px: self.px.max(other.px), paragraph: self.paragraph || other.paragraph }
    }
}

#[cfg(test)]
mod tests;
