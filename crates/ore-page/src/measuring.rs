//! How a page's text and pictures measure, as Rune draws them.

use std::cell::RefCell;
use std::collections::HashMap;

use ore_core::document::{FamilyId, Image, Weight};
use ore_layout::{Extents, Font, Measure, Own};
use ore_ui::space;
use rune::TextStyle;

use crate::Source;
use crate::page::Page;
use crate::scripts;

/// The room inside the frame of the words standing in for a picture: the half step, so the words
/// have what they can of a picture the size of an icon.
pub(crate) const AROUND_WORDS: f32 = space::XS;

/// The widest the words standing in for a picture run before they wrap: a comfortable line.
const WIDEST_WORDS: f32 = 40.0 * space::GRID;

/// Measures `page` drawn `times` as large as it is laid out.
pub(crate) struct Ruler<'p, 'a, H, S> {
    page: &'p Page<'a, H, S>,
    times: f32,
    fonts: RefCell<HashMap<FontKey, Measured>>,
}

/// What tells one [`Font`] from another, its lengths by their bits.
type FontKey = (Option<FamilyId>, bool, u32, Weight, bool, u32);

/// What of one font is measured so far. A page says the same words over and over, each a measure of
/// its own, and has far more of them than Rune keeps the measures of for the whole window.
#[derive(Default)]
struct Measured {
    extents: Option<Extents>,
    advances: HashMap<String, f32>,
}

impl<'p, 'a, H, S> Ruler<'p, 'a, H, S> {
    pub fn new(page: &'p Page<'a, H, S>, times: f32) -> Self {
        Self { page, times, fonts: RefCell::default() }
    }

    /// What is measured of `font` so far, for `measure` to answer from or add to.
    fn measured<T>(&self, font: &Font, measure: impl FnOnce(&mut Measured) -> T) -> T {
        let Font { family, code, size, weight, italic, tracking } = *font;
        let key = (family, code, size.to_bits(), weight, italic, tracking.to_bits());
        measure(self.fonts.borrow_mut().entry(key).or_default())
    }
}

impl<H: 'static, S: Source<H>> Measure for Ruler<'_, '_, H, S> {
    fn extents(&self, font: &Font) -> Extents {
        self.measured(font, |measured| {
            *measured.extents.get_or_insert_with(|| {
                let style = self.page.typefaces.style(font, self.times);
                let [ascent, descent, x_height] = reach(style).map(|share| share * font.size);
                Extents { ascent, descent, gap: 0.0, x_height }
            })
        })
    }

    fn fallbacks(&self, text: &str, font: &Font) -> [f32; 2] {
        scripts::reach(text).map(|share| share * font.size)
    }

    fn advance(&self, text: &str, font: &Font) -> f32 {
        self.measured(font, |measured| {
            if let Some(advance) = measured.advances.get(text) {
                return *advance;
            }
            let advance = rune::text::advance(text, self.page.typefaces.style(font, self.times)) / self.times;
            measured.advances.insert(text.to_owned(), advance);
            advance
        })
    }

    fn breaks(&self, text: &str) -> Vec<usize> {
        // With no room at all, a line ends wherever one may.
        let lines = rune::text::measure_lines(text, self.page.k.ty.body, Some(0.0));
        lines.into_iter().map(|(line, _)| line.start).filter(|at| *at > 0).collect()
    }

    fn picture(&self, image: &Image) -> Option<Own> {
        self.page.own(image).map(|own| match own {
            Own::Picture(_) => own,
            Own::Words(width) => Own::Words(width / self.times),
        })
    }

    fn words(&self, image: &Image, width: f32) -> f32 {
        self.page.words_height(&image.alt, width * self.times) / self.times
    }
}

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// How wide the words standing in for a picture are in their frame, on as few lines as read
    /// well.
    pub(crate) fn words_width(&self, words: &str) -> f32 {
        let (width, _) = rune::text::measure(words, &[], self.k.ty.small, Some(WIDEST_WORDS));
        width.ceil() + 2.0 * AROUND_WORDS
    }

    /// How tall they are in their frame, `width` wide.
    fn words_height(&self, words: &str, width: f32) -> f32 {
        let room = (width - 2.0 * AROUND_WORDS).max(1.0);
        let (_, height) = rune::text::measure(words, &[], self.k.ty.small, Some(room));
        height + 2.0 * AROUND_WORDS
    }
}

/// How far above its baseline the letters of `style` reach, how far below, and how tall its small
/// ones are, each by its size.
fn reach(style: TextStyle) -> [f32; 3] {
    /// What most typefaces reach, where Rune can't say.
    const TYPICAL: [f32; 3] = [0.95, 0.25, 0.5];
    /// Large enough that a letter is as tall as its design has it.
    const LARGE: f32 = 64.0;
    let (ascent, descent) = rune::text::primary_extents(style).unwrap_or((TYPICAL[0], TYPICAL[1]));
    let small = rune::text::ink("x", TextStyle { size: LARGE, tracking: 0.0, ..style });
    [ascent, descent, small.map_or(TYPICAL[2], |ink| ink.bounds[3] / LARGE)]
}
