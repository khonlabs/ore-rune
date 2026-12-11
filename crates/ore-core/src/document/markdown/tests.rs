use super::super::{
    Cell, Frame, Heading, Href, Image, LinkSpan, List, Look, Row, SourceId, Space, Styled, TextPicture,
};
use super::*;

fn paragraph(content: &str) -> Block {
    Block::Paragraph(Text::plain(content))
}

fn styled(range: Range<usize>, style: Style) -> Styled {
    Styled { range, style }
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
const ITALIC: Style = Style { italic: true, ..PLAIN };
const CODE: Style = Style { code: true, ..PLAIN };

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
    let cell = |words: &str, span| Cell { span, ..Cell::new(vec![paragraph(words)]) };
    let table = Table {
        rows: vec![vec![cell("Page", 1), cell("Due", 1)], vec![cell("Reader | today", 2)]],
        ..Table::default()
    };
    let blocks = [Block::Table(table)];
    assert_eq!(markdown(&blocks), "| Page | Due |\n| --- | --- |\n| Reader \\| today |  |");
    assert_eq!(plain(&blocks), "Page\tDue\nReader | today\t");
}

#[test]
fn pictures_are_their_words_never_their_addresses() {
    let image = |alt: &str| Image { source: SourceId(0), alt: alt.to_owned(), ..Image::default() };
    let line = |images: Vec<Image>| Block::Inline(images.into_iter().map(Atom::Image).collect());
    let blocks = [
        line(vec![image("Chart"), image(""), image("Key")]),
        line(vec![image(" ")]),
        Block::Image(image("Logo")),
        paragraph("Hi"),
    ];
    assert_eq!(markdown(&blocks), "[Image: Chart] [Image: Key]\n\n[Image: Logo]\n\nHi");
}

#[test]
fn pictures_among_words_are_their_words_where_they_stand() {
    let image = |alt: &str| Image { source: SourceId(0), alt: alt.to_owned(), ..Image::default() };
    let at = |at: usize, alt: &str| TextPicture { at, image: image(alt) };
    let bold = Styled { range: 0..6, style: Style { bold: true, ..Style::default() } };
    let text = Text::new("Notice Support".to_owned(), vec![bold], Vec::new()).with_pictures(vec![
        at(0, "Shield"),
        at(6, ""),
        at(7, "Dot"),
        at(14, "Arrow"),
    ]);
    let blocks = [Block::Paragraph(text)];
    assert_eq!(plain(&blocks), "[Image: Shield] Notice [Image: Dot] Support [Image: Arrow]");
    assert_eq!(markdown(&blocks), "[Image: Shield] **Notice** [Image: Dot] Support [Image: Arrow]");
}

#[test]
fn a_designed_page_is_its_words_in_reading_order() {
    let frame = |words: &str| Frame { blocks: vec![paragraph(words)], ..Frame::default() };
    let blocks = [
        Block::Frame(Frame { look: Look::default(), blocks: vec![paragraph("Your month")], ..Frame::default() }),
        Block::Space(Space::PARAGRAPH),
        Block::Row(Row { items: vec![frame("Clicks 12"), frame("Views 30")], ..Row::default() }),
        Block::Space(Space::px(super::super::Px::new(24.0))),
        Block::Inline(vec![
            Atom::Frame(frame("Top page")),
            Atom::Image(Image { alt: "Trophy".to_owned(), ..Image::default() }),
        ]),
    ];
    assert_eq!(plain(&blocks), "Your month\n\nClicks 12\n\nViews 30\n\nTop page\n\n[Image: Trophy]");
}
