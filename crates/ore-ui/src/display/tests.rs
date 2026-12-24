use rune_kit::Kit;

use super::*;

#[test]
fn a_title_is_calm_medium_never_bold_with_room_to_breathe() {
    let k = Kit::neutral(true);
    let style = title(&k);

    assert_eq!(style.weight, k.ty.ui_medium.weight, "a step over running text, no more");
    assert!((15.0..=16.0).contains(&style.size), "{}", style.size);
    assert!(style.line_height / style.size >= 1.4, "{}", style.line_height);
}

#[test]
fn it_grows_with_the_size_the_person_reads_at() {
    let k = Kit::neutral(true);
    let larger = k.with_text_scale(1.5);

    assert_eq!(title(&larger).size, title(&k).size * 1.5);
    assert_eq!(title(&larger).line_height, title(&k).line_height * 1.5);
}
