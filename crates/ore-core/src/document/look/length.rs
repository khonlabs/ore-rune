//! Lengths a page sets: CSS pixels, which Ore draws as points, and shares of what holds a box.

/// The size, in pixels, of text a page leaves at the reader's own: what `1em` is there, and what
/// the page's relative sizes (`small`, `<font size>`) are shares of.
pub const READING: f32 = 14.0;

/// A length in CSS pixels, kept to a 64th of one as browsers keep theirs, so two documents read
/// from the same page are equal. Negative where a page pulls a box over what is beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Px(i32);

impl Px {
    pub const ZERO: Self = Self(0);

    /// The longest length kept, either way: past it a page is only trying to push its boxes off
    /// any screen.
    const MOST: f32 = 100_000.0;

    /// `pixels`, rounded to a 64th; an unreadable length is zero.
    pub fn new(pixels: f32) -> Self {
        if !pixels.is_finite() {
            return Self::ZERO;
        }
        Self((pixels.clamp(-Self::MOST, Self::MOST) * 64.0).round() as i32)
    }

    /// So many whole pixels.
    pub const fn whole(pixels: i16) -> Self {
        Self(pixels as i32 * 64)
    }

    pub fn get(self) -> f32 {
        self.0 as f32 / 64.0
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }
}

/// How large a length is asked to be: so many pixels and a share of what holds it, together, as
/// `calc(100% - 20px)` adds them; most lengths are one or the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Length {
    px: Px,
    /// In thousandths of a percent: 100 000 is all of it.
    share: i32,
}

impl Length {
    pub const ZERO: Self = Self { px: Px::ZERO, share: 0 };
    /// All of what holds it.
    pub const FULL: Self = Self { px: Px::ZERO, share: 100_000 };

    /// The largest share kept, either way: ten thousand percent.
    const MOST: f32 = 10_000.0;

    pub fn px(pixels: f32) -> Self {
        Self { px: Px::new(pixels), share: 0 }
    }

    /// `percent` of what holds it.
    pub fn percent(percent: f32) -> Self {
        let percent = if percent.is_finite() { percent.clamp(-Self::MOST, Self::MOST) } else { 0.0 };
        Self { px: Px::ZERO, share: (percent * 1000.0).round() as i32 }
    }

    /// `percent` of what holds it and `pixels` besides.
    pub fn sum(percent: f32, pixels: f32) -> Self {
        Self { px: Px::new(pixels), ..Self::percent(percent) }
    }

    /// Its pixels, where what holds it is `whole` pixels long.
    pub fn of(self, whole: f32) -> f32 {
        self.px.get() + whole * self.fraction()
    }

    /// Its pixels, where it is no share of anything: `None` for one that waits for what holds it.
    pub fn fixed(self) -> Option<f32> {
        (self.share == 0).then(|| self.px.get())
    }

    /// Its share of what holds it, 1 being all of it, besides its pixels.
    pub fn fraction(self) -> f32 {
        self.share as f32 / 100_000.0
    }

    /// Whether it takes a share of what holds it.
    pub fn is_share(self) -> bool {
        self.share != 0
    }

    pub fn is_zero(self) -> bool {
        self == Self::ZERO
    }
}

impl From<Px> for Length {
    fn from(px: Px) -> Self {
        Self { px, share: 0 }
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

    /// Of `[top, right, bottom, left]`.
    pub fn of([top, right, bottom, left]: [T; 4]) -> Self {
        Self { top, right, bottom, left }
    }

    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> Sides<U> {
        Sides { top: f(self.top), right: f(self.right), bottom: f(self.bottom), left: f(self.left) }
    }
}

/// How wide a box asks to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extent {
    Length(Length),
    /// As wide as what it holds, and no wider than its room (`fit-content`).
    Fit,
    /// As wide as its longest unbreakable run (`min-content`).
    Least,
    /// As wide as what it holds on one line (`max-content`).
    Most,
}

impl Extent {
    pub fn px(pixels: f32) -> Self {
        Self::Length(Length::px(pixels))
    }

    pub fn percent(percent: f32) -> Self {
        Self::Length(Length::percent(percent))
    }

    /// Its length, where it asks for one.
    pub fn length(self) -> Option<Length> {
        match self {
            Self::Length(length) => Some(length),
            Self::Fit | Self::Least | Self::Most => None,
        }
    }
}

/// The room beside a box: a length, or what is left over, which sets a box narrower than its
/// place in the middle when it is on both sides (`margin: 0 auto`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Margin {
    Length(Length),
    Auto,
}

impl Margin {
    pub const NONE: Self = Self::Length(Length::ZERO);

    pub fn px(pixels: f32) -> Self {
        Self::Length(Length::px(pixels))
    }

    /// Its pixels beside a box in room `whole` pixels wide; none where it takes what is left over.
    pub fn of(self, whole: f32) -> f32 {
        match self {
            Self::Length(length) => length.of(whole),
            Self::Auto => 0.0,
        }
    }

    pub fn is_auto(self) -> bool {
        self == Self::Auto
    }
}

impl Default for Margin {
    fn default() -> Self {
        Self::NONE
    }
}

/// Room the page leaves between the blocks around it, which their margins make where they meet.
/// It keeps apart what the page set itself and a paragraph's own room, which a browser sets and the
/// reader may set its own way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Space {
    /// The most any of the margins that meet asks for.
    pub most: Px,
    /// The furthest any of them pulls the blocks together: zero or less.
    pub pull: Px,
    /// The room a browser leaves around the blocks where the page said nothing of it: a paragraph's
    /// own, a list's or a heading's.
    pub own: Px,
}

impl Space {
    /// The room between paragraphs, as the reader sets it.
    pub const PARAGRAPH: Self = Self { most: Px::ZERO, pull: Px::ZERO, own: Px::whole(READING as i16) };

    /// A margin of `pixels` the page set.
    pub fn px(pixels: Px) -> Self {
        Self { most: pixels.max(Px::ZERO), pull: pixels.min(Px::ZERO), own: Px::ZERO }
    }

    /// A margin of `pixels` a browser sets where the page doesn't.
    pub fn own(pixels: Px) -> Self {
        Self { own: pixels.max(Px::ZERO), ..Self::default() }
    }

    pub fn is_none(self) -> bool {
        self == Self::default()
    }

    /// The room of margins that meet, as CSS margins collapse: the largest, less the furthest pull.
    pub fn meet(self, other: Self) -> Self {
        Self { most: self.most.max(other.most), pull: self.pull.min(other.pull), own: self.own.max(other.own) }
    }

    /// How tall it is as a browser leaves it.
    pub fn as_designed(self) -> f32 {
        self.most.max(self.own).get() + self.pull.get()
    }

    /// How tall it is where the reader leaves `paragraph` pixels between paragraphs.
    pub fn as_read(self, paragraph: f32) -> f32 {
        let own = if self.own.is_zero() { 0.0 } else { paragraph };
        self.most.get().max(own) + self.pull.get()
    }
}
