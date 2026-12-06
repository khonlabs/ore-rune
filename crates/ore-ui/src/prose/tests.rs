use rune_kit::Kit;

use super::*;

#[test]
fn headings_step_down_to_running_text() {
    let k = Kit::neutral(false);
    let scale = TextScale::ACTUAL;
    let sizes: Vec<f32> = (1..=6).map(|level| heading(&k, level, scale).size).collect();
    assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]), "{sizes:?}");
    assert_eq!(heading(&k, 6, scale).size, body(&k, scale).size);
    assert!((1..=6).all(|level| heading(&k, level, scale).weight == BOLD));
}

#[test]
fn spacing_keeps_to_the_grid() {
    for gap in [BLOCK_GAP, ITEM_GAP] {
        assert_eq!(gap % space::XS, 0.0, "{gap} is off the half step");
    }
}

#[test]
fn the_steps_rise_and_the_size_as_written_is_one_of_them() {
    assert!(TextScale::STEPS.windows(2).all(|pair| pair[0] < pair[1]), "{:?}", TextScale::STEPS);
    assert!(TextScale::STEPS.contains(&TextScale::ACTUAL.percent()));
    assert_eq!(TextScale::default(), TextScale::ACTUAL);
    assert!(TextScale::ACTUAL.is_actual());
    assert!(!TextScale::nearest(110).is_actual());
}

#[test]
fn growing_and_shrinking_walk_the_steps_and_stop_only_at_the_ends() {
    let mut grown = vec![TextScale::nearest(80)];
    while let Some(next) = grown.last().and_then(|scale| scale.bigger()) {
        grown.push(next);
    }
    assert_eq!(grown.iter().map(|scale| scale.percent()).collect::<Vec<_>>(), TextScale::STEPS);

    let largest = TextScale::nearest(200);
    assert_eq!(largest.bigger(), None);
    assert_eq!(largest.smaller(), Some(TextScale::nearest(175)));
    let smallest = TextScale::nearest(80);
    assert_eq!(smallest.smaller(), None);
    assert_eq!(TextScale::ACTUAL.smaller().and_then(TextScale::bigger), Some(TextScale::ACTUAL));
}

/// A size outside the steps, or between two, lands on the closest, the smaller when two are as close.
#[test]
fn a_stray_size_lands_on_a_step() {
    let landings = [
        (0, 80),
        (-40, 80),
        (79, 80),
        (85, 80),
        (86, 90),
        (100, 100),
        (105, 100),
        (106, 110),
        (137, 125),
        (138, 150),
        (163, 175),
        (1000, 200),
        (i64::MIN, 80),
        (i64::MAX, 200),
    ];
    for (kept, landing) in landings {
        assert_eq!(TextScale::nearest(kept).percent(), landing, "{kept}");
    }
    for step in TextScale::STEPS {
        assert_eq!(TextScale::nearest(i64::from(step)).percent(), step);
    }
}

#[test]
fn only_the_text_grows_its_lines_on_whole_points() {
    let k = Kit::neutral(false);
    assert_eq!(body(&k, TextScale::ACTUAL), k.ty.body, "the size as written is the kit's");

    let double = TextScale::nearest(200);
    let (written, doubled) = (heading(&k, 1, TextScale::ACTUAL), heading(&k, 1, double));
    assert_eq!(doubled.size, written.size * 2.0);
    assert_eq!(doubled.line_height, written.line_height * 2.0);
    assert_eq!((doubled.weight, doubled.family), (written.weight, written.family));

    for scale in TextScale::STEPS.map(i64::from).map(TextScale::nearest) {
        for style in [body(&k, scale), heading(&k, 2, scale), preformatted(&k, scale)] {
            assert_eq!(style.line_height.fract(), 0.0, "{scale:?}: {style:?}");
        }
    }
    assert_eq!(double.length(space::MD), space::XL);
}
