use super::super::{Color, SourceId, Weight};
use super::*;

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap_or_else(|| panic!("{raw} is a link"))
}

fn bold(range: Range<usize>) -> Styled {
    Styled { range, style: Style { weight: Weight::BOLD, ..Style::default() } }
}

fn link(range: Range<usize>, to: &str) -> LinkSpan {
    LinkSpan { range, href: href(to) }
}

fn image(source: u32) -> Image {
    Image { source: SourceId(source), ..Image::default() }
}

#[test]
fn text_keeps_only_ranges_it_can_show() {
    let text = Text::new(
        "สวัสดี world".to_owned(),
        vec![
            bold(7..9),                                      // starts inside a Thai character
            bold(0..0),                                      // empty
            bold(19..40),                                    // past the end
            Styled { range: 0..3, style: Style::default() }, // plain is no style
            bold(19..24),
        ],
        vec![link(19..24, "https://b.example"), link(0..3, "https://a.example"), link(1..21, "https://c.example")],
    );
    assert_eq!(text.styles(), [bold(19..24)]);
    // Sorted by where they start; the link overlapping the one before it is dropped.
    assert_eq!(text.links(), [link(0..3, "https://a.example"), link(19..24, "https://b.example")]);
    assert_eq!(&text.content()[text.links()[1].range.clone()], "world");
}

#[test]
fn pictures_stand_among_a_texts_words_only_where_a_character_starts() {
    let picture = |at: usize, source: u32| TextAtom { at, atom: Atom::Image(image(source)) };
    let text = Text::plain("สวัสดี world").with_atoms(vec![
        picture(18, 0), // between the words
        picture(1, 1),  // inside a Thai character
        picture(24, 2), // at the end
        picture(40, 3), // past it
        picture(0, 4),  // at the start
    ]);
    assert_eq!(text.atoms(), [picture(0, 4), picture(18, 0), picture(24, 2)], "by where they stand");
}

#[test]
fn runs_kept_on_one_line_are_whole_runs_of_the_text() {
    let text = Text::plain("สวัสดี Privacy Notice").with_unbroken(vec![
        (19..33).into(), // "Privacy Notice"
        (1..4).into(),   // inside a Thai character
        (7..7).into(),   // empty
        (19..40).into(), // past the end
        (0..18).into(),  // "สวัสดี"
    ]);
    assert_eq!(text.unbroken(), [Stretch::from(0..18), (19..33).into()], "by where they start");
    let kept = |text: &Text| -> Vec<String> {
        text.unbroken().iter().map(|run| text.content()[run.bytes.clone()].to_owned()).collect()
    };
    assert_eq!(kept(&text.slice(26..33)), [" Notice"], "a slice keeps the part of a run within it");
    assert!(text.slice(18..19).unbroken().is_empty());
}

#[test]
fn a_slice_of_text_keeps_what_stands_in_it() {
    let picture = |at: usize, source: u32| TextAtom { at, atom: Atom::Image(image(source)) };
    let text = Text::new(
        "Notice Support Terms".to_owned(),
        vec![bold(4..10)],
        vec![link(0..6, "https://a.example"), link(7..14, "https://b.example")],
    )
    .with_atoms(vec![picture(6, 0), picture(14, 1), picture(20, 2)]);

    let first = text.slice(0..7);
    assert_eq!(first.content(), "Notice ");
    assert_eq!(first.styles(), [bold(4..7)], "a run that crosses the end is cut there");
    assert_eq!(first.links(), [link(0..6, "https://a.example")]);
    assert_eq!(first.atoms(), [picture(6, 0)]);

    // A picture at the cut stands before the character there: the next slice's.
    let middle = text.slice(7..14);
    assert_eq!(middle.styles(), [bold(0..3)]);
    assert_eq!(middle.links(), [link(0..7, "https://b.example")]);
    assert!(middle.atoms().is_empty());
    assert_eq!(text.slice(14..20).atoms(), [picture(0, 1), picture(6, 2)], "and at the end, the last slice's");
}

#[test]
fn a_box_round_a_stretch_knows_which_atoms_at_its_ends_are_in_it() {
    let icon = |at: usize, source: u32| TextAtom { at, atom: Atom::Image(image(source)) };
    let filled = Look { fill: Some(Color::BLACK), ..Look::default() };
    let boxed = |bytes: Range<usize>, atoms: Range<usize>| TextBox {
        over: Stretch { bytes, atoms },
        look: filled.clone(),
        ..TextBox::default()
    };
    // An icon, a button holding one of its own before its word, and an icon after it.
    let text = Text::plain("Buy now").with_atoms(vec![icon(0, 0), icon(0, 1), icon(3, 2)]).with_boxes(vec![
        boxed(0..3, 1..2),
        boxed(1..99, 0..0),
        boxed(0..3, 2..9),
    ]);
    assert_eq!(text.boxes(), [boxed(0..3, 1..2)], "and none runs past the text or its atoms");

    let word = text.slice(0..3);
    assert_eq!(word.atoms(), [icon(0, 0), icon(0, 1)]);
    assert_eq!(word.boxes(), [boxed(0..3, 1..2)]);
    let rest = text.slice(3..7);
    assert_eq!(rest.atoms(), [icon(0, 2)]);
    assert!(rest.boxes().is_empty(), "nothing of the button is past its word");
}
