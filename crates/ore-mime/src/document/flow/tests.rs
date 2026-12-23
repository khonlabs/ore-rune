use ore_core::document::{Color, Image, Length, LineHeight, Px, Sides, SourceId, Weight};

use super::*;

const PLAIN: Style = Style::PLAIN;
const BOLD: Style = Style { weight: Weight::BOLD, ..PLAIN };
const NORMAL: WhiteSpace = WhiteSpace::Normal;

/// The words `flow` comes to.
fn words(flow: &mut Flow) -> Option<Text> {
    flow.take()?.text().cloned()
}

fn content(flow: &mut Flow) -> Option<String> {
    words(flow).map(|text| text.content().to_owned())
}

fn picture(source: u32) -> Atom {
    Atom::Image(Image { source: SourceId(source), ..Image::default() })
}

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap_or_else(|| panic!("{raw} is a link"))
}

fn filled() -> Look {
    Look { fill: Some(Color::WHITE), padding: Sides::all(Length::px(4.0)), ..Look::default() }
}

#[test]
fn spaces_come_to_one_where_they_are_written_first() {
    let mut flow = Flow::default();
    flow.push("  Visit ", PLAIN, NORMAL);
    flow.within_link(Some(&href("https://x.example")));
    flow.push(" the \n site", BOLD, NORMAL);
    flow.within_link(None);
    flow.push(" now ", PLAIN, NORMAL);
    let text = words(&mut flow).unwrap_or_default();
    assert_eq!(text.content(), "Visit the site now");
    assert_eq!(text.links()[0].range, 6..14);
    assert_eq!(text.styles()[0].range, 6..14);
}

#[test]
fn a_link_or_style_open_at_the_end_carries_on() {
    let mut flow = Flow::default();
    flow.within_link(Some(&href("https://x.example")));
    flow.push("one", BOLD, NORMAL);
    let first = words(&mut flow).unwrap_or_default();
    flow.push("two", BOLD, NORMAL);
    flow.within_link(None);
    let second = words(&mut flow).unwrap_or_default();
    for text in [&first, &second] {
        assert_eq!(text.links()[0].range, 0..3);
        assert_eq!(text.styles()[0].range, 0..3);
    }
}

#[test]
fn a_line_keeps_the_indent_it_is_written_with() {
    let mut flow = Flow::default();
    flow.line_break(PLAIN);
    flow.push("\u{a0}\u{a0}Indented  \n", PLAIN, NORMAL);
    assert_eq!(content(&mut flow).as_deref(), Some("\n\u{a0}\u{a0}Indented"));
}

#[test]
fn the_last_line_break_ends_the_last_line_and_each_after_it_holds_a_blank_one() {
    let mut flow = Flow::default();
    flow.push("Dear Ploy, ", PLAIN, NORMAL);
    flow.line_break(PLAIN);
    assert_eq!(content(&mut flow).as_deref(), Some("Dear Ploy,"));
    flow.push("Dear Ploy,", PLAIN, NORMAL);
    flow.end_line();
    flow.end_line();
    flow.line_break(PLAIN);
    flow.line_break(PLAIN);
    assert_eq!(content(&mut flow).as_deref(), Some("Dear Ploy,\n\n\u{a0}"));
}

#[test]
fn collapsed_whitespace_is_no_paragraph_but_a_line_break_holds_a_blank_line() {
    let mut flow = Flow::default();
    flow.push(" \n\t ", PLAIN, NORMAL);
    assert_eq!(flow.take(), None);
    flow.push(" \n\t ", PLAIN, NORMAL);
    flow.line_break(PLAIN);
    assert_eq!(content(&mut flow).as_deref(), Some("\u{a0}"), "as a browser holds `<p> <br></p>` open");
}

#[test]
fn what_holds_a_line_without_showing_is_a_blank_line_as_tall_as_its_text() {
    let mut flow = Flow::default();
    let large = Style { size: Some(Px::new(20.0)), line: Some(LineHeight::Px(Px::new(28.0))), ..PLAIN };
    flow.push(" ", PLAIN, NORMAL);
    flow.push("\u{a0}\u{200B}\u{34F} ", large, NORMAL);
    let text = words(&mut flow).unwrap_or_default();
    assert_eq!((text.content(), text.styles()[0].style), ("\u{a0}", large));
    flow.push("one", PLAIN, NORMAL);
    flow.end_line();
    flow.line_break(large);
    let text = words(&mut flow).unwrap_or_default();
    assert_eq!((text.content(), text.styles()[0].style), ("one\n\u{a0}", large), "a break is as tall as its own text");
}

