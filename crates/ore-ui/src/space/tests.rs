use super::*;

#[test]
fn every_token_sits_on_the_grid_or_its_half_step() {
    for token in [SM, MD, LG, XL, FRAME_INSET] {
        assert_eq!(token % GRID, 0.0, "{token} is off the 8 pt grid");
    }
    assert_eq!(XS * 2.0, GRID);
}
