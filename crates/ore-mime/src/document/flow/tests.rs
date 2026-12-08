use ore_core::document::{LineHeight, Px};

use super::*;

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap_or_else(|| panic!("{raw} is a link"))
}

const PLAIN: Style = Style {
    bold: false,
    italic: false,
    underline: false,
    strike: false,
    code: false,
    color: None,
    background: None,
    size: None,
    line: None,
    unlined: false,
};
const BOLD: Style = Style { bold: true, ..PLAIN };

#[test]
fn the_space_before_a_link_or_a_run_is_outside_it() {
    let mut flow = Flow::default();
    flow.push("Visit ", Style::default(), false);
    flow.open_link(href("https://x.example"));
    flow.push("the site", BOLD, false);
    flow.close_link();
    flow.push(" now", Style::default(), false);
    let text = flow.take().unwrap_or_default();
    assert_eq!(text.content(), "Visit the site now");
    assert_eq!(text.links()[0].range, 6..14);
    assert_eq!(text.styles()[0].range, 6..14);
}

#[test]
fn a_link_or_style_open_at_the_end_carries_on() {
    let mut flow = Flow::default();
    flow.open_link(href("https://x.example"));
    flow.push("one", BOLD, false);
    let first = flow.take().unwrap_or_default();
    flow.push("two", BOLD, false);
    flow.close_link();
    let second = flow.take().unwrap_or_default();
    for text in [&first, &second] {
        assert_eq!(text.links()[0].range, 0..3);
        assert_eq!(text.styles()[0].range, 0..3);
    }
}

#[test]
fn trims_blank_lines_but_not_an_indent() {
    let mut flow = Flow::default();
    flow.line_break();
    flow.push("\u{a0}\u{a0}Indented  \n", Style::default(), true);
    flow.line_break();
    assert_eq!(flow.take().map(|t| t.content().to_owned()).as_deref(), Some("\u{a0}\u{a0}Indented"));
}

#[test]
fn collapsed_whitespace_is_no_paragraph() {
    let mut flow = Flow::default();
    flow.push(" \n\t ", PLAIN, false);
    flow.line_break();
    assert_eq!(flow.take(), None);
}

#[test]
fn a_line_in_other_metrics_starts_a_paragraph_keeping_the_blank_lines_before_it() {
    let mut flow = Flow::default();
    let large = Style { size: Some(TextSize::Px(Px::new(28.0))), line: Some(LineHeight::Px(Px::new(36.0))), ..PLAIN };
    flow.push("Releases", PLAIN, false);
    flow.push(" and more", large, false);
    assert!(!flow.changes_metrics("14", large), "a line keeps what it holds together");
    flow.line_break();
    assert!(flow.changes_metrics("14", large));
    assert!(!flow.changes_metrics("same", PLAIN));
    assert!(!flow.changes_metrics(" ", large), "whitespace starts no line");
    flow.line_break();
    let before = flow.take_before_line().expect("the lines before");
    assert_eq!(before.content(), "Releases and more\n\u{a0}");
    flow.push("14", large, false);
    assert!(!flow.changes_metrics("x", large));
}

#[test]
fn what_holds_a_line_without_showing_is_a_blank_line_as_tall_as_its_text() {
    let mut flow = Flow::default();
    let large = Style { size: Some(TextSize::Px(Px::new(20.0))), bold: true, ..PLAIN };
    flow.push(" ", PLAIN, false);
    flow.push("\u{a0}\u{200B}\u{34F} ", large, false);
    flow.line_break();
    assert!(!flow.has_text());
    let line = flow.take().expect("a blank line");
    assert_eq!(line.content(), "\u{a0}");
    assert_eq!(
        line.styles().iter().map(|styled| styled.style).collect::<Vec<_>>(),
        [Style { size: large.size, ..PLAIN }]
    );
}

#[test]
fn keeps_whitespace_when_asked_with_line_ends_made_one() {
    let mut flow = Flow::default();
    flow.push("a  b\r\nc\rd\n", Style::default(), true);
    assert_eq!(flow.take().map(|t| t.content().to_owned()).as_deref(), Some("a  b\nc\nd"));
}