#[test]
fn whitespace_is_kept_as_its_page_asks_with_line_ends_made_one() {
    let written = |white_space| {
        let mut flow = Flow::default();
        flow.push("a  b\r\nc \rd\n", PLAIN, white_space);
        content(&mut flow)
    };
    assert_eq!(written(WhiteSpace::Kept).as_deref(), Some("a  b\nc \nd"));
    assert_eq!(written(WhiteSpace::KeptWrapping).as_deref(), Some("a  b\nc \nd"));
    assert_eq!(written(WhiteSpace::LinesKept).as_deref(), Some("a b\nc\nd"));
    assert_eq!(written(WhiteSpace::Unbroken).as_deref(), Some("a b c d"));
}

#[test]
fn pictures_stand_among_the_words_of_their_line_and_hold_the_spaces_beside_them() {
    let mut flow = Flow::default();
    flow.atom(picture(0));
    flow.push(" Notice ", PLAIN, NORMAL);
    flow.atom(picture(1));
    flow.push(" Support ", PLAIN, NORMAL);
    flow.atom(picture(2));
    flow.push(" ", PLAIN, NORMAL);
    let text = words(&mut flow).unwrap_or_default();
    assert_eq!(text.content(), " Notice  Support ");
    assert_eq!(text.atoms().iter().map(|standing| standing.at).collect::<Vec<_>>(), [0, 8, 17]);
    flow.atom(picture(3));
    let alone = words(&mut flow).unwrap_or_default();
    assert_eq!((alone.content(), alone.atoms().len()), ("", 1), "a line of its own, with no word beside it");
}

#[test]
fn a_run_kept_on_one_line_goes_on_into_the_next_paragraph() {
    let mut flow = Flow::default();
    flow.push("Read the ", PLAIN, NORMAL);
    flow.keep_unbroken(true);
    flow.push("Terms of Service", PLAIN, NORMAL);
    flow.atom(picture(0));
    flow.keep_unbroken(false);
    flow.push(" now", PLAIN, NORMAL);
    let kept = |flow: &mut Flow| -> Vec<(String, usize)> {
        let text = words(flow).expect("words");
        let run = |run: &Stretch| (text.content()[run.bytes.clone()].to_owned(), run.atoms.len());
        text.unbroken().iter().map(run).collect()
    };
    assert_eq!(kept(&mut flow), [("Terms of Service".to_owned(), 1)], "its picture with it");
    flow.keep_unbroken(true);
    flow.push("Sign in", PLAIN, NORMAL);
    assert_eq!(kept(&mut flow), [("Sign in".to_owned(), 0)]);
    flow.push("again", PLAIN, NORMAL);
    flow.keep_unbroken(false);
    flow.push(" later", PLAIN, NORMAL);
    assert_eq!(kept(&mut flow), [("again".to_owned(), 0)], "the run open across them goes on");
}

#[test]
fn a_box_is_drawn_round_its_words_an_outer_one_first() {
    let mut flow = Flow::default();
    let outer = Look { padding: Sides::all(Length::px(1.0)), ..Look::default() };
    flow.push("a ", PLAIN, NORMAL);
    assert!(flow.open_box(outer.clone(), PLAIN));
    assert!(flow.open_box(filled(), PLAIN));
    flow.push("b", PLAIN, NORMAL);
    flow.close_box();
    flow.push(" c ", PLAIN, NORMAL);
    flow.close_box();
    let text = words(&mut flow).unwrap_or_default();
    let drawn: Vec<(&str, &Look)> =
        text.boxes().iter().map(|boxed| (&text.content()[boxed.over.bytes.clone()], &boxed.look)).collect();
    assert_eq!(drawn, [("b c", &outer), ("b", &filled())], "the space a line ends in is in none");
}

#[test]
fn a_box_cut_by_a_block_inside_it_draws_each_of_its_ends_once() {
    let mut flow = Flow::default();
    assert!(flow.open_box(filled(), PLAIN));
    flow.push("before", PLAIN, NORMAL);
    let first = words(&mut flow).unwrap_or_default();
    flow.push("between", PLAIN, NORMAL);
    let second = words(&mut flow).unwrap_or_default();
    flow.push("after", PLAIN, NORMAL);
    flow.close_box();
    let last = words(&mut flow).unwrap_or_default();
    let ends = |text: &Text| {
        let padding = text.boxes()[0].look.padding;
        (!padding.left.is_zero(), !padding.right.is_zero())
    };
    assert_eq!([ends(&first), ends(&second), ends(&last)], [(true, false), (false, false), (false, true)]);
}

#[test]
fn boxes_inside_one_another_past_any_pages_need_are_left_out() {
    let mut flow = Flow::default();
    let opened = (0..100).filter(|_| flow.open_box(filled(), PLAIN)).count();
    assert_eq!(opened, MAX_BOXES);
}
