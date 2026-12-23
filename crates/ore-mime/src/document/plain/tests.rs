use ore_core::document::Text;

use super::*;

fn paragraph(text: &str) -> Block {
    Block::Paragraph(Text::plain(text))
}

/// A paragraph's room between blocks.
const APART: Block = Block::Space(Space::PARAGRAPH);

#[test]
fn blank_lines_part_paragraphs_and_lines_stay() {
    assert_eq!(
        document("Hi Ploy,\r\n\r\nLine one\r\nLine two\r\n  \r\n\r\nBye").blocks,
        [paragraph("Hi Ploy,"), APART, paragraph("Line one\nLine two"), APART, paragraph("Bye")]
    );
    assert!(document("").is_empty());
    assert!(document("\n \n\t\n").is_empty());
}

#[test]
fn a_tab_goes_on_to_the_next_stop_as_in_a_terminal() {
    assert_eq!(
        document("Tea\t120\nOolong tea\t95").blocks,
        [Block::Paragraph(Text::plain("Tea     120\nOolong tea      95"))]
    );
}

#[test]
fn quoted_lines_are_quotes_inside_one_another() {
    let text = "Sounds good.\n\nOn Monday, Ploy wrote:\n> Lunch?\n>> Where?\n> > Here.\n>\n> Noon.\nThanks";
    assert_eq!(
        document(text).blocks,
        [
            paragraph("Sounds good."),
            APART,
            paragraph("On Monday, Ploy wrote:"),
            APART,
            Block::quote(vec![
                paragraph("Lunch?"),
                APART,
                Block::quote(vec![paragraph("Where?\nHere.")]),
                APART,
                paragraph("Noon."),
            ]),
            APART,
            paragraph("Thanks"),
        ]
    );
}

#[test]
fn quotes_nest_only_so_deep() {
    let document = document(&format!("{}deep", ">".repeat(500)));
    let mut depth = 0;
    let mut blocks = &document.blocks;
    while let [Block::Quote(inner)] = blocks.as_slice() {
        depth += 1;
        blocks = &inner.blocks;
    }
    assert_eq!(depth, MAX_NESTING);
    assert_eq!(blocks, &[paragraph("deep")]);
}

#[test]
fn web_addresses_are_links() {
    let document = document("See https://x.example/a, or (http://y.example).");
    let [Block::Paragraph(text)] = document.blocks.as_slice() else { panic!("one paragraph") };
    let links: Vec<(&str, &str)> =
        text.links().iter().map(|link| (&text.content()[link.range.clone()], link.href.as_str())).collect();
    assert_eq!(links, [("https://x.example/a", "https://x.example/a"), ("http://y.example", "http://y.example")]);
}

#[test]
fn hostile_text_is_read_in_one_pass() {
    for text in ["\n".repeat(1_000_000), "> \n".repeat(300_000), ">".repeat(1_000_000), "a\n>a\n".repeat(150_000)] {
        assert!(document(&text).blocks.len() <= text.len());
    }
}
