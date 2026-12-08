use super::super::{Cell, Heading, Href, Image, LinkSpan, List, SourceId, Styled};
use super::*;

fn paragraph(content: &str) -> Block {
    Block::Paragraph(Text::plain(content))
}

fn styled(range: Range<usize>, style: Style) -> Styled {
    Styled { range, style }
}

const BOLD: Style = Style { bold: true, italic: false, underline: false, strike: false, code: false };
const ITALIC: Style = Style { bold: false, italic: true, underline: false, strike: false, code: false };
const CODE: Style = Style { bold: false, italic: false, underline: false, strike: false, code: true };

fn link(range: Range<usize>, to: &str) -> LinkSpan {
    LinkSpan { range, href: Href::parse(to).unwrap() }
}

#[test]
fn paragraphs_are_a_blank_line_apart_their_lines_kept() {
    let blocks = [paragraph("Noon works.\nSee you there."), paragraph("Nok")];
    assert_eq!(markdown(&blocks), "Noon works.\nSee you there.\n\nNok");
    assert_eq!(plain(&blocks), "Noon works.\nSee you there.\n\nNok");
}

#[test]
fn styles_mark_their_words_with_the_spaces_outside() {
    let text = Text::new(
        "Ship it today, not later: run cargo test first".to_owned(),
        vec![styled(0..8, BOLD), styled(5..13, ITALIC), styled(30..40, CODE)],
        Vec::new(),
    );
    let blocks = [Block::Paragraph(text)];
    assert_eq!(markdown(&blocks), "**Ship** ***it*** *today*, not later: run `cargo test` first");
    assert_eq!(plain(&blocks), "Ship it today, not later: run cargo test first");
}

#[test]
fn code_with_backticks_takes_a_longer_fence() {
    let text = Text::new("Type `x` here".to_owned(), vec![styled(0..13, CODE)], Vec::new());
    assert_eq!(markdown(&[Block::Paragraph(text)]), "``Type `x` here``");
}

#[test]
fn links_read_as_markdown_writes_them_and_an_address_as_itself() {
    let content = "See the plan at https://plan.example/a now".to_owned();
    let text = Text::new(
        content,
        vec![styled(4..8, BOLD)],
        vec![link(4..12, "https://plan.example/p"), link(16..38, "https://plan.example/a")],
    );
    assert_eq!(
        markdown(&[Block::Paragraph(text)]),
        "See [**the** plan](https://plan.example/p) at <https://plan.example/a> now"
    );

    let odd = Text::new("Wiki".to_owned(), Vec::new(), vec![link(0..4, "https://w.example/Rust_(language)")]);
    assert_eq!(markdown(&[Block::Paragraph(odd)]), "[Wiki](<https://w.example/Rust_(language)>)");
}

#[test]
fn headings_lists_quotes_and_code_blocks() {
    let blocks = [
        Block::Heading(Heading { level: 2, text: Text::plain("Plan") }),
        Block::List(List {
            kind: ListKind::Numbers { start: 9 },
            items: vec![vec![paragraph("Core")], vec![paragraph("Features"), paragraph("then providers")]],
        }),
        Block::List(List { kind: ListKind::Bullets, items: vec![vec![paragraph("One")]] }),
        Block::Quote(vec![paragraph("Is it out?"), Block::Quote(vec![paragraph("Soon")])]),
        Block::Preformatted(Text::plain("cargo test\n")),
        Block::Rule,
    ];
    assert_eq!(
        markdown(&blocks),
        "## Plan\n\n9. Core\n10. Features\n\n    then providers\n\n- One\n\n> Is it out?\n>\n> > Soon\n\n```\ncargo test\n```\n\n---"
    );
    assert_eq!(
        plain(&blocks),
        "Plan\n\n9. Core\n10. Features\n\n    then providers\n\n• One\n\n> Is it out?\n>\n> > Soon\n\ncargo test"
    );
}

#[test]
fn a_table_has_its_first_row_as_its_head() {
    let cell = |words: &str, span| Cell { blocks: vec![paragraph(words)], header: false, span };
    let table = Table { rows: vec![vec![cell("Page", 1), cell("Due", 1)], vec![cell("Reader | today", 2)]] };
    let blocks = [Block::Table(table)];
    assert_eq!(markdown(&blocks), "| Page | Due |\n| --- | --- |\n| Reader \\| today |  |");
    assert_eq!(plain(&blocks), "Page\tDue\nReader | today\t");
}

#[test]
fn pictures_are_their_words_never_their_addresses() {
    let image = |alt: &str| Image { source: SourceId(0), alt: alt.to_owned(), width: None, height: None, link: None };
    let blocks = [Block::Images(vec![image("Chart"), image("")]), Block::Images(vec![image(" ")]), paragraph("Hi")];
    assert_eq!(markdown(&blocks), "[Image: Chart]\n\nHi");
}
