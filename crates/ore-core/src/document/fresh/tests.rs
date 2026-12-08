use super::super::{Heading, Image, LinkSpan, SourceId, Space, Style, Styled};
use super::*;
use crate::document::Href;

fn paragraph(content: &str) -> Block {
    Block::Paragraph(Text::plain(content))
}

fn quote(content: &str) -> Block {
    Block::Quote(vec![paragraph(content)])
}

/// What `blocks` say themselves, each block's text.
fn said(blocks: Vec<Block>) -> (Vec<String>, bool) {
    let document = Document::new(blocks, Vec::new());
    let fresh = fresh(&document);
    let texts = fresh
        .blocks()
        .map(|block| match block {
            Block::Paragraph(text) => text.content().to_owned(),
            Block::Quote(_) => "(quote)".to_owned(),
            Block::Space(_) => "¶".to_owned(),
            other => format!("{other:?}"),
        })
        .collect();
    (texts, fresh.is_trimmed())
}

#[test]
fn a_reply_says_what_comes_before_the_history_it_quotes() {
    let (shown, trimmed) = said(vec![
        paragraph("Noon works for me."),
        paragraph("On Mon, 7 Dec 2026 at 09:41, Ploy Srisuk <ploy@ore.example> wrote:"),
        quote("Lunch tomorrow?"),
    ]);
    assert_eq!(shown, ["Noon works for me."]);
    assert!(trimmed);
}

#[test]
fn the_room_between_blocks_is_blank_and_a_sign_off_keeps_the_room_above_it() {
    const APART: Block = Block::Space(Space::PARAGRAPH);
    let (shown, trimmed) = said(vec![
        paragraph("Noon works for me."),
        APART,
        paragraph("On Mon, 7 Dec 2026 at 09:41, Ploy Srisuk <ploy@ore.example> wrote:"),
        APART,
        quote("Lunch tomorrow?"),
        APART,
        paragraph("Nok"),
        APART,
    ]);
    assert_eq!(shown, ["Noon works for me.", "¶", "Nok"]);
    assert!(trimmed);
}

#[test]
fn the_line_introducing_the_history_goes_with_it_within_a_paragraph_or_broken_over_two_lines() {
    let (shown, _) = said(vec![paragraph("Noon works.\nOn Mon, 7 Dec 2026, Ploy wrote:"), quote("Lunch?")]);
    assert_eq!(shown, ["Noon works."]);

    // Gmail breaks a long one before the address.
    let (shown, _) = said(vec![
        paragraph("Noon works.\n\nNok\nOn Mon, 7 Dec 2026 at 09:41 Ploy Srisuk <\nploy@ore.example> wrote:"),
        quote("Lunch?"),
    ]);
    assert_eq!(shown, ["Noon works.\n\nNok"]);

    // In any language, a short line ending in a colon.
    let (shown, _) = said(vec![paragraph("ได้เลยค่ะ"), paragraph("เมื่อ 7 ธ.ค. 2026 Nok เขียนว่า:"), quote("พรุ่งนี้ว่างไหม")]);
    assert_eq!(shown, ["ได้เลยค่ะ"]);
}

#[test]
fn quotes_between_what_the_sender_wrote_stay() {
    let (shown, trimmed) = said(vec![
        quote("Can you make noon?"),
        paragraph("Yes."),
        quote("And bring the slides?"),
        paragraph("Will do."),
    ]);
    assert_eq!(shown, ["(quote)", "Yes.", "(quote)", "Will do."]);
    assert!(!trimmed, "nothing is history: the answers come after what they answer");
}

#[test]
fn a_sign_off_under_the_history_stays_and_the_history_goes() {
    let (shown, trimmed) = said(vec![
        paragraph("ไฟล์ทั้งหมดอยู่ในหน้า Reader รอบสองค่ะ"),
        quote("สวยมากครับ ขอให้ลองเพิ่ม state ด้วยนะครับ"),
        paragraph("พลอย"),
    ]);
    assert_eq!(shown, ["ไฟล์ทั้งหมดอยู่ในหน้า Reader รอบสองค่ะ", "พลอย"]);
    assert!(trimmed);

    let (shown, _) = said(vec![
        paragraph("Noon works.\nOn Mon, 7 Dec 2026, Ploy wrote:"),
        quote("Lunch?"),
        paragraph(""),
        paragraph("Thanks,\nNok"),
    ]);
    assert_eq!(shown, ["Noon works.", "Thanks,\nNok"], "with the line that introduced it");

    // An answer after the quote it answers is no sign-off, nor are answers between quotes.
    let (shown, _) = said(vec![paragraph("Hi Ploy,"), quote("Can you make noon?"), paragraph("Yes, I can.")]);
    assert_eq!(shown, ["Hi Ploy,", "(quote)", "Yes, I can."]);
    let (shown, _) = said(vec![quote("Noon?"), paragraph("Sure"), quote("Slides?"), paragraph("Will do")]);
    assert_eq!(shown, ["(quote)", "Sure", "(quote)", "Will do"]);
}

