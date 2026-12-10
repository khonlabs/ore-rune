use super::*;

fn item(text: &str) -> Block {
    Block::Item { number: None, text: text.to_owned() }
}

#[test]
fn a_summary_reads_into_paragraphs_headings_and_items() {
    let text = Text::parse(
        "The team agreed to ship on **Friday**.\nQA signs off first.\n\n- Ana owns the release\n* Notes go out after\n\nAction items:\n1. Review the build by Thursday\n2) Book the room",
    );
    assert_eq!(
        text.blocks(),
        [
            Block::Paragraph("The team agreed to ship on Friday. QA signs off first.".to_owned()),
            item("Ana owns the release"),
            item("Notes go out after"),
            Block::Heading("Action items:".to_owned()),
            Block::Item { number: Some(1), text: "Review the build by Thursday".to_owned() },
            Block::Item { number: Some(2), text: "Book the room".to_owned() },
        ]
    );
}

#[test]
fn markdown_headings_and_bold_lines_head_what_follows() {
    let text = Text::parse("## Key points\n- One\n**Next steps**\n- Two\n---\nDone");
    assert_eq!(
        text.blocks(),
        [
            Block::Heading("Key points".to_owned()),
            item("One"),
            Block::Heading("Next steps".to_owned()),
            item("Two"),
            Block::Paragraph("Done".to_owned()),
        ]
    );
}

#[test]
fn a_long_line_ending_in_a_colon_is_prose() {
    let line = "The client wrote back late on Monday with a list of questions about the contract:";
    assert_eq!(Text::parse(line).blocks(), [Block::Paragraph(line.to_owned())]);
}

#[test]
fn a_number_without_its_mark_is_prose() {
    assert_eq!(Text::parse("2024 was a good year").blocks(), [Block::Paragraph("2024 was a good year".to_owned())]);
}

#[test]
fn plain_text_marks_each_item() {
    let text = Text::parse("Gist\n- One\n1. First");
    assert_eq!(text.plain(), "Gist\n• One\n1. First");
}

#[test]
fn mail_keeps_its_lines_and_only_a_marked_line_heads_what_follows() {
    let mail = Text::parse_mail(
        "Dear Ms Smith:\n\nReader: done, today\nComposer: starts tomorrow\n\n- One\n- Two\n\n# Next\n\nPloy\nDesign",
    );
    assert_eq!(
        mail.blocks(),
        [
            Block::Paragraph("Dear Ms Smith:".to_owned()),
            Block::Paragraph("Reader: done, today\nComposer: starts tomorrow".to_owned()),
            item("One"),
            item("Two"),
            Block::Heading("Next".to_owned()),
            Block::Paragraph("Ploy\nDesign".to_owned()),
        ]
    );
    assert_eq!(
        mail.plain(),
        "Dear Ms Smith:\nReader: done, today\nComposer: starts tomorrow\n• One\n• Two\nNext\nPloy\nDesign"
    );
    // The same words as an answer run together, the salutation heading them.
    assert_eq!(Text::parse("Dear Ms Smith:\n\nPloy\nDesign").blocks()[0], Block::Heading("Dear Ms Smith:".to_owned()));
    assert_eq!(Text::parse("Dear Ms Smith:\n\nPloy\nDesign").blocks()[1], Block::Paragraph("Ploy Design".to_owned()));
}

#[test]
fn the_cells_of_a_table_in_mail_stand_apart() {
    let row = Text::parse_mail("Reader\tdone\ttoday");
    assert_eq!(row.blocks(), [Block::Paragraph("Reader · done · today".to_owned())]);
}

#[test]
fn nothing_reads_as_no_blocks() {
    assert!(Text::parse("  \n\n ").is_empty());
}

#[test]
fn a_draft_loses_the_fence_around_it() {
    assert_eq!(tidy("```text\nHi Ana,\n\nThanks!\n```"), "Hi Ana,\n\nThanks!");
    assert_eq!(tidy("```\nHi\n```"), "Hi");
}

#[test]
fn a_draft_loses_a_subject_line_tags_and_quotes() {
    assert_eq!(tidy("Subject: Lunch\n\nHi Ana,\nLunch on Friday?"), "Hi Ana,\nLunch on Friday?");
    assert_eq!(tidy("<text>\nHello\n</text>"), "Hello");
    assert_eq!(tidy("\"Hello there\""), "Hello there");
    assert_eq!(tidy("She said \"yes\" to it"), "She said \"yes\" to it");
}

#[test]
fn a_local_model_s_reasoning_is_left_out() {
    assert_eq!(tidy("<think>\nThe person wants a reply.\n</think>\n\nHi Ana,"), "Hi Ana,");
}

#[test]
fn line_endings_are_unix() {
    assert_eq!(tidy("Hi\r\nthere\r\n"), "Hi\nthere");
}

#[test]
fn inline_code_marks_go_but_a_lone_backtick_stays() {
    assert_eq!(inline("run `cargo test`"), "run cargo test");
    assert_eq!(inline("it`s"), "it`s");
}

#[test]
fn an_answer_written_as_markdown_reads_into_the_same_blocks() {
    let text = Text::parse(
        "# Reader, round two\nPloy sent the mockups.\nThey are on the grid.\n\nAction items:\n- Answer Ploy\n- Start the composer\n\nThen:\n1. Ship",
    );
    let written = text.markdown();
    assert_eq!(
        written,
        "## Reader, round two\n\nPloy sent the mockups. They are on the grid.\n\nAction items:\n\n- Answer Ploy\n- Start the composer\n\nThen:\n\n1. Ship"
    );
    assert_eq!(Text::parse(&written), text);
    assert_eq!(Text::default().markdown(), "");
}
