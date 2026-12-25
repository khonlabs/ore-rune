use super::super::{
    Frame, Heading, Image, LineInk, LinkSpan, Look, Sides, SourceId, Space, Stretch, Style, Styled, Weight,
};
use super::*;
use crate::document::Href;

fn paragraph(content: &str) -> Block {
    Block::Paragraph(Text::plain(content))
}

fn quote(content: &str) -> Block {
    Block::quote(vec![paragraph(content)])
}

/// `blocks` in a box the page drew a line beside, as Gmail draws one beside its quote.
fn boxed(blocks: Vec<Block>) -> Block {
    let line = Border::solid(1.0, LineInk::Text);
    let look = Look { border: Sides { left: line, ..Sides::default() }, ..Look::default() };
    Block::Frame(Frame { look, blocks, ..Frame::default() })
}

/// Each of `blocks`' text.
fn texts<'a>(blocks: impl Iterator<Item = &'a Block>) -> Vec<String> {
    blocks
        .map(|block| match block {
            Block::Paragraph(text) => text.content().to_owned(),
            Block::Quote(_) => "(quote)".to_owned(),
            Block::Space(_) => "¶".to_owned(),
            Block::Rule => "(rule)".to_owned(),
            Block::Frame(_) => "(box)".to_owned(),
            other => format!("{other:?}"),
        })
        .collect()
}

/// What `blocks` say themselves, each block's text.
fn said(blocks: Vec<Block>) -> (Vec<String>, bool) {
    let document = Document::new(blocks, Vec::new());
    let fresh = fresh(&document);
    (texts(fresh.blocks()), fresh.is_trimmed())
}

