//! Pages no browser was asked about: cut short, run together, or sized as nobody would. Each is laid
//! out all the same, in no more work than it is worth.

use ore_core::document::{ColorScheme, Px, Sides, Window};
use ore_layout::{Fit, Manner, Page, layout};

use crate::metrics::TestType;
use crate::reading::READING;

/// How many pages are damaged, each from one of the pages beside this file.
const DAMAGED: usize = 2_000;

const WIDTHS: [f32; 5] = [0.0, 1.0, 217.0, 700.0, 5_000.0];

const LENGTHS: [&str; 12] = [
    "-1px",
    "0",
    "1e30px",
    "-1e30px",
    "99999999px",
    "0.0001px",
    "NaN",
    "100%",
    "-50%",
    "calc(100% - 9999px)",
    "auto",
    "min-content",
];

const LENGTHY: [&str; 16] = [
    "width",
    "height",
    "min-width",
    "max-width",
    "min-height",
    "max-height",
    "padding",
    "margin",
    "left",
    "top",
    "border-width",
    "font-size",
    "line-height",
    "letter-spacing",
    "text-indent",
    "gap",
];

const STANDS: [&str; 14] = [
    "display:flex",
    "display:inline-flex",
    "display:grid",
    "display:table",
    "display:inline-table",
    "display:table-row",
    "display:table-cell",
    "display:inline-block",
    "display:contents",
    "float:left",
    "float:right",
    "position:absolute",
    "position:relative",
    "white-space:nowrap",
];

#[test]
fn a_damaged_page_is_laid_out_all_the_same() {
    let pages: Vec<String> = crate::pages().into_iter().map(|(_, html)| html).collect();
    let mut chance = Chance(0x9e37_79b9_7f4a_7c15);
    for _ in 0..DAMAGED {
        let html = damaged(&pages, &mut chance);
        let width = *chance.one_of(&WIDTHS);
        let manner = *chance.one_of(&[Manner::Designed, Manner::Read(READING)]);
        let (size, measured) = laid_out(&html, width, manner);
        assert!(size.iter().all(|side| side.is_finite()), "{size:?} at {width}:\n{html}");
        assert!(measured < 200 * (html.len() + 100), "{measured} letters measured at {width}:\n{html}");
    }
}

#[test]
fn a_word_of_many_lines_is_measured_a_line_at_a_time() {
    let word = "abcdefgh".repeat(5_000);
    let (size, measured) = laid_out(&format!("<p>{word}</p>"), 200.0, Manner::Designed);
    assert!(size[1] > 5_000.0, "it goes on over more than a thousand lines");
    assert!(measured < 40 * word.len(), "{measured} letters measured for {}", word.len());
}

/// The page `html` as `manner` sets it in `width`: how large it is, and how many letters were measured for it.
fn laid_out(html: &str, width: f32, manner: Manner) -> ([f32; 2], usize) {
    let document = ore_mime::document::from_html(html);
    let document = document.in_window(Window { scheme: ColorScheme::Light, width: Px::new(width) });
    let none = Sides::default();
    let page = Page { width, margin: none, padding: none, fit: Fit::Fill, manner };
    let measure = TestType::new(document);
    let size = layout(&document.blocks.iter().collect::<Vec<_>>(), &page, &measure).size;
    (size, measure.measured())
}

/// One of `pages` with a few things done to it.
fn damaged(pages: &[String], chance: &mut Chance) -> String {
    let mut html = chance.one_of(pages).clone();
    for _ in 0..=chance.below(5) {
        match chance.below(4) {
            // Some of it missing.
            0 => {
                let from = chance.place_in(&html);
                let to = html.floor_char_boundary(from + chance.below(400));
                html.replace_range(from..to.max(from), "");
            }
            // A piece of another in the middle of it.
            1 => {
                let other = chance.one_of(pages);
                let from = chance.place_in(other);
                let piece = &other[from..other.floor_char_boundary(from + 500)];
                html.insert_str(chance.place_in(&html), piece);
            }
            // Or one of its boxes made another size, or stood another way.
            what => {
                let style = match what {
                    2 => format!("{}:{};", chance.one_of(&LENGTHY), chance.one_of(&LENGTHS)),
                    _ => format!("{};", chance.one_of(&STANDS)),
                };
                let styles: Vec<usize> = html.match_indices("style=\"").map(|(at, found)| at + found.len()).collect();
                if !styles.is_empty() {
                    html.insert_str(*chance.one_of(&styles), &style);
                }
            }
        }
    }
    html
}

/// Numbers by chance, the same ones every time (xorshift).
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    fn one_of<'a, T>(&mut self, things: &'a [T]) -> &'a T {
        &things[self.below(things.len())]
    }

    fn place_in(&mut self, html: &str) -> usize {
        html.floor_char_boundary(self.below(html.len() + 1))
    }
}
