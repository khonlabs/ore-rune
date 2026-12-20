use rune_kit::Kit;

use super::*;

#[test]
fn leading_type_is_medium_never_bold_and_the_larger_the_tighter() {
    let k = Kit::neutral(true);
    let ranked = [eyebrow(&k), heading(&k), title(&k), figure(&k), hero(&k)];

    assert!(ranked.is_sorted_by(|a, b| a.size < b.size));
    assert!(ranked.is_sorted_by(|a, b| a.tracking >= b.tracking), "the larger, the tighter");
    assert!(ranked.iter().all(|style| style.weight == k.ty.ui_medium.weight), "a step over running text, no more");
    assert!(ranked.iter().all(|style| style.line_height >= style.size), "no line is shorter than its letters");
}

#[test]
fn a_title_and_a_heading_are_set_at_the_size_of_a_calm_title() {
    let k = Kit::neutral(true);
    for style in [title(&k), heading(&k)] {
        assert!((15.0..=16.0).contains(&style.size), "{}", style.size);
        assert!(style.line_height / style.size >= 1.4, "with room to breathe: {}", style.line_height);
    }
}

#[test]
fn it_grows_with_the_size_the_person_reads_at() {
    let k = Kit::neutral(true);
    let larger = k.with_text_scale(1.5);

    assert_eq!(title(&larger).size, title(&k).size * 1.5);
    assert_eq!(title(&larger).line_height, title(&k).line_height * 1.5);
}
