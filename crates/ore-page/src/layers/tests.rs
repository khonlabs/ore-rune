use ore_core::document::{self, Stop};

use super::*;

const RED: document::Color = document::Color::rgb(255, 0, 0);
const BLUE: document::Color = document::Color::rgb(0, 0, 255);

fn blend(stops: &[(document::Color, Option<Length>)], repeats: bool) -> Blend {
    let stops = stops.iter().map(|(color, at)| Stop { color: *color, at: *at }).collect();
    Blend { shape: BlendShape::Along(900), stops, repeats }
}

/// Where the colours of `blend` stand along a line 200 long.
fn places(blend: &Blend) -> Vec<f32> {
    stops(blend, 200.0).iter().map(|(at, _)| (at * 1000.0).round() / 1000.0).collect()
}

#[test]
fn colours_that_dont_say_where_they_stand_are_spread_between_those_that_do() {
    let at = |percent: f32| Some(Length::percent(percent));
    assert_eq!(places(&blend(&[(RED, None), (BLUE, None), (RED, None)], false)), [0.0, 0.5, 1.0]);
    assert_eq!(
        places(&blend(&[(RED, at(20.0)), (BLUE, None), (RED, at(60.0)), (BLUE, None)], false)),
        [0.2, 0.4, 0.6, 1.0]
    );
    // One before the one it follows stands with it.
    assert_eq!(places(&blend(&[(RED, at(50.0)), (BLUE, at(20.0)), (RED, None)], false)), [0.5, 0.5, 1.0]);
    assert_eq!(places(&blend(&[(RED, Some(Length::px(50.0))), (BLUE, None)], false)), [0.25, 1.0]);
}

#[test]
fn colours_past_the_ends_of_the_line_are_cut_where_it_ends() {
    let whole =
        stops(&blend(&[(RED, Some(Length::percent(-50.0))), (BLUE, Some(Length::percent(150.0)))], false), 200.0);
    let [(from, first), (to, last)] = whole.as_slice() else { panic!("{whole:?}") };
    assert_eq!((*from, *to), (0.0, 1.0));
    assert!((first.b - 0.25).abs() < 0.01 && (last.b - 0.75).abs() < 0.01, "{first:?} to {last:?}");
}

#[test]
fn colours_that_repeat_go_on_to_both_ends() {
    let stripes = |from: f32, to: f32| {
        let px = |at: f32| Some(Length::px(at));
        places(&blend(&[(RED, px(from)), (RED, px(to)), (BLUE, px(to)), (BLUE, px(2.0 * to - from))], true))
    };
    assert_eq!(stripes(0.0, 50.0), [0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0]);
    let from_within = stripes(20.0, 60.0);
    assert_eq!((from_within.first(), from_within.last()), (Some(&0.0), Some(&1.0)));
    // Finer than can be seen, they are the one colour they come to.
    assert_eq!(stripes(0.0, 0.1), [0.0]);
}

#[test]
fn more_colours_than_one_blend_draws_are_drawn_in_stretches_that_meet() {
    let line: Vec<(f32, Color)> =
        (0..40).map(|n| (n as f32 / 39.0, Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 })).collect();
    let bands = bands(line.clone());
    assert!(bands.len() > 1 && bands.iter().all(|band| band.len() <= MOST_STOPS));
    let shown = |band: &[(f32, Color)]| {
        let mut opaque = band.iter().filter(|(_, color)| color.a > 0.0).map(|(at, _)| *at);
        (opaque.next().unwrap(), opaque.next_back().unwrap())
    };
    for pair in bands.windows(2) {
        assert_eq!(shown(&pair[0]).1, shown(&pair[1]).0, "one starts where the one before ends");
        assert_eq!(pair[0].last().map(|(_, color)| color.a), Some(0.0), "and is clear from there");
    }
    assert_eq!((shown(&bands[0]).0, shown(&bands[bands.len() - 1]).1), (0.0, 1.0));
}

#[test]
fn a_picture_behind_a_box_is_as_large_and_stands_as_its_page_says() {
    let layer = |size: LayerSize, at: [f32; 2]| Layer {
        size,
        at: at.map(Length::percent),
        ..Layer::new(Paint::Blend(blend(&[(RED, None), (BLUE, None)], false)))
    };
    let of = |size, at| tile(&layer(size, at), Some([40.0, 20.0]), [200.0, 200.0]).map(|tile| (tile.at, tile.size));
    assert_eq!(of(LayerSize::Own, [100.0, 0.0]), Some(([160.0, 0.0], [40.0, 20.0])));
    assert_eq!(of(LayerSize::Cover, [50.0, 50.0]), Some(([-100.0, 0.0], [400.0, 200.0])));
    assert_eq!(of(LayerSize::Contain, [50.0, 50.0]), Some(([0.0, 50.0], [200.0, 100.0])));
    let half = LayerSize::Set([Some(Length::percent(50.0)), None]);
    assert_eq!(of(half, [0.0, 0.0]), Some(([0.0, 0.0], [100.0, 50.0])));
}

#[test]
fn copies_start_before_the_box_and_go_on_past_it() {
    let tile = Tile { at: [30.0, 10.0], size: [40.0, 20.0] };
    assert_eq!(copies(tile, [true, false], [100.0, 100.0]), [[-10.0, 10.0], [30.0, 10.0], [70.0, 10.0]]);
    assert_eq!(copies(tile, [false, false], [100.0, 100.0]), [[30.0, 10.0]]);
    let speck = Tile { at: [0.0; 2], size: [0.01, 0.01] };
    assert!(copies(speck, [true, true], [1e6, 1e6]).len() <= MOST_COPIES, "however small it is");
}