#[test]
fn an_outlook_header_starts_the_history_with_the_line_over_it() {
    let (shown, trimmed) = said(vec![
        paragraph("Approved."),
        Block::Rule,
        paragraph("From: Mika Lindqvist\nSent: Monday, 7 December 2026 09:41\nTo: Nok\nSubject: Budget"),
        paragraph("Can you approve the budget?"),
    ]);
    assert_eq!(shown, ["Approved."]);
    assert!(trimmed);

    let (shown, _) =
        said(vec![paragraph("See below.\n\n-----Original Message-----\nFrom: Mika"), paragraph("The old one.")]);
    assert_eq!(shown, ["See below."]);
}

#[test]
fn a_from_line_alone_is_just_text() {
    let (shown, trimmed) = said(vec![paragraph("From: the team, with thanks."), paragraph("See you all.")]);
    assert_eq!(shown, ["From: the team, with thanks.", "See you all."]);
    assert!(!trimmed);
}

#[test]
fn a_forward_says_its_note_and_with_none_shows_whole() {
    let forwarded = || paragraph("---------- Forwarded message ---------\nFrom: Mika\nDate: Mon, 7 Dec 2026");
    let (shown, _) = said(vec![paragraph("FYI"), forwarded(), paragraph("The plan.")]);
    assert_eq!(shown, ["FYI"]);

    let (shown, trimmed) = said(vec![forwarded(), paragraph("The plan.")]);
    assert_eq!(shown.len(), 2, "nothing of its own: it shows whole");
    assert!(!trimmed);
}

#[test]
fn a_message_that_is_all_quote_shows_whole() {
    let (shown, trimmed) = said(vec![paragraph("On Mon, Ploy wrote:"), quote("Lunch?")]);
    assert_eq!(shown, ["On Mon, Ploy wrote:", "(quote)"]);
    assert!(!trimmed);
}

#[test]
fn the_signature_under_its_delimiter_is_left_out() {
    let (shown, trimmed) = said(vec![paragraph("Shipped tonight."), paragraph("-- \nMika Lindqvist\nOre release")]);
    assert_eq!(shown, ["Shipped tonight."]);
    assert!(trimmed);

    let (shown, _) = said(vec![paragraph("Shipped tonight.\n--\nMika")]);
    assert_eq!(shown, ["Shipped tonight."], "the delimiter's space trimmed away, as many programs do");

    let (shown, _) =
        said(vec![paragraph("Shipped.\n-- \nMika"), paragraph("On Mon, Ploy wrote:"), quote("Is it out?\n-- \nPloy")]);
    assert_eq!(shown, ["Shipped."], "history and signature both");
}

#[test]
fn a_phone_signing_off_is_left_out() {
    let (shown, trimmed) = said(vec![paragraph("On my way."), paragraph("Sent from my iPhone")]);
    assert_eq!(shown, ["On my way."]);
    assert!(trimmed);
}

#[test]
fn blank_paragraphs_and_lines_left_at_the_end_go() {
    let (shown, _) = said(vec![paragraph("Done."), paragraph("  "), Block::Rule, paragraph(""), quote("Is it?")]);
    assert_eq!(shown, ["Done."]);
}

#[test]
fn a_cut_keeps_the_styles_and_links_before_it() {
    let content = "See the plan, thanks.\nOn Mon, Mika wrote:".to_owned();
    let bold = Styled { range: 0..12, style: Style { bold: true, ..Style::default() } };
    let link = LinkSpan { range: 8..12, href: Href::parse("https://plan.example").unwrap() };
    let text = Text::new(content, vec![bold.clone()], vec![link.clone()]);
    let document = Document::new(vec![Block::Paragraph(text), quote("Plan?")], Vec::new());
    let fresh = fresh(&document);
    let Some(Block::Paragraph(cut)) = fresh.blocks().next() else { panic!("a paragraph is kept") };
    assert_eq!(cut.content(), "See the plan, thanks.");
    assert_eq!(cut.styles(), [bold]);
    assert_eq!(cut.links(), [link]);
}

#[test]
fn an_empty_or_picture_only_message_says_what_it_has() {
    let document = Document::default();
    assert!(fresh(&document).is_empty());

    let picture = Block::Image(Image { source: SourceId(0), alt: "Chart".to_owned(), ..Image::default() });
    let document = Document::new(vec![picture.clone()], Vec::new());
    assert_eq!(fresh(&document).blocks().collect::<Vec<_>>(), [&picture]);
}

#[test]
fn a_long_message_is_brief_by_its_first_blocks_and_always_one() {
    let block = |n: usize| paragraph(&"x".repeat(n));
    let document = Document::new(vec![block(400), block(400), block(400), block(400)], Vec::new());
    let fresh = fresh(&document);
    assert_eq!(fresh.brief(1_000), Some(3));
    assert_eq!(fresh.brief(5_000), None);
    assert_eq!(fresh.brief(10), Some(1), "the first block shows however long");

    let heading = Block::Heading(Heading { level: 1, text: Text::plain("x".repeat(600)) });
    let after = paragraph("A sentence said after it.");
    let document = Document::new(vec![heading, Block::Quote(vec![block(600)]), after], Vec::new());
    assert_eq!(super::fresh(&document).brief(1_000), Some(2), "text in a quote counts");
}

#[test]
fn hostile_input_is_read_in_linear_time() {
    let line = "On Mon, Ploy wrote:\n".repeat(50_000);
    let document = Document::new(vec![paragraph(&line), quote(&"> ".repeat(100_000))], Vec::new());
    let fresh = fresh(&document);
    assert!(!fresh.is_empty());
}
