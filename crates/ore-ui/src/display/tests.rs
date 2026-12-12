use rune_kit::Kit;

use super::*;

#[test]
fn larger_type_is_heavier_and_set_tighter() {
    let k = Kit::neutral(true);
    let ranked = [eyebrow(&k), heading(&k), figure(&k), title(&k), banner(&k), hero(&k)];

    assert!(ranked.is_sorted_by(|a, b| a.size < b.size));
    assert!(ranked.is_sorted_by(|a, b| a.tracking >= b.tracking), "the larger, the tighter");
    assert!(ranked.iter().all(|style| style.weight >= k.ty.ui_medium.weight));
    assert!(ranked.iter().all(|style| style.line_height >= style.size), "no line is shorter than its letters");
}

#[test]
fn it_grows_with_the_size_the_person_reads_at() {
    let k = Kit::neutral(true);
    let larger = k.with_text_scale(1.5);

    assert_eq!(title(&larger).size, title(&k).size * 1.5);
    assert_eq!(title(&larger).line_height, title(&k).line_height * 1.5);
}
