use super::*;

#[test]
fn lengths_keep_a_64th_of_a_pixel_and_stay_in_bounds() {
    assert_eq!(Px::new(0.6).get(), 0.59375);
    assert_eq!(Px::new(16.0).get(), 16.0);
    assert_eq!(Px::whole(16), Px::new(16.0));
    assert_eq!(Px::new(-3.0).get(), -3.0, "a page may pull a box over what is beside it");
    assert!(Px::new(f32::NAN).is_zero());
    assert_eq!(Px::new(f32::INFINITY), Px::ZERO);
    assert_eq!(Px::new(1.0e9).get(), 100_000.0, "a page can't ask for more than a hundred thousand");
}

#[test]
fn a_length_is_pixels_a_share_or_both() {
    assert_eq!(Length::px(12.0).of(600.0), 12.0);
    assert_eq!(Length::percent(50.0).of(600.0), 300.0);
    assert_eq!(Length::sum(100.0, -20.0).of(600.0), 580.0, "calc(100% - 20px)");
    assert_eq!(Length::percent(250.0).of(10.0), 25.0, "more than the whole, as a page may ask");
    assert!((Length::percent(33.333).of(900.0) - 300.0).abs() < 0.01);
    assert_eq!((Length::px(12.0).fixed(), Length::percent(5.0).fixed()), (Some(12.0), None));
    assert!(Length::percent(5.0).is_share() && !Length::px(5.0).is_share());
    assert!(Length::default().is_zero() && !Length::sum(1.0, -1.0).is_zero());
    assert_eq!(Length::FULL, Length::percent(100.0));
}

#[test]
fn line_heights_are_points_or_a_multiple_of_the_text() {
    assert_eq!(LineHeight::Px(Px::new(28.0)).resolve(22.0), 28.0);
    assert_eq!(LineHeight::times(1.5).resolve(16.0), 24.0);
    assert_eq!(LineHeight::times(1.625).resolve(16.0), 26.0);
}

#[test]
fn margins_that_meet_keep_the_largest_less_the_furthest_pull() {
    let set = |pixels: f32| Space::px(Px::new(pixels));
    assert_eq!(set(20.0).meet(set(8.0)), set(20.0));
    assert_eq!(set(20.0).meet(set(-8.0)).meet(set(-5.0)).as_designed(), 12.0);
    assert_eq!(set(-8.0).as_designed(), -8.0);
    assert!(Space::default().is_none());
    assert!(!Space::PARAGRAPH.is_none());
}

#[test]
fn a_paragraphs_own_room_is_a_browsers_on_a_designed_page_and_the_readers_elsewhere() {
    let met = Space::px(Px::new(4.0)).meet(Space::PARAGRAPH);
    assert_eq!((met.as_designed(), met.as_read(12.0)), (READING, 12.0));
    let wide = Space::px(Px::new(40.0)).meet(Space::PARAGRAPH);
    assert_eq!((wide.as_designed(), wide.as_read(12.0)), (40.0, 40.0), "the page's own, where it asks for more");
    assert_eq!(Space::px(Px::new(4.0)).as_read(12.0), 4.0);
}

#[test]
fn a_look_shows_when_it_draws_or_takes_room() {
    let aligned = Look { alignment: Some(Alignment::of_lines(Side::Center)), ..Look::default() };
    assert!(!aligned.shows(), "alignment alone is the content's, not a box");
    assert!(Look { width: Some(Extent::px(300.0)), ..Look::default() }.shows());
    let roomy = Look { padding: Sides::all(Length::px(8.0)), ..Look::default() };
    assert!(roomy.shows() && !roomy.paints());
    assert!(roomy.closes_top() && roomy.closes_bottom());
    let clear = Look { fill: Some(Color::CLEAR), ..Look::default() };
    assert!(!clear.paints(), "a clear fill draws nothing");
    let line = Border::solid(1.0, LineInk::Text);
    assert!(line.shows(), "a line in the text's colour");
    assert!(!Border { ink: LineInk::Of(Color::CLEAR), ..line }.shows());
    assert!(Look { border: Sides { top: line, ..Sides::default() }, ..Look::default() }.paints());
}

#[test]
fn room_stays_inside_a_box_closed_by_a_frame_padding_a_height_or_standing_apart() {
    let tall = Look { height: Some(Length::px(80.0)), ..Look::default() };
    assert!(!tall.closes_top() && tall.closes_bottom(), "a height ends below what the box holds");
    let aside = Look { float: Some(Float::Left), ..Look::default() };
    assert!(aside.closes_top() && aside.closes_bottom() && !aside.flows());
    let over = Position { from: Anchor::Around, ..Position::default() };
    let placed = Look { position: Some(over), ..Look::default() };
    assert!(placed.is_placed() && placed.closes_top() && !placed.flows());
    let nudged = Look { position: Some(Position::default()), ..Look::default() };
    assert!(!nudged.is_placed() && !nudged.closes_top() && nudged.flows(), "it keeps its place in the page");
}

#[test]
fn bold_text_is_as_heavy_as_a_page_calls_bold() {
    let style = |weight| Style { weight: Weight(weight), ..Style::default() };
    assert!(style(600).is_bold() && style(900).is_bold());
    assert!(!style(500).is_bold() && !Style::default().is_bold());
    assert!(Style::default().is_plain() && !style(300).is_plain());
}
