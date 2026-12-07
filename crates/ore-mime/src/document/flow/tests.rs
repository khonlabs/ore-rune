use super::*;

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap_or_else(|| panic!("{raw} is a link"))
}

const BOLD: Style = Style { bold: true, italic: false, underline: false, strike: false, code: false };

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
fn nothing_that_shows_is_no_paragraph() {
    let mut flow = Flow::default();
    flow.push(" \u{a0}\u{200B}\u{34F} ", Style::default(), false);
    flow.line_break();
    assert!(!flow.has_text());
    assert_eq!(flow.take(), None);
}

#[test]
fn keeps_whitespace_when_asked_with_line_ends_made_one() {
    let mut flow = Flow::default();
    flow.push("a  b\r\nc\rd\n", Style::default(), true);
    assert_eq!(flow.take().map(|t| t.content().to_owned()).as_deref(), Some("a  b\nc\nd"));
}
