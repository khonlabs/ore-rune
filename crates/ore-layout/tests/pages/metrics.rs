//! How the typeface the pages are set in measures, as `scripts/layout-reference/font.py` draws it:
//! the references are taken in the same one.

use std::cell::Cell;

use ore_core::Document;
use ore_core::document::{Image, ImageSource, Weight};
use ore_layout::{Extents, Font, Measure, Own};

/// The test's typeface, and the sizes of a page's pictures: `https://pictures.example/120x40.png` is
/// 120 pixels by 40.
pub struct TestType {
    pictures: Vec<Option<[f32; 2]>>,
    /// How many letters it was asked the width of.
    measured: Cell<usize>,
}

impl TestType {
    pub fn new(document: &Document) -> Self {
        Self { pictures: document.sources().iter().map(picture_size).collect(), measured: Cell::default() }
    }

    pub fn measured(&self) -> usize {
        self.measured.get()
    }
}

/// How far the typeface reaches above its baseline and below it, in thousandths of its size.
const ASCENT: f32 = 0.8;
const DESCENT: f32 = 0.2;

/// How far a browser takes text `size` pixels large to reach above and below its baseline: whole
/// pixels.
pub fn reach(size: f32) -> [f32; 2] {
    [(ASCENT * size).round(), (DESCENT * size).round()]
}

/// How wide `letter` is, in thousandths of its size.
pub fn width(letter: char, bold: bool) -> f32 {
    let width: u16 = match letter {
        '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' | '\u{ad}' => 0,
        // Thai vowels and tones above and below their letter.
        '\u{e31}' | '\u{e34}'..='\u{e39}' | '\u{e47}'..='\u{e4c}' => 0,
        ' ' | '\u{a0}' => 250,
        'i' | 'j' | 'l' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 300,
        'm' | 'w' | 'M' | 'W' => 800,
        letter if is_ideograph(letter) => 1000,
        'A'..='Z' => 600,
        _ => 500,
    };
    let bolder = if bold && width > 0 { 50 } else { 0 };
    f32::from(width + bolder) / 1000.0
}

fn is_ideograph(letter: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&letter)
}

impl Measure for TestType {
    fn extents(&self, font: &Font) -> Extents {
        Extents { ascent: ASCENT * font.size, descent: DESCENT * font.size, gap: 0.0, x_height: 0.5 * font.size }
    }

    /// Its one typeface has every letter.
    fn fallbacks(&self, _: &str, _: &Font) -> [f32; 2] {
        [0.0; 2]
    }

    fn advance(&self, text: &str, font: &Font) -> f32 {
        self.measured.set(self.measured.get() + text.len());
        let bold = font.weight >= Weight::SEMIBOLD;
        let wide = |letter: char| {
            let width = width(letter, bold) * font.size;
            if width > 0.0 { width + font.tracking } else { width }
        };
        text.chars().map(wide).sum()
    }

    /// As a browser breaks lines, of what the pages hold: after spaces, after a hyphen between
    /// letters, and beside ideographs.
    fn breaks(&self, text: &str) -> Vec<usize> {
        let letters: Vec<(usize, char)> = text.char_indices().collect();
        let mut breaks = Vec::new();
        for i in 1..letters.len() {
            let (at, next) = letters[i];
            let last = letters[i - 1].1;
            let after_hyphen = || last == '-' && next.is_alphanumeric() && i > 1 && letters[i - 2].1.is_alphanumeric();
            let beside_ideograph = || is_ideograph(next) || is_ideograph(last);
            let ends_word = matches!(last, ' ' | '\u{200b}') || after_hyphen() || beside_ideograph();
            if ends_word && !matches!(next, ' ' | '\u{a0}') && last != '\u{a0}' {
                breaks.push(at);
            }
        }
        breaks
    }

    fn picture(&self, image: &Image) -> Option<Own> {
        self.pictures.get(image.source.index()).copied().flatten().map(Own::Picture)
    }

    fn words(&self, _: &Image, _: f32) -> f32 {
        0.0
    }
}

fn picture_size(source: &ImageSource) -> Option<[f32; 2]> {
    let ImageSource::Remote(href) = source else {
        return None;
    };
    let name = href.as_str().rsplit('/').next()?.strip_suffix(".png")?;
    let (width, height) = name.split_once('x')?;
    Some([width.parse().ok()?, height.parse().ok()?])
}
