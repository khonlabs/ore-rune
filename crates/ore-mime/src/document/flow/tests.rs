use ore_core::document::{LineHeight, Px, SourceId};

use super::*;

/// The words `flow` comes to, or a blank line's.
fn words(flow: &mut Flow) -> Option<Text> {
    match flow.take()? {
        Written::Text(text) | Written::Blank(text) => Some(text),
        Written::Atoms(atoms) => panic!("words, not atoms alone: {atoms:?}"),
    }
}

fn picture(source: u32) -> Image {
    Image { source: SourceId(source), ..Image::default() }
}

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
    case: None,
    tracking: None,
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
    let text = words(&mut flow).unwrap_or_default();
    assert_eq!(text.content(), "Visit the site now");
    assert_eq!(text.links()[0].range, 6..14);
    assert_eq!(text.styles()[0].range, 6..14);
}

#[test]
fn a_link_or_style_open_at_the_end_carries_on() {
    let mut flow = Flow::default();
    flow.open_link(href("https://x.example"));
    flow.push("one", BOLD, false);
    let first = words(&mut flow).unwrap_or_default();
    flow.push("two", BOLD, false);
    flow.close_link();
    let second = words(&mut flow).unwrap_or_default();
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
    assert_eq!(words(&mut flow).map(|t| t.content().to_owned()).as_deref(), Some("\u{a0}\u{a0}Indented"));
}

#[test]
fn the_last_line_break_ends_the_last_line_and_each_after_it_holds_a_blank_one() {
    let mut flow = Flow::default();
    flow.push("Dear Ploy,", Style::default(), false);
    flow.line_break();
    assert_eq!(words(&mut flow).map(|t| t.content().to_owned()).as_deref(), Some("Dear Ploy,"));
    flow.push("Dear Ploy,", Style::default(), false);
    flow.end_line();
    flow.line_break();
    flow.line_break();
    assert_eq!(words(&mut flow).map(|t| t.content().to_owned()).as_deref(), Some("Dear Ploy,\n\u{a0}\n\u{a0}"));
}

#[test]
fn collapsed_whitespace_is_no_paragraph_but_a_line_break_holds_a_blank_line() {
    let mut flow = Flow::default();
    flow.push(" \n\t ", PLAIN, false);
    assert_eq!(flow.take(), None);
    flow.push(" \n\t ", PLAIN, false);
    flow.line_break();
    assert!(matches!(flow.take(), Some(Written::Blank(_))), "as a browser holds `<p> <br></p>` open");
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
    let Some(Written::Text(before)) = flow.take_before_line() else { panic!("the lines before") };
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
    let Some(Written::Blank(line)) = flow.take() else { panic!("a blank line") };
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
    assert_eq!(words(&mut flow).map(|t| t.content().to_owned()).as_deref(), Some("a  b\nc\nd"));
}

#[test]
fn pictures_stand_among_the_words_of_their_line() {
    let mut flow = Flow::default();
    flow.push("Notice ", PLAIN, false);
    assert!(!flow.starts_line());
    flow.picture(picture(0));
    flow.push(" Support", PLAIN, false);
    flow.picture(picture(1));
    flow.push("Terms ", PLAIN, false);
    flow.picture(picture(2));
    flow.push(" ", PLAIN, false);
    let Some(Written::Text(text)) = flow.take() else { panic!("words with their pictures") };
    // The spaces either side of a picture both show, as a picture keeps them apart.
    assert_eq!(text.content(), "Notice  SupportTerms ");
    let stands: Vec<(usize, SourceId)> = text.pictures().iter().map(|p| (p.at, p.image.source)).collect();
    assert_eq!(stands, [(7, SourceId(0)), (15, SourceId(1)), (21, SourceId(2))], "one at the end keeps its place");
}

#[test]
fn words_after_a_picture_that_starts_a_line_are_on_its_line() {
    let mut flow = Flow::default();
    assert!(flow.starts_line());
    flow.picture(picture(0));
    assert!(!flow.starts_line(), "a picture is on the line");
    assert!(flow.has_only_atoms());
    flow.push(" Shield", PLAIN, false);
    assert!(!flow.has_only_atoms());
    let Some(Written::Text(text)) = flow.take() else { panic!("words with their picture") };
    assert_eq!(text.content(), " Shield");
    assert_eq!(text.pictures()[0].at, 0);
}

#[test]
fn pictures_with_no_words_beside_them_are_a_line_of_pictures() {
    let mut flow = Flow::default();
    flow.picture(picture(0));
    flow.push(" \u{a0} ", PLAIN, false);
    flow.picture(picture(1));
    assert_eq!(flow.take(), Some(Written::Atoms(vec![Atom::Image(picture(0)), Atom::Image(picture(1))])));
    assert_eq!(flow.take(), None, "and they are taken");
}

#[test]
fn a_run_kept_on_one_line_leaves_out_the_space_before_it_and_goes_on_into_the_next_paragraph() {
    let mut flow = Flow::default();
    flow.push("Read the ", Style::default(), false);
    flow.open_unbroken();
    flow.push(" Terms of Service", Style::default(), false);
    flow.close_unbroken();
    flow.push(" now", Style::default(), false);
    let kept = |flow: &mut Flow| -> Vec<String> {
        let text = words(flow).expect("words");
        text.unbroken().iter().map(|run| text.content()[run.clone()].to_owned()).collect()
    };
    assert_eq!(kept(&mut flow), ["Terms of Service"], "the line may break before it");

    flow.open_unbroken();
    flow.push("Sign in", Style::default(), false);
    assert_eq!(kept(&mut flow), ["Sign in"]);
    flow.push("again", Style::default(), false);
    flow.close_unbroken();
    flow.push(" later", Style::default(), false);
    assert_eq!(kept(&mut flow), ["again"], "the run open across them goes on");
}
