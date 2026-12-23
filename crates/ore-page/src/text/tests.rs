use ore_core::document::{LinkSpan, Styled};

use super::*;

#[test]
fn places_in_a_text_move_past_the_breaks_added_before_them() {
    // "one two three", broken after "one " and after "two ".
    let broken = Broken { text: "one \ntwo \nthree".to_owned(), from: 0, breaks: vec![4, 8] };
    assert_eq!(&broken.text[broken.range(&(4..7))], "two");
    assert_eq!(&broken.text[broken.range(&(0..4))], "one ", "a run ends before the break added there");
    assert_eq!(&broken.text[broken.range(&(2..13))], "e \ntwo \nthree", "and one over it takes it in");
    assert_eq!(broken.range(&(13..13)), 15..15);
}

#[test]
fn a_text_is_cut_where_its_style_changes_and_its_links_start_and_end() {
    let leaning = Style { italic: true, ..Style::PLAIN };
    let href = Href::parse("https://x.example").expect("an address");
    let text = Text::new(
        "one two three".to_owned(),
        vec![Styled { range: 0..7, style: leaning }],
        vec![LinkSpan { range: 4..13, href }],
    );
    let cut: Vec<_> = stretches(&text).into_iter().map(|run| (run.bytes, run.style.italic, run.is_link)).collect();
    assert_eq!(cut, [(0..4, true, false), (4..7, true, true), (7..13, false, true)]);
}

#[test]
fn a_word_starts_at_its_first_letter_but_not_after_an_apostrophe() {
    let text = "it's a two-part, 2nd one";
    let starts: Vec<&str> = word_starts(text, 0..text.len()).map(|at| &text[at]).collect();
    assert_eq!(starts, ["i", "a", "t", "p", "2", "o"]);
    // A run that starts inside a word starts none there.
    assert_eq!(word_starts(text, 1..6).map(|at| at.start).collect::<Vec<_>>(), [5]);
}
