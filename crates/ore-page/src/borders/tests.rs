use super::*;

/// The colour `hex` as a frame line is given it, and as it is written.
fn shaded(hex: u32, line: Line, edge: Edge, is_outer: bool) -> String {
    shade(srgb(hex), line, edge, is_outer).hex()
}

#[test]
fn a_carved_line_is_dark_where_no_light_falls_and_light_where_it_does() {
    let blue = 0x78_78ff;
    let of = |line, edge| shaded(blue, line, edge, true);
    assert_eq!(of(Line::Solid, Edge::Top), "#7878ffff", "one that isn't is as it is");
    assert_eq!(of(Line::Inset, Edge::Top), of(Line::Outset, Edge::Bottom));
    assert_eq!(of(Line::Inset, Edge::Right), of(Line::Outset, Edge::Left));
    assert_ne!(of(Line::Inset, Edge::Top), of(Line::Inset, Edge::Bottom));
    // The two halves of a groove are the other way round from each other, and from a ridge's.
    assert_eq!(shaded(blue, Line::Groove, Edge::Left, true), shaded(blue, Line::Ridge, Edge::Left, false));
    assert_ne!(shaded(blue, Line::Groove, Edge::Left, true), shaded(blue, Line::Groove, Edge::Left, false));
}

#[test]
fn black_has_shades_to_be_seen_by() {
    assert_eq!(shaded(0, Line::Inset, Edge::Top, true), "#545454ff");
    assert_eq!(shaded(0, Line::Inset, Edge::Bottom, true), "#a8a8a8ff");
}

#[test]
fn a_double_lines_two_are_a_third_of_it_each_in_whole_pixels() {
    for (width, each) in [(3.0, 1.0), (4.0, 1.0), (5.0, 2.0), (6.0, 2.0), (7.0, 2.0), (8.0, 3.0)] {
        assert_eq!(third(width) * width, each, "of {width}");
    }
}

#[test]
fn dashes_are_spaced_for_a_line_to_end_in_a_whole_one() {
    for run in [40.0, 97.0, 251.0] {
        let [dash, gap] = dashes(Line::Dashed, 2.0);
        let spaced = evened(run, dash, gap);
        let count = (run + spaced) / (dash + spaced);
        assert!((count - count.round()).abs() < 0.001, "{count} dashes on {run}");
        assert!((spaced - gap).abs() < gap / 2.0, "{spaced} between them, not {gap}");
    }
}

#[test]
fn sides_meet_along_the_diagonal_of_their_corner() {
    let widths = [4.0, 0.0, 0.0, 10.0];
    let size = [100.0, 50.0];
    assert_eq!(band(Edge::Top, widths, size, 0.0, 1.0), [[0.0, 0.0], [100.0, 0.0], [100.0, 4.0], [10.0, 4.0]]);
    assert_eq!(band(Edge::Left, widths, size, 0.0, 1.0), [[0.0, 50.0], [0.0, 0.0], [10.0, 4.0], [10.0, 50.0]]);
}
