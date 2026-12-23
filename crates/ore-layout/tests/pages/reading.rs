//! What is Ore's to say of a layout, not a browser's.

use ore_core::Document;
use ore_core::document::{Block, ColorScheme, Px, Sides, Weight, Window};
use ore_layout::{Fit, Fragment, Manner, Page, Reading, Shown, Type, layout};

use crate::metrics::TestType;

/// The reader's type: 10 pixels large, so that a letter is 5 of them wide, on lines 20 tall.
pub const READING: Reading = Reading {
    scale: 1.0,
    body: Type { size: 10.0, line: 20.0 },
    headings: [Type { size: 20.0, line: 30.0 }; 6],
    code: Type { size: 10.0, line: 15.0 },
    bold: Weight::BOLD,
    paragraph: 12.0,
    item: 4.0,
    quote_line: 2.0,
    quote_indent: 14.0,
    marker: 16.0,
    marker_gap: 8.0,
};

/// What a page shows: its size, its texts' words and places in the order they read, and the places
/// of everything else.
#[derive(Debug, Default)]
struct Found {
    size: [f32; 2],
    texts: Vec<(String, [f32; 4])>,
    others: Vec<[f32; 4]>,
}

impl Found {
    /// The page `html` as `manner` sets it in `width`, as wide as `fit` has it.
    fn of(html: &str, width: f32, manner: Manner, fit: Fit) -> Self {
        let document = ore_mime::document::from_html(html);
        let document: &Document = document.in_window(Window { scheme: ColorScheme::Light, width: Px::new(width) });
        let page = Page { width, margin: Sides::default(), padding: Sides::default(), fit, manner };
        let blocks: Vec<&Block> = document.blocks.iter().collect();
        let laid = layout(&blocks, &page, &TestType::new(document));
        let mut found = Self { size: laid.size, ..Self::default() };
        laid.fragments.iter().for_each(|fragment| found.add(fragment, [0.0; 2]));
        found
    }

    fn read(html: &str, width: f32) -> Self {
        Self::of(html, width, Manner::Read(READING), Fit::Fill)
    }

    fn designed(html: &str, width: f32) -> Self {
        Self::of(html, width, Manner::Designed, Fit::Fill)
    }

    fn add(&mut self, fragment: &Fragment<'_>, from: [f32; 2]) {
        let at = [from[0] + fragment.at[0], from[1] + fragment.at[1]];
        let place = [at[0], at[1], fragment.size[0], fragment.size[1]];
        match &fragment.shown {
            Shown::Box(boxed) => {
                if boxed.look.paints() {
                    self.others.push(place);
                }
                boxed.inside.iter().for_each(|inner| self.add(inner, at));
            }
            Shown::Text(lines) => {
                let on = |line: &ore_layout::Line| lines.text.content()[line.range.clone()].trim_end().to_owned();
                self.texts.push((lines.lines.iter().map(on).collect::<Vec<_>>().join("/"), place));
            }
            _ => self.others.push(place),
        }
    }

    fn words(&self) -> Vec<&str> {
        self.texts.iter().map(|(words, _)| words.as_str()).collect()
    }
}

#[test]
fn words_nobody_designed_are_set_as_the_reader_sets_them() {
    let found = Found::read("<h1>Plan</h1><p>One<p>Two", 200.0);
    let tops: Vec<[f32; 2]> = found.texts.iter().map(|(_, [_, top, _, height])| [*top, *height]).collect();
    assert_eq!(tops, [[0.0, 30.0], [42.0, 20.0], [74.0, 20.0]], "a paragraph's room between each two");
    assert_eq!(found.size, [200.0, 94.0], "and none at its edges");
}

#[test]
fn what_someone_else_wrote_stands_in_from_the_readers_line() {
    let found = Found::read("<p>Yes.</p><blockquote type=cite><p>Shall we?<p>Soon?</blockquote>", 200.0);
    assert_eq!(found.others.first(), Some(&[0.0, 32.0, 2.0, 52.0]), "as tall as what it quotes");
    assert_eq!(found.texts[1].1[..2], [16.0, 32.0]);
}

