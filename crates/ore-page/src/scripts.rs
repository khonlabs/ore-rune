//! The scripts most typefaces have no letters of, and how tall the ones that do are: Rune sets their
//! words in one of those behind the page's own, and says how wide they come out but not how tall.

/// How far the typefaces that set the scripts in `words` reach above their baseline and below it, by
/// the size of the text: nothing where they are all of the page's own.
pub(crate) fn reach(words: &str) -> [f32; 2] {
    let mut found = [false; SCRIPTS.len()];
    if !words.is_ascii() {
        let mut last = None;
        for letter in words.chars().filter(|letter| *letter >= FIRST) {
            let of = SCRIPTS.iter().position(|script| (script.first..=script.last).contains(&letter));
            if let Some(script) = of.filter(|_| of != last) {
                found[script] = true;
                last = of;
            }
        }
    }
    let found = SCRIPTS.iter().zip(found).filter(|(_, is_found)| *is_found);
    found.fold([0.0; 2], |[above, below], (Script { reach, .. }, _)| [reach[0].max(above), reach[1].max(below)])
}

/// A stretch of letters set in a typeface of their own, and how far that reaches: what those of
/// macOS, Windows and Noto do, about.
struct Script {
    first: char,
    last: char,
    reach: [f32; 2],
}

const fn script(first: char, last: char, reach: [f32; 2]) -> Script {
    Script { first, last, reach }
}

/// The first letter of any of [`SCRIPTS`].
const FIRST: char = '\u{590}';

const SCRIPTS: [Script; 11] = [
    // Hebrew.
    script('\u{590}', '\u{5ff}', [1.07, 0.29]),
    // Arabic.
    script('\u{600}', '\u{8ff}', [1.07, 0.35]),
    // The scripts of India and Sri Lanka.
    script('\u{900}', '\u{dff}', [1.07, 0.4]),
    // Thai and Lao.
    script('\u{e00}', '\u{eff}', [1.06, 0.45]),
    // Burmese.
    script('\u{1000}', '\u{109f}', [1.07, 0.6]),
    // Khmer.
    script('\u{1780}', '\u{17ff}', [1.07, 0.5]),
    // Chinese and Japanese, their marks, and Korean.
    script('\u{2e80}', '\u{9fff}', HAN),
    script('\u{ac00}', '\u{d7ff}', HAN),
    script('\u{f900}', '\u{ffef}', HAN),
    script('\u{20000}', '\u{3ffff}', HAN),
    // Emoji.
    script('\u{1f000}', '\u{1faff}', [0.95, 0.25]),
];

const HAN: [f32; 2] = [1.06, 0.3];