/// What `blocks` say above what is left out, what is left out, and what they say under it.
fn parts(blocks: Vec<Block>) -> [Vec<String>; 3] {
    let document = Document::new(blocks, Vec::new());
    let fresh = fresh(&document);
    [texts(fresh.before()), texts(fresh.left_out()), texts(fresh.after())]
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
fn a_quote_in_a_box_the_page_drew_is_history_as_gmail_draws_one() {
    let reply = "Thank you so much.\n\nBest regards,\nThanathip";
    let introduction = "ในวันที่ อังคาร 8 ธ.ค. 2026 เวลา 17:16 น. Pim <pim@ore.example> เขียนว่า:";
    let earlier = boxed(vec![Block::quote(vec![
        paragraph("Dear N'Tak,\n\nWelcome aboard!\n\nOn Tue, 8 Dec 2026 at 08:46, Thanathip wrote:"),
        boxed(vec![quote("May I send the letter later?")]),
    ])]);
    let [before, left_out, after] = parts(vec![paragraph(&format!("{reply}\n\n{introduction}")), earlier]);
    assert_eq!(before, [reply]);
    assert_eq!(left_out, [introduction, "(box)"]);
    assert!(after.is_empty());

    let (shown, _) = said(vec![paragraph("Noon works."), boxed(vec![boxed(vec![quote("Lunch?")])]), paragraph("Nok")]);
    assert_eq!(shown, ["Noon works.", "Nok"], "however deep the boxes, and a sign-off under them stays");
}

#[test]
fn a_box_that_says_more_than_quotes_is_what_the_sender_wrote() {
    for blocks in [
        vec![paragraph("Hi Ploy,"), boxed(vec![paragraph("Note:"), quote("Lunch?")])],
        vec![paragraph("Hi Ploy,"), boxed(Vec::new())],
        vec![
            boxed(vec![quote("Can you make noon?")]),
            paragraph("Yes."),
            boxed(vec![quote("Slides?")]),
            paragraph("Sure."),
        ],
    ] {
        let (_, trimmed) = said(blocks);
        assert!(!trimmed);
    }
}

#[test]
fn an_outlook_header_in_a_box_starts_the_history_with_the_box() {
    // Outlook draws a line over its header with the box's top edge.
    let header = boxed(vec![
        Block::Space(Space::PARAGRAPH),
        paragraph("From: Ploy <ploy@ore.example>\nSent: Monday, 7 December 2026 09:00\nTo: Nok\nSubject: Lunch"),
    ]);
    let [before, left_out, _] = parts(vec![
        paragraph("Thanks, see you then."),
        paragraph(" "),
        header,
        paragraph(" "),
        paragraph("Shall we meet?"),
    ]);
    assert_eq!(before, ["Thanks, see you then."]);
    assert_eq!(left_out, ["(box)", " ", "Shall we meet?"]);

    // One that comes after the box's own words can't be cut from them.
    let (_, trimmed) =
        said(vec![paragraph("Hi."), boxed(vec![paragraph("Agenda"), paragraph("From: Ploy\nSent: Monday")])]);
    assert!(!trimmed);
}

#[test]
fn a_line_drawn_in_plain_text_over_a_header_goes_with_it() {
    let (shown, trimmed) = said(vec![
        paragraph("Yes, tomorrow."),
        paragraph("________________________________"),
        paragraph("จาก: Ploy <ploy@ore.example>\nส่ง: 7 ธันวาคม 2569 9:00\nถึง: Nok"),
        paragraph("Lunch?"),
    ]);
    assert_eq!((shown, trimmed), (vec!["Yes, tomorrow.".to_owned()], true));
}

#[test]
fn a_trip_and_a_memo_are_what_the_sender_wrote() {
    for says in ["From: Bangkok\nTo: Osaka\nDate: 23 November 2026", "To: All staff\nFrom: HR\nDate: 1 January 2027"] {
        let (shown, trimmed) = said(vec![paragraph(says), paragraph("Gate opens at 9.")]);
        assert_eq!((shown, trimmed), (vec![says.to_owned(), "Gate opens at 9.".to_owned()], false));
    }
}

/// As Outlook draws the line over the message answered: in a box in the middle of the page, or in a
/// line of text of its own, before the header or at its start.
#[test]
fn a_line_the_page_draws_over_a_header_goes_with_it_however_it_is_drawn() {
    let look = Look { border: Sides::all(Border::solid(1.0, LineInk::Reader)), ..Look::default() };
    let line = || Atom::Frame(Frame { look: look.clone(), ..Frame::default() });
    let header = "From: Ploy\nSent: Monday";
    let within = Text::plain(format!("\n{header}")).with_atoms(vec![TextAtom { at: 0, atom: line() }]);
    let boxed = Block::Frame(Frame { blocks: vec![Block::Rule], ..Frame::default() });
    for over in [
        vec![boxed, paragraph(header)],
        vec![Block::Paragraph(Text::of_atoms(vec![line()])), paragraph(header)],
        vec![Block::Paragraph(within)],
    ] {
        let blocks = [vec![paragraph("Yes.")], over, vec![paragraph("Lunch?")]].concat();
        let document = Document::new(blocks.clone(), Vec::new());
        let fresh = fresh(&document);
        assert_eq!(fresh.blocks().collect::<Vec<_>>(), [&blocks[0]]);
        assert_eq!(fresh.left_out().collect::<Vec<_>>(), blocks[1..].iter().collect::<Vec<_>>());
    }
    // A box with a word in it is the sender's.
    let word = Frame { blocks: vec![paragraph("Paid")], ..Frame::default() };
    let stamped = Block::Paragraph(Text::of_atoms(vec![Atom::Frame(word)]));
    let document = Document::new(vec![paragraph("Yes."), stamped, paragraph(header)], Vec::new());
    assert_eq!(fresh(&document).len(), 2);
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
    for line in ["Sent from my iPhone", "ส่งจาก iPhone ของฉัน", "Sent from Outlook for iOS", "Von meinem iPhone gesendet"]
    {
        let (shown, trimmed) = said(vec![paragraph("On my way."), paragraph(line)]);
        assert_eq!((shown, trimmed), (vec!["On my way.".to_owned()], true), "{line}");
    }
}

#[test]
fn blank_paragraphs_and_lines_left_at_the_end_go() {
    let (shown, _) = said(vec![paragraph("Done."), paragraph("  "), Block::Rule, paragraph(""), quote("Is it?")]);
    assert_eq!(shown, ["Done."]);
}

#[test]
fn a_cut_keeps_the_styles_links_and_unbroken_runs_before_it() {
    let content = "See the plan, thanks.\nOn Mon, Mika wrote:".to_owned();
    let bold = Styled { range: 0..12, style: Style { weight: Weight::BOLD, ..Style::default() } };
    let link = LinkSpan { range: 8..12, href: Href::parse("https://plan.example").unwrap() };
    let text =
        Text::new(content, vec![bold.clone()], vec![link.clone()]).with_unbroken(vec![(4..12).into(), (14..30).into()]);
    let document = Document::new(vec![Block::Paragraph(text), quote("Plan?")], Vec::new());
    let fresh = fresh(&document);
    let Some(Block::Paragraph(cut)) = fresh.blocks().next() else { panic!("a paragraph is kept") };
    assert_eq!(cut.content(), "See the plan, thanks.");
    assert_eq!(cut.styles(), [bold]);
    assert_eq!(cut.links(), [link]);
    assert_eq!(
        cut.unbroken(),
        [Stretch::from(4..12), (14..21).into()],
        "a run kept on one line is cut where the text is"
    );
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
    let document = Document::new(vec![heading, Block::quote(vec![block(600)]), after], Vec::new());
    assert_eq!(super::fresh(&document).brief(1_000), Some(2), "text in a quote counts");
}

#[test]
fn what_is_left_out_is_kept_where_the_document_has_it() {
    let [before, left_out, after] = parts(vec![
        paragraph("Noon works for me."),
        paragraph("On Mon, 7 Dec 2026 at 09:41, Ploy Srisuk <ploy@ore.example> wrote:"),
        quote("Lunch tomorrow?"),
    ]);
    assert_eq!(before, ["Noon works for me."]);
    assert_eq!(left_out, ["On Mon, 7 Dec 2026 at 09:41, Ploy Srisuk <ploy@ore.example> wrote:", "(quote)"]);
    assert!(after.is_empty());

    // Cut within a paragraph, the line that introduces the quote starts what is left out.
    let [before, left_out, _] = parts(vec![paragraph("Noon works.\nOn Mon, 7 Dec 2026, Ploy wrote:"), quote("Lunch?")]);
    assert_eq!(before, ["Noon works."]);
    assert_eq!(left_out, ["On Mon, 7 Dec 2026, Ploy wrote:", "(quote)"]);

    // The signature and the history under it, one after the other.
    let [before, left_out, _] =
        parts(vec![paragraph("Shipped.\n-- \nMika"), paragraph("On Mon, Ploy wrote:"), quote("Is it out?")]);
    assert_eq!(before, ["Shipped."]);
    assert_eq!(left_out, ["-- \nMika", "On Mon, Ploy wrote:", "(quote)"]);
}

#[test]
fn a_sign_off_comes_after_what_is_left_out_and_the_room_between_stays_with_it() {
    const APART: Block = Block::Space(Space::PARAGRAPH);
    let [before, left_out, after] = parts(vec![
        paragraph("Noon works for me."),
        APART,
        paragraph("On Mon, 7 Dec 2026 at 09:41, Ploy Srisuk <ploy@ore.example> wrote:"),
        APART,
        quote("Lunch tomorrow?"),
        APART,
        paragraph("Nok"),
        APART,
    ]);
    assert_eq!(before, ["Noon works for me."]);
    assert_eq!(left_out, ["On Mon, 7 Dec 2026 at 09:41, Ploy Srisuk <ploy@ore.example> wrote:", "¶", "(quote)"]);
    assert_eq!(after, ["¶", "Nok"]);
}

#[test]
fn what_is_left_out_starts_with_what_it_says_and_keeps_a_line_drawn_over_it() {
    let [before, left_out, _] =
        parts(vec![paragraph("Done."), paragraph("  "), Block::Rule, paragraph(""), quote("Is it?"), paragraph("")]);
    assert_eq!(before, ["Done."]);
    assert_eq!(left_out, ["(rule)", "", "(quote)"], "no blank line above it, nor under it");
}

#[test]
fn nothing_is_left_out_of_a_message_with_no_history_or_of_one_that_is_all_history() {
    for blocks in [
        vec![paragraph("From: the team, with thanks."), paragraph("See you all.")],
        vec![paragraph("On Mon, Ploy wrote:"), quote("Lunch?")],
        vec![quote("Can you make noon?"), paragraph("Yes."), quote("And bring the slides?"), paragraph("Will do.")],
    ] {
        let [_, left_out, after] = parts(blocks);
        assert!(left_out.is_empty());
        assert!(after.is_empty());
    }
}

#[test]
fn a_cut_carries_the_styles_and_links_after_it_to_what_is_left_out() {
    let content = "Thanks.\nOn Mon, Mika wrote:".to_owned();
    let bold = Styled { range: 0..10, style: Style { weight: Weight::BOLD, ..Style::default() } };
    let at = content.find("Mika").unwrap();
    let link = LinkSpan { range: at..at + 4, href: Href::parse("mailto:mika@ore.example").unwrap() };
    let text = Text::new(content, vec![bold], vec![link.clone()]);
    let document = Document::new(vec![Block::Paragraph(text), quote("Plan?")], Vec::new());
    let fresh = fresh(&document);
    let Some(Block::Paragraph(rest)) = fresh.left_out().next() else { panic!("the rest of the paragraph") };
    assert_eq!(rest.content(), "On Mon, Mika wrote:");
    let start = "Thanks.\n".len();
    let [bold] = rest.styles() else { panic!("one style carries on") };
    assert_eq!(bold.range, 0..10 - start, "from where the cut is");
    assert_eq!(rest.links(), [LinkSpan { range: link.range.start - start..link.range.end - start, ..link }]);
}

#[test]
fn hostile_input_is_read_in_linear_time() {
    let line = "On Mon, Ploy wrote:\n".repeat(50_000);
    let document = Document::new(vec![paragraph(&line), quote(&"> ".repeat(100_000))], Vec::new());
    let fresh = fresh(&document);
    assert!(!fresh.is_empty());
}