#[test]
fn a_bubble_is_as_wide_as_what_it_says_and_no_wider_than_its_room() {
    let bubble = |html: &str| Found::of(html, 100.0, Manner::Read(READING), Fit::Hug).size;
    assert_eq!(bubble("<p>Hello"), [22.0, 20.0], "as wide as its word");
    assert_eq!(bubble("<p>One of these<p>Two"), [56.0, 52.0], "or its widest line");
    assert_eq!(bubble("<p>More than a line of this has words")[0], 100.0);
}

#[test]
fn a_page_wider_than_its_room_gives_way() {
    let picture = Found::designed("<img src=https://pictures.example/400x200.png width=400 height=200>", 100.0);
    assert_eq!(picture.others, [[0.0, 0.0, 100.0, 50.0]], "its pictures shrink in their shape");

    let table = "<table width=400 cellspacing=0 cellpadding=0><tr><td width=200>North<td width=200>South</table>";
    let table = Found::designed(table, 100.0);
    assert_eq!((table.size[0], table.words()), (100.0, vec!["North", "South"]), "its tables take what there is");

    let kept = Found::read("<pre>first second third fourth</pre>", 80.0);
    assert_eq!(kept.words(), ["first second/third fourth"], "and lines kept whole break between words");

    let cells = "<td>Column".repeat(20);
    let wide = Found::designed(&format!("<table><tr>{cells}</table>"), 100.0);
    assert!(wide.size[0] > 400.0, "but no word breaks for a column to fit: {:?}", wide.size);
}

const BADGE: &str = "<b style=\"display:inline-block;padding:2px;background:#eee\">New</b>";

#[test]
fn what_says_something_among_a_lines_words_parts_them() {
    let found = Found::designed(&format!("<div>Read {BADGE} mail</div>"), 400.0);
    assert_eq!(found.words(), ["Read", "New", " mail"], "in the order they read");
    let ends = |(_, [left, _, width, _]): &(String, [f32; 4])| [*left, left + width];
    let [before, badge, after] = [0, 1, 2].map(|n| ends(&found.texts[n]));
    assert!(before[1] <= badge[0] && badge[1] <= after[0], "none over another: {:?}", found.texts);

    // The lines above and below it go on as a text each.
    let found = Found::designed(&format!("<div>one two<br>three {BADGE}<br>four<br>five</div>"), 400.0);
    assert_eq!(found.words(), ["one two", "three", "New", "four/five"]);
}

#[test]
fn a_picture_among_a_lines_words_leaves_them_one_text() {
    let picture = "<img src=https://pictures.example/10x10.png>";
    let found = Found::designed(&format!("<div>Look {picture} here</div>"), 400.0);
    assert_eq!((found.words(), found.others.len()), (vec!["Look  here"], 1));
    // Pictures alone say nothing, whatever room is between them, but for a line under it.
    assert!(Found::designed(&format!("<div>{picture}&nbsp;{picture}</div>"), 400.0).texts.is_empty());
    assert_eq!(Found::designed(&format!("<div>{picture}<u>&nbsp;</u></div>"), 400.0).texts.len(), 1);
    assert_eq!(Found::designed("<div>&nbsp;</div>", 400.0).texts.len(), 1, "a blank line is one");
}

#[test]
fn a_line_that_runs_from_the_right_is_parted_from_the_right() {
    let found = Found::designed(&format!("<div dir=rtl>שלום {BADGE} לך</div>"), 400.0);
    let lefts: Vec<f32> = found.texts.iter().map(|(_, [left, ..])| *left).collect();
    assert!(lefts[0] > lefts[1] && lefts[1] > lefts[2], "{:?}", found.texts);
    let [left, _, width, _] = found.texts[0].1;
    assert!((left + width - 400.0).abs() < 0.5, "{:?}", found.texts);
}
