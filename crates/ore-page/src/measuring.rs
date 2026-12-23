//! How a page's text and pictures measure, as Rune draws them.

use ore_core::document::Image;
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
}

impl<'p, 'a, H, S> Ruler<'p, 'a, H, S> {
    pub fn new(page: &'p Page<'a, H, S>, times: f32) -> Self {
        Self { page, times }
    }
}

impl<H: 'static, S: Source<H>> Measure for Ruler<'_, '_, H, S> {
    fn extents(&self, font: &Font) -> Extents {
        let style = self.page.typefaces.style(font, self.times);
        let [ascent, descent, x_height] = reach(style).map(|share| share * font.size);
        Extents { ascent, descent, gap: 0.0, x_height }
    }

    fn fallbacks(&self, text: &str, font: &Font) -> [f32; 2] {
        scripts::reach(text).map(|share| share * font.size)
    }

    fn advance(&self, text: &str, font: &Font) -> f32 {
        rune::text::advance(text, self.page.typefaces.style(font, self.times)) / self.times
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
