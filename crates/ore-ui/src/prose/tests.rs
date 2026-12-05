use rune_kit::Kit;

use super::*;

#[test]
fn headings_step_down_to_running_text() {
    let k = Kit::neutral(false);
    let sizes: Vec<f32> = (1..=6).map(|level| heading(&k, level).size).collect();
    assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]), "{sizes:?}");
    assert_eq!(heading(&k, 6).size, body(&k).size);
    assert!((1..=6).all(|level| heading(&k, level).weight == BOLD));
}

#[test]
fn spacing_keeps_to_the_grid() {
    for gap in [BLOCK_GAP, ITEM_GAP] {
        assert_eq!(gap % space::XS, 0.0, "{gap} is off the half step");
    }
}
