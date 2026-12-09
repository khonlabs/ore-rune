use super::*;

#[test]
fn sizes_keep_a_quarter_pixel_and_stay_in_bounds() {
    assert_eq!(Px::new(0.6).get(), 0.5);
    assert_eq!(Px::new(16.13).get(), 16.25);
    assert!(Px::new(-3.0).is_zero(), "nothing is less than nothing");
    assert!(Px::new(f32::NAN).is_zero());
    assert_eq!(Px::new(f32::INFINITY), Px::ZERO);
    assert_eq!(Px::new(1.0e9).get(), 100_000.0, "a page can't ask for more than a hundred thousand");
}

#[test]
fn a_percentage_is_a_share_in_hundredths() {
    assert_eq!(Length::percent(50.0), Length::Percent(5000));
    assert_eq!(Length::percent(33.333).fraction(), Some(0.3333));
    assert_eq!(Length::percent(250.0), Length::Percent(10_000), "never more than the whole");
    assert_eq!(Length::px(12.0).fraction(), None);
    assert!(Length::default().is_zero());
}

#[test]
fn text_sizes_resolve_against_the_readers() {
    assert_eq!(TextSize::Px(Px::new(22.0)).resolve(14.0), 22.0);
    assert_eq!(TextSize::relative(1.5).resolve(14.0), 21.0);
    assert_eq!(TextSize::relative(1.5).times(2.0), TextSize::Relative(300));
    assert_eq!(TextSize::Px(Px::new(10.0)).times(1.2), TextSize::Px(Px::new(12.0)));
    assert_eq!(TextSize::relative(f32::NAN), TextSize::Relative(100), "a broken share is the size itself");
}

#[test]
fn line_heights_are_points_or_a_multiple_of_the_text() {
    assert_eq!(LineHeight::Px(Px::new(28.0)).resolve(22.0), 28.0);
    assert_eq!(LineHeight::times(1.5).resolve(16.0), 24.0);
}

#[test]
fn margins_that_meet_keep_the_larger_and_the_paragraphs_room() {
    let page = Space::px(Px::new(20.0));
    assert_eq!(page.meet(Space::px(Px::new(8.0))), page);
    assert_eq!(Space::px(Px::new(4.0)).meet(Space::PARAGRAPH), Space { px: Px::new(4.0), paragraph: true });
    assert!(Space::default().is_none());
    assert!(!Space::PARAGRAPH.is_none());
}

#[test]
fn a_look_shows_when_it_draws_or_takes_room() {
    let aligned = Look { alignment: Some(Alignment { side: Side::Center, boxes: false }), ..Look::default() };
    assert!(!aligned.shows(), "alignment alone is the content's, not a box");
    assert!(Look { width: Some(Length::px(300.0)), ..Look::default() }.shows());
    let roomy = Look { padding: Sides::all(Px::new(8.0)), ..Look::default() };
    assert!(roomy.shows() && !roomy.paints());
    assert!(roomy.closes_top() && roomy.closes_bottom());
    let clear = Look { fill: Some(Color::rgba(0, 0, 0, 0)), ..Look::default() };
    assert!(!clear.paints(), "a clear fill draws nothing");
    let line = Border { width: Px::new(1.0), color: None };
    assert!(line.shows(), "a line in the text's colour");
    assert!(!Border { color: Some(Color::rgba(0, 0, 0, 0)), ..line }.shows());
    assert!(Look { border: Sides { top: line, ..Sides::default() }, ..Look::default() }.paints());
}

#[test]
fn letters_are_spaced_in_pixels_or_in_the_texts_size_and_may_draw_closer() {
    assert_eq!(Tracking::em(0.08).resolve(12.5), 1.0);
    assert_eq!(Tracking::px(1.5).resolve(40.0), 1.5, "pixels whatever the size");
    assert_eq!(Tracking::px(-0.5).resolve(16.0), -0.5, "closer than the font sets them");
    assert_eq!(Tracking::px(900.0), Tracking::px(64.0), "never spread past a page's widest");
    assert_eq!(Tracking::em(-9.0), Tracking::em(-2.0));
    assert_eq!(Tracking::px(f32::NAN).resolve(16.0), 0.0);
}
